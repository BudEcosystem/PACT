"""Which device classes have everything a pool asks for.

`spec/serving-fit.yaml` `devices:`. Memory compares as amounts of memory, a number
as a number, and any other fact as it is written.

A decider takes one case and answers one JSON object. A number in a case may
arrive as a number or as its text, and both mean the same; an answer's numbers
are numbers, a yes or no is a boolean, and something unknown is `None`.
"""

from __future__ import annotations

import operator
from collections.abc import Callable, Mapping
from typing import Any

from ..machine import bytes_of
from .amounts import SPACE, number_of, text_of

#: What a class says of itself; any other fact is under its `facts:`.
_OWN = ("memory", "host-memory", "kind", "per-node", "scale-up")
_MEMORY = ("memory", "host-memory")

#: The comparisons, the two-letter ones first, so `>=` is never read as `>`.
_COMPARISONS: dict[str, Callable[[Any, Any], bool]] = {
    ">=": operator.ge, "<=": operator.le, "==": operator.eq, "!=": operator.ne,
    ">": operator.gt, "<": operator.lt, "=": operator.eq,
}


def _ask(fact: str, wanted: str) -> "Callable[[Mapping[str, Any]], bool] | None":
    """One line of `needs:` as a question to a class; `None` when it does not read."""
    sign = next((c for c in _COMPARISONS if wanted.startswith(c)), "")
    text, compare = wanted[len(sign):].strip(SPACE), _COMPARISONS[sign or "="]
    if not text:
        return None
    read: Callable[[str], Any] = bytes_of if fact in _MEMORY else number_of
    want = read(text)
    if want is None:
        if fact in _MEMORY or compare not in (operator.eq, operator.ne):
            return None  # words are matched, never ordered
        want, read = text, str

    def answers(device: Mapping[str, Any]) -> bool:
        written = (device if fact in _OWN else device.get("facts") or {}).get(fact)
        have = None if written is None else read(text_of(written))
        return have is not None and compare(have, want)

    return answers


def decide_device(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{needs, classes}` → `{matches: [class, …]}` in the cluster's order, or
    `{unreadable: true}` for a request that does not read. A class that does not say a
    fact does not have it."""
    asks = [_ask(fact, text_of(wanted)) for fact, wanted in case["needs"].items()]
    if None in asks:
        return {"unreadable": True}
    return {"matches": [name for name, device in case["classes"].items() if all(ask(device or {}) for ask in asks)]}
