"""Offline top-three retrieval check. No prompts on argv, in logs or in the report."""
import argparse
import json
import math
import os
import shutil
import re
import select
import subprocess
import time
import uuid
from pathlib import Path
from contextlib import nullcontext
from itertools import islice
from cgbench.classify import spans


SOURCE = {".rs", ".py", ".js", ".ts", ".jsx", ".tsx", ".go", ".cs"}


def history_cases(root, count):
    """Proxy only. Compare past subjects with changed source paths on today's tree."""
    data = subprocess.check_output(
        ["git", "log", "--no-merges", "--no-ext-diff", "--no-textconv", "--no-renames",
         "--format=%x1e%s", "--name-only", "-n", str(count), "HEAD", "--"],
        cwd=root, timeout=30,
    ).decode(errors="replace")
    for entry in data.split("\x1e"):
        lines = entry.splitlines()
        if not lines:
            continue
        expected = {p for p in lines[1:] if Path(p).suffix in SOURCE}
        if expected and lines[0].strip():
            yield lines[0], expected


def cases(path, corpus):
    with path.open() as rows:
        for row in rows:
            item = json.loads(row)
            if item.get("corpus") == corpus:
                yield item["q"], {item["file"], *(a["file"] for a in item.get("also", []))}


def normalized(name):
    # Lexical only. Never follow a path supplied by a transcript.
    path = Path(os.path.normpath(name))
    if path.is_relative_to("/var"):
        return Path("/private") / path.relative_to("/")
    return path


def session_case(path, root):
    """Use first-turn file tools and recognized shell reads. Paths in the transcript are never opened."""
    root = normalized(root)
    question = None
    files = set()
    with path.open() as lines:
        for line in lines:
            event = json.loads(line)
            if normalized(event.get("cwd") or ".") != root or event.get("isMeta"):
                continue
            content = event.get("message", {}).get("content")
            if event.get("type") == "user" and isinstance(content, str) and content.strip():
                if question is not None:
                    break
                question = content
            if not question or event.get("type") != "assistant" or not isinstance(content, list):
                continue
            for tool in content:
                if not isinstance(tool, dict) or tool.get("type") != "tool_use":
                    continue
                args = tool.get("input") or {}
                if tool.get("name") == "Bash":
                    names = [s.path for s in spans("Bash", args)]
                elif tool.get("name") in {"Read", "Edit", "Write", "MultiEdit", "mcp__codeglance__map_file"}:
                    names = [args.get("file_path") or args.get("path")]
                else:
                    continue
                for name in names:
                    if not isinstance(name, str) or ".." in Path(name).parts:
                        continue
                    path_in_repo = normalized(root / name)
                    if path_in_repo.suffix in SOURCE and path_in_repo.is_relative_to(root):
                        files.add(str(path_in_repo.relative_to(root)))
    if files and question and len(question) <= 2048 and not question.startswith("<"):
        return question, files


class ServerExited(Exception):
    pass


class QueryError(Exception):
    pass


def rpc(proc, seq, method, params):
    request = dict(jsonrpc="2.0", method=method, params=params)
    if seq is not None:
        request["id"] = seq
    proc.stdin.write(json.dumps(request).encode() + b"\n")
    proc.stdin.flush()
    if seq is None:
        return
    deadline = time.monotonic() + 60
    while select.select([proc.stdout], [], [], max(0, deadline - time.monotonic()))[0]:
        line = proc.stdout.readline()
        if not line:
            raise ServerExited("server exited")
        reply = json.loads(line)
        if reply.get("id") == seq:
            if "error" in reply or reply["result"].get("isError"):
                raise QueryError(f"request {seq} failed")
            return reply["result"]
    raise TimeoutError(method)


def measure(proc, questions, started=None, details=None, offset=0):
    rpc(proc, 1, "initialize", dict(protocolVersion="2025-06-18", capabilities={},
                                   clientInfo=dict(name="offline-probe", version="1")))
    rpc(proc, None, "notifications/initialized", {})
    tools = rpc(proc, 2, "tools/list", {})["tools"]
    report = {"search_code": any(t["name"] == "search_code" for t in tools),
              "always_load": [t["name"] for t in tools if t.get("_meta", {}).get("anthropic/alwaysLoad")],
              "cases": 0, "answers": 0, "file_hits_at_3": 0, "within_300ms": 0,
              "failures": 0, "partial_index": 0}
    # Exclude time spent reading the evaluation dataset from server startup.
    startup = time.monotonic() - started if started is not None else 0
    report["startup_ms"] = round(startup * 1000)
    warm = []
    first = True
    timeouts = 0
    if not report["search_code"]:
        return report
    for seq, (question, expected) in enumerate(questions, 3):
        start = time.monotonic()
        report["cases"] += 1
        try:
            reply = rpc(proc, seq, "tools/call", dict(name="search_code", arguments={"query": question}))
        except TimeoutError:
            report["timeouts"] = report.get("timeouts", 0) + 1
            report["failures"] += 1
            timeouts += 1
            if timeouts >= 2:
                report["aborted"] = "consecutive timeouts"
                break
            continue
        except QueryError:
            timeouts = 0
            report["failures"] += 1
            continue
        timeouts = 0
        end = time.monotonic()
        ms = (end - start) * 1000
        if first:
            ms += startup * 1000
            first = False
            report["startup_and_first_ms"] = round(ms)
        else:
            warm.append(ms)
        report["within_300ms"] += ms <= 300
        lines = reply["content"][0]["text"]
        report["partial_index"] += "not indexed yet" in lines
        paths = re.findall(r"^(.+?):\d+-\d+\s", lines, re.M)
        top = list(dict.fromkeys(paths))[:3]
        hit = bool(expected.intersection(top))
        report["answers"] += bool(top)
        report["file_hits_at_3"] += hit
        if details is not None:
            print(json.dumps(dict(case=offset+seq-2, top3=top, hit=hit, ms=round(ms))), file=details)
    if warm:
        for pct in (50, 95):
            report[f"warm_p{pct}_ms"] = round(sorted(warm)[math.ceil(len(warm)*pct/100)-1])
    return report


def run_server(binary, root, questions, details, offset=0):
    started = time.monotonic()
    with subprocess.Popen([binary, "serve"], cwd=root, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, bufsize=0) as proc:
        try:
            return measure(proc, questions, started, details, offset)
        finally:
            # EOF lets the server release its board seat. Bound shutdown
            # separately, outside the latency measurement.
            proc.stdin.close()
            try:
                proc.wait(timeout=2)
            except subprocess.TimeoutExpired:
                proc.kill()


def cold_runs(binary, root, questions, limit, details):
    """A fresh process per question. Keep the on-disk index and OS caches."""
    samples = []
    starts = []
    totals = dict(cases=0, answers=0, file_hits_at_3=0, within_300ms=0,
                  failures=0, partial_index=0)
    consecutive = 0
    for offset, question in enumerate(islice(questions, limit)):
        try:
            result = run_server(binary, root, [question], details, offset)
        except TimeoutError:
            result = dict(cases=1, failures=1, timeouts=1)
        except (ServerExited, QueryError, BrokenPipeError, json.JSONDecodeError):
            totals["cases"] += 1
            totals["failures"] += 1
            totals["aborted"] = "server or protocol error"
            break
        if result.get("search_code") is False:
            totals["aborted"] = "search_code unavailable"
            break
        for key in totals:
            totals[key] += result.get(key, 0)
        consecutive = consecutive + 1 if result.get("timeouts") else 0
        if consecutive >= 2:
            totals["aborted"] = "consecutive timeouts"
            break
        if "startup_and_first_ms" in result:
            samples.append(result["startup_and_first_ms"])
            starts.append(result["startup_ms"])
    for name, values in (("cold", samples), ("startup", starts)):
        if values:
            for pct in (50, 95):
                totals[f"{name}_p{pct}_ms"] = sorted(values)[math.ceil(len(values)*pct/100)-1]
    if not totals["cases"]:
        totals.setdefault("aborted", "no matching questions")
    return totals


def hook_runs(binary, root, questions, details):
    """Replay actual events. Fresh session IDs avoid suppressing independent tasks."""
    report = dict(cases=0, answers=0, file_hits_at_3=0, failures=0,
                  answers_within_300ms=0, silent=0)
    latencies = []
    for n, (task, expected) in enumerate(questions, 1):
        report["cases"] += 1
        event = dict(hook_event_name="UserPromptSubmit", cwd=str(root),
                     prompt=task, session_id=str(uuid.uuid4()))
        started = time.monotonic()
        try:
            result = subprocess.run(
                [binary, "hook"], cwd=root, env=dict(os.environ, CODEGLANCE_AUTO_CONTEXT="1", CODEGLANCE_CONTEXT_REPLAY="1"),
                input=json.dumps(event).encode(), stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                timeout=2, check=True,
            )
            ms = (time.monotonic() - started) * 1000
            text = json.loads(result.stdout or b"{}").get("hookSpecificOutput", {}).get("additionalContext", "")
        except (subprocess.SubprocessError, json.JSONDecodeError):
            report["failures"] += 1
            continue
        latencies.append(ms)
        paths = re.findall(r"^(.+?):\d+-\d+  ", text, re.M)
        hit = bool(expected.intersection(paths))
        report["answers"] += bool(paths)
        report["silent"] += not paths
        report["answers_within_300ms"] += bool(paths) and ms <= 300
        report["file_hits_at_3"] += hit
        if details is not None:
            print(json.dumps(dict(case=n, top3=paths, hit=hit, ms=round(ms))), file=details)
    for pct in (50, 95):
        if latencies:
            report[f"hook_p{pct}_ms"] = round(sorted(latencies)[math.ceil(len(latencies)*pct/100)-1])
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", default="codeglance")
    parser.add_argument("--repo", type=Path, default=Path.cwd())
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--questions", type=Path)
    source.add_argument("--sessions", type=Path, help="Claude project transcript directory")
    source.add_argument("--commits", type=int, help="use subjects and source paths from N non-merge commits")
    parser.add_argument("--corpus", default="codeglance")
    parser.add_argument("--details", type=Path, help="new private JSONL file of ranked paths, no prompts")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--hook", action="store_true", help="replay opt-in UserPromptSubmit, including startup")
    mode.add_argument("--cold", type=int, metavar="N",
                        help="start a fresh server for each of the first N questions")
    args = parser.parse_args()
    has_source = args.sessions or args.questions or args.commits
    if args.cold is not None and (args.cold <= 0 or not has_source):
        parser.error("--cold requires a positive count and a question source")
    if args.commits is not None and args.commits <= 0:
        parser.error("--commits requires a positive count")
    if args.hook and not has_source:
        parser.error("--hook requires a question source")
    root = args.repo.resolve()
    questions = ()
    if args.questions:
        questions = cases(args.questions, args.corpus)
    if args.commits:
        if not (root / ".git").exists():
            parser.error("history replay requires a repository root")
        questions = history_cases(root, args.commits)
    if args.sessions:
        if not (root / ".git").exists():
            parser.error("session replay requires a repository root")
        questions = filter(None, (session_case(p, root) for p in sorted(args.sessions.glob("*.jsonl"))
                                  if p.is_file() and not p.is_symlink()))
    binary = shutil.which(args.binary)
    if not binary:
        parser.error("binary not found")
    binary = str(Path(binary).absolute())
    output = nullcontext()
    if args.details:
        fd = os.open(args.details, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        output = os.fdopen(fd, "w")
    with output as details:
        if args.hook:
            result = hook_runs(binary, root, questions, details)
        elif args.cold:
            result = cold_runs(binary, root, questions, args.cold, details)
        else:
            result = run_server(binary, root, questions, details)
        print(json.dumps(result))
        if "aborted" in result or (has_source and not result["cases"]):
            raise SystemExit(1)


if __name__ == "__main__":
    main()
