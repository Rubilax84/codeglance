"""A child in its own process group, the whole group killed at the timeout."""

from __future__ import annotations

import os
import signal
import subprocess
import time


def run_group(args: list[str], timeout: float, **popen) -> tuple[int | None, float, bool]:
    """(exit status, seconds, timed out); a killed run's status is the signal's, never 0."""
    started = time.monotonic()
    process = subprocess.Popen(args, start_new_session=True, **popen)
    try:
        process.wait(timeout=timeout)
        timed_out = False
    except subprocess.TimeoutExpired:
        os.killpg(process.pid, signal.SIGKILL)
        process.wait()
        timed_out = True
    return process.returncode, round(time.monotonic() - started, 1), timed_out
