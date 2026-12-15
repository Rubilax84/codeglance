import json
import tempfile
import unittest
from pathlib import Path

from cgbench import batch


class Order(unittest.TestCase):
    def test_both_arms_per_task_in_a_seeded_order(self):
        plan = batch.order(["a", "b", "c", "d", "e", "f"], seed=14)
        self.assertEqual([task for task, _ in plan], ["a", "a", "b", "b", "c", "c", "d", "d", "e", "e", "f", "f"])
        for index in range(0, len(plan), 2):
            self.assertEqual({plan[index][1], plan[index + 1][1]}, {"on", "off"})
        firsts = {plan[index][1] for index in range(0, len(plan), 2)}
        self.assertEqual(firsts, {"on", "off"})  # not always the same arm first
        self.assertEqual(plan, batch.order(["a", "b", "c", "d", "e", "f"], seed=14))
        self.assertNotEqual(plan, batch.order(["a", "b", "c", "d", "e", "f"], seed=15))


class RunAll(unittest.TestCase):
    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory()
        self.root = Path(self.scratch.name)
        self.runs = []
        self.problems = {}  # (task, arm) -> problems of each attempt in turn

    def tearDown(self):
        self.scratch.cleanup()

    def run_one(self, task, arm, out):
        out.mkdir()
        copy = self.root / "ws" / f"x{len(self.runs)}" / "repo"
        copy.mkdir(parents=True)
        self.runs.append((task, arm))
        return {"copy": str(copy)}

    def score_one(self, out):
        task, arm = out.name.rsplit("-", 1)
        problems = self.problems.get((task, arm), [[]])
        found = problems.pop(0) if len(problems) > 1 else problems[0]
        score = {"cost": {"total_cost_usd": 0.1}, "isolation_problems": found}
        (out / "score.json").write_text(json.dumps(score))
        return score

    def run_all(self, plan):
        return batch.run_all(plan, self.root, self.run_one, self.score_one, log=lambda line: None)

    def test_runs_scores_and_drops_the_copy(self):
        scores = self.run_all([("t", "on"), ("t", "off")])
        self.assertEqual(self.runs, [("t", "on"), ("t", "off")])
        self.assertEqual([s["attempts"] for s in scores], [1, 1])
        self.assertEqual(list((self.root / "ws").iterdir()), [])
        self.assertEqual(json.loads((self.root / "t-on" / "score.json").read_text())["attempts"], 1)

    def test_a_problem_is_rerun_once(self):
        self.problems[("t", "on")] = [["leak"], []]
        scores = self.run_all([("t", "on")])
        self.assertEqual(self.runs, [("t", "on")] * 2)
        self.assertEqual(scores[0]["attempts"], 2)
        self.assertTrue((self.root / "t-on.rejected1").is_dir())

    def test_a_second_problem_is_kept_not_rerun_again(self):
        self.problems[("t", "on")] = [["leak"], ["leak"]]
        self.assertEqual(self.run_all([("t", "on")])[0]["isolation_problems"], ["leak"])
        self.run_all([("t", "on")])
        self.assertEqual(len(self.runs), 2)

    def test_resumes(self):
        self.run_all([("t", "on")])
        (self.root / "u-off").mkdir()  # an interrupted run, never scored
        self.run_all([("t", "on"), ("u", "off")])
        self.assertEqual(self.runs, [("t", "on"), ("u", "off")])
        self.assertTrue((self.root / "u-off.rejected1").is_dir())

    def test_set_aside_takes_a_free_name(self):
        for name in ("r", "r.rejected1"):
            (self.root / name).mkdir()
        batch.set_aside(self.root / "r")
        self.assertTrue((self.root / "r.rejected2").is_dir())
        batch.set_aside(self.root / "absent")

    def test_drop_copy_only_under_ws(self):
        other = self.root / "elsewhere" / "x" / "repo"
        other.mkdir(parents=True)
        batch.drop_copy({"copy": str(other)})
        self.assertTrue(other.exists())


if __name__ == "__main__":
    unittest.main()
