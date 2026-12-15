import json
import tempfile
import unittest
from pathlib import Path

from cgbench import transcript


def line(event):
    return json.dumps(event)


def assistant(message_id, blocks, parent=None):
    return line({"type": "assistant", "parent_tool_use_id": parent, "message": {"id": message_id, "content": blocks}})


def tool(call_id, name, **inputs):
    return {"type": "tool_use", "id": call_id, "name": name, "input": inputs}


def result(call_id, content, is_error=False):
    return line({"type": "user", "message": {"content": [
        {"type": "tool_result", "tool_use_id": call_id, "content": content, "is_error": is_error}]}})


STREAM = [
    line({"type": "system", "subtype": "init", "tools": ["Read"]}),
    line({"type": "system", "subtype": "init", "tools": ["second"]}),
    line({"type": "system", "subtype": "hook_started", "hook_event": "SessionStart"}),
    line({"type": "system", "subtype": "thinking_tokens"}),
    "",
    "not json",
    assistant("m1", [{"type": "text", "text": "looking"}, tool("t1", "Read", file_path="/a")]),
    result("t1", "line one"),
    assistant("m1", [tool("t2", "Grep", pattern="x")]),
    result("t2", [{"type": "text", "text": "a"}, {"type": "text", "text": "b"}, "skip"], is_error=True),
    assistant("s1", [{"type": "text", "text": "sub"}, tool("t3", "Read", file_path="/b")], parent="t9"),
    result("t3", {"weird": True}),
    result("unknown", "ignored"),
    line({"type": "user", "message": {"content": "plain prompt"}}),
    assistant("m2", [tool("t4", "Edit", file_path="/a")]),
    line({"type": "result", "total_cost_usd": 0.5}),
]


class Parse(unittest.TestCase):
    def setUp(self):
        self.t = transcript.parse(STREAM)

    def test_init_is_the_first(self):
        self.assertEqual(self.t.init["tools"], ["Read"])

    def test_hooks_kept_other_system_events_not(self):
        self.assertEqual([h["hook_event"] for h in self.t.hooks], ["SessionStart"])

    def test_turns_count_main_messages_once(self):
        self.assertEqual(self.t.turns, 2)
        self.assertEqual([c.turn for c in self.t.calls], [0, 0, 0, 1])

    def test_calls_and_results(self):
        self.assertEqual([c.name for c in self.t.calls], ["Read", "Grep", "Read", "Edit"])
        self.assertEqual(self.t.calls[0].result, "line one")
        self.assertEqual(self.t.calls[1].result, "a\nb")
        self.assertTrue(self.t.calls[1].is_error)
        self.assertEqual(self.t.calls[2].result, "")
        self.assertEqual(self.t.calls[3].result, "")

    def test_subagent(self):
        self.assertTrue(self.t.calls[2].subagent)
        self.assertEqual([c.id for c in self.t.main_calls], ["t1", "t2", "t4"])
        self.assertEqual(self.t.texts, ["looking"])

    def test_result(self):
        self.assertEqual(self.t.result["total_cost_usd"], 0.5)
        self.assertEqual(transcript.Transcript().result, {})

    def test_every_report_is_kept_and_the_answer_joins_them(self):
        woken = transcript.parse([
            json.dumps({"type": "result", "result": "first", "total_cost_usd": 0.1}),
            json.dumps({"type": "result", "result": "second", "total_cost_usd": 0.2}),
        ])
        self.assertEqual((len(woken.results), woken.result["total_cost_usd"], woken.answer),
                         (2, 0.2, "first\nsecond"))

    def test_load(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "s.jsonl"
            path.write_text("\n".join(STREAM))
            self.assertEqual(len(transcript.load(path).calls), 4)


if __name__ == "__main__":
    unittest.main()
