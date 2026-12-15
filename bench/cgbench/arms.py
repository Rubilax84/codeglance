"""The two arms' Claude Code configuration: the same, but for codeglance.

Neither arm loads the user's, the project's or the local settings
(`--setting-sources ""`), so no user hook, plugin, permission rule or
CLAUDE.md reaches either; both get the same sandbox and permissions from
`--settings`, and only the MCP servers of `--mcp-config`
(`--strict-mcp-config`). The "on" arm adds what a real install adds, as
docs/setup.md writes it: the server, its hooks, and the `codeglance`
program on PATH.
"""

from __future__ import annotations

from pathlib import Path

ARMS = ("on", "off")
SERVER = "codeglance"

# docs/setup.md, "Add it to Claude Code": the matcher and timeout of every
# event. tests/test_isolation_arms.py holds this to the document.
HOOKS = {
    "PreToolUse": {"matcher": "Read|Bash|Edit|MultiEdit|Write|NotebookEdit|mcp__.*codeglance.*"},
    "SessionStart": {"timeout": 60},
    "SessionEnd": {"timeout": 10},
    "SubagentStart": {"timeout": 10},
    "PostCompact": {"timeout": 10},
    "UserPromptSubmit": {"timeout": 30},
    "PostToolUse": {"timeout": 30},
}

# Both arms: Bash runs only in the sandbox (no network, writes inside the
# copy), nothing else is asked for, and the web tools are off.
SANDBOX = {
    "enabled": True,
    "autoAllowBashIfSandboxed": True,
    "allowUnsandboxedCommands": False,
    "failIfUnavailable": True,
    "network": {"allowedDomains": []},
}
ALLOWED = ["Read", "Grep", "Glob", "Edit", "MultiEdit", "Write", "NotebookEdit", "TodoWrite"]
DISALLOWED = ["WebFetch", "WebSearch"]
# The user's own Claude Code configuration (instructions, hooks, the MCP
# servers registered there) stays out of both arms' reach; the sandbox
# applies Read denials to Bash as well.
PRIVATE = ["Read(~/.claude/**)", "Read(~/.claude.json)"]


def hooks(binary: Path) -> dict:
    command = f"{binary} hook"
    out = {}
    for event, options in HOOKS.items():
        hook = {"type": "command", "command": command}
        if "timeout" in options:
            hook["timeout"] = options["timeout"]
        entry = {"hooks": [hook]}
        if "matcher" in options:
            entry["matcher"] = options["matcher"]
        out[event] = [entry]
    return out


def settings(arm: str, binary: Path) -> dict:
    _check(arm)
    allow = list(ALLOWED)
    out: dict = {
        "sandbox": SANDBOX,
        "permissions": {"allow": allow, "deny": DISALLOWED + PRIVATE},
        "autoMemoryEnabled": False,
    }
    if arm == "on":
        allow.append(f"mcp__{SERVER}")
        out["hooks"] = hooks(binary)
    return out


def mcp_config(arm: str, binary: Path) -> dict:
    _check(arm)
    servers = {SERVER: {"type": "stdio", "command": str(binary), "args": ["serve"]}} if arm == "on" else {}
    return {"mcpServers": servers}


def _check(arm: str) -> None:
    if arm not in ARMS:
        raise ValueError(f"arm {arm!r} is none of {ARMS}")
