"""The pinned clones and their dependencies, outside any run."""

from __future__ import annotations

import os
import subprocess
from pathlib import Path

from .config import Repo, Task

REPOS_ROOT = Path(os.environ.get("CGBENCH_REPOS", Path.home() / "work" / "codeglance-bench-repos"))


def clone_dir(repo: Repo, root: Path = REPOS_ROOT) -> Path:
    return root / repo.name


def deps_dir(repo: Repo, root: Path = REPOS_ROOT) -> Path:
    return root / ".deps" / repo.name


def task_dir(repo: Repo, task: Task, root: Path = REPOS_ROOT) -> Path:
    """A lasting checkout of the task's parent, where its own lock file's dependencies are installed."""
    return deps_dir(repo, root) / "tasks" / task.id


def expand(text: str, repo: Repo, root: Path = REPOS_ROOT, task: Task | None = None) -> str:
    """`{clone}`, `{deps}` and `{task}` in a setup step or a link, as paths."""
    text = text.replace("{clone}", str(clone_dir(repo, root))).replace("{deps}", str(deps_dir(repo, root)))
    if task is not None:
        text = text.replace("{task}", str(task_dir(repo, task, root)))
    return text


def git(cwd: Path, *args: str) -> str:
    return subprocess.run(["git", *args], cwd=cwd, check=True, capture_output=True, text=True).stdout


def ensure_clone(repo: Repo, root: Path = REPOS_ROOT) -> Path:
    """Clones the repository once and checks out its pin; refuses another HEAD's history."""
    target = clone_dir(repo, root)
    if not target.exists():
        root.mkdir(parents=True, exist_ok=True)
        subprocess.run(["git", "clone", "--quiet", repo.url, str(target)], check=True)
    git(target, "cat-file", "-e", f"{repo.pin}^{{commit}}")
    git(target, "checkout", "--quiet", "--detach", repo.pin)
    return target


def run_steps(steps: tuple[tuple[str, ...], ...], repo: Repo, cwd: Path, root: Path = REPOS_ROOT,
              task: Task | None = None) -> None:
    for step in steps:
        subprocess.run([expand(part, repo, root, task) for part in step], cwd=cwd, check=True)


def setup(repo: Repo, root: Path = REPOS_ROOT) -> None:
    """Fetches what the tests need, once, in the pinned clone (network on)."""
    target = ensure_clone(repo, root)
    deps_dir(repo, root).mkdir(parents=True, exist_ok=True)
    run_steps(repo.setup, repo, target, root)
