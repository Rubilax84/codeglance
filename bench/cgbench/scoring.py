"""Scores one finished run: its transcript, its diff, its tests."""

from __future__ import annotations

import json
from pathlib import Path

from . import diffscore, environment, isolation, navscore, outcomes, testscore, transcript, workspace
from .config import Repo, Task, test_command
from .repos import REPOS_ROOT

TEST_TIMEOUT = 1800


def line_count(path: str) -> int | None:
    try:
        with open(path, "rb") as handle:
            return sum(1 for _ in handle)
    except OSError:
        return None


def score(run_dir: Path, task: Task, repo: Repo, test_path: list[str], run_tests: bool = True,
          root: Path = REPOS_ROOT) -> dict:
    meta = json.loads((run_dir / "meta.json").read_text())
    copy = Path(meta["copy"])
    record = transcript.load(run_dir / "stream.jsonl")
    files = workspace.reference_files(task, repo, root) if task.edits else [path for path, _ in task.key]
    relevant = tuple(path for path in files if not repo.is_test_path(path))
    out = {
        "task": task.id,
        "arm": meta["arm"],
        "model": meta.get("model"),
        "repo": repo.name,
        "kind": repo.kind,
        "type": task.type,
        "size": task.size,
        "tests_discriminate": task.tests_discriminate,
        "timed_out": meta["timed_out"],
        "seconds": meta["seconds"],
        "index": meta.get("index"),
        "cost": outcomes.costs(record),
        "outcomes": outcomes.measure(record, str(copy), line_count, relevant),
        "isolation_problems": isolation.problems(record, meta["arm"]),
    }
    if not task.edits:
        out["answer"] = navscore.score(str(record.result.get("result") or ""), task.key)
    else:
        _edits(out, run_dir, copy, task, repo, test_path, run_tests, root)
    (run_dir / "score.json").write_text(json.dumps(out, indent=2))
    return out


def _edits(out: dict, run_dir: Path, copy: Path, task: Task, repo: Repo, test_path: list[str], run_tests: bool,
           root: Path) -> None:
    """An edit task's diff against the reference, then its tests when it has any."""
    kept = run_dir / "agent.diff"
    if not kept.exists():  # taken once, before the tests' overlay changes the copy
        kept.write_text(workspace.changes(copy, task.parent))
    agent_diff = kept.read_text()
    out["diff"] = diffscore.score(agent_diff, workspace.reference(task, repo, root), repo.is_test_path)
    command = test_command(task, repo)
    if run_tests and command:
        tests = [path for path in workspace.reference_files(task, repo, root) if repo.is_test_path(path)]
        workspace.overlay(task, repo, copy, tests, root)
        out["tests"] = {"overlaid": tests, **testscore.run(
            command, copy, environment.child_env(test_path), TEST_TIMEOUT
        )}
