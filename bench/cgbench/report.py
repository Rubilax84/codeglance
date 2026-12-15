"""The scored runs as a markdown report: every run, then on against off, overall and by group."""

from __future__ import annotations

import statistics
from typing import Callable

from . import stats

Measure = Callable[[dict], "float | None"]

# Paired on/off ratios, on log(x + 1): the measures where less is better.
MEASURES: dict[str, Measure] = {
    "read tokens before 1st edit": lambda s: s["outcomes"]["read_tokens_before_first_edit"],
    "turns before 1st edit": lambda s: s["outcomes"]["turns_before_first_edit"],
    "read tokens, whole run": lambda s: s["outcomes"].get("read_tokens_total"),
    "turns to 1st relevant file": lambda s: s["outcomes"].get("turns_to_first_relevant"),
    "read tokens before 1st relevant file": lambda s: s["outcomes"].get("read_tokens_before_first_relevant"),
    "re-reads": lambda s: s["outcomes"]["rereads"],
    "cost USD": lambda s: s["cost"]["total_cost_usd"],
    "output tokens": lambda s: s["cost"]["output_tokens"],
}
GROUPS = {"model": "model", "repo kind": "kind", "task type": "type"}


def pairs(scores: list[dict], measure: Measure) -> list[tuple[float, float]]:
    """(on, off) per task that has both arms scored and the measure in both."""
    out = []
    for on, off in _paired(scores):
        a, b = measure(on), measure(off)
        if a is not None and b is not None:
            out.append((float(a), float(b)))
    return out


def _paired(scores: list[dict]) -> list[tuple[dict, dict]]:
    """(on, off) of the same task on the same model."""
    by_task: dict[tuple, dict[str, dict]] = {}
    for score in scores:
        by_task.setdefault((score["task"], score.get("model")), {})[score["arm"]] = score
    return [(arms["on"], arms["off"]) for arms in by_task.values() if "on" in arms and "off" in arms]


def _cell(value) -> str:
    if value is None:
        return "-"
    if isinstance(value, float):
        return f"{value:.3f}" if value < 10 else f"{value:,.0f}"
    return str(value)


def _verdict(score: dict):
    """Tests passed (`*`: they pass at the parent too), or a question's key named (named/of)."""
    if "answer" in score:
        return f"key {score['answer']['named']}/{score['answer']['of']}"
    tests = score.get("tests", {}).get("passed")
    if tests is not None and not score.get("tests_discriminate", True):
        return f"{tests}*"
    return tests


def _seconds(score: dict) -> str:
    """The run's wall time, marked when it was killed at the timeout."""
    seconds = round(score.get("seconds") or 0)
    return f"{seconds} timeout" if score.get("timed_out") else str(seconds)


def row(score: dict) -> str:
    o, c, d = score["outcomes"], score["cost"], score.get("diff", {})
    spirals = "/".join(str(v) for v in o["spirals"].values())
    cells = [
        score["task"], score.get("model"), score["arm"], c["total_cost_usd"], c["num_turns"],
        _seconds(score), c["output_tokens"],
        o["read_tokens_before_first_edit"], o["turns_before_first_edit"], o.get("read_tokens_total"),
        o.get("turns_to_first_relevant"), o["rereads"],
        o["codeglance_calls"], o["refused_reads"], spirals, _verdict(score), d.get("line_f1"), d.get("files_jaccard"),
        len(score["isolation_problems"]),
    ]
    return "| " + " | ".join(_cell(cell) for cell in cells) + " |"


HEADER = (
    "| task | model | arm | cost $ | turns | s | out tok | read tok <1st edit | turns <1st edit | read tok total "
    "| turns to 1st relevant | re-reads | cg calls | refused | spirals r/d/a | tests / key | line F1 | files J "
    "| isolation problems |\n"
    "|" + "---|" * 19
)


def comparison(scores: list[dict]) -> list[str]:
    """The paired ratios, then quality: tests passed (discriminating tasks only) and line F1."""
    lines = ["| measure | pairs | median on | median off | ratio on/off | 95% interval |", "|---|---|---|---|---|---|"]
    for name, measure in MEASURES.items():
        result = stats.compare(pairs(scores, measure))
        if result is None:
            lines.append(f"| {name} | 0 | - | - | - | - |")
            continue
        lines.append(
            f"| {name} | {result['pairs']} | {_cell(result['median_on'])} | {_cell(result['median_off'])} "
            f"| {result['median_ratio']:.2f} | {result['ratio_low']:.2f}-{result['ratio_high']:.2f} |"
        )
    paired = _paired(scores)
    tested = [(on, off) for on, off in paired if on.get("tests_discriminate", True) and "tests" in on and "tests" in off]
    passed_on = sum(on["tests"]["passed"] for on, _ in tested)
    passed_off = sum(off["tests"]["passed"] for _, off in tested)
    lines.append(f"| tests passed (discriminating tasks) | {len(tested)} | {passed_on} | {passed_off} | - | - |")
    asked = [(on, off) for on, off in paired if "answer" in on and "answer" in off]
    if asked:
        lines.append(f"| questions answered (key named) | {len(asked)} | {sum(on['answer']['passed'] for on, _ in asked)} "
                     f"| {sum(off['answer']['passed'] for _, off in asked)} | - | - |")
    f1 = pairs(scores, lambda s: s["diff"]["line_f1"] if "diff" in s else None)
    if f1:
        difference = statistics.median(on - off for on, off in f1)
        lines.append(f"| line F1 (median; on-off median {difference:+.3f}) | {len(f1)} "
                     f"| {_cell(statistics.median(a for a, _ in f1))} | {_cell(statistics.median(b for _, b in f1))} | - | - |")
    return lines


def usage(scores: list[dict]) -> list[str]:
    """How much the on arm used codeglance, and the spiral counters of both arms."""
    on = [s for s in scores if s["arm"] == "on"]
    calls = sum(sum(s["outcomes"]["calls"].values()) for s in on)
    codeglance = sum(s["outcomes"]["codeglance_calls"] for s in on)
    using = sum(s["outcomes"]["codeglance_calls"] > 0 for s in on)
    lines = [f"On arm: {codeglance} codeglance calls of {calls} tool calls "
             f"({codeglance / calls:.0%}); {using} of {len(on)} runs used it at least once." if calls else
             "On arm: no tool calls.", "", "| arm | repeat | dead ends | adrift | refused reads |", "|---|---|---|---|---|"]
    for arm in ("on", "off"):
        mine = [s for s in scores if s["arm"] == arm]
        totals = [sum(s["outcomes"]["spirals"][key] for s in mine) for key in ("repeat", "dead_ends", "adrift")]
        refused = sum(s["outcomes"]["refused_reads"] for s in mine)
        lines.append(f"| {arm} | {' | '.join(map(str, totals))} | {refused} |")
    return lines


def render(scores: list[dict]) -> str:
    ordered = sorted(scores, key=lambda s: (s["task"], str(s.get("model")), s["arm"]))
    total = sum(s["cost"]["total_cost_usd"] or 0 for s in scores)
    lines = [f"{len(scores)} runs, ${total:.2f} in total. `*` marks tests that pass at the parent too.", "",
             "## On vs off, all tasks", "", *comparison(scores), "", "## codeglance use and spirals", "",
             *usage(scores)]
    for title, key in GROUPS.items():
        for value in sorted({str(s.get(key)) for s in scores}):
            lines += ["", f"## On vs off, {title} {value}", "", *comparison([s for s in scores if str(s.get(key)) == value])]
    lines += ["", "## Runs", "", HEADER, *(row(s) for s in ordered)]
    return "\n".join(lines) + "\n"
