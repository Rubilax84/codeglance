"""Whether a task's tests tell the answer apart: red at the parent, green at the commit."""

from __future__ import annotations

from pathlib import Path

from . import environment, testscore, workspace
from .config import Repo, Task, test_command

TIMEOUT = 1800


def check(task: Task, repo: Repo, dest: Path, path: list[str]) -> dict:
    """The task's tests at the parent with the reference's test files over it, then at the commit."""
    copy = workspace.prepare(task, repo, dest)
    env = environment.child_env(path)
    command = test_command(task, repo)
    tests = tuple(file for file in workspace.reference_files(task, repo) if repo.is_test_path(file))
    workspace.overlay(task, repo, copy, list(tests))
    parent = testscore.run(command, copy, env, TIMEOUT)
    workspace.apply(copy, workspace.reference(task, repo, without=tests))
    commit = testscore.run(command, copy, env, TIMEOUT)
    return {"task": task.id, "overlaid": list(tests), "parent_passes": parent["passed"],
            "commit_passes": commit["passed"], "parent": parent, "commit": commit}
