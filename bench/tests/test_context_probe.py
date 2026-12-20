import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from context_probe import QueryError, cold_runs, history_cases, hook_runs, main, measure, session_case


class Probe(unittest.TestCase):
    def test_main_dispatches_cold_and_hook_with_both_sources(self):
        with tempfile.TemporaryDirectory() as temp:
            (Path(temp) / ".git").mkdir()
            for mode, runner in [(["--cold", "2"], "cold_runs"), (["--hook"], "hook_runs")]:
                for source in [["--commits", "5"], ["--questions", "input.jsonl"]]:
                    argv = ["probe", "--repo", temp, *mode, *source]
                    with patch("sys.argv", argv), patch("context_probe.shutil.which", return_value="/bin/tool"), \
                            patch("context_probe." + runner, return_value={"cases": 1}) as call, \
                            patch("builtins.print"):
                        main()
                        call.assert_called_once()

    def test_cold_runs_limit_attempts_and_keep_failures_out_of_percentiles(self):
        base = dict(search_code=True, cases=1, answers=1, file_hits_at_3=1,
                    partial_index=0, failures=0, within_300ms=1, startup_ms=40)
        results = [dict(base, startup_and_first_ms=180), TimeoutError(),
                   dict(base, startup_and_first_ms=450, within_300ms=0)]
        with patch("context_probe.run_server", side_effect=results) as run:
            report = cold_runs("bin", ".", range(5), 3, None)
        self.assertEqual([c.args[2] for c in run.call_args_list], [[0], [1], [2]])
        self.assertEqual(report["cases"], 3)
        self.assertEqual(report["failures"], 1)
        self.assertEqual(report["cold_p50_ms"], 180)
        self.assertEqual(report["cold_p95_ms"], 450)
        self.assertEqual(report["within_300ms"], 1)

    def test_cold_stops_after_two_consecutive_timeouts_across_servers(self):
        with patch("context_probe.run_server", side_effect=[TimeoutError(), dict(
            cases=1, failures=1, timeouts=1, search_code=True
        )]):
            report = cold_runs("bin", ".", range(10), 10, None)
        self.assertEqual(report["aborted"], "consecutive timeouts")
        self.assertEqual(report["failures"], 2)

    def test_no_matches_and_protocol_errors_are_explicit(self):
        self.assertEqual(cold_runs("bin", ".", [], 10, None)["aborted"], "no matching questions")
        first = dict(cases=1, search_code=True, startup_ms=10, startup_and_first_ms=101)
        with patch("context_probe.run_server", side_effect=[first, QueryError()]):
            report = cold_runs("bin", ".", range(10), 10, None)
        self.assertIn("aborted", report)
        self.assertEqual(report["failures"], 1)
        self.assertEqual(report["cold_p50_ms"], 101)

    def test_history_excludes_documentation_only_commits(self):
        raw = b"\x1edocs\n\nREADME.md\n\x1efix: parser error\n\nsrc/a.rs\nCHANGELOG.md\n"
        with patch("context_probe.subprocess.check_output", return_value=raw):
            self.assertEqual(list(history_cases(".", 2)), [("fix: parser error", {"src/a.rs"})])

    def test_hook_runs_do_not_pass_prompts_on_argv_or_log_them(self):
        import subprocess
        answer = json.dumps({"hookSpecificOutput": {"additionalContext": "Locations\na.rs:1-4  parse"}})
        responses = [subprocess.CompletedProcess([], 0, stdout=text.encode()) for text in (answer, "")]
        with patch("context_probe.subprocess.run", side_effect=responses) as run:
            report = hook_runs("tool", Path("/repo"), [("secret", {"a.rs"}), ("hello", set())], None)
        self.assertEqual(run.call_args_list[0].args[0], ["tool", "hook"])
        self.assertEqual(json.loads(run.call_args_list[0].kwargs["input"])["prompt"], "secret")
        self.assertNotIn("secret", json.dumps(report))
        self.assertEqual((report["answers"], report["silent"], report["file_hits_at_3"]), (1, 1, 1))

    def test_first_turn_stays_in_root(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            def read(path):
                return dict(type="tool_use", name="Read", input={"file_path": path})
            events = [
                ("user", "question"),
                ("assistant", [read("a.rs"), read("../other"), read("/outside"),
                               dict(type="tool_use", name="Bash", input={"command":"cd src && cat main.rs"})]),
                ("user", "next"),
                ("assistant", [read("b.rs")]),
            ]
            file = root / "session.jsonl"
            file.write_text("".join(json.dumps(dict(cwd=temp, type=kind, message={"content": c}))
                                    + "\n" for kind, c in events))
            self.assertEqual(session_case(file, root), ("question", {"a.rs", "src/main.rs"}))
            self.assertIsNone(session_case(file, root / "elsewhere"))

    def test_first_query_includes_startup_but_excludes_transcript_parsing(self):
        answer = {"content": [{"text": "a.rs:1-2 fn"}]}
        replies = [{}, None, {"tools": [{"name": "search_code"}]}, answer, answer]
        with patch("context_probe.rpc", side_effect=replies), patch(
            "context_probe.time.monotonic", side_effect=[.25, 10, 10.1, 12, 12.1]
        ):
            result = measure(None, [("a", {"a.rs"}), ("b", {"b.rs"})], started=0)
        self.assertEqual(result["startup_and_first_ms"], 350)
        self.assertEqual(result["within_300ms"], 1)
        self.assertEqual(result["warm_p95_ms"], 100)

    def test_errors_do_not_warm_the_model_and_timeouts_stop_replay(self):
        answer = {"content": [{"text": "a.rs:1-2 fn"}]}
        replies = [{}, None, {"tools": [{"name": "search_code"}]}, QueryError(),
                   answer, TimeoutError(), TimeoutError()]
        with patch("context_probe.rpc", side_effect=replies), patch(
            "context_probe.time.monotonic", side_effect=[.25, 1, 2, 2.1, 3, 4]
        ):
            result = measure(None, [("q", {"a.rs"})] * 6, started=0)
        self.assertEqual(result["startup_and_first_ms"], 350)
        self.assertNotIn("warm_p50_ms", result)
        self.assertEqual(result["failures"], 3)
        self.assertEqual(result["cases"], 4)
        self.assertIn("aborted", result)

    def test_hits_are_per_question_and_only_top_three(self):
        answer = {"content": [{"text": "a.rs:1-2 fn\na.rs:2-3 fn\nb.rs:2-3 fn\nc.rs:3-4 fn\nd.rs:4-5 fn"}]}
        replies = [{}, None, {"tools": [{"name": "search_code"}]}, answer, answer]
        with patch("context_probe.rpc", side_effect=replies):
            result = measure(None, [("secret", {"c.rs"}), ("other", {"d.rs"})])
        self.assertEqual(result["answers"], 2)
        self.assertEqual(result["file_hits_at_3"], 1)
        self.assertNotIn("secret", json.dumps(result))
