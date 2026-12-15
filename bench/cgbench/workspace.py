"""A throwaway copy of a task's repository at the parent of its commit."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

from .config import Repo, Task
from .repos import REPOS_ROOT, clone_dir, expand, git

BENCH_EMAIL = "bench@replay.invalid"


class LeakError(RuntimeError):
    """The copy can show the answer: a ref or an object ahead of the parent."""


def prepare(task: Task, repo: Repo, dest: Path, root: Path = REPOS_ROOT, link: bool = True) -> Path:
    """A fresh repository at `dest` holding only the parent's history.

    Only the objects reachable from the parent are fetched, so neither a ref
    nor an unreachable object of the answer exists in the copy.
    """
    dest.mkdir(parents=True)  # FileExistsError for a copy already there
    git(dest, "init", "--quiet", "--initial-branch=main")
    git(dest, "fetch", "--quiet", "--no-tags", str(clone_dir(repo, root)), task.parent)
    git(dest, "checkout", "--quiet", "-B", "main", "FETCH_HEAD")
    (dest / ".git" / "FETCH_HEAD").unlink(missing_ok=True)
    git(dest, "config", "user.name", "bench")
    git(dest, "config", "user.email", BENCH_EMAIL)
    _strip(repo, dest)
    if link:
        _link_deps(task, repo, dest, root)
    assert_no_leak(task, dest)
    return dest


def _strip(repo: Repo, dest: Path) -> None:
    """Deletes `repo.strip` from the copy, marked skip-worktree so neither status nor the diff shows it."""
    if not repo.strip:
        return
    tracked = git(dest, "ls-files", "-z", "--", *repo.strip).split("\0")
    tracked = [path for path in tracked if path]
    if tracked:
        subprocess.run(["git", "update-index", "--skip-worktree", "--stdin"], cwd=dest, check=True,
                       input="\n".join(tracked).encode())
    for path in repo.strip:
        target = dest / path
        if target.is_dir() and not target.is_symlink():
            shutil.rmtree(target)
        else:
            target.unlink(missing_ok=True)


def _link_deps(task: Task, repo: Repo, dest: Path, root: Path) -> None:
    exclude = dest / ".git" / "info" / "exclude"
    exclude.parent.mkdir(parents=True, exist_ok=True)
    with exclude.open("a") as handle:
        for name, target in repo.links.items():
            os.symlink(expand(target, repo, root, task), dest / name)
            handle.write(f"/{name}\n")


def assert_no_leak(task: Task, dest: Path) -> None:
    if git(dest, "rev-parse", "HEAD").strip() != task.parent:
        raise LeakError(f"{task.id}: HEAD is not the parent")
    tips = set(git(dest, "for-each-ref", "--format=%(objectname)").split())
    if tips != {task.parent}:
        raise LeakError(f"{task.id}: refs other than the parent: {sorted(tips - {task.parent})}")
    if not task.edits:
        return  # a question starts at its own commit: no answer to hide
    present = subprocess.run(
        ["git", "cat-file", "-e", f"{task.commit}^{{commit}}"], cwd=dest, capture_output=True
    )
    if present.returncode == 0:
        raise LeakError(f"{task.id}: the answer's commit is in the copy")


def changes(dest: Path, base: str) -> str:
    """The copy's diff against `base`, new files included, links and ignored files left out."""
    with tempfile.TemporaryDirectory() as scratch:
        index = Path(scratch) / "index"
        shutil.copy(dest / ".git" / "index", index)
        env = {**os.environ, "GIT_INDEX_FILE": str(index)}
        subprocess.run(["git", "add", "-A"], cwd=dest, env=env, check=True, capture_output=True)
        return subprocess.run(
            ["git", "diff", "--cached", "--no-color", "--no-ext-diff", base],
            cwd=dest, env=env, check=True, capture_output=True, text=True,
        ).stdout


def reference(task: Task, repo: Repo, root: Path = REPOS_ROOT, without: tuple[str, ...] = ()) -> str:
    """The reference commit's diff, the paths `without` left out."""
    excluded = [f":(exclude){path}" for path in without]
    return git(clone_dir(repo, root), "diff", "--no-color", "--no-ext-diff", task.parent, task.commit,
               "--", ".", *excluded)


def reference_files(task: Task, repo: Repo, root: Path = REPOS_ROOT) -> list[str]:
    out = git(clone_dir(repo, root), "diff", "--name-only", "--diff-filter=d", task.parent, task.commit)
    return [line for line in out.splitlines() if line]


def overlay(task: Task, repo: Repo, dest: Path, paths: list[str], root: Path = REPOS_ROOT) -> None:
    """Writes the reference commit's version of `paths` into the copy."""
    clone = clone_dir(repo, root)
    for path in paths:
        blob = subprocess.run(
            ["git", "show", f"{task.commit}:{path}"], cwd=clone, check=True, capture_output=True
        ).stdout
        target = dest / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(blob)


def apply(dest: Path, diff: str) -> None:
    """Applies a diff (the reference) to the copy's working tree; an empty one changes nothing."""
    if not diff.strip():
        return
    subprocess.run(["git", "apply", "--whitespace=nowarn", "-"], cwd=dest, input=diff.encode(), check=True)
