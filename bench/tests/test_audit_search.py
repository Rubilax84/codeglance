import unittest

from audit_search import paired_p, summarize


class Audit(unittest.TestCase):
    def test_buckets_and_paired_changes(self):
        def row(rank, after):
            return dict(k=20, rank20=rank, before=rank if rank and rank <= 10 else None,
                        after=after, search_us=8, rerank_us=2, multiple_labels=False,
                        candidates=[dict(covers=True), dict(covers=True)])

        result = summarize([row(1, 2), row(10, 1), row(20, 10), row(None, None)])
        self.assertEqual(result["ranks_2_10"], 1)
        self.assertEqual(result["ranks_11_20"], 1)
        self.assertEqual(result["outside_20"], 1)
        self.assertEqual(result["recall20"], 0.75)
        self.assertEqual(result["before"]["in_ten"], 2)
        self.assertEqual(result["after"]["in_ten"], 3)
        self.assertEqual((result["wins"], result["losses"]), (1, 1))
        self.assertEqual(result["overlapping_hits"], 4)
        self.assertEqual(result["rerank_us"]["p95"], 2)

    def test_exact_p_and_empty_input(self):
        self.assertEqual(paired_p(0, 0), 1.0)
        self.assertEqual(paired_p(6, 0), 0.03125)
        with self.assertRaises(ValueError):
            summarize([])
