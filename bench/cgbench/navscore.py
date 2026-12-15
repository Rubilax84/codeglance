"""A question's answer against its key: does it name each file and each function?"""

from __future__ import annotations

import posixpath
import re


def _names_file(answer: str, path: str) -> bool:
    return path in answer or re.search(rf"(?<![\w.-]){re.escape(posixpath.basename(path))}\b", answer) is not None


def _names_function(answer: str, function: str) -> bool:
    return re.search(rf"(?<!\w){re.escape(function)}(?!\w)", answer) is not None


def score(answer: str, key: tuple[tuple[str, str], ...]) -> dict:
    files = [_names_file(answer, path) for path, _ in key]
    functions = [_names_function(answer, function) for _, function in key]
    named = sum(files) + sum(functions)
    return {"named": named, "of": 2 * len(key), "passed": all(files) and all(functions)}
