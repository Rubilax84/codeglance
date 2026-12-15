import math
import unittest

from cgbench import diffscore, report, stats

AGENT = """diff --git a/src/a.py b/src/a.py
--- a/src/a.py
+++ b/src/a.py
@@ -1,3 +1,3 @@
-old
+new
+
+extra
diff --git a/tests/t.py b/tests/t.py
+++ b/tests/t.py
+test line
"""
REFERENCE = """diff --git a/src/a.py b/src/a.py
--- a/src/a.py
+++ b/src/a.py
-old
+  new
diff --git a/src/b.py b/src/b.py
+other
"""


def is_test(path):
    return path.startswith("tests/")


class Diff(unittest.TestCase):
    def test_parse(self):
        files = diffscore.parse("+orphan\n" + AGENT)
        self.assertEqual(set(files), {"src/a.py", "tests/t.py"})
        self.assertEqual(files["src/a.py"], {"-old": 1, "+new": 1, "+extra": 1})

    def test_score(self):
        found = diffscore.score(AGENT, REFERENCE, is_test)
        self.assertEqual(found["files_jaccard"], 0.5)
        self.assertAlmostEqual(found["line_precision"], 2 / 3)
        self.assertAlmostEqual(found["line_recall"], 2 / 3)
        self.assertAlmostEqual(found["line_f1"], 2 / 3)
        self.assertEqual(found["agent_files"], ["src/a.py"])
        self.assertEqual(found["agent_lines"], 3)
        self.assertEqual(found["test_files_touched"], ["tests/t.py"])

    def test_empty_agent(self):
        found = diffscore.score("", REFERENCE, is_test)
        self.assertIsNone(found["line_precision"])
        self.assertEqual(found["line_recall"], 0.0)
        self.assertEqual(found["line_f1"], 0.0)
        self.assertEqual(found["files_jaccard"], 0.0)

    def test_both_empty(self):
        found = diffscore.score("", "", is_test)
        self.assertEqual((found["files_jaccard"], found["line_f1"]), (0.0, 0.0))


class Stats(unittest.TestCase):
    def test_log_ratios(self):
        self.assertEqual(stats.log_ratios([(0, 0)]), [0.0])
        self.assertAlmostEqual(stats.log_ratios([(9, 99)])[0], math.log(0.1))

    def test_bootstrap_constant(self):
        self.assertEqual(stats.bootstrap_median([0.5] * 4, resamples=50), (0.5, 0.5))

    def test_bootstrap_bounds(self):
        low, high = stats.bootstrap_median([float(v) for v in range(21)], resamples=2000)
        # seed 14: the 2.5th and 97.5th percentiles, not the extremes (3 and 17)
        self.assertEqual((low, high), (6.0, 14.0))

    def test_compare(self):
        self.assertIsNone(stats.compare([]))
        found = stats.compare([(1, 3), (3, 7), (7, 15)])
        self.assertEqual(found["pairs"], 3)
        self.assertEqual((found["median_on"], found["median_off"]), (3, 7))
        self.assertAlmostEqual(found["median_ratio"], 0.5)
        self.assertLessEqual(found["ratio_low"], found["median_ratio"])
        self.assertGreaterEqual(found["ratio_high"], found["median_ratio"])


def score(task, arm, read_tokens=100, cost=0.5, tests=True):
    return {
        "task": task, "arm": arm,
        "outcomes": {"read_tokens_before_first_edit": read_tokens, "turns_before_first_edit": 3, "rereads": 0,
                     "codeglance_calls": 0, "refused_reads": 0, "spirals": {"repeat": 0, "dead_ends": 1, "adrift": 2}},
        "cost": {"total_cost_usd": cost, "num_turns": 9, "duration_ms": 61_000, "output_tokens": 1234},
        "diff": {"line_f1": 0.5, "files_jaccard": 1.0},
        "tests": {"passed": tests},
        "isolation_problems": [],
    }


class Report(unittest.TestCase):
    def test_pairs(self):
        scores = [score("a", "on", 10), score("a", "off", 30), score("b", "on"), score("c", "off"),
                  score("d", "on", None), score("d", "off", 5)]
        measure = report.MEASURES["read tokens before 1st edit"]
        self.assertEqual(report.pairs(scores, measure), [(10.0, 30.0)])

    def test_cells(self):
        self.assertEqual(report._cell(None), "-")
        self.assertEqual(report._cell(0.12345), "0.123")
        self.assertEqual(report._cell(12345.6), "12,346")
        self.assertEqual(report._cell(True), "True")

    def test_row(self):
        row = report.row(score("a", "on"))
        self.assertIn("| a | on | 0.500 | 9 | 61 | 1234 | 100 |", row)
        self.assertIn("| 0/1/2 | True |", row)
        no_tests = score("a", "on")
        del no_tests["tests"]
        no_tests["cost"]["duration_ms"] = None
        cells = [cell.strip() for cell in report.row(no_tests).split("|")[1:-1]]
        self.assertEqual((cells[4], cells[12]), ("0", "-"))

    def test_render(self):
        text = report.render([score("a", "on", 10), score("a", "off", 30)])
        self.assertIn("| read tokens before 1st edit | 1 | 10 | 30 | 0.35 |", text)
        self.assertIn("| re-reads | 1 |", text)
        self.assertIn("| cost USD | 1 |", text)
        self.assertIn("| read tokens before 1st edit | 0 | - |", report.render([score("a", "on")]))


if __name__ == "__main__":
    unittest.main()
