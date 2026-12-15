"""The bench's task sets: each a tasks file and the checks it must pass.

v1 is the first 30 tasks; search is the v2 set where the agent has to find
the code; layerflow is a private codebase's set, read from the private
folder only (its prompts and paths never enter this repository).
"""

from __future__ import annotations

from collections import Counter
from dataclasses import dataclass
from pathlib import Path
from typing import Callable

from . import lint, quotas, workspace
from .config import BENCH_DIR, PRIVATE_DIR, Repo, Task
from .repos import REPOS_ROOT

Check = Callable[[list[Task], dict[str, Repo]], list[str]]
CONTRACT_HUNKS = 5
CONTRACT_FILES = 2


@dataclass(frozen=True)
class TaskSet:
    name: str
    path: Path
    check: Check


def search_quotas(tasks: list[Task], repos: dict[str, Repo]) -> list[str]:
    """v2: 24 tasks from large repositories, 16 of the 20 edit tasks with tests that tell."""
    found = quotas.against("type", Counter(task.type for task in tasks), {"bug": 8, "contract": 8, "feature": 4, "nav": 4})
    found += [f"{task.id}: repository {task.repo} is small" for task in tasks if repos[task.repo].kind == "small"]
    telling = sum(task.edits and bool(task.test) and task.tests_discriminate for task in tasks)
    if telling < 16:
        found.append(f"{telling} edit tasks with discriminating tests, not 16 or more")
    return found


def layerflow_quotas(tasks: list[Task], repos: dict[str, Repo]) -> list[str]:
    """LayerFlow: 8 tasks, 2 or more questions and 2 or more contract changes; no tests (they need Postgres)."""
    types = Counter(task.type for task in tasks)
    found = [] if len(tasks) == 8 else [f"{len(tasks)} tasks, not 8"]
    found += [f"{kind}: {types[kind]}, not 2 or more" for kind in ("nav", "contract") if types[kind] < 2]
    found += [f"{task.id}: has a test command" for task in tasks if task.test]
    return found


def reference_problems(tasks: list[Task], repos: dict[str, Repo], root: Path = REPOS_ROOT) -> list[str]:
    """Each prompt against its reference (the lint); a contract's reference has its callers."""
    found = []
    for task in tasks:
        repo = repos[task.repo]
        if task.edits:
            paths = workspace.reference_files(task, repo, root)
            source = [path for path in paths if not repo.is_test_path(path)]
            diff = workspace.reference(task, repo, root)
            names = lint.identifiers(diff, paths)
            if task.type == "contract":
                found += _contract(task, workspace.reference(task, repo, root, without=tuple(set(paths) - set(source))),
                                   source)
        else:
            names = lint.identifiers("", [file for file, _ in task.key]) | {name for _, name in task.key}
        found += [f"{task.id}: prompt {problem}" for problem in lint.problems(task.prompt, names, task.lint_allow)]
    return found


def _contract(task: Task, source_diff: str, source: list[str]) -> list[str]:
    hunks = sum(line.startswith("@@") for line in source_diff.splitlines())
    if hunks >= CONTRACT_HUNKS and len(source) >= CONTRACT_FILES:
        return []
    return [f"{task.id}: a contract change in {hunks} hunks of {len(source)} files, "
            f"not {CONTRACT_HUNKS}+ in {CONTRACT_FILES}+"]


def _with_references(check: Check) -> Check:
    return lambda tasks, repos: check(tasks, repos) + reference_problems(tasks, repos)


SETS = {
    "v1": TaskSet("v1", BENCH_DIR / "tasks.toml", quotas.problems),
    "search": TaskSet("search", BENCH_DIR / "tasks_search.toml", _with_references(search_quotas)),
    "layerflow": TaskSet("layerflow", PRIVATE_DIR / "tasks_layerflow.toml", _with_references(layerflow_quotas)),
}
