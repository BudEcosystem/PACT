"""Whether replica bounds and ratios can all hold at once, and what they narrow to.

`spec/serving-fit.yaml` `replicas:`. Ratios are decided exactly, never in floating
point: the checker solves on whole proportions, and so does every port.

A decider takes one case and answers one JSON object. A number in a case may
arrive as a number or as its text, and both mean the same; an answer's numbers
are numbers, a yes or no is a boolean, and something unknown is `None`.
"""

from __future__ import annotations

import itertools
import math
from collections.abc import Mapping
from dataclasses import dataclass
from fractions import Fraction
from typing import Any

from .amounts import proportion_of, text_of

#: A count past which a least count is taken to grow without end. It is above every
#: count an author can write, so a written bound is never mistaken for one.
_ENDLESS = 2**63

#: The largest count the checker holds; a cap past it is this one.
_MOST = 2**64 - 1

#: How many times the walk goes over the ratios before it says the bounds do not
#: settle. The checker and every port have the same number, so all say the same.
_PASSES = 10_000

_DEVICES = "devices-at-most"


@dataclass(frozen=True)
class _Ratio:
    of: str
    to: str
    at_least: "Fraction | None"
    at_most: "Fraction | None"


class _Conflict(Exception):
    """Bounds that no whole numbers meet, each as a row of the table spells it."""

    def __init__(self, bounds: frozenset[str]) -> None:
        super().__init__(bounds)
        self.bounds = bounds


class _Bounds:
    """Every pool's least and most count, each with the written bounds that made it.

    A step only raises a least count or lowers a most count, and what each carries is what
    a conflict names. Two ratios nearly each other's opposite raise the counts by one a
    pass, so the walk is held to `_PASSES`: past it, the bounds still moving are a conflict.
    """

    def __init__(self, pools: Mapping[str, Mapping[str, Any]]) -> None:
        self.least: dict[str, tuple[int, frozenset[str]]] = {}
        self.most: "dict[str, tuple[int | None, frozenset[str]]]" = {}
        self.changed = False
        for pool, lines in pools.items():
            if text_of(lines.get("unlisted", "no")) == "yes":
                one = frozenset({f"{pool}.one"})
                self.least[pool], self.most[pool] = (1, one), (1, one)
                continue
            # A least count left out is one, and is named as if written.
            self.least[pool] = (_count(lines.get("at-least"), 1), frozenset({f"{pool}.at-least"}))
            most = _count(lines.get("at-most"), None)
            self.most[pool] = (most, frozenset() if most is None else frozenset({f"{pool}.at-most"}))

    def raise_to(self, pool: str, to: int, why: frozenset[str]) -> None:
        if to > self.least[pool][0]:
            self.least[pool], self.changed = (min(to, _ENDLESS), why), True

    def lower_to(self, pool: str, to: int, why: frozenset[str]) -> None:
        most = self.most[pool][0]
        if most is None or to < most:
            self.most[pool], self.changed = (min(to, _MOST), why), True

    def meet(self) -> None:
        """Raise the first conflict, by pool name."""
        for pool in sorted(self.least):
            (least, why), (most, why_most) = self.least[pool], self.most[pool]
            if most is not None and least > most:
                raise _Conflict(why | why_most)
            if least >= _ENDLESS:
                raise _Conflict(why)

    def counts(self) -> dict[str, tuple[int, "int | None"]]:
        return {pool: (self.least[pool][0], self.most[pool][0]) for pool in self.least}

    def unsettled(self, was: Mapping[str, tuple[int, "int | None"]]) -> _Conflict:
        """The bounds of every pool that moved since `was`."""
        moved = [pool for pool, count in self.counts().items() if count != was[pool]]
        return _Conflict(frozenset().union(*(self.least[p][1] | self.most[p][1] for p in moved)))

    def hold_ratio(self, i: int, ratio: _Ratio) -> None:
        if ratio.of not in self.least or ratio.to not in self.least:
            return
        least_of, why_least_of = self.least[ratio.of]
        least_to, why_least_to = self.least[ratio.to]
        most_of, why_most_of = self.most[ratio.of]
        most_to, why_most_to = self.most[ratio.to]
        if ratio.at_least is not None:  # of ≥ at-least × to
            here = {f"ratio.{i}.at-least"}
            self.raise_to(ratio.of, math.ceil(ratio.at_least * least_to), why_least_to | here)
            if most_of is not None and ratio.at_least:
                self.lower_to(ratio.to, math.floor(most_of / ratio.at_least), why_most_of | here)
        if ratio.at_most is not None:  # of ≤ at-most × to
            here = {f"ratio.{i}.at-most"}
            if most_to is not None:
                self.lower_to(ratio.of, math.floor(ratio.at_most * most_to), why_most_to | here)
            if ratio.at_most:
                self.raise_to(ratio.to, math.ceil(least_of / ratio.at_most), why_least_of | here)
            else:
                self.lower_to(ratio.of, 0, frozenset(here))

    def hold_devices(self, ceiling: int, each: Mapping[str, Fraction]) -> None:
        """No more members than the deployment's devices hold, the others at their least."""
        taken = sum((each[p] * self.least[p][0] for p in each), Fraction(0))

        def why(without: "str | None") -> frozenset[str]:
            counted = [p for p in each if p != without and each[p] and self.least[p][0]]
            return frozenset({_DEVICES}).union(*(self.least[p][1] for p in counted))

        if taken > ceiling:
            raise _Conflict(why(None))
        for pool, devices in each.items():
            if devices:
                rest = taken - devices * self.least[pool][0]
                self.lower_to(pool, math.floor((ceiling - rest) / devices), why(pool))


def _count(written: Any, unsaid: "int | None") -> "int | None":
    return unsaid if written is None else max(int(text_of(written)), 0)


def _proportion(written: Any) -> Fraction:
    return proportion_of(float(text_of(written)))


def _in_order(bounds: frozenset[str], pools: Mapping[str, Any], ratios: int) -> list[str]:
    """Pool by pool in the order of their names, then the ratios, then the devices."""
    order = [f"{p}.{b}" for p in sorted(pools) for b in ("at-least", "at-most", "one")]
    order += [f"ratio.{i}.{b}" for i in range(ratios) for b in ("at-least", "at-most")]
    return [b for b in [*order, _DEVICES] if b in bounds]


def decide_replicas(case: Mapping[str, Any]) -> dict[str, Any]:
    """A row of `replicas:` without its expectations → `{holds, narrows-to, conflict}`.

    `narrows-to` gives every pool's `[least, most]`, `None` for a most nothing bounds;
    `conflict` names the bounds that meet, pool by pool in the order of their names, then
    the ratios, then the devices. The one that does not apply is `None`.
    """
    pools = {pool: lines or {} for pool, lines in case["pools"].items()}
    ratios = [
        _Ratio(r["of"], r["to"], *(None if r.get(b) is None else _proportion(r[b]) for b in ("at-least", "at-most")))
        for r in case.get("ratio") or []
    ]
    each = {pool: _proportion(lines.get("devices", 1)) for pool, lines in pools.items()}
    ceiling = _count(case.get(_DEVICES), None)
    bounds = _Bounds(pools)
    try:
        bounds.meet()
        for passes in itertools.count(1):
            was = bounds.counts() if passes == _PASSES else None
            bounds.changed = False
            for i, ratio in enumerate(ratios):
                bounds.hold_ratio(i, ratio)
            if ceiling is not None:
                bounds.hold_devices(ceiling, each)
            bounds.meet()
            if not bounds.changed:
                break
            if was is not None:
                raise bounds.unsettled(was)
    except _Conflict as met:
        return {"holds": False, "narrows-to": None, "conflict": _in_order(met.bounds, pools, len(ratios))}
    narrowed = {pool: [bounds.least[pool][0], bounds.most[pool][0]] for pool in pools}
    return {"holds": True, "narrows-to": narrowed, "conflict": None}
