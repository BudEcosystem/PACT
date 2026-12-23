"""Whether a parallel layout fills the devices of its unit.

`spec/serving-fit.yaml` `layouts:`. `says` and `fix` are the checker's own words.

A decider takes one case and answers one JSON object. A number in a case may
arrive as a number or as its text, and both mean the same; an answer's numbers
are numbers, a yes or no is a boolean, and something unknown is `None`.
"""

from __future__ import annotations

import math
from collections.abc import Mapping
from typing import Any

from .amounts import text_of, words_of
from .curve import whole_of

#: The largest count the schema reads: a whole number of at most fifteen digits.
_COUNTABLE = 10**15 - 1


def _relations(written: "Mapping[str, Any] | None") -> dict[str, tuple[str, str]]:
    """How each axis that adds no devices takes its own: `within` or on the `same-ranks-as`
    another. An axis that is not here, or names no other, multiplies."""
    return {
        axis: (text_of(token["occupies"]), text_of(token["of"]))
        for axis, token in (written or {}).items()
        if token.get("of") is not None and token.get("occupies") in ("within", "same-ranks-as")
    }


def _takes_its_own(axis: str, sizes: Mapping[str, int], relations: Mapping[str, tuple[str, str]]) -> bool:
    """Whether an axis takes devices of its own. It follows the axis it shares with until
    one multiplies; a loop of relations multiplies, so no devices vanish in it."""
    seen, at = set(), axis
    while at not in seen:
        seen.add(at)
        other = relations.get(at, ("", ""))[1]
        if other not in sizes or other == at:
            return at == axis
        at = other
    return True


def _faults(
    sizes: Mapping[str, int], sharing: Mapping[str, tuple[str, str]], fills: int, nesting: list[str]
) -> list[str]:
    """What is wrong besides the count, in the order the checker finds it."""
    faults = []
    for axis, (how, other) in sharing.items():
        size = sizes[axis]
        if how == "within" and sizes[other] % size:
            faults.append("does-not-divide")
        if how == "same-ranks-as" and size > fills:
            faults.append("more-ranks-than-the-layout")
    faults += ["nesting-names-nothing" for axis in nesting if axis not in sizes]
    for axis, (how, other) in sharing.items():
        if how == "within" and axis in nesting and other in nesting:
            if nesting.index(axis) < nesting.index(other):
                faults.append("nested-outside")
    return faults


def _says(sharing: Mapping[str, tuple[str, str]], fills: int, pods: int, per_pod: int) -> str:
    how = "; ".join(
        f"'{axis}' splits within '{other}'" if word == "within"
        else f"'{axis}' uses the same devices as '{other}'"
        for axis, (word, other) in sharing.items()
    )
    devices = pods * per_pod
    unit = f"{devices} device{'' if devices == 1 else 's'}"
    if pods > 1:
        unit = f"{pods} × {per_pod} = {devices} devices"
    return f"'parallel' multiplies to {fills}{f' ({how})' if how else ''}, and this unit has {unit}."


def _fix(sizes: Mapping[str, int], own: list[str], fills: int, pods: int, per_pod: int) -> str:
    """What to type to make the count and the unit agree."""
    devices = pods * per_pod
    formula = " × ".join(own) or "the sizes of its ways of splitting"
    write = ""
    if own:
        others = fills // sizes[own[-1]]
        if others and devices % others == 0:
            write = f"`{own[-1]}: {devices // others}`"
    if not write and pods and fills % pods == 0:
        write = f"`devices-per-pod: {fills // pods}`"
    return f"Make 'devices-per-pod' × 'pods' equal {formula}{f' — here, write {write}' if write else ''}."


def decide_layout(case: Mapping[str, Any]) -> dict[str, Any]:
    """A row of `layouts:` without its expectations → `{fills, faults, fits, says, fix}`.

    `says` states the count whether or not it is the unit's; `fix` is there only when it
    is not. A layout or a unit past counting fills `None` and never fits. An axis that is
    not split at least one way is one the schema refuses, so it is not part of the count.
    """
    sizes = {axis: size for axis, n in case["parallel"].items() if (size := whole_of(n))}
    relations = _relations(case.get("relations"))
    pods, per_pod = (int(text_of(case.get(key, 1))) for key in ("pods", "devices-per-pod"))
    own = [axis for axis in sizes if _takes_its_own(axis, sizes, relations)]
    sharing = {axis: relations[axis] for axis in sizes if axis not in own}
    fills = math.prod(sizes[axis] for axis in own)
    faults = _faults(sizes, sharing, fills, words_of(case.get("nesting")))
    if max(fills, pods * per_pod) > _COUNTABLE:
        what = "'devices-per-pod' × 'pods'" if pods * per_pod > _COUNTABLE else "'parallel'"
        return {
            "fills": None, "faults": faults, "fits": False,
            "says": f"{what} multiplies to more devices than can be counted (more than {_COUNTABLE}), "
                    "so no layout can be held to this unit.",
            "fix": "Write the unit's real size: 'devices-per-pod' × 'pods' is the devices one member "
                   "holds, and 'parallel' multiplies to the same number.",
        }
    filled = fills == pods * per_pod
    return {
        "fills": fills,
        "faults": faults,
        "fits": filled and not faults,
        "says": _says(sharing, fills, pods, per_pod),
        "fix": None if filled else _fix(sizes, own, fills, pods, per_pod),
    }
