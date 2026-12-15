import unittest

from cgbench import outcomes
from cgbench.transcript import Call, Transcript


def call(order, tool, turn=0, result="", subagent=False, is_error=False, **inputs):
    return Call(f"t{order}", tool, inputs, turn, subagent, order, result, is_error)


def lines(path):
    return {"/r/a.py": 40}.get(path)


class Tokens(unittest.TestCase):
    def test_rounds_up(self):
        self.assertEqual(outcomes.tokens(""), 0)
        self.assertEqual(outcomes.tokens("abcde"), 2)


class Measure(unittest.TestCase):
    def build(self, calls, turns=3, hooks=()):
        return outcomes.measure(Transcript(calls=calls, turns=turns, hooks=list(hooks)), "/r", lines)

    def test_before_the_first_edit(self):
        calls = [
            call(0, "Grep", result="a.py:3: find_ordinal", pattern="find_ordinal"),
            call(1, "Read", turn=1, result="x" * 40, file_path="/r/a.py"),
            call(2, "Read", turn=1, result="y" * 400, subagent=True, file_path="/r/b.py"),
            call(3, "TodoWrite", turn=1, result="z" * 400),
            call(4, "Edit", turn=2, file_path="/r/a.py"),
            call(5, "Read", turn=2, result="w" * 4000, file_path="/r/a.py"),
        ]
        found = self.build(calls)
        self.assertTrue(found["edited"])
        self.assertEqual(found["turns_before_first_edit"], 2)
        self.assertEqual(found["read_tokens_before_first_edit"], 5 + 10)
        self.assertEqual(found["subagent_read_tokens_before_first_edit"], 100)
        self.assertEqual(found["reads_before_first_edit"], 2)
        self.assertEqual(found["rereads"], 1)
        self.assertEqual(found["subagent_calls"], 1)
        self.assertEqual(found["calls"], {"search": 1, "read": 2, "other": 1, "edit": 1})

    def test_no_edit(self):
        found = self.build([call(0, "Read", result="abcd", file_path="/r/a.py")], turns=7)
        self.assertFalse(found["edited"])
        self.assertEqual(found["turns_before_first_edit"], 7)
        self.assertEqual(found["read_tokens_before_first_edit"], 1)

    def test_codeglance_calls(self):
        calls = [
            call(0, "mcp__codeglance__find_symbol", name="foo"),
            call(1, "Bash", command="codeglance read foo"),
            call(2, "Bash", command="grep codeglance x"),
            call(3, "mcp__codeglance__board"),
        ]
        self.assertEqual(self.build(calls)["codeglance_calls"], 3)

    def test_refused_reads_only(self):
        calls = [
            call(0, "Read", is_error=True, result="PreToolUse hook: use read_symbol", file_path="/r/a.py"),
            call(1, "Edit", is_error=True, result="permission denied", file_path="/r/a.py"),
            call(2, "Grep", is_error=True, result="No such file", pattern="x"),
        ]
        self.assertEqual(self.build(calls)["refused_reads"], 1)

    def test_spirals_from_steps(self):
        search = lambda order, pattern: call(order, "Grep", result="No matches found", pattern=pattern)
        calls = [search(0, "foo_bar"), search(1, "foo_bars"), search(2, "zzz")]
        spirals = self.build(calls)["spirals"]
        self.assertEqual(spirals["dead_ends"], 1)
        self.assertEqual(spirals["repeat"], 0)
        calls.append(search(3, "foo_bar"))
        self.assertEqual(self.build(calls)["spirals"]["repeat"], 1)

    def test_following_a_result_is_not_drift(self):
        names = ["alpha", "bravo", "charlie", "delta", "echo", "foxtrot"]
        calls = [call(i, "Read", result=f"see {names[i + 1] if i + 1 < len(names) else ''}", file_path=f"/r/{name}.py")
                 for i, name in enumerate(names)]
        self.assertEqual(self.build(calls)["spirals"]["adrift"], 0)

    def test_hook_output(self):
        hooks = [
            {"subtype": "hook_response", "output": "abcdefgh"},
            {"subtype": "hook_response", "stdout": "abcd"},
            {"subtype": "hook_response"},
            {"subtype": "hook_started", "output": "ignored!"},
        ]
        self.assertEqual(self.build([], hooks=hooks)["hook_output_tokens"], 3)


class Follows(unittest.TestCase):
    def test_target_in_previous_result(self):
        self.assertTrue(outcomes._follows(call(0, "Read", file_path="/r/src/_utils.py"), "see _utils.find"))
        self.assertTrue(outcomes._follows(call(0, "mcp__codeglance__find_uses", names=["Retrying"]), "class retrying"))
        self.assertFalse(outcomes._follows(call(0, "Read", file_path="/r/ab.py"), "ab is here"))
        self.assertFalse(outcomes._follows(call(0, "Read", file_path="/r/other.py"), "nothing"))
        self.assertFalse(outcomes._follows(call(0, "Grep", path=7), "7"))


class Costs(unittest.TestCase):
    def test_from_result(self):
        result = {"total_cost_usd": 1.5, "num_turns": 4, "duration_ms": 900, "subtype": "success",
                  "is_error": False, "usage": {"input_tokens": 3, "output_tokens": 9}}
        found = outcomes.costs(Transcript(results=[result]))
        self.assertEqual((found["total_cost_usd"], found["output_tokens"], found["stop"]), (1.5, 9, "success"))
        self.assertIsNone(found["cache_read_input_tokens"])
        self.assertEqual(found["reports"], 1)

    def test_a_run_woken_again_reports_again(self):
        """A background task's end wakes the run: the cost is a running
        total, the turns, time and tokens of each report add up."""
        first = {"total_cost_usd": 0.05, "num_turns": 57, "duration_ms": 300, "subtype": "success",
                 "usage": {"output_tokens": 30, "cache_read_input_tokens": 7}}
        second = {"total_cost_usd": 0.14, "num_turns": 4, "duration_ms": 16, "subtype": "success",
                  "usage": {"output_tokens": 15}}
        found = outcomes.costs(Transcript(results=[first, second]))
        self.assertEqual((found["total_cost_usd"], found["num_turns"], found["duration_ms"], found["output_tokens"],
                          found["cache_read_input_tokens"], found["reports"]), (0.14, 61, 316, 45, 7, 2))

    def test_no_result(self):
        self.assertIsNone(outcomes.costs(Transcript())["total_cost_usd"])


if __name__ == "__main__":
    unittest.main()
