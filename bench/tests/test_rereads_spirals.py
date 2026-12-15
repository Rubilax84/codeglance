import unittest

from cgbench import rereads, spirals
from cgbench.classify import WHOLE, Span
from cgbench.spirals import Step


class Covered(unittest.TestCase):
    def test_union(self):
        self.assertTrue(rereads.covered([(1, 5), (6, 10)], 2, 9))
        self.assertTrue(rereads.covered([(6, 10), (1, 5)], 1, 10))
        self.assertFalse(rereads.covered([(1, 5), (7, 10)], 1, 10))
        self.assertFalse(rereads.covered([(3, 9)], 1, 4))
        self.assertFalse(rereads.covered([(5, 10)], 4, 10))
        self.assertFalse(rereads.covered([(1, 5)], 1, 6))
        self.assertTrue(rereads.covered([(1, 3), (2, 8)], 4, 8))

    def test_absolute(self):
        self.assertEqual(rereads.absolute("a/../b.py", "/r"), "/r/b.py")
        self.assertEqual(rereads.absolute("/x/y.py", "/r"), "/x/y.py")


class Log(unittest.TestCase):
    def setUp(self):
        self.log = rereads.ReadLog("/r", lambda path: {"/r/a.py": 100}.get(path))

    def test_first_read_is_new(self):
        self.assertFalse(self.log.add(Span("a.py", 1, 50)))

    def test_inside_is_again(self):
        self.log.add(Span("a.py", 1, 50))
        self.assertTrue(self.log.add(Span("/r/a.py", 10, 20)))

    def test_whole_clamped_to_length(self):
        self.log.add(Span("a.py", 1, 2000))
        self.assertTrue(self.log.add(Span("a.py", 1, WHOLE)))

    def test_past_the_end_is_again(self):
        self.log.add(Span("a.py", 1, WHOLE))
        self.assertTrue(self.log.add(Span("a.py", 150, 160)))

    def test_unknown_length_unclamped(self):
        self.log.add(Span("b.py", 1, 2000))
        self.assertFalse(self.log.add(Span("b.py", 1, WHOLE)))

    def test_new_lines_are_new(self):
        self.log.add(Span("a.py", 1, 10))
        self.assertFalse(self.log.add(Span("a.py", 5, 20)))


class Spirals(unittest.TestCase):
    def test_nothing(self):
        self.assertEqual(spirals.count([]), {"repeat": 0, "dead_ends": 0, "adrift": 0})

    def test_repeat_fires_and_clears(self):
        steps = [Step("read", repeat=True), Step("read"), Step("read", repeat=True), Step("read", repeat=True)]
        self.assertEqual(spirals.count(steps)["repeat"], 1)
        self.assertEqual(spirals.count(steps + [Step("read", repeat=True)])["repeat"], 2)

    def test_repeat_out_of_window(self):
        steps = [Step("read", repeat=True)] + [Step("check")] * 5 + [Step("read", repeat=True)]
        self.assertEqual(spirals.count(steps)["repeat"], 0)

    def test_dead_ends_only_searches(self):
        dead = Step("search", dead_end=True)
        self.assertEqual(spirals.count([dead, dead])["dead_ends"], 0)
        self.assertEqual(spirals.count([dead, Step("read", dead_end=True), dead])["dead_ends"], 0)
        self.assertEqual(spirals.count([dead, Step("read", dead_end=True), dead, dead])["dead_ends"], 1)
        self.assertEqual(spirals.count([dead, Step("search"), dead, Step("search"), dead])["dead_ends"], 1)

    def test_adrift_reset_by_follow_or_check(self):
        self.assertEqual(spirals.count([Step("read")] * 5)["adrift"], 1)
        self.assertEqual(spirals.count([Step("read")] * 10)["adrift"], 2)
        self.assertEqual(spirals.count([Step("read")] * 4 + [Step("read", follows=True)] + [Step("read")] * 4)["adrift"], 0)
        self.assertEqual(spirals.count([Step("read")] * 4 + [Step("check")] + [Step("read")] * 4)["adrift"], 0)
        # an edit is progress: a burst of edits, or reads broken by one, is not drift
        self.assertEqual(spirals.count([Step("edit")] * 7)["adrift"], 0)
        self.assertEqual(spirals.count([Step("read")] * 4 + [Step("edit")] + [Step("read")] * 4)["adrift"], 0)


if __name__ == "__main__":
    unittest.main()
