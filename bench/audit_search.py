"""Summarize paired codeglance eval --audit reports without printing queries."""

import argparse
import json
import math
from pathlib import Path


def paired_p(wins, losses):
    """Exact two-sided McNemar test of a change in first-place hits."""
    n = wins + losses
    tail = sum(math.comb(n, k) for k in range(min(wins, losses) + 1))
    return min(1.0, 2 * tail / (1 << n))


def summarize(rows):
    if not rows or len({row["k"] for row in rows}) != 1:
        raise ValueError("expected a nonempty audit at a single depth")

    def metrics(key):
        ranks = [row[key] for row in rows if row[key] is not None]
        return dict(first=ranks.count(1), in_ten=len(ranks),
                    mrr=round(sum(1 / r for r in ranks) / len(rows), 4))

    def latency(key):
        times = sorted(row[key] for row in rows)
        return {f"p{p}": times[math.ceil(len(times) * p / 100) - 1] for p in (50, 95)}

    wins = sum(r["before"] != 1 and r["after"] == 1 for r in rows)
    losses = sum(r["before"] == 1 and r["after"] != 1 for r in rows)
    ranks = [r["rank20"] for r in rows]
    return dict(
        n=len(rows), k=rows[0]["k"], before=metrics("before"), after=metrics("after"),
        wins=wins, losses=losses, paired_p=paired_p(wins, losses),
        ranks_2_10=sum(r is not None and 2 <= r <= 10 for r in ranks),
        ranks_11_20=sum(r is not None and r > 10 for r in ranks),
        outside_20=ranks.count(None), recall20=1 - ranks.count(None) / len(rows),
        multiple_labels=sum(row["multiple_labels"] for row in rows),
        overlapping_hits=sum(sum(c["covers"] for c in row["candidates"]) > 1 for row in rows),
        search_us=latency("search_us"), rerank_us=latency("rerank_us"),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reports", nargs="+", type=Path)
    for path in parser.parse_args().reports:
        print(path, json.dumps(summarize(json.loads(path.read_text(encoding="utf-8")))))
