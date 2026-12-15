"""Whether the agent's result passes the tests, with the reference's test files over it."""

from __future__ import annotations

import subprocess
import tempfile
from pathlib import Path

from .procs import run_group

TAIL_CHARS = 2000


def run(command: tuple[str, ...], cwd: Path, env: dict[str, str], timeout: float) -> dict:
    """Runs the test command; its output goes to a file, so a chatty suite cannot fill a pipe."""
    with tempfile.TemporaryFile() as output:
        code, seconds, timed_out = run_group(
            list(command), timeout, cwd=cwd, env=env, stdout=output, stderr=subprocess.STDOUT,
            stdin=subprocess.DEVNULL,
        )
        output.seek(0)
        text = output.read().decode("utf-8", "replace")
    return {"passed": code == 0, "exit": code, "timed_out": timed_out, "seconds": seconds,
            "tail": text[-TAIL_CHARS:]}
