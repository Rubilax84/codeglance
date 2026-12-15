"""When a run first opened a file the answer lives in.

The files are the reference's non-test files for an edit task and the
key's files for a question. Opened means read: a Read or a shell read of
the file, or a codeglance read whose result shows the file's path.
"""

from __future__ import annotations

from . import classify
from .transcript import Call


def _matches(path: str, relevant: tuple[str, ...]) -> bool:
    return any(path == each or path.endswith("/" + each) for each in relevant)


def opens(call: Call, relevant: tuple[str, ...]) -> bool:
    if any(_matches(span.path, relevant) for span in classify.spans(call.name, call.input)):
        return True
    return (classify.codeglance_tool(call.name) is not None and classify.kind(call.name, call.input) == "read"
            and any(each in call.result for each in relevant))


def first(calls: list[Call], relevant: tuple[str, ...]) -> Call | None:
    return next((call for call in calls if relevant and opens(call, relevant)), None)
