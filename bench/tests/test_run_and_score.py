import json
import sys
import tempfile
import unittest
from dataclasses import replace
from pathlib import Path

from cgbench import runner, scoring, workspace
from tests.test_inputs import CloneFixture as Fixture

STREAM = [
    {"type": "system", "subtype": "init", "tools": ["Read"], "mcp_servers": [], "sandbox_enabled": True},
    {"type": "assistant", "parent_tool_use_id": None, "message": {"id": "m1", "content": [
        {"type": "tool_use", "id": "t1", "name": "Edit", "input": {"file_path": "a.py"}}]}},
    {"type": "result", "total_cost_usd": 0.1, "num_turns": 1, "usage": {"output_tokens": 5}},
]


class Score(Fixture):
    def run_dir(self, edit):
        copy = self.prepare()
        (copy / "a.py").write_text(edit)
        run = self.root / "run"
        run.mkdir()
        (run / "meta.json").write_text(json.dumps({"copy": str(copy), "arm": "off", "timed_out": False, "seconds": 1}))
        (run / "stream.jsonl").write_text("\n".join(json.dumps(event) for event in STREAM))
        return run, copy

    def score(self, run, run_tests=True, command=(sys.executable, "-c", "pass")):
        task = replace(self.task, test=command)
        return scoring.score(run, task, self.repo, [], run_tests=run_tests, root=self.root)

    def test_scores_and_runs_the_tests_over_the_reference_tests(self):
        run, copy = self.run_dir("two\n")
        found = self.score(run, command=(sys.executable, "-c", "import pathlib; assert pathlib.Path('tests/t.py').exists()"))
        self.assertEqual(found["diff"]["line_f1"], 1.0)
        self.assertEqual(found["tests"]["overlaid"], ["tests/t.py"])
        self.assertTrue(found["tests"]["passed"])
        self.assertEqual(found["isolation_problems"], [])
        self.assertTrue(found["outcomes"]["edited"])
        self.assertEqual(json.loads((run / "score.json").read_text())["cost"]["total_cost_usd"], 0.1)

    def test_without_tests(self):
        run, _ = self.run_dir("wrong\n")
        found = self.score(run, run_tests=False)
        self.assertNotIn("tests", found)
        self.assertTrue(found["tests_discriminate"])
        flagged = replace(self.task, tests_discriminate=False)
        found = scoring.score(run, flagged, self.repo, [], run_tests=False, root=self.root)
        self.assertFalse(found["tests_discriminate"])
        self.assertEqual(found["diff"]["line_f1"], 0.5)  # both remove "one", only the reference adds "two"

    def test_the_agent_diff_is_taken_once(self):
        run, copy = self.run_dir("two\n")
        self.score(run)
        (copy / "a.py").write_text("changed after\n")
        self.score(run)
        self.assertNotIn("changed after", (run / "agent.diff").read_text())


class Runner(unittest.TestCase):
    def test_claude_args(self):
        plan = runner.Plan(task=None, repo=None, arm="off", model="sonnet", out=Path("/o"), binary=Path("/b"),
                           max_turns=7, budget_usd=2.5, timeout=10)
        args = runner.claude_args(plan, Path("/s.json"), Path("/m.json"), "sid")
        joined = " ".join(args)
        for flag in ("--setting-sources  --settings /s.json", "--strict-mcp-config --mcp-config /m.json",
                     "--max-turns 7", "--max-budget-usd 2.5", "--session-id sid", "--model sonnet",
                     "--permission-prompts none", "--disallowedTools WebFetch,WebSearch"):
            self.assertIn(flag, joined)
        self.assertEqual(args[args.index("--setting-sources") + 1], "")

    def test_keep_session(self):
        with tempfile.TemporaryDirectory() as folder:
            projects, dest = Path(folder) / "projects", Path(folder) / "kept"
            (projects / "p" / "sid" / "subagents").mkdir(parents=True)
            (projects / "p" / "sid.jsonl").write_text("x")
            (projects / "p" / "sid" / "subagents" / "a.jsonl").write_text("y")
            (projects / "q").mkdir()
            (projects / "q" / "other.jsonl").write_text("z")
            kept = runner.keep_session("sid", dest, projects)
            self.assertEqual(kept, [str(projects / "p" / "sid.jsonl")])
            self.assertEqual((dest / "sid" / "subagents" / "a.jsonl").read_text(), "y")
            self.assertEqual(runner.keep_session("none", Path(folder) / "empty", projects), [])
            self.assertFalse((Path(folder) / "empty").exists())
            (projects / "p" / "lone.jsonl").write_text("w")
            runner.keep_session("lone", dest, projects)
            self.assertFalse((dest / "lone").exists())


class LineCount(unittest.TestCase):
    def test_counts_or_none(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "a"
            path.write_text("1\n2\n3")
            self.assertEqual(scoring.line_count(str(path)), 3)
            self.assertIsNone(scoring.line_count(str(Path(folder) / "missing")))


if __name__ == "__main__":
    unittest.main()
