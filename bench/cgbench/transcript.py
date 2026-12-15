"""A run's `claude -p --output-format stream-json` output, as tool calls and turns."""

from __future__ import annotations

import json
from dataclasses import dataclass, field
from pathlib import Path
from typing import Iterable


@dataclass
class Call:
    id: str
    name: str
    input: dict
    turn: int
    subagent: bool
    order: int
    result: str = ""
    is_error: bool = False


@dataclass
class Transcript:
    init: dict = field(default_factory=dict)
    calls: list[Call] = field(default_factory=list)
    turns: int = 0
    hooks: list[dict] = field(default_factory=list)
    results: list[dict] = field(default_factory=list)
    texts: list[str] = field(default_factory=list)

    @property
    def result(self) -> dict:
        """The last result event: a run whose background task finished after
        the answer goes on and reports again, so there can be several."""
        return self.results[-1] if self.results else {}

    @property
    def answer(self) -> str:
        return "\n".join(str(result.get("result") or "") for result in self.results)

    @property
    def main_calls(self) -> list[Call]:
        return [call for call in self.calls if not call.subagent]


def result_text(content) -> str:
    """A tool_result's content as text: a string, or the text blocks of a list."""
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return "\n".join(block.get("text", "") for block in content if isinstance(block, dict))
    return ""


def parse(lines: Iterable[str]) -> Transcript:
    out = Transcript()
    by_id: dict[str, Call] = {}
    main_messages: list[str] = []
    for line in lines:
        line = line.strip()
        if not line:
            continue
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        kind = event.get("type")
        if kind == "system":
            _system(out, event)
        elif kind == "assistant":
            _assistant(out, event, by_id, main_messages)
        elif kind == "user":
            _user(out, event, by_id)
        elif kind == "result":
            out.results.append(event)
    out.turns = len(main_messages)
    return out


def _system(out: Transcript, event: dict) -> None:
    subtype = event.get("subtype", "")
    if subtype == "init" and not out.init:
        out.init = event
    elif subtype.startswith("hook"):
        out.hooks.append(event)


def _assistant(out: Transcript, event: dict, by_id: dict[str, Call], main_messages: list[str]) -> None:
    message = event.get("message", {})
    subagent = event.get("parent_tool_use_id") is not None
    if not subagent and message.get("id") not in main_messages:
        main_messages.append(message.get("id"))
    turn = len(main_messages) - 1
    for block in message.get("content", []):
        if block.get("type") == "tool_use":
            call = Call(block["id"], block["name"], block.get("input") or {}, turn, subagent, len(out.calls))
            out.calls.append(call)
            by_id[call.id] = call
        elif block.get("type") == "text" and not subagent:
            out.texts.append(block.get("text", ""))


def _user(out: Transcript, event: dict, by_id: dict[str, Call]) -> None:
    content = event.get("message", {}).get("content", [])
    if not isinstance(content, list):
        return
    for block in content:
        if isinstance(block, dict) and block.get("type") == "tool_result":
            call = by_id.get(block.get("tool_use_id"))
            if call is not None:
                call.result = result_text(block.get("content"))
                call.is_error = bool(block.get("is_error"))


def load(path: Path) -> Transcript:
    with path.open() as handle:
        return parse(handle)
