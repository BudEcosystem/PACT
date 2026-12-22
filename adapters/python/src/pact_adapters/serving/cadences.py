"""Whether a hand-off may cross two pools, by how often each side hands on.

`spec/serving-fit.yaml` `cadences:`, against the schema's own order
(`tables.cadence_order`), coarsest first.

A decider takes one case and answers one JSON object. A number in a case may
arrive as a number or as its text, and both mean the same; an answer's numbers
are numbers, a yes or no is a boolean, and something unknown is `None`.
"""

from __future__ import annotations

from collections.abc import Mapping
from typing import Any


def decide_cadence(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{from, to, order}` → `{crosses, coarser}`: the step is crossed as often as the
    coarser of the two, and what is handed on finer than a `chunk` stays in one unit.
    A side left out hands on once a `request`; a word the order does not have decides
    nothing."""
    order = list(case["order"])
    sides = [case.get(side) or "request" for side in ("from", "to")]
    if any(side not in order for side in sides):
        return {"crosses": None, "coarser": None}
    at = min(order.index(side) for side in sides)
    return {"crosses": at <= order.index("chunk"), "coarser": order[at]}
