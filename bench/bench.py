#!/usr/bin/env python3
"""The replay bench (#14): the same task headless with codeglance on and off.

  bench.py tasks [--check]          the task table; --check holds the quotas
  bench.py setup REPO...            clone at the pin and fetch the test deps
  bench.py leaks [TASK...]          prepare each task's copy and prove no answer is in it
  bench.py check TASK...           the tests red at the parent (reference tests over it), green at the commit
  bench.py batch [TASK...] --run-id ID   all tasks, both arms in a seeded order per task, scored as they end
  bench.py run TASK ARM [options]   one headless run into <runs>/<run-id>/<task>-<arm>
  bench.py score RUN_DIR...         outcomes, diff closeness and tests of finished runs
  bench.py report RUNS_DIR          markdown table and paired comparison of scored runs
"""

from __future__ import annotations

import argparse
import json
import sys
import tempfile
from pathlib import Path

from cgbench import batch, config, environment, quotas, report, repos, runner, scoring, taskcheck, workspace

# Named for neither arm: the agent sees this path as its cwd.
RUNS_ROOT = Path.home() / "work" / "replay-bench-runs"
BINARY = Path(__file__).resolve().parent.parent / "target" / "release" / "codeglance"


def _load():
    all_repos = config.load_repos()
    return all_repos, config.load_tasks(all_repos)


def cmd_tasks(args) -> int:
    all_repos, tasks = _load()
    print("| id | repo | kind | type | size | lines | prompt |\n|---|---|---|---|---|---|---|")
    for task in tasks.values():
        first = task.prompt.splitlines()[0]
        print(f"| {task.id} | {task.repo} | {all_repos[task.repo].kind} | {task.type} | {task.size} | {task.lines} | {first} |")
    if args.check:
        found = quotas.problems(list(tasks.values()), all_repos)
        for problem in found:
            print(f"quota: {problem}", file=sys.stderr)
        return 1 if found else 0
    return 0


def cmd_setup(args) -> int:
    all_repos, tasks = _load()
    for name in args.repos:
        repo = all_repos[name]
        repos.setup(repo)
        for task in (task for task in tasks.values() if task.repo == name and repo.task_setup):
            folder = repos.task_dir(repo, task)
            if not folder.exists():
                workspace.prepare(task, repo, folder, link=False)
            repos.run_steps(repo.task_setup, repo, folder, task=task)
    return 0


def cmd_leaks(args) -> int:
    all_repos, tasks = _load()
    chosen = args.tasks or list(tasks)
    with tempfile.TemporaryDirectory() as scratch:
        for task_id in chosen:
            task = tasks[task_id]
            workspace.prepare(task, all_repos[task.repo], Path(scratch) / task_id)
            print(f"{task_id}: clean")
    return 0


def cmd_check(args) -> int:
    all_repos, tasks = _load()
    with tempfile.TemporaryDirectory() as scratch:
        path = environment.search_path("off", Path(scratch), args.binary)
        for task_id in args.tasks:
            task = tasks[task_id]
            result = taskcheck.check(task, all_repos[task.repo], Path(scratch) / task_id, path)
            print(json.dumps({key: result[key] for key in ("task", "overlaid", "parent_passes", "commit_passes")}))
            if not result["commit_passes"]:
                print(result["commit"]["tail"], file=sys.stderr)
    return 0


def cmd_run(args) -> int:
    all_repos, tasks = _load()
    task = tasks[args.task]
    plan = runner.Plan(
        task=task, repo=all_repos[task.repo], arm=args.arm, model=args.model,
        out=args.runs / args.run_id / f"{task.id}-{args.arm}", binary=args.binary,
        max_turns=args.max_turns, budget_usd=args.budget, timeout=args.timeout,
    )
    meta = runner.run(plan)
    print(json.dumps({key: meta[key] for key in ("task", "arm", "exit", "seconds", "timed_out")}))
    return 0


def cmd_batch(args) -> int:
    all_repos, tasks = _load()
    root = args.runs / args.run_id
    root.mkdir(parents=True, exist_ok=True)
    test_path = environment.search_path("off", root, args.binary)

    def run_one(task_id: str, arm: str, out: Path) -> dict:
        task = tasks[task_id]
        return runner.run(runner.Plan(
            task=task, repo=all_repos[task.repo], arm=arm, model=args.model, out=out, binary=args.binary,
            max_turns=args.max_turns, budget_usd=args.budget, timeout=args.timeout,
        ))

    def score_one(out: Path) -> dict:
        task = tasks[json.loads((out / "meta.json").read_text())["task"]]
        return scoring.score(out, task, all_repos[task.repo], test_path)

    plan = batch.order(args.tasks or list(tasks), args.seed)
    (root / "order.json").write_text(json.dumps({"seed": args.seed, "order": plan}, indent=1))
    batch.run_all(plan, root, run_one, score_one, log=lambda line: print(line, flush=True))
    return 0


def cmd_score(args) -> int:
    all_repos, tasks = _load()
    for run_dir in args.run_dirs:
        test_path = environment.search_path("off", run_dir.parent, args.binary)
        meta = json.loads((run_dir / "meta.json").read_text())
        task = tasks[meta["task"]]
        result = scoring.score(run_dir, task, all_repos[task.repo], test_path, run_tests=not args.no_tests)
        print(json.dumps({"run": run_dir.name, "tests": result.get("tests", {}).get("passed"),
                          "isolation_problems": result["isolation_problems"]}))
    return 0


def cmd_report(args) -> int:
    scores = [json.loads(path.read_text()) for path in sorted(args.runs_dir.glob("*/score.json"))]
    print(report.render(scores), end="")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    tasks = sub.add_parser("tasks")
    tasks.add_argument("--check", action="store_true")
    tasks.set_defaults(func=cmd_tasks)
    setup = sub.add_parser("setup")
    setup.add_argument("repos", nargs="+")
    setup.set_defaults(func=cmd_setup)
    leaks = sub.add_parser("leaks")
    leaks.add_argument("tasks", nargs="*")
    leaks.set_defaults(func=cmd_leaks)
    check = sub.add_parser("check")
    check.add_argument("tasks", nargs="+")
    check.add_argument("--binary", type=Path, default=BINARY)
    check.set_defaults(func=cmd_check)
    run = sub.add_parser("run")
    run.add_argument("task")
    run.add_argument("arm", choices=("on", "off"))
    run.set_defaults(func=cmd_run)
    many = sub.add_parser("batch", help="every task (or those named) in both arms, scored as each ends")
    many.add_argument("tasks", nargs="*")
    many.add_argument("--seed", type=int, default=14, help="draws each task's order of the arms")
    many.set_defaults(func=cmd_batch)
    for each in (run, many):
        each.add_argument("--model", default="sonnet")
        each.add_argument("--run-id", required=True)
        each.add_argument("--max-turns", type=int, default=60)
        each.add_argument("--budget", type=float, default=5.0, help="USD cap per run (--max-budget-usd)")
        each.add_argument("--timeout", type=float, default=1800, help="wall-clock seconds")
    score = sub.add_parser("score")
    score.add_argument("run_dirs", nargs="+", type=Path)
    score.add_argument("--no-tests", action="store_true")
    score.set_defaults(func=cmd_score)
    rep = sub.add_parser("report")
    rep.add_argument("runs_dir", type=Path)
    rep.set_defaults(func=cmd_report)
    for each in (run, many, score):
        each.add_argument("--runs", type=Path, default=RUNS_ROOT)
        each.add_argument("--binary", type=Path, default=BINARY)
    args = parser.parse_args(argv)
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
