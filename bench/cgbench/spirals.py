"""Passive counters of "spirals" (#14): an agent going round instead of on.

Nothing acts on them; the bench only reports how often each fires, so a
later change can ask whether spirals are expensive before intervening.

- repeat: 2 of the last 5 steps were a near-identical search or a re-read;
- dead_ends: 3 of the last 5 searches came back empty or refused;
- adrift: 5 steps in a row without following an import (a step whose
  target appeared in the previous result), running a check or editing:
  an edit is the agent going on, and a burst of edits to several files
  is not drift (the v1 run counted it so).

Each counter fires, then starts again from nothing, so one long spiral
counts once per window rather than once per step.
"""

from __future__ import annotations

from collections import deque
from dataclasses import dataclass

WINDOW = 5
REPEATS = 2
DEAD_ENDS = 3
ADRIFT = 5


@dataclass(frozen=True)
class Step:
    kind: str
    repeat: bool = False
    dead_end: bool = False
    follows: bool = False


def count(steps: list[Step]) -> dict[str, int]:
    fired = {"repeat": 0, "dead_ends": 0, "adrift": 0}
    recent: deque[bool] = deque(maxlen=WINDOW)
    searches: deque[bool] = deque(maxlen=WINDOW)
    adrift = 0
    for step in steps:
        recent.append(step.repeat)
        if sum(recent) >= REPEATS:
            fired["repeat"] += 1
            recent.clear()
        if step.kind == "search":
            searches.append(step.dead_end)
            if sum(searches) >= DEAD_ENDS:
                fired["dead_ends"] += 1
                searches.clear()
        adrift = 0 if step.follows or step.kind in ("check", "edit") else adrift + 1
        if adrift >= ADRIFT:
            fired["adrift"] += 1
            adrift = 0
    return fired
