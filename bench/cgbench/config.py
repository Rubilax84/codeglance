"""The bench's inputs: the repositories (repos.toml) and the tasks (tasks.toml)."""

from __future__ import annotations

import os
import re
import tomllib
from dataclasses import dataclass, field
from pathlib import Path

BENCH_DIR = Path(__file__).resolve().parent.parent
# Repositories and tasks that must stay out of this repository (a private
# codebase's paths and prompts); read only when the folder exists.
PRIVATE_DIR = Path(os.environ.get("CGBENCH_PRIVATE", Path.home() / "work" / "codeglance-bench-private"))
REPO_KINDS = ("large", "small", "awkward")
# nav: a question, no edit; scored on whether the answer names its key.
TASK_TYPES = ("bug", "contract", "feature", "anti", "nav")
SIZES = {"S": (5, 30), "M": (30, 100), "L": (100, 250)}


@dataclass(frozen=True)
class Repo:
    name: str
    url: str
    pin: str
    kind: str
    lang: str
    test: tuple[str, ...]
    test_paths: str
    setup: tuple[tuple[str, ...], ...] = ()
    task_setup: tuple[tuple[str, ...], ...] = ()
    links: dict[str, str] = field(default_factory=dict)
    # Paths deleted from every copy, so the agent never loads them (a
    # repository's own agent instructions, hooks and MCP config).
    strip: tuple[str, ...] = ()

    def is_test_path(self, path: str) -> bool:
        return re.search(self.test_paths, path) is not None


@dataclass(frozen=True)
class Task:
    id: str
    repo: str
    commit: str
    parent: str
    type: str
    size: str | None
    lines: int | None
    prompt: str
    test: tuple[str, ...] = ()
    # nav only: (file, function) pairs a right answer names.
    key: tuple[tuple[str, str], ...] = ()
    # Words of the answer the prompt may use because the tests read them.
    lint_allow: tuple[str, ...] = ()
    # False when `bench.py check` found the tests green at the parent too:
    # passing them says nothing, and the task is judged by its diff alone.
    tests_discriminate: bool = True

    @property
    def edits(self) -> bool:
        return self.type != "nav"


def _repo(raw: dict) -> Repo:
    if raw["kind"] not in REPO_KINDS:
        raise ValueError(f"repo {raw['name']}: kind {raw['kind']!r} is none of {REPO_KINDS}")
    return Repo(
        name=raw["name"],
        url=raw["url"],
        pin=raw["pin"],
        kind=raw["kind"],
        lang=raw["lang"],
        test=tuple(raw["test"]),
        test_paths=raw["test_paths"],
        setup=tuple(tuple(step) for step in raw.get("setup", [])),
        task_setup=tuple(tuple(step) for step in raw.get("task_setup", [])),
        links=dict(raw.get("links", {})),
        strip=tuple(raw.get("strip", ())),
    )


def _task(raw: dict, repos: dict[str, Repo]) -> Task:
    if raw["repo"] not in repos:
        raise ValueError(f"task {raw['id']}: no repo {raw['repo']!r}")
    if raw["type"] not in TASK_TYPES:
        raise ValueError(f"task {raw['id']}: type {raw['type']!r} is none of {TASK_TYPES}")
    if raw["type"] == "nav":
        _check_nav(raw)
    else:
        low, high = SIZES[raw["size"]]
        if not low <= raw["lines"] <= high:
            raise ValueError(f"task {raw['id']}: {raw['lines']} lines is not size {raw['size']}")
    return Task(
        id=raw["id"],
        repo=raw["repo"],
        commit=raw["commit"],
        parent=raw["parent"],
        type=raw["type"],
        size=raw.get("size"),
        lines=raw.get("lines"),
        prompt=raw["prompt"].strip(),
        test=tuple(raw.get("test", ())),
        key=tuple((entry["file"], entry["function"]) for entry in raw.get("key", ())),
        lint_allow=tuple(raw.get("lint_allow", ())),
        tests_discriminate=bool(raw.get("tests_discriminate", True)),
    )


def _check_nav(raw: dict) -> None:
    """A question asked at one commit: no answer to leak, nothing to test, a key to score by."""
    if raw["commit"] != raw["parent"]:
        raise ValueError(f"task {raw['id']}: a nav task's commit is its parent")
    if not raw.get("key"):
        raise ValueError(f"task {raw['id']}: a nav task needs a key")
    if raw.get("test"):
        raise ValueError(f"task {raw['id']}: a nav task has no test")


def load_repos(path: Path = BENCH_DIR / "repos.toml", private: Path = PRIVATE_DIR / "repos.toml") -> dict[str, Repo]:
    """The bench's repositories, and the private ones when their file exists."""
    found = {}
    for each in (path, private):
        if each.exists():
            with each.open("rb") as handle:
                found.update({raw["name"]: _repo(raw) for raw in tomllib.load(handle)["repo"]})
    return found


def load_tasks(repos: dict[str, Repo], path: Path = BENCH_DIR / "tasks.toml") -> dict[str, Task]:
    with path.open("rb") as handle:
        tasks = [_task(raw, repos) for raw in tomllib.load(handle)["task"]]
    ids = [task.id for task in tasks]
    if len(set(ids)) != len(ids):
        raise ValueError("task ids repeat")
    return {task.id: task for task in tasks}


def test_command(task: Task, repo: Repo) -> tuple[str, ...]:
    return task.test or repo.test
