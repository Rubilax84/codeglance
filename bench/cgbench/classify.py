"""What a tool call is: an edit, a check, a read or a search, and what it read."""

from __future__ import annotations

import posixpath
import re
import shlex
from dataclasses import dataclass

EDIT_TOOLS = {"Edit", "MultiEdit", "Write", "NotebookEdit"}
READ_TOOLS = {"Read", "NotebookRead", "LS"}
SEARCH_TOOLS = {"Grep", "Glob"}
CODEGLANCE_PREFIX = "mcp__codeglance__"
# The server's tools that bring code in; the board's (board, claim, note,
# release) do not.
CODEGLANCE_READS = {
    "map_file", "find_symbol", "read_symbol", "map_project", "search_code",
    "list_projects", "find_uses", "review_diff", "dead_code",
}
CODEGLANCE_SEARCHES = {"find_symbol", "search_code", "find_uses"}

BASH_READS = {"cat", "head", "tail", "less", "more", "bat", "nl", "wc", "ls", "tree", "file", "awk", "sed"}
BASH_SEARCHES = {"grep", "egrep", "fgrep", "rg", "ag", "ack", "find", "fd"}
GIT_READS = {"log", "show", "diff", "grep", "blame", "ls-files", "status"}
CHECK = re.compile(
    r"(^|\s)(cargo\s+(test|check|build|clippy)|pytest|python3?(\.\d+)?\s+-m\s+(pytest|unittest|mypy)"
    r"|\.venv/bin/python\s+-m\s+pytest|(npm|pnpm|yarn)\s+(run\s+)?(test|build|lint|typecheck)"
    r"|npx\s+(vitest|tsc|mocha|jest)|node_modules/\.bin/(vitest|tsc|mocha|jest)|node\s+--test"
    r"|mocha|vitest|tsc\b|go\s+(test|build|vet)|mypy|ruff|make\s+test|tox)"
)
BASH_EDIT = re.compile(
    r"(^|\s)(sed\s+(-[a-zA-Z]*i|--in-place)|perl\s+-[a-zA-Z]*i|git\s+apply|patch\s|tee\s)"
    # output redirected into a file: `> f`, `>> f`, not `2>&1` or `> /dev/null`
    r"|(?<![0-9&>])>>?\s*(?![&>]|/dev/)[^\s|;&]"
)
WHOLE = 10**9
READ_DEFAULT_LINES = 2000


@dataclass(frozen=True)
class Span:
    path: str
    start: int
    end: int


def _segments(command: str) -> list[list[str]]:
    """The simple commands of a shell line, split at && || ; | and newlines."""
    try:
        lexer = shlex.shlex(command, posix=True, punctuation_chars=";&|")
        lexer.whitespace_split = True
        tokens = list(lexer)
    except ValueError:
        tokens = command.split()
    segments, current = [], []
    for token in tokens:
        if token and set(token) <= set(";&|"):
            if current:
                segments.append(current)
            current = []
        else:
            current.append(token)
    if current:
        segments.append(current)
    return segments


def _split(segment: list[str]) -> tuple[str, list[str]]:
    """The program of a simple command (its base name) and its arguments."""
    for index, token in enumerate(segment):
        if "=" in token and not token.startswith("-") and token.split("=", 1)[0].isidentifier():
            continue  # an environment assignment before the command
        return token.rsplit("/", 1)[-1], segment[index + 1:]
    return "", []


def _program(segment: list[str]) -> str:
    return _split(segment)[0]


def codeglance_tool(name: str) -> str | None:
    return name[len(CODEGLANCE_PREFIX):] if name.startswith(CODEGLANCE_PREFIX) else None


def is_bash_codeglance(command: str) -> bool:
    return any(_program(segment) == "codeglance" for segment in _segments(command))


def kind(name: str, tool_input: dict) -> str:
    """edit, check, search, read or other; an edit wins over a check over a search over a read."""
    if name in EDIT_TOOLS:
        return "edit"
    if name in SEARCH_TOOLS:
        return "search"
    if name in READ_TOOLS:
        return "read"
    tool = codeglance_tool(name)
    if tool is not None:
        if tool in CODEGLANCE_SEARCHES:
            return "search"
        return "read" if tool in CODEGLANCE_READS else "other"
    if name == "Bash":
        return _bash_kind(tool_input.get("command", ""))
    return "other"


def _bash_kind(command: str) -> str:
    if BASH_EDIT.search(command):
        return "edit"
    if CHECK.search(command):
        return "check"
    split = [_split(segment) for segment in _segments(command)]
    if any(program in BASH_SEARCHES or (program == "git" and args[:1] == ["grep"]) for program, args in split):
        return "search"
    if any(
        program in BASH_READS or program == "codeglance" or (program == "git" and args[:1] and args[0] in GIT_READS)
        for program, args in split
    ):
        return "read"
    return "other"


def is_reading(name: str, tool_input: dict) -> bool:
    return kind(name, tool_input) in ("read", "search")


def spans(name: str, tool_input: dict) -> list[Span]:
    """The line ranges of files a call reads; WHOLE stands for the end of the file."""
    if name == "Read" and tool_input.get("file_path"):
        start = int(tool_input.get("offset") or 1)
        limit = int(tool_input.get("limit") or READ_DEFAULT_LINES)
        return [Span(tool_input["file_path"], start, start + limit - 1)]
    if name == "Bash":
        found, base = [], ""
        for segment in _segments(tool_input.get("command", "")):
            program, args = _split(segment)
            if program == "cd" and args:
                base = args[0] if args[0].startswith(("/", "~")) else posixpath.join(base, args[0])
                continue
            found.extend(Span(posixpath.join(base, span.path), span.start, span.end) for span in _bash_spans(segment))
        return found
    return []


def _bash_spans(segment: list[str]) -> list[Span]:
    program, args = _split(segment)
    operands = [arg for arg in args if not arg.startswith("-")]
    if program in ("cat", "bat", "nl", "less", "more"):
        return [Span(path, 1, WHOLE) for path in operands]
    if program == "sed":
        return _sed_spans(args, operands)
    if program == "head":
        count = _count(args, default=10)
        return [Span(path, 1, count) for path in operands if not path.isdigit()]
    if program == "tail":
        start = _tail_start(args)
        if start is None:
            return []
        return [Span(path, start, WHOLE) for path in operands if not path.lstrip("+").isdigit()]
    return []


def _sed_spans(args: list[str], operands: list[str]) -> list[Span]:
    """`sed -n 'A,Bp' FILE...`: lines A to B (`$` the end) of each file."""
    if "-n" not in args or len(operands) < 2:
        return []
    match = re.fullmatch(r"(\d+)(?:,(\d+|\$))?p", operands[0])
    if match is None:
        return []
    start = int(match.group(1))
    last = match.group(2)
    end = WHOLE if last == "$" else int(last) if last else start
    return [Span(path, start, end) for path in operands[1:]]


def _count(args: list[str], default: int) -> int:
    for index, arg in enumerate(args):
        if arg == "-n" and index + 1 < len(args) and args[index + 1].isdigit():
            return int(args[index + 1])
        if re.fullmatch(r"-n?\d+", arg):
            return int(arg.lstrip("-n"))
    return default


def _tail_start(args: list[str]) -> int | None:
    """`tail -n +K` reads from line K on; a tail counted from the end is not a span."""
    for index, arg in enumerate(args):
        if arg == "-n" and index + 1 < len(args) and args[index + 1].startswith("+"):
            return int(args[index + 1][1:])
        if arg.startswith("-n+"):
            return int(arg[3:])
    return None


def search_key(name: str, tool_input: dict) -> str | None:
    """What a search looks for, normalised so near-identical searches compare equal."""
    raw = None
    if name == "Grep":
        raw = tool_input.get("pattern")
    elif name == "Glob":
        raw = tool_input.get("pattern")
    elif codeglance_tool(name) in CODEGLANCE_SEARCHES:
        raw = tool_input.get("query") or tool_input.get("name") or " ".join(tool_input.get("names") or [])
    elif name == "Bash":
        raw = _bash_pattern(tool_input.get("command", ""))
    return normalise(raw) if raw else None


def _bash_pattern(command: str) -> str | None:
    for segment in _segments(command):
        program, args = _split(segment)
        if program == "git" and args[:1] == ["grep"]:
            program, args = "grep", args[1:]
        operands = [arg for arg in args if not arg.startswith("-")]
        if program in ("find",) and "-name" in args[:-1]:
            return args[args.index("-name") + 1]
        if program in BASH_SEARCHES - {"find"} and operands:
            return operands[0]
    return None


def normalise(pattern: str) -> str:
    text = pattern.lower().replace("\\b", "").replace("\\", "")
    text = re.sub(r"[\"'`]", "", text)
    return re.sub(r"\s+", " ", text).strip()


def near_identical(left: str, right: str) -> bool:
    if left == right:
        return True
    short, long = sorted((left, right), key=len)
    return short in long and len(short) / len(long) >= 0.8


EMPTY_RESULTS = re.compile(r"^(no matches found|no files found|found 0 |no results|0 matches)", re.I)


def is_empty(result: str) -> bool:
    return not result.strip() or EMPTY_RESULTS.search(result.strip()) is not None


def is_refused(is_error: bool, result: str) -> bool:
    """A call a hook or the permission system turned away, not one that ran and failed."""
    if not is_error:
        return False
    return bool(re.search(r"hook|denied|refus|blocked|not allowed|permission", result, re.I))
