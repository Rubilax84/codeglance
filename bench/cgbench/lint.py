"""A prompt must not lead to its answer by grep: no identifier of the reference in it.

An identifier is a compound name (snake_case, camelCase, PascalCase with two
parts or more), a function, type or module the reference defines, or the
stem of a file it touches. A compound name is matched in any case; a single
word only in its own case ("Match" the type, not "match" the verb): a prompt
has to describe the behaviour, and English is not an index. A task may
allow words its tests require (a JSON key the tests read), listed in
`lint_allow` where a reviewer sees them.
"""

from __future__ import annotations

import posixpath
import re

WORD = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
COMPOUND = re.compile(r"^_*[A-Za-z0-9]+(?:_[A-Za-z0-9]+)+_*$|[a-z0-9][A-Z]|[A-Z]{2,}[a-z]")
DEFINITION = re.compile(
    r"\b(?:def|fn|function|class|struct|enum|trait|interface|type|mod|macro_rules!)\s+"
    r"([A-Za-z_][A-Za-z0-9_]*)"
)
MIN_NAME = 4
# Stems that name no place: every package has them.
GENERIC_STEMS = {"index", "main", "lib", "mod", "init", "__init__", "utils", "util", "types", "test", "tests"}
FILE_NAME = re.compile(r"\b[\w-]+\.(?:rs|ts|tsx|js|mjs|py|html|scss|css|json|toml|md|prisma|sql)\b")
CODE_QUOTE = re.compile(r"`")


def is_compound(name: str) -> bool:
    return bool(COMPOUND.search(name))


def identifiers(diff: str, paths: list[str]) -> set[str]:
    """The names a prompt must not carry: from the changed lines, the hunk headers and the paths."""
    found: set[str] = set()
    for line in diff.splitlines():
        if line.startswith(("+++", "---", "diff ", "index ")):
            continue
        if line.startswith("@@"):
            line = line.split("@@")[-1]
        elif not line.startswith(("+", "-")):
            continue
        found.update(name for name in WORD.findall(line) if is_compound(name) and len(name) >= MIN_NAME)
        found.update(name for name in DEFINITION.findall(line) if len(name) >= MIN_NAME)
    for path in paths:
        stem = posixpath.splitext(posixpath.basename(path))[0]
        if len(stem) >= MIN_NAME and stem.lower() not in GENERIC_STEMS:
            found.add(stem)
    return found


def problems(prompt: str, names: set[str], allowed: tuple[str, ...] = ()) -> list[str]:
    """What in the prompt points at the code: its identifiers, file names, code quotes."""
    words = set(WORD.findall(prompt)) - set(allowed)
    lowered = {word.lower() for word in words if is_compound(word)}
    found = [f"names {name!r}" for name in sorted(names)
             if name in words or (is_compound(name) and name.lower() in lowered)]
    known = {name.lower() for name in names}
    found += [f"compound word {word!r}" for word in sorted(words) if is_compound(word) and word.lower() not in known]
    found += [f"file name {match!r}" for match in FILE_NAME.findall(prompt)]
    if CODE_QUOTE.search(prompt):
        found.append("a backtick")
    return found
