import os
import subprocess
import sys
import tempfile
import time
import unittest
from dataclasses import replace
from pathlib import Path

from cgbench import config, environment, quotas, repos, testscore, workspace
from cgbench.config import Repo, Task

REPO_TOML = """
[[repo]]
name = "r"
url = "u"
pin = "p"
kind = "{kind}"
lang = "python"
test = ["pytest"]
test_paths = '^tests/'
"""
TASK_TOML = """
[[task]]
id = "{id}"
repo = "{repo}"
commit = "c"
parent = "p"
type = "{type}"
size = "S"
lines = {lines}
prompt = "  do it  "
"""


def repo(name="r", kind="small", **extra):
    return Repo(name=name, url="u", pin="p", kind=kind, lang="py", test=("pytest",), test_paths="^tests/", **extra)


def task(id="t", repo_name="r", type="bug", size="S", **extra):
    return Task(id=id, repo=repo_name, commit="c", parent="p", type=type, size=size, lines=10, prompt="x", **extra)


class Config(unittest.TestCase):
    def load(self, kind="small", tasks=({},)):
        with tempfile.TemporaryDirectory() as folder:
            repos_path, tasks_path = Path(folder) / "r.toml", Path(folder) / "t.toml"
            repos_path.write_text(REPO_TOML.format(kind=kind))
            defaults = {"id": "t", "repo": "r", "type": "bug", "lines": 10}
            tasks_path.write_text("".join(TASK_TOML.format(**{**defaults, **each}) for each in tasks))
            loaded = config.load_repos(repos_path)
            return loaded, config.load_tasks(loaded, tasks_path)

    def test_loads(self):
        loaded, tasks = self.load()
        self.assertEqual(loaded["r"].setup, ())
        self.assertEqual(tasks["t"].prompt, "do it")
        self.assertEqual(config.test_command(tasks["t"], loaded["r"]), ("pytest",))
        self.assertEqual(config.test_command(replace(tasks["t"], test=("x",)), loaded["r"]), ("x",))

    def test_rejects(self):
        for bad in ({"kind": "huge"}, {"tasks": ({"repo": "nope"},)}, {"tasks": ({"type": "chore"},)},
                    {"tasks": ({"lines": 31},)}, {"tasks": ({"lines": 4},)}, {"tasks": ({}, {})}):
            with self.subTest(bad), self.assertRaises(ValueError):
                self.load(**bad)

    def test_is_test_path(self):
        self.assertTrue(repo().is_test_path("tests/a.py"))
        self.assertFalse(repo().is_test_path("src/tests.py"))

    def test_the_real_set_loads(self):
        loaded = config.load_repos()
        tasks = config.load_tasks(loaded)
        self.assertEqual(len(tasks), 30)
        self.assertTrue(tasks["ten-ordinal"].tests_discriminate)
        self.assertFalse(tasks["rg-utf8-ignore"].tests_discriminate)


class Quotas(unittest.TestCase):
    def test_the_real_set_meets_them(self):
        loaded = config.load_repos()
        self.assertEqual(quotas.problems(list(config.load_tasks(loaded).values()), loaded), [])

    def test_a_repository_no_task_uses_is_not_counted(self):
        tasks = [task()]
        self.assertEqual(quotas.problems(tasks, {"r": repo()}), quotas.problems(tasks, {"r": repo(), "x": repo(name="x")}))

    def test_reports_each_gap(self):
        found = quotas.problems([task(), task(id="u", type="anti", size="L")], {"r": repo()})
        self.assertIn("r: 2 tasks, not 5", found)
        self.assertIn("type bug: 1, not 10", found)
        self.assertIn("size L: 1, not 5", found)
        self.assertIn("kind large: 0, not 10", found)
        self.assertIn("small: 1 repos, not 2", found)


class Environment(unittest.TestCase):
    def test_tool_folder_hides(self):
        with tempfile.TemporaryDirectory() as folder:
            source, dest = Path(folder) / "bin", Path(folder) / "tools"
            source.mkdir()
            for name in ("git", "codeglance", "codeglance-x", "envai"):
                (source / name).touch()
            environment.tool_folder(source, dest)
            environment.tool_folder(source, dest)  # again: links already there
            self.assertEqual(sorted(os.listdir(dest)), ["git"])

    def test_arm_folder(self):
        with tempfile.TemporaryDirectory() as folder:
            dest = environment.arm_folder(Path("/b/codeglance"), Path(folder) / "arm")
            environment.arm_folder(Path("/b/codeglance"), dest)
            self.assertEqual(os.readlink(dest / "codeglance"), "/b/codeglance")

    def test_child_env(self):
        env = environment.child_env(["/a", "/b"], {"HOME": "/h", "ANTHROPIC_BASE_URL": "x", "CLAUDECODE": "1"})
        self.assertEqual(env, {"HOME": "/h", "PATH": "/a:/b", "SHELL": "/bin/bash", "TERM": "dumb"})

    def test_search_path(self):
        with tempfile.TemporaryDirectory() as folder:
            original = environment.HOMEBREW_BIN
            environment.HOMEBREW_BIN = Path(folder)
            try:
                off = environment.search_path("off", Path(folder) / "runs", Path("/b/codeglance"))
                on = environment.search_path("on", Path(folder) / "runs", Path("/b/codeglance"))
            finally:
                environment.HOMEBREW_BIN = original
        self.assertEqual(on[1:], off)
        self.assertTrue(on[0].endswith(".arm-on"))
        self.assertEqual(off[-len(environment.SYSTEM_PATH):], environment.SYSTEM_PATH)


def git(cwd, *args):
    return subprocess.run(["git", *args], cwd=cwd, check=True, capture_output=True, text=True).stdout.strip()


class CloneFixture(unittest.TestCase):
    """A clone with a parent and an answer commit."""

    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory()
        self.root = Path(self.scratch.name)
        clone = self.root / "r"
        clone.mkdir()
        git(clone, "init", "-q", "-b", "main")
        git(clone, "config", "user.email", "a@b")
        git(clone, "config", "user.name", "a")
        (clone / "a.py").write_text("one\n")
        git(clone, "add", ".")
        git(clone, "commit", "-qm", "parent")
        parent = git(clone, "rev-parse", "HEAD")
        (clone / "a.py").write_text("two\n")
        (clone / "tests").mkdir()
        (clone / "tests" / "t.py").write_text("assert True\n")
        git(clone, "add", ".")
        git(clone, "commit", "-qm", "answer")
        git(clone, "tag", "v1")
        (self.root / ".deps" / "r").mkdir(parents=True)
        self.repo = repo(links={"venv": "{deps}"})
        self.task = Task(id="t", repo="r", commit=git(clone, "rev-parse", "HEAD"), parent=parent,
                         type="bug", size="S", lines=10, prompt="x")

    def tearDown(self):
        self.scratch.cleanup()

    def prepare(self):
        return workspace.prepare(self.task, self.repo, self.root / "copy", self.root)


class Workspace(CloneFixture):
    """The copy must hold only the parent."""

    def test_copy_is_clean(self):
        copy = self.prepare()
        self.assertEqual((copy / "a.py").read_text(), "one\n")
        self.assertEqual(git(copy, "tag"), "")
        self.assertTrue((copy / "venv").is_symlink())
        self.assertEqual(workspace.changes(copy, self.task.parent), "")
        with self.assertRaises(FileExistsError):
            self.prepare()
        taken = self.root / "taken"
        taken.mkdir()
        with self.assertRaises(FileExistsError):
            workspace.prepare(self.task, self.repo, taken, self.root)
        self.assertFalse((taken / ".git").exists())

    def test_changes_include_new_files_not_links(self):
        copy = self.prepare()
        (copy / "a.py").write_text("three\n")
        (copy / "new.py").write_text("x\n")
        diff = workspace.changes(copy, self.task.parent)
        self.assertIn("+three", diff)
        self.assertIn("b/new.py", diff)
        self.assertNotIn("venv", diff)
        # the copy's own index is untouched: the diff used a scratch one
        self.assertEqual(git(copy, "diff", "--cached", "--name-only"), "")

    def test_leaks_are_caught(self):
        copy = self.prepare()
        git(copy, "fetch", "-q", str(self.root / "r"), "main")
        with self.assertRaisesRegex(workspace.LeakError, "answer"):
            workspace.assert_no_leak(self.task, copy)
        git(copy, "branch", "other", "FETCH_HEAD")
        with self.assertRaisesRegex(workspace.LeakError, "refs other"):
            workspace.assert_no_leak(self.task, copy)
        git(copy, "checkout", "-q", "other")
        with self.assertRaisesRegex(workspace.LeakError, "HEAD"):
            workspace.assert_no_leak(self.task, copy)

    def test_a_question_starts_at_its_own_commit(self):
        question = replace(self.task, type="nav", commit=self.task.parent,
                                       key=(("a.py", "f"),), test=())
        copy = self.prepare()
        workspace.assert_no_leak(question, copy)  # its commit is the parent: not a leak
        git(copy, "fetch", "-q", str(self.root / "r"), "main")
        git(copy, "branch", "other", "FETCH_HEAD")
        with self.assertRaisesRegex(workspace.LeakError, "refs other"):
            workspace.assert_no_leak(question, copy)

    def test_reference_overlay_apply(self):
        copy = self.prepare()
        self.assertEqual(workspace.reference_files(self.task, self.repo, self.root), ["a.py", "tests/t.py"])
        self.assertNotIn("tests/t.py", workspace.reference(self.task, self.repo, self.root, without=("tests/t.py",)))
        workspace.overlay(self.task, self.repo, copy, ["tests/t.py"], self.root)
        self.assertTrue((copy / "tests" / "t.py").exists())
        workspace.apply(copy, workspace.reference(self.task, self.repo, self.root, without=("tests/t.py",)))
        self.assertEqual((copy / "a.py").read_text(), "two\n")

    def test_expand(self):
        self.assertEqual(repos.expand("{clone}:{deps}", self.repo, self.root), f"{self.root}/r:{self.root}/.deps/r")
        self.assertEqual(repos.expand("{task}/x", self.repo, self.root), "{task}/x")
        self.assertEqual(repos.expand("{task}/x", self.repo, self.root, self.task), f"{self.root}/.deps/r/tasks/t/x")

    def test_links_to_the_task_checkout(self):
        self.repo = repo(links={"node_modules": "{task}/node_modules"})
        copy = self.prepare()
        self.assertEqual(os.readlink(copy / "node_modules"), f"{self.root}/.deps/r/tasks/t/node_modules")

    def test_prepare_without_links(self):
        copy = workspace.prepare(self.task, self.repo, self.root / "bare", self.root, link=False)
        self.assertFalse((copy / "venv").exists())
        self.assertEqual((copy / ".git" / "info" / "exclude").read_text().count("/venv"), 0)

    def test_apply_empty_changes_nothing(self):
        copy = self.prepare()
        workspace.apply(copy, "")
        workspace.apply(copy, "\n")
        self.assertEqual(workspace.changes(copy, self.task.parent), "")


class TestScore(unittest.TestCase):
    def run_it(self, code, timeout=30):
        return testscore.run((sys.executable, "-c", code), Path("."), dict(os.environ), timeout)

    def test_pass_and_fail(self):
        self.assertTrue(self.run_it("print('ok')")["passed"])
        failed = self.run_it("import sys; print('bad'); sys.exit(1)")
        self.assertEqual((failed["passed"], failed["exit"], failed["tail"]), (False, 1, "bad\n"))

    def test_timeout_kills(self):
        found = self.run_it("import time; time.sleep(30)", timeout=0.5)
        self.assertTrue(found["timed_out"])
        self.assertFalse(found["passed"])
        self.assertLess(found["seconds"], 10)

    def test_timeout_kills_the_whole_group(self):
        code = ("import subprocess, sys, time; "
                "child = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(30)']); "
                "print(child.pid, flush=True); time.sleep(30)")
        found = self.run_it(code, timeout=1.5)
        grandchild = int(found["tail"].split()[0])
        # killed at once, but an orphan is reaped by init a moment later:
        # under load a fixed short pause saw it still listed (a flake)
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            try:
                os.kill(grandchild, 0)
            except ProcessLookupError:
                return
            time.sleep(0.05)
        self.fail(f"the grandchild {grandchild} outlived the timeout")

    def test_tail(self):
        self.assertEqual(len(self.run_it("print('x' * 5000)")["tail"]), testscore.TAIL_CHARS)


if __name__ == "__main__":
    unittest.main()
