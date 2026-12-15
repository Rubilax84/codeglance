"""Paired comparison of the arms: medians, and a bootstrap interval on log tokens."""

from __future__ import annotations

import math
import random
import statistics

RESAMPLES = 10_000
SEED = 14
LEVEL = 0.95


def log_ratios(pairs: list[tuple[float, float]]) -> list[float]:
    """log((on+1)/(off+1)) per task: below 0 the on arm brought in less."""
    return [math.log(on + 1) - math.log(off + 1) for on, off in pairs]


def bootstrap_median(values: list[float], resamples: int = RESAMPLES, seed: int = SEED) -> tuple[float, float]:
    """A percentile interval for the median, the tasks resampled with replacement."""
    rng = random.Random(seed)
    medians = sorted(
        statistics.median(rng.choices(values, k=len(values))) for _ in range(resamples)
    )
    tail = (1 - LEVEL) / 2
    return medians[int(tail * resamples)], medians[min(resamples - 1, int((1 - tail) * resamples))]


def compare(pairs: list[tuple[float, float]]) -> dict | None:
    """The median on/off ratio of a measure and its interval; None without a pair."""
    if not pairs:
        return None
    ratios = log_ratios(pairs)
    low, high = bootstrap_median(ratios)
    return {
        "pairs": len(pairs),
        "median_on": statistics.median(on for on, _ in pairs),
        "median_off": statistics.median(off for _, off in pairs),
        "median_ratio": math.exp(statistics.median(ratios)),
        "ratio_low": math.exp(low),
        "ratio_high": math.exp(high),
    }
