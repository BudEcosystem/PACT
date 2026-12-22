"""Whether a figure measured at one statistic keeps a promise held at another.

A speed is recorded for a share of requests: `p50` is the typical one, `p95` all
but the slowest one in twenty. A figure keeps a promise only when it holds for at
least the share the promise is made over, so a `p50` never keeps a `p95` promise
however fast it is. A figure that states no statistic, or is a `mean` or a `max`,
keeps none; and no percentile figure keeps a promise made over the mean or the
worst case. The rule and its sentences are `Coverage`'s in
`crates/pact-loader/src/serving/exposure.rs`, and `tests/conformance/statistics.json`
with the `speeds:` of `spec/accept-when.yaml` holds the three ports to them.
"""

from __future__ import annotations

import re
from dataclasses import dataclass

from ..machine import SPACE

#: What an agent's latency lines are held at when `limits.measured-at:` is not written.
PROMISED_WHEN_UNSAID = "p95"

#: `[0-9]` and not `\d`, which takes any script's digits; the sign is what Rust's
#: own reader of a whole number allows.
_PERCENTILE = re.compile(r"p\+?([0-9]+)")


@dataclass(frozen=True)
class Held:
    """Whether the figure keeps the promise, in which of four ways, and in words."""

    holds: bool
    #: `covers`, `below`, `unstated` or `not-a-percentile`.
    coverage: str
    says: str


def quantile(word: str) -> "int | None":
    """The share of requests a statistic word names: `p95` is 95. `None` for a word
    that is no percentile (`mean`, `max`)."""
    read = _PERCENTILE.fullmatch(word.strip(SPACE))
    share = int(read.group(1)) if read else 0
    return share if 1 <= share <= 99 else None


def held(measured: "str | None", promised: str) -> Held:
    """Whether a figure held at `measured` (`None` or blank when it does not say)
    keeps a promise held at `promised`."""
    stated = measured if measured and measured.strip(SPACE) else None
    wanted = quantile(promised)
    if wanted is None:
        over = (
            "mean, which is the typical value and never the worst case"
            if promised.strip(SPACE) == "mean" else "worst case"
        )
        return Held(False, "not-a-percentile", (
            f"measured at {stated or 'no stated statistic'}, promised at {promised}: "
            f"no percentile figure keeps a promise over the {over}"
        ))
    if stated is None:
        return Held(False, "unstated", (
            f"promised at {promised}, and the measurement says nowhere which share of "
            f"requests its figures hold for (`statistic:`)"
        ))
    have = quantile(stated)
    if have is not None and have >= wanted:
        return Held(True, "covers", (
            f"measured at {stated}, promised at {promised}: the figure holds for at "
            f"least the share promised"
        ))
    return Held(False, "below", (
        f"measured at {stated}, promised at {promised}: a figure that holds for fewer "
        f"requests than promised says nothing of the slowest ones the promise covers"
    ))


def speed(written: str, statistic: str, measured_at: str) -> "tuple[bool, str]":
    """Whether a row's recorded speed may be read by the line `written`, and why not.

    Asked only once the figure itself is inside the line: a figure that misses
    the bar is refused for that, whatever share of requests it holds for.
    `statistic` is the row's `speed.statistic` (`""` when it states none) and
    `measured_at` what the agent's limits are held at.
    """
    kept = held(statistic, measured_at)
    return (True, "") if kept.holds else (False, f"cannot be shown to keep `{written}` — {kept.says}")


def rank(first_words_ms: "float | None", statistic: str, measured_at: str) -> tuple[int, float]:
    """Where a row's speed puts it under `prefer: fastest`; lower is offered first.

    Figures that keep the promised statistic come first, the soonest first; then
    figures that do not; then rows with none. A preference removes nothing.
    """
    if first_words_ms is None:
        return (2, 0.0)
    return (0 if held(statistic, measured_at).holds else 1, first_words_ms)
