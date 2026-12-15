"""The v2 sets' parts: tasks files and checks, the prompt lint, relevance, questions, stripped copies, models."""

import json
import unittest.mock
import subprocess
import tempfile
import unittest
from dataclasses import replace
from pathlib import Path

import bench
from cgbench import config, lint, navscore, outcomes, relevance, scoring, tasksets, workspace
from cgbench.config import Task
from cgbench.transcript import Call, Transcript
from tests.test_inputs import REPO_TOML, CloneFixture, git, repo, task
from tests.test_outcomes import call
from tests.test_run_and_score import STREAM

NAV_TOML = """
[[task]]
id = "q"
repo = "r"
commit = "{commit}"
parent = "p"
type = "nav"
prompt = "where?"
{extra}
"""


class Config(unittest.TestCase):
    def load(self, text, private=None):
        with tempfile.TemporaryDirectory() as folder:
            repos_path, tasks_path = Path(folder) / "r.toml", Path(folder) / "t.toml"
            repos_path.write_text(REPO_TOML.format(kind="large"))
            if private is not None:
                (Path(folder) / "p.toml").write_text(private)
            tasks_path.write_text(text)
            loaded = config.load_repos(repos_path, Path(folder) / "p.toml")
            return loaded, config.load_tasks(loaded, tasks_path)

    def test_a_question(self):
        _, tasks = self.load(NAV_TOML.format(commit="p", extra='key = [{file = "a/b.rs", function = "f"}]'))
        question = tasks["q"]
        self.assertEqual((question.key, question.size, question.lines), ((("a/b.rs", "f"),), None, None))
        self.assertFalse(question.edits)
        self.assertTrue(task().edits)

    def test_a_question_rejects(self):
        for commit, extra in (("c", 'key = [{file = "a", function = "f"}]'), ("p", ""),
                              ("p", 'key = [{file = "a", function = "f"}]\ntest = ["x"]')):
            with self.subTest(commit=commit, extra=extra), self.assertRaises(ValueError):
                self.load(NAV_TOML.format(commit=commit, extra=extra))

    def test_private_repos_merge_when_present(self):
        private = REPO_TOML.format(kind="large").replace('name = "r"', 'name = "secret"').replace(
            'test = ["pytest"]', 'test = []\nstrip = ["CLAUDE.md", ".claude"]')
        loaded, _ = self.load("task = []", private)
        self.assertEqual(sorted(loaded), ["r", "secret"])
        self.assertEqual(loaded["secret"].strip, ("CLAUDE.md", ".claude"))
        self.assertEqual(loaded["secret"].test, ())
        loaded, _ = self.load("task = []")
        self.assertEqual(sorted(loaded), ["r"])

    def test_sets(self):
        self.assertEqual(sorted(tasksets.SETS), ["layerflow", "search", "v1"])
        self.assertEqual(tasksets.SETS["layerflow"].path.parent, config.PRIVATE_DIR)
        self.assertNotEqual(config.PRIVATE_DIR.resolve().parts[:len(config.BENCH_DIR.parent.resolve().parts)],
                            config.BENCH_DIR.parent.resolve().parts)  # never inside this repository


class Lint(unittest.TestCase):
    DIFF = "\n".join([
        "diff --git a/src/walk_dir.rs b/src/walk_dir.rs",
        "--- a/src/walk_dir.rs",
        "+++ b/src/walk_dir.rs",
        "@@ -1,3 +1,3 @@ fn should_skip(entry: DirEntry) {",
        " let unchanged_name = 1;",
        "-    let x = parseGlob(y);",
        "+    fn mount(app: App) -> HTTPServer {}",
        "+    let ok = 1;",
    ])

    def test_identifiers(self):
        found = lint.identifiers(self.DIFF, ["src/walk_dir.rs", "src/index.ts", "a/ab.py"])
        self.assertEqual(found, {"should_skip", "DirEntry", "parseGlob", "mount", "HTTPServer", "walk_dir"})

    def test_compound(self):
        for word in ("snake_case", "camelCase", "PascalCase", "HTTPServer", "a1_b"):
            self.assertTrue(lint.is_compound(word), word)
        for word in ("plain", "Plain", "HTTP", "_private", "x_", "Mount", "__init__"):
            self.assertFalse(lint.is_compound(word), word)

    def test_problems(self):
        names = {"should_skip", "mount", "walk_dir"}
        self.assertEqual(lint.problems("When files are mounted, nothing is skipped.", names), [])
        # a single word only in its own case: the type Mount is not the function mount
        self.assertEqual(lint.problems("The Mount step and should_skip are wrong.", names),
                         ["names 'should_skip'"])
        self.assertEqual(lint.problems("Then mount it.", names), ["names 'mount'"])
        # a compound name in any case
        self.assertEqual(lint.problems("Set WALK_DIR first.", names), ["names 'walk_dir'"])
        # a word the tests require may be allowed, by the task, in the open
        self.assertEqual(lint.problems("Then mount it.", names, ("mount",)), [])
        self.assertEqual(lint.problems("Fix someHelper in lib.rs, see `x`.", names),
                         ["compound word 'someHelper'", "file name 'lib.rs'", "a backtick"])


class Quotas(unittest.TestCase):
    def tasks(self, counts, discriminating=16, kind="large"):
        out, number = [], 0
        for kind_name, count in counts.items():
            for _ in range(count):
                edits = kind_name != "nav"
                out.append(task(id=f"t{number}", type=kind_name, test=("x",) if edits and number < discriminating else ()))
                number += 1
        return out, {"r": repo(kind=kind)}

    def test_search(self):
        tasks, repos = self.tasks({"bug": 8, "contract": 8, "feature": 4, "nav": 4})
        self.assertEqual(tasksets.search_quotas(tasks, repos), [])
        tasks, repos = self.tasks({"bug": 7, "contract": 8, "feature": 4, "nav": 4}, discriminating=15, kind="small")
        found = tasksets.search_quotas(tasks, repos)
        self.assertIn("type bug: 7, not 8", found)
        self.assertIn("t0: repository r is small", found)
        self.assertIn("15 edit tasks with discriminating tests, not 16 or more", found)
        tasks, repos = self.tasks({"bug": 8, "contract": 8, "feature": 4, "nav": 4})
        tasks = [replace(each, tests_discriminate=False) if each.id == "t0" else each for each in tasks]
        self.assertIn("15 edit tasks with discriminating tests, not 16 or more", tasksets.search_quotas(tasks, repos))

    def test_layerflow(self):
        tasks, repos = self.tasks({"bug": 2, "contract": 2, "feature": 2, "nav": 2}, discriminating=0)
        self.assertEqual(tasksets.layerflow_quotas(tasks, repos), [])
        tasks, repos = self.tasks({"bug": 5, "contract": 1, "nav": 1}, discriminating=1)
        self.assertEqual(tasksets.layerflow_quotas(tasks, repos),
                         ["7 tasks, not 8", "nav: 1, not 2 or more", "contract: 1, not 2 or more", "t0: has a test command"])


class References(CloneFixture):
    def test_prompt_lint_against_the_reference(self):
        # the fixture's answer changes a.py ("one" -> "two") and adds tests/t.py
        self.assertEqual(tasksets.reference_problems([replace(self.task, prompt="Make it say two.")], {"r": self.repo},
                                                     self.root), [])
        clone = self.root / "r"
        (clone / "split_words.py").write_text("def find_ordinal():\n    pass\n")
        git(clone, "add", ".")
        git(clone, "commit", "-qm", "more")
        later = replace(self.task, commit=git(clone, "rev-parse", "HEAD"), prompt="Fix find_ordinal in split words.")
        found = tasksets.reference_problems([later], {"r": self.repo}, self.root)
        self.assertEqual(found, ["t: prompt names 'find_ordinal'"])

    def test_contract_needs_callers(self):
        contract = replace(self.task, type="contract", prompt="Change it.")
        self.assertEqual(tasksets.reference_problems([contract], {"r": self.repo}, self.root),
                         ["t: a contract change in 1 hunks of 1 files, not 5+ in 2+"])
        self.assertEqual(tasksets._contract(contract, "@@\n" * 5, ["a", "b"]), [])
        self.assertEqual(len(tasksets._contract(contract, "@@\n" * 5, ["a"])), 1)
        self.assertEqual(len(tasksets._contract(contract, "@@\n" * 4, ["a", "b"])), 1)

    def test_a_question_is_linted_against_its_key(self):
        question = replace(self.task, type="nav", commit=self.task.parent, key=(("src/glob_set.rs", "matches"),),
                           prompt="Which part matches the glob set?")
        self.assertEqual(tasksets.reference_problems([question], {"r": self.repo}, self.root),
                         ["t: prompt names 'matches'"])
        fine = replace(question, prompt="Which part decides whether a pattern applies?")
        self.assertEqual(tasksets.reference_problems([fine], {"r": self.repo}, self.root), [])

    def test_the_set_check_runs_both(self):
        check = tasksets._with_references(lambda tasks, repos: ["quota"])
        with unittest.mock.patch.object(tasksets, "reference_problems", return_value=["lint"]):
            self.assertEqual(check([], {}), ["quota", "lint"])


class Strip(CloneFixture):
    def test_stripped_paths_are_gone_and_out_of_the_diff(self):
        clone = self.root / "r"
        (clone / ".claude").mkdir()
        (clone / ".claude" / "settings.json").write_text("{}")
        (clone / "CLAUDE.md").write_text("rules")
        (clone / "docs").mkdir()
        (clone / "docs" / "x.md").write_text("doc")
        git(clone, "add", ".")
        git(clone, "commit", "-qm", "agent files")
        parent = git(clone, "rev-parse", "HEAD")
        (clone / "a.py").write_text("three\n")
        git(clone, "commit", "-qam", "answer")
        self.task = replace(self.task, parent=parent, commit=git(clone, "rev-parse", "HEAD"))
        self.repo = replace(self.repo, strip=("CLAUDE.md", ".claude", ".mcp.json"))
        copy = self.prepare()
        self.assertFalse((copy / "CLAUDE.md").exists())
        self.assertFalse((copy / ".claude").exists())
        self.assertTrue((copy / "docs" / "x.md").exists())
        self.assertEqual(git(copy, "status", "--porcelain"), "")
        (copy / "a.py").write_text("changed\n")
        changed = workspace.changes(copy, self.task.parent)
        self.assertIn("a/a.py", changed)
        self.assertNotIn("CLAUDE", changed)
        self.assertNotIn(".claude", changed)

    def test_nothing_to_strip(self):
        self.repo = replace(self.repo, strip=("CLAUDE.md",))
        copy = self.prepare()
        self.assertEqual(git(copy, "status", "--porcelain"), "")


class Relevance(unittest.TestCase):
    RELEVANT = ("crates/ignore/src/walk.rs",)

    def test_opens(self):
        self.assertTrue(relevance.opens(call(0, "Read", file_path="/c/crates/ignore/src/walk.rs"), self.RELEVANT))
        self.assertTrue(relevance.opens(call(0, "Read", file_path="crates/ignore/src/walk.rs"), self.RELEVANT))
        self.assertTrue(relevance.opens(call(0, "Bash", command="sed -n 1,9p crates/ignore/src/walk.rs"), self.RELEVANT))
        self.assertFalse(relevance.opens(call(0, "Read", file_path="/c/other/crates/ignore/src/walk.rs.bak"), self.RELEVANT))
        self.assertFalse(relevance.opens(call(0, "Read", file_path="/c/xcrates/ignore/src/walk.rs"), self.RELEVANT))
        shown = "crates/ignore/src/walk.rs:10-30\nfn x() {}"
        self.assertTrue(relevance.opens(call(0, "mcp__codeglance__read_symbol", result=shown, name="x"), self.RELEVANT))
        self.assertFalse(relevance.opens(call(0, "mcp__codeglance__find_symbol", result=shown, name="x"), self.RELEVANT))
        self.assertFalse(relevance.opens(call(0, "Grep", result=shown, pattern="x"), self.RELEVANT))
        self.assertFalse(relevance.opens(call(0, "mcp__codeglance__read_symbol", result="other.rs", name="x"),
                                         self.RELEVANT))

    def test_first(self):
        calls = [call(0, "Read", file_path="/c/a.rs"), call(1, "Read", file_path="/c/crates/ignore/src/walk.rs"),
                 call(2, "Read", file_path="/c/crates/ignore/src/walk.rs")]
        self.assertIs(relevance.first(calls, self.RELEVANT), calls[1])
        self.assertIsNone(relevance.first(calls, ()))
        self.assertIsNone(relevance.first(calls[:1], self.RELEVANT))


class Measures(unittest.TestCase):
    def test_whole_run_and_first_relevant(self):
        calls = [
            call(0, "Grep", turn=1, result="g" * 40, pattern="x"),
            call(1, "Read", turn=2, result="r" * 400, file_path="/r/other.rs"),
            call(2, "Read", turn=3, result="w" * 80, file_path="/r/src/walk.rs"),
            call(3, "Edit", turn=4, result="", file_path="/r/src/walk.rs"),
            call(4, "Read", turn=5, result="z" * 40, file_path="/r/src/walk.rs"),
            call(5, "Read", turn=5, result="s" * 400, subagent=True, file_path="/r/src/walk.rs"),
        ]
        found = outcomes.measure(Transcript(calls=calls, turns=5), "/r", lambda path: None, ("src/walk.rs",))
        self.assertEqual(found["read_tokens_total"], 10 + 100 + 20 + 10)
        self.assertEqual((found["turns_to_first_relevant"], found["calls_to_first_relevant"],
                          found["read_tokens_before_first_relevant"]), (3, 2, 110))
        never = outcomes.measure(Transcript(calls=calls[:2], turns=2), "/r", lambda path: None, ("src/walk.rs",))
        self.assertEqual((never["turns_to_first_relevant"], never["calls_to_first_relevant"],
                          never["read_tokens_before_first_relevant"]), (None, None, None))


class Answers(unittest.TestCase):
    KEY = (("crates/ignore/src/walk.rs", "should_skip_entry"), ("crates/ignore/src/dir.rs", "matched"))

    def test_score(self):
        full = "It is decided in crates/ignore/src/walk.rs (should_skip_entry), then dir.rs calls matched()."
        self.assertEqual(navscore.score(full, self.KEY), {"named": 4, "of": 4, "passed": True})
        self.assertEqual(navscore.score("walk.rs decides, in should_skip_entry_fast and unmatched.", self.KEY),
                         {"named": 1, "of": 4, "passed": False})
        self.assertEqual(navscore.score("mywalk.rs and xdir.rs: should_skip_entry matched", self.KEY),
                         {"named": 2, "of": 4, "passed": False})
        self.assertEqual(navscore.score("", self.KEY), {"named": 0, "of": 4, "passed": False})


class ScoreQuestion(CloneFixture):
    def test_a_question_scores_the_answer_not_a_diff(self):
        copy = self.prepare()
        run = self.root / "run"
        run.mkdir()
        (run / "meta.json").write_text(json.dumps({"copy": str(copy), "arm": "on", "model": "haiku",
                                                   "timed_out": False, "seconds": 1}))
        stream = [*STREAM[:-1], {**STREAM[-1], "result": "See a.py, function decide."}]
        (run / "stream.jsonl").write_text("\n".join(json.dumps(event) for event in stream))
        question = replace(self.task, type="nav", commit=self.task.parent, key=(("a.py", "decide"),))
        found = scoring.score(run, question, self.repo, [], root=self.root)
        self.assertEqual(found["answer"], {"named": 2, "of": 2, "passed": True})
        self.assertEqual(found["model"], "haiku")
        self.assertNotIn("diff", found)
        self.assertNotIn("tests", found)
        self.assertFalse((run / "agent.diff").exists())
        self.assertEqual(json.loads((run / "score.json").read_text())["answer"]["passed"], True)

    def test_an_edit_without_a_test_command_has_no_tests(self):
        copy = self.prepare()
        run = self.root / "run"
        run.mkdir()
        (run / "meta.json").write_text(json.dumps({"copy": str(copy), "arm": "off", "timed_out": False, "seconds": 1}))
        (run / "stream.jsonl").write_text("\n".join(json.dumps(event) for event in STREAM))
        found = scoring.score(run, self.task, replace(self.repo, test=()), [], root=self.root)
        self.assertIn("diff", found)
        self.assertNotIn("tests", found)
        self.assertIsNone(found["model"])
        self.assertEqual(found["outcomes"]["turns_to_first_relevant"], None)


class Budgets(unittest.TestCase):
    def test_by_model_unless_named(self):
        args = type("A", (), {"budget": None})()
        self.assertEqual((bench._budget(args, "sonnet"), bench._budget(args, "haiku")), (5.0, 2.0))
        args.budget = 1.5
        self.assertEqual(bench._budget(args, "haiku"), 1.5)

    def test_an_unknown_model_needs_a_budget(self):
        with self.assertRaises(SystemExit), unittest.mock.patch.object(bench, "_load", return_value=({}, {})):
            bench.main(["batch", "--run-id", "x", "--models", "opus", "--runs", tempfile.gettempdir()])


if __name__ == "__main__":
    unittest.main()
