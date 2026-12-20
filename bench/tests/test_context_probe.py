import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from context_probe import measure, session_case


class Probe(unittest.TestCase):
    def test_first_turn_stays_in_root(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            def read(path):
                return dict(type="tool_use", name="Read", input={"file_path": path})
            events = [
                ("user", "question"),
                ("assistant", [read("a.rs"), read("../other"), read("/outside")]),
                ("user", "next"),
                ("assistant", [read("b.rs")]),
            ]
            file = root / "session.jsonl"
            file.write_text("".join(json.dumps(dict(cwd=temp, type=kind, message={"content": c}))
                                    + "\n" for kind, c in events))
            self.assertEqual(session_case(file, root), ("question", {"a.rs"}))
            self.assertIsNone(session_case(file, root / "elsewhere"))

    def test_hits_are_per_question_and_only_top_three(self):
        answer = {"content": [{"text": "a.rs:1-2 fn\na.rs:2-3 fn\nb.rs:2-3 fn\nc.rs:3-4 fn\nd.rs:4-5 fn"}]}
        replies = [{}, None, {"tools": [{"name": "search_code"}]}, answer, answer]
        with patch("context_probe.rpc", side_effect=replies):
            result = measure(None, [("secret", {"c.rs"}), ("other", {"d.rs"})])
        self.assertEqual(result["answers"], 2)
        self.assertEqual(result["file_hits_at_3"], 1)
        self.assertNotIn("secret", json.dumps(result))
