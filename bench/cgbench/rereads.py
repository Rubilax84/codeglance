"""Which reads take only lines the context already read."""

from __future__ import annotations

import posixpath
from typing import Callable

from .classify import Span

LineCount = Callable[[str], "int | None"]


def absolute(path: str, cwd: str) -> str:
    return posixpath.normpath(path if path.startswith("/") else posixpath.join(cwd, path))


def covered(intervals: list[tuple[int, int]], start: int, end: int) -> bool:
    """Whether the union of `intervals` holds every line from start to end."""
    reach = start - 1
    for low, high in sorted(intervals):
        if low > reach + 1:
            break
        reach = max(reach, high)
        if reach >= end:
            return True
    return reach >= end


class ReadLog:
    """The lines read so far, by file; a span inside them is a re-read."""

    def __init__(self, cwd: str, line_count: LineCount):
        self._cwd = cwd
        self._line_count = line_count
        self._read: dict[str, list[tuple[int, int]]] = {}

    def add(self, span: Span) -> bool:
        """Records the span; True when every line of it was read before."""
        path = absolute(span.path, self._cwd)
        count = self._line_count(path)
        end = min(span.end, count) if count else span.end
        start = min(span.start, end)
        seen = self._read.setdefault(path, [])
        again = covered(seen, start, end)
        seen.append((start, end))
        return again
