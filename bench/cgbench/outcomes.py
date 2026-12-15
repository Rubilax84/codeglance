"""The outcomes #14 measures in one run's transcript, edits and tests aside."""

from __future__ import annotations

import math
import posixpath
from collections import Counter

from . import classify, relevance, spirals
from .rereads import LineCount, ReadLog
from .transcript import Call, Transcript

CHARS_PER_TOKEN = 4
MIN_TARGET = 3


def tokens(text: str) -> int:
    """An estimate: a tool result's characters over four (the same for both arms)."""
    return math.ceil(len(text) / CHARS_PER_TOKEN)


def _first_edit(calls: list[Call]) -> Call | None:
    return next((call for call in calls if classify.kind(call.name, call.input) == "edit"), None)


def _targets(call: Call) -> list[str]:
    """What a step went to: file names, a searched pattern, symbol names."""
    names = [posixpath.splitext(posixpath.basename(span.path))[0] for span in classify.spans(call.name, call.input)]
    key = classify.search_key(call.name, call.input)
    if key:
        names.append(key)
    for field in ("file_path", "path", "name"):
        value = call.input.get(field)
        if isinstance(value, str):
            names.append(posixpath.splitext(posixpath.basename(value))[0])
    names.extend(call.input.get("names") or [])
    return [name for name in names if len(name) >= MIN_TARGET]


def _follows(call: Call, previous: str) -> bool:
    lowered = previous.lower()
    return any(target.lower() in lowered for target in _targets(call))


def _reading_tokens(calls: list[Call]) -> int:
    return sum(tokens(call.result) for call in calls if classify.is_reading(call.name, call.input))


def _first_relevant(calls: list[Call], relevant: tuple[str, ...]) -> dict:
    """How far the run went before it opened a file of the answer: turns, calls, read tokens."""
    found = relevance.first(calls, relevant)
    if found is None:
        return {"turns_to_first_relevant": None, "calls_to_first_relevant": None,
                "read_tokens_before_first_relevant": None}
    before = [call for call in calls if call.order < found.order]
    return {"turns_to_first_relevant": found.turn, "calls_to_first_relevant": len(before),
            "read_tokens_before_first_relevant": _reading_tokens(before)}


def measure(transcript: Transcript, cwd: str, line_count: LineCount, relevant: tuple[str, ...] = ()) -> dict:
    calls = transcript.main_calls
    edit = _first_edit(calls)
    edit_order = edit.order if edit else math.inf
    log = ReadLog(cwd, line_count)
    searches: list[str] = []
    steps: list[spirals.Step] = []
    kinds: Counter[str] = Counter()
    rereads = refused = codeglance_calls = 0
    previous = ""
    for call in calls:
        kind = classify.kind(call.name, call.input)
        kinds[kind] += 1
        again = any([log.add(span) for span in classify.spans(call.name, call.input)])
        rereads += again
        key = classify.search_key(call.name, call.input) if kind == "search" else None
        similar = key is not None and any(classify.near_identical(key, seen) for seen in searches)
        if key is not None:
            searches.append(key)
        was_refused = classify.is_refused(call.is_error, call.result)
        refused += was_refused and kind in ("read", "search")
        codeglance_calls += classify.codeglance_tool(call.name) is not None or (
            call.name == "Bash" and classify.is_bash_codeglance(call.input.get("command", ""))
        )
        steps.append(spirals.Step(
            kind=kind,
            repeat=again or similar,
            dead_end=kind == "search" and (was_refused or classify.is_empty(call.result)),
            follows=_follows(call, previous),
        ))
        previous = call.result
    reading_before = [
        call for call in transcript.calls
        if call.order < edit_order and classify.is_reading(call.name, call.input)
    ]
    return {
        "edited": edit is not None,
        "turns_before_first_edit": edit.turn if edit else transcript.turns,
        "read_tokens_before_first_edit": sum(tokens(c.result) for c in reading_before if not c.subagent),
        "subagent_read_tokens_before_first_edit": sum(tokens(c.result) for c in reading_before if c.subagent),
        "reads_before_first_edit": sum(not c.subagent for c in reading_before),
        "read_tokens_total": _reading_tokens(calls),
        **_first_relevant(calls, relevant),
        "rereads": rereads,
        "refused_reads": refused,
        "codeglance_calls": codeglance_calls,
        "calls": dict(kinds),
        "subagent_calls": sum(call.subagent for call in transcript.calls),
        "hook_output_tokens": sum(
            tokens(str(hook.get("output") or hook.get("stdout") or ""))
            for hook in transcript.hooks if hook.get("subtype") == "hook_response"
        ),
        "spirals": spirals.count(steps),
    }


def costs(transcript: Transcript) -> dict:
    """What the run cost, as `claude -p` reported it in its result events.

    A run reports once per answer: a background task that finishes later
    wakes it and it reports again. The cost is already a running total;
    turns, time and tokens are per report and are summed.
    """
    result = transcript.result
    return {
        "total_cost_usd": result.get("total_cost_usd"),
        "num_turns": _total(transcript.results, "num_turns"),
        "duration_ms": _total(transcript.results, "duration_ms"),
        **{key: _total([r.get("usage") or {} for r in transcript.results], key) for key in USAGE_KEYS},
        "stop": result.get("subtype"),
        "is_error": result.get("is_error"),
        "reports": len(transcript.results),
    }


USAGE_KEYS = ("input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens")


def _total(events: list[dict], key: str) -> int | None:
    values = [event[key] for event in events if event.get(key) is not None]
    return sum(values) if values else None

