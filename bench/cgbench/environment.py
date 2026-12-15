"""The process environment of a run: nothing inherited but what the tools need.

The bench is started from anywhere, an agent's session included, whose
variables (ANTHROPIC_BASE_URL, CLAUDE_CODE_*, CLAUDECODE) would change how
the child runs; so the child gets a fresh environment. PATH holds the
usual tools without codeglance or envai, and the "on" arm a folder with
only the codeglance under test in front of it.
"""

from __future__ import annotations

import os
import shutil
from pathlib import Path

HIDDEN = ("codeglance", "envai")
SYSTEM_PATH = ["/usr/bin", "/bin", "/usr/sbin", "/sbin"]
HOMEBREW_BIN = Path("/opt/homebrew/bin")
KEPT = ("HOME", "USER", "LOGNAME", "TMPDIR", "LANG")


def tool_folder(source: Path, dest: Path, hidden: tuple[str, ...] = HIDDEN) -> Path:
    """Links to every program of `source` but the hidden ones."""
    dest.mkdir(parents=True, exist_ok=True)
    for entry in sorted(source.iterdir()):
        link = dest / entry.name
        if entry.name.startswith(hidden) or link.exists() or link.is_symlink():
            continue
        os.symlink(entry, link)
    return dest


def arm_folder(binary: Path, dest: Path) -> Path:
    dest.mkdir(parents=True, exist_ok=True)
    link = dest / "codeglance"
    if not link.is_symlink():
        os.symlink(binary, link)
    return dest


def child_env(path: list[str], base: dict[str, str] | None = None) -> dict[str, str]:
    base = os.environ if base is None else base
    env = {key: base[key] for key in KEPT if key in base}
    env.update({"PATH": os.pathsep.join(path), "SHELL": "/bin/bash", "TERM": "dumb"})
    return env


def search_path(arm: str, folder: Path, binary: Path) -> list[str]:
    """PATH for a run (and its scoring): the tools, node's and cargo's folders, the system's."""
    tools = tool_folder(HOMEBREW_BIN, folder / ".tools")
    extra = [str(Path(found).parent) for found in (shutil.which("node"), shutil.which("cargo")) if found]
    path = [str(tools), *dict.fromkeys(extra), *SYSTEM_PATH]
    if arm == "on":
        path.insert(0, str(arm_folder(binary, folder / ".arm-on")))
    return path
