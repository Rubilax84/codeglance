"""Proof from a run's own transcript that its arm saw what it should, and nothing more."""

from __future__ import annotations

import json
import re
from pathlib import Path

from .arms import DISALLOWED, SERVER, hooks
from .transcript import Transcript

EXPECTED_HOOK_EVENTS = {"SessionStart", "PreToolUse"}
# Every event the on arm installs a hook for; any other ran from elsewhere.
INSTALLED_HOOK_EVENTS = set(hooks(Path(SERVER)))
# The clones' folder is named by the brief (~/work/codeglance-bench-repos)
# and shows in the targets of the dependency links; that path is no mention.
MENTION = re.compile(r"codeglance(?!-bench-repos)", re.I)


def _hook_event(hook: dict) -> str:
    return str(hook.get("hook_event") or hook.get("hook_event_name") or hook.get("hook_name") or "")


def problems(transcript: Transcript, arm: str) -> list[str]:
    init = transcript.init
    if not init:
        return ["no init event"]
    found = _common(init)
    tools = init.get("tools", [])
    servers = {server.get("name"): server.get("status") for server in init.get("mcp_servers", [])}
    codeglance_tools = [tool for tool in tools if SERVER in tool]
    events = {_hook_event(hook).split(":")[0] for hook in transcript.hooks}
    if arm == "off":
        if codeglance_tools:
            found.append(f"off arm has codeglance tools: {codeglance_tools}")
        if servers:
            found.append(f"off arm has MCP servers: {servers}")
        if transcript.hooks:
            found.append(f"off arm ran hooks: {sorted(events)}")
        if MENTION.search(json.dumps([c.result for c in transcript.calls] + transcript.texts)):
            found.append("off arm's transcript names codeglance")
    else:
        if servers.get(SERVER) != "connected":
            found.append(f"on arm's codeglance server is {servers.get(SERVER)!r}")
        if not any(tool.startswith(f"mcp__{SERVER}__") for tool in tools):
            found.append("on arm has no codeglance tool")
        missing = EXPECTED_HOOK_EVENTS - events
        if missing:
            found.append(f"on arm's hooks never ran for {sorted(missing)}")
        foreign = events - INSTALLED_HOOK_EVENTS
        if foreign:  # a hook of the repository's own, or of the user's
            found.append(f"on arm ran hooks codeglance has none for: {sorted(foreign)}")
    return found


def _common(init: dict) -> list[str]:
    found = []
    if init.get("sandbox_enabled") is not True:
        found.append("sandbox is not enabled")
    if init.get("skills"):
        found.append(f"skills loaded: {init['skills']}")
    if init.get("slash_commands"):
        found.append(f"commands loaded: {init['slash_commands']}")
    foreign = [plugin.get("name") for plugin in init.get("plugins", []) if plugin.get("path") != "builtin"]
    if foreign:
        found.append(f"plugins loaded: {foreign}")
    leaked = [tool for tool in init.get("tools", []) if tool in DISALLOWED]
    if leaked:
        found.append(f"disallowed tools offered: {leaked}")
    return found
