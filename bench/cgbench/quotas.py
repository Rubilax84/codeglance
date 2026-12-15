"""The task set's quotas from #14, checked rather than trusted."""

from __future__ import annotations

from collections import Counter

from .config import Repo, Task

PER_REPO = 5
TYPES = {"bug": 10, "contract": 8, "feature": 6, "anti": 6}
SIZES = {"S": 15, "M": 10, "L": 5}
KINDS = {"large": 10, "small": 10, "awkward": 10}
REPOS_PER_KIND = 2


def problems(tasks: list[Task], repos: dict[str, Repo]) -> list[str]:
    found = []
    per_repo = Counter(task.repo for task in tasks)
    found += [f"{name}: {count} tasks, not {PER_REPO}" for name, count in per_repo.items() if count != PER_REPO]
    found += against("type", Counter(task.type for task in tasks), TYPES)
    found += against("size", Counter(task.size for task in tasks), SIZES)
    found += against("kind", Counter(repos[task.repo].kind for task in tasks), KINDS)
    # The repositories the set uses: a private one loaded beside them is not v1's.
    kinds = Counter(repos[name].kind for name in {task.repo for task in tasks})
    found += [f"{kind}: {count} repos, not {REPOS_PER_KIND}" for kind, count in kinds.items() if count != REPOS_PER_KIND]
    return found


def against(label: str, counts: Counter, wanted: dict[str, int]) -> list[str]:
    return [
        f"{label} {key}: {counts.get(key, 0)}, not {count}"
        for key, count in wanted.items() if counts.get(key, 0) != count
    ]
