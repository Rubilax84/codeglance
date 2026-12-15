"""How close the agent's diff came to the reference commit's."""

from __future__ import annotations

from collections import Counter
from typing import Callable


def parse(diff: str) -> dict[str, Counter[str]]:
    """Each file's changed lines, '+' or '-' then the line stripped; blank lines left out."""
    files: dict[str, Counter[str]] = {}
    current: Counter[str] | None = None
    for line in diff.splitlines():
        if line.startswith("diff --git "):
            path = line.split(" b/", 1)[-1]
            current = files.setdefault(path, Counter())
        elif current is None or line.startswith(("+++", "---")):
            continue
        elif line.startswith(("+", "-")) and line[1:].strip():
            current[line[0] + line[1:].strip()] += 1
    return files


def _lines(files: dict[str, Counter[str]]) -> Counter[str]:
    total: Counter[str] = Counter()
    for counter in files.values():
        total.update(counter)
    return total


def _ratio(part: int, whole: int) -> float | None:
    return part / whole if whole else None


def score(agent: str, reference: str, is_test: Callable[[str], bool]) -> dict:
    """File overlap and changed-line precision, recall and F1, on the files that are not tests."""
    mine = {path: lines for path, lines in parse(agent).items() if not is_test(path)}
    theirs = {path: lines for path, lines in parse(reference).items() if not is_test(path)}
    union = set(mine) | set(theirs)
    agent_lines, reference_lines = _lines(mine), _lines(theirs)
    common = sum((agent_lines & reference_lines).values())
    precision = _ratio(common, sum(agent_lines.values()))
    recall = _ratio(common, sum(reference_lines.values()))
    f1 = 2 * precision * recall / (precision + recall) if precision and recall else 0.0
    return {
        "files_jaccard": _ratio(len(set(mine) & set(theirs)), len(union)) or 0.0,
        "line_precision": precision,
        "line_recall": recall,
        "line_f1": f1,
        "agent_files": sorted(mine),
        "agent_lines": sum(agent_lines.values()),
        "test_files_touched": sorted(path for path in parse(agent) if is_test(path)),
    }
