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
from pathlib import Path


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
    """Use only first-turn explicit file tools. Paths in the transcript are never opened."""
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
                if tool.get("type") != "tool_use" or tool.get("name") not in {
                    "Read", "Edit", "Write", "MultiEdit", "mcp__codeglance__map_file"
                }:
                    continue
                args = tool.get("input", {})
                name = args.get("file_path") or args.get("path")
                if isinstance(name, str) and ".." not in Path(name).parts:
                    path_in_repo = normalized(root / name)
                    if path_in_repo.suffix not in {".rs", ".py", ".js", ".ts", ".jsx", ".tsx", ".go", ".cs"}:
                        continue
                    if path_in_repo.is_relative_to(root):
                        files.add(str(path_in_repo.relative_to(root)))
    if files and question and len(question) <= 2048 and not question.startswith("<"):
        return question, files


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
            raise RuntimeError("server exited")
        reply = json.loads(line)
        if reply.get("id") == seq:
            if "error" in reply or reply["result"].get("isError"):
                raise QueryError(f"request {seq} failed")
            return reply["result"]
    raise TimeoutError(method)


def measure(proc, questions, started=None, details=None):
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
            print(json.dumps(dict(case=seq-2, top3=top, hit=hit, ms=round(ms))), file=details)
    if warm:
        for pct in (50, 95):
            report[f"warm_p{pct}_ms"] = round(sorted(warm)[math.ceil(len(warm)*pct/100)-1])
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", default="codeglance")
    parser.add_argument("--repo", type=Path, default=Path.cwd())
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--questions", type=Path)
    source.add_argument("--sessions", type=Path, help="Claude project transcript directory")
    parser.add_argument("--corpus", default="codeglance")
    parser.add_argument("--details", type=Path, help="new private JSONL file of ranked paths, no prompts")
    args = parser.parse_args()
    root = args.repo.resolve()
    questions = ()
    if args.questions:
        questions = cases(args.questions, args.corpus)
    if args.sessions:
        if not (root / ".git").exists():
            parser.error("session replay requires a repository root")
        questions = filter(None, (session_case(p, root) for p in sorted(args.sessions.glob("*.jsonl"))
                                  if p.is_file() and not p.is_symlink()))
    binary = shutil.which(args.binary)
    if not binary:
        parser.error("binary not found")
    started = time.monotonic()
    with subprocess.Popen([str(Path(binary).absolute()), "serve"], cwd=root, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, bufsize=0) as proc:
        try:
            if args.details:
                fd = os.open(args.details, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
                with os.fdopen(fd, "w") as details:
                    print(json.dumps(measure(proc, questions, started, details)))
            else:
                print(json.dumps(measure(proc, questions, started)))
        finally:
            proc.kill()


if __name__ == "__main__":
    main()
