"""A whole bench: every task in both arms on each model, one run at a time, each scored as it ends.

The arms' order is drawn per task and model, so a drift in time (the model's load,
a warm cache) does not favour the arm that always goes first. A run whose
transcript shows an isolation problem is set aside and run once more. A
run already scored cleanly is kept, so an interrupted batch resumes.
"""

from __future__ import annotations

import json
import random
import shutil
from pathlib import Path
from typing import Callable

from .arms import ARMS

RunOne = Callable[[str, str, str, Path], dict]  # (task id, model, arm, out) -> meta
ScoreOne = Callable[[Path], dict]  # run folder -> score
REJECTED = ".rejected"
ATTEMPTS = 2


Run = tuple[str, str, str]  # (task id, model, arm)


def order(task_ids: list[str], seed: int, models: list[str]) -> list[Run]:
    """(task, model, arm) in the tasks' order, the two arms of each task and model in a seeded random order."""
    rng = random.Random(seed)
    out = []
    for task_id in task_ids:
        for model in models:
            arms = list(ARMS)
            rng.shuffle(arms)
            out.extend((task_id, model, arm) for arm in arms)
    return out


def folder(root: Path, run: Run) -> Path:
    return root / "-".join(run)


def finished(out: Path) -> dict | None:
    """The run's score when it is final: clean, or already run twice."""
    path = out / "score.json"
    if not path.exists():
        return None
    score = json.loads(path.read_text())
    return score if not score["isolation_problems"] or score.get("attempts", 0) >= ATTEMPTS else None


def run_all(plan: list[Run], root: Path, run_one: RunOne, score_one: ScoreOne,
            log: Callable[[str], None] = print) -> list[dict]:
    scores = []
    for run in plan:
        out = folder(root, run)
        kept = finished(out)
        if kept is None:
            kept = _attempt(run, out, run_one, score_one, log)
        scores.append(kept)
    return scores


def _attempt(run: Run, out: Path, run_one: RunOne, score_one: ScoreOne, log) -> dict:
    task_id, model, arm = run
    for attempt in range(1, ATTEMPTS + 1):
        set_aside(out)
        meta = run_one(task_id, model, arm, out)
        score = score_one(out)
        drop_copy(meta)
        log(json.dumps({"task": task_id, "model": model, "arm": arm, "attempt": attempt,
                        "cost": score["cost"]["total_cost_usd"], "isolation_problems": score["isolation_problems"]}))
        if not score["isolation_problems"]:
            break
    score["attempts"] = attempt
    (out / "score.json").write_text(json.dumps(score, indent=2))
    return score


def set_aside(out: Path) -> None:
    """Moves an unfinished or rejected run out of the way, under the first free `.rejectedN`."""
    if not out.exists():
        return
    number = 1
    while out.with_name(f"{out.name}{REJECTED}{number}").exists():
        number += 1
    out.rename(out.with_name(f"{out.name}{REJECTED}{number}"))


def drop_copy(meta: dict) -> None:
    """Deletes the run's workspace (ws/<random>/<repo>): its transcript and score stay."""
    copy = Path(meta["copy"])
    if copy.parent.parent.name == "ws":
        shutil.rmtree(copy.parent, ignore_errors=True)
