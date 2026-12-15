"""The scored runs as a markdown report: one row a run, then the paired comparison."""

from __future__ import annotations

from typing import Callable

from . import stats

MEASURES: dict[str, Callable[[dict], float | None]] = {
    "read tokens before 1st edit": lambda s: s["outcomes"]["read_tokens_before_first_edit"],
    "turns before 1st edit": lambda s: s["outcomes"]["turns_before_first_edit"],
    "re-reads": lambda s: s["outcomes"]["rereads"],
    "cost USD": lambda s: s["cost"]["total_cost_usd"],
    "output tokens": lambda s: s["cost"]["output_tokens"],
}


def pairs(scores: list[dict], measure: Callable[[dict], float | None]) -> list[tuple[float, float]]:
    """(on, off) per task that has both arms scored and the measure in both."""
    by_task: dict[str, dict[str, dict]] = {}
    for score in scores:
        by_task.setdefault(score["task"], {})[score["arm"]] = score
    out = []
    for arms in by_task.values():
        if "on" in arms and "off" in arms:
            on, off = measure(arms["on"]), measure(arms["off"])
            if on is not None and off is not None:
                out.append((float(on), float(off)))
    return out


def _cell(value) -> str:
    if value is None:
        return "-"
    if isinstance(value, float):
        return f"{value:.3f}" if value < 10 else f"{value:,.0f}"
    return str(value)


def row(score: dict) -> str:
    o, c, d = score["outcomes"], score["cost"], score["diff"]
    tests = score.get("tests", {}).get("passed")
    spirals = "/".join(str(v) for v in o["spirals"].values())
    cells = [
        score["task"], score["arm"], c["total_cost_usd"], c["num_turns"],
        round((c["duration_ms"] or 0) / 1000), c["output_tokens"],
        o["read_tokens_before_first_edit"], o["turns_before_first_edit"], o["rereads"],
        o["codeglance_calls"], o["refused_reads"], spirals, tests, d["line_f1"], d["files_jaccard"],
        len(score["isolation_problems"]),
    ]
    return "| " + " | ".join(_cell(cell) for cell in cells) + " |"


HEADER = (
    "| task | arm | cost $ | turns | s | out tok | read tok <1st edit | turns <1st edit | re-reads "
    "| cg calls | refused | spirals r/d/a | tests | line F1 | files J | isolation problems |\n"
    "|" + "---|" * 16
)


def render(scores: list[dict]) -> str:
    lines = ["## Runs", "", HEADER, *(row(s) for s in sorted(scores, key=lambda s: (s["task"], s["arm"])))]
    lines += ["", "## On vs off (paired; ratio = on/off, median of log ratios, 95% bootstrap)", ""]
    lines += ["| measure | pairs | median on | median off | ratio | interval |", "|---|---|---|---|---|---|"]
    for name, measure in MEASURES.items():
        result = stats.compare(pairs(scores, measure))
        if result is None:
            lines.append(f"| {name} | 0 | - | - | - | - |")
            continue
        lines.append(
            f"| {name} | {result['pairs']} | {_cell(result['median_on'])} | {_cell(result['median_off'])} "
            f"| {result['median_ratio']:.2f} | {result['ratio_low']:.2f}-{result['ratio_high']:.2f} |"
        )
    return "\n".join(lines) + "\n"
