"""One headless run: a task in a fresh copy, one arm, `claude -p` with a timeout."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import uuid
from dataclasses import dataclass
from pathlib import Path

from . import arms, environment, workspace
from .procs import run_group
from .config import Repo, Task

CLAUDE = Path(os.environ.get("CGBENCH_CLAUDE", Path.home() / ".local" / "bin" / "claude"))
PROJECTS = Path.home() / ".claude" / "projects"
INDEX_TIMEOUT = 1800


@dataclass(frozen=True)
class Plan:
    task: Task
    repo: Repo
    arm: str
    model: str
    out: Path
    binary: Path
    max_turns: int
    budget_usd: float
    timeout: float


def claude_args(plan: Plan, settings: Path, mcp: Path, session: str) -> list[str]:
    """The command line; the prompt goes in on stdin."""
    return [
        str(CLAUDE), "-p",
        "--model", plan.model,
        "--output-format", "stream-json", "--verbose", "--include-hook-events",
        "--setting-sources", "",
        "--settings", str(settings),
        "--strict-mcp-config", "--mcp-config", str(mcp),
        "--permission-mode", "acceptEdits", "--permission-prompts", "none",
        "--disallowedTools", ",".join(arms.DISALLOWED),
        "--disable-slash-commands",
        "--max-turns", str(plan.max_turns),
        "--max-budget-usd", str(plan.budget_usd),
        "--session-id", session,
    ]


def run(plan: Plan) -> dict:
    plan.out.mkdir(parents=True)
    # The agent's cwd names neither the arm nor the task: an opaque folder,
    # then the repository's own name, as a checkout would be.
    copy = workspace.prepare(plan.task, plan.repo, plan.out.parent / "ws" / uuid.uuid4().hex[:8] / plan.repo.name)
    settings = plan.out / "settings.json"
    mcp = plan.out / "mcp.json"
    settings.write_text(json.dumps(arms.settings(plan.arm, plan.binary), indent=2))
    mcp.write_text(json.dumps(arms.mcp_config(plan.arm, plan.binary), indent=2))
    env = environment.child_env(environment.search_path(plan.arm, plan.out.parent, plan.binary))
    meta: dict = {"task": plan.task.id, "arm": plan.arm, "model": plan.model, "copy": str(copy)}
    if plan.arm == "on":
        with (plan.out / "index.log").open("wb") as log:
            code, seconds, _ = run_group(
                [str(plan.binary), "index", "--repo", str(copy)], INDEX_TIMEOUT,
                cwd=copy, env=env, stdout=log, stderr=subprocess.STDOUT,
            )
        meta["index"] = {"exit": code, "seconds": seconds}
    session = str(uuid.uuid4())
    args = claude_args(plan, settings, mcp, session)
    # This isolates wording. The benchmark disables project/user settings, so it
    # cannot test discovery of the managed CLAUDE.md in a live profile.
    meta["navigation_guide"] = False
    if plan.arm == "on" and os.environ.get("CGBENCH_NAVIGATION") == "1":
        guide = subprocess.check_output(
            [str(plan.binary), "instructions", "--agent", "claude"],
            text=True, timeout=5,
        ).strip()
        if not guide or "\n" in guide or len(guide) > 1024:
            raise ValueError("expected one bounded navigation guide")
        args.extend(["--append-system-prompt", guide])
        meta["navigation_guide"] = True
        meta["guide_channel"] = "append-system-prompt"
    prompt = plan.out / "prompt.txt"
    prompt.write_text(plan.task.prompt + "\n")
    with prompt.open("rb") as stdin, (plan.out / "stream.jsonl").open("wb") as out, \
            (plan.out / "stderr.txt").open("wb") as err:
        code, seconds, timed_out = run_group(args, plan.timeout, cwd=copy, env=env, stdin=stdin, stdout=out,
                                             stderr=err)
    meta.update({"session": session, "args": args, "exit": code, "seconds": seconds, "timed_out": timed_out})
    meta["session_files"] = keep_session(session, plan.out / "session")
    (plan.out / "meta.json").write_text(json.dumps(meta, indent=2))
    return meta


def keep_session(session: str, dest: Path, projects: Path = PROJECTS) -> list[str]:
    """Copies the run's own transcript (and its subagents') next to the stream."""
    kept = []
    for found in projects.glob(f"*/{session}.jsonl"):
        dest.mkdir(parents=True, exist_ok=True)
        shutil.copy(found, dest / found.name)
        kept.append(str(found))
        sub = found.with_suffix("")
        if sub.is_dir():
            shutil.copytree(sub, dest / sub.name, dirs_exist_ok=True)
    return kept
