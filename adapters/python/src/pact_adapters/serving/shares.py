"""Whether pools that share a device fit on it together.

`spec/serving-fit.yaml` `shares:`. `faults` are in the order the checker finds them.

A decider takes one case and answers one JSON object. A number in a case may
arrive as a number or as its text, and both mean the same; an answer's numbers
are numbers, a yes or no is a boolean, and something unknown is `None`.
"""

from __future__ import annotations

from collections.abc import Iterable, Mapping
from dataclasses import dataclass
from typing import Any

from .amounts import nearest, number_of, plain, text_of, words_of

#: What a sum of shares may miss by and still be the whole device: 0.2, 0.4, 0.3 and 0.1
#: are all of it, and doubles add them up to a little more.
_CLOSE = 1e-9


@dataclass(frozen=True)
class _Sharer:
    name: str
    #: How it shares its devices; `""` when it does not say, which is `exclusive`.
    sharing: str
    share: float
    others: tuple[str, ...]

    @property
    def alone(self) -> bool:
        return self.sharing in ("", "exclusive")


def _shown(share: float) -> str:
    """To three places, as the checker prints one."""
    return plain(nearest(share * 1000) / 1000)


def _listed(names: Iterable[str]) -> str:
    """`'a'`, `'a' and 'b'`, `'a', 'b' and 'c'`."""
    quoted = [f"'{n}'" for n in names]
    return " and ".join([", ".join(quoted[:-1]), quoted[-1]] if quoted[1:] else quoted)


def _own_fault(pool: _Sharer, allowed: list[str]) -> "tuple[str, str] | None":
    """What is wrong with one pool's lines, whoever it shares with."""
    if pool.sharing and pool.sharing not in allowed:
        return "not-allowed", (
            f"Pool '{pool.name}' shares its devices by '{pool.sharing}', and cluster 'site-a' "
            f"lets a device be shared only by {_listed(allowed)}."
        )
    if not 0 < pool.share <= 1 + _CLOSE:
        return "not-a-fraction", (
            f"Pool '{pool.name}' takes {_shown(pool.share)} of a device, and a share is more than "
            "nothing and at most the whole device."
        )
    if pool.share < 1 - _CLOSE and pool.alone:
        return "share-of-an-exclusive-device", (
            f"Pool '{pool.name}' takes {_shown(pool.share)} of a device, and shares its devices with "
            "nothing (`sharing: exclusive`), so the rest of the device sits idle."
        )
    return None


def _joined(pools: list[_Sharer]) -> list[list[_Sharer]]:
    """The pools that sit on one device: those that name each other, directly or through
    a third. In the checker's order, which is that of the pool each group was last
    joined to."""
    places = {pool.name: i for i, pool in enumerate(pools)}
    group = list(range(len(pools)))
    for i, pool in enumerate(pools):
        for other in pool.others:
            if other in places:
                old, new = group[i], group[places[other]]
                group = [new if g == old else g for g in group]
    return [[p for i, p in enumerate(pools) if group[i] == g] for g in sorted(set(group))]


def _group_fault(members: list[_Sharer]) -> "tuple[str, str] | None":
    """What is wrong with the pools of one device together."""
    alone = next((pool for pool in members if pool.alone), None)
    if alone is not None:
        return "shared-yet-exclusive", (
            f"Pool '{alone.name}' shares its devices with {_listed(p.name for p in members if p != alone)}, "
            "and says it shares them with nothing (`sharing: exclusive`)."
        )
    taken = 0.0
    for pool in members:
        taken += pool.share
    if taken > 1 + _CLOSE:
        return "over", (
            f"Pools {_listed(p.name for p in members)} share their devices and take "
            f"{' + '.join(_shown(p.share) for p in members)} = {_shown(taken)} of each, which is more "
            "than all of it."
        )
    return None


def decide_share(case: Mapping[str, Any]) -> dict[str, Any]:
    """A row of `shares:` without its expectations → `{faults, fits, says}`. `says` is the
    first fault's sentence, and `None` where there is none. A case names no cluster, so
    its sentence calls it `site-a`, as the table's rows do."""
    allowed = words_of(case.get("cluster")) or ["exclusive"]
    pools = []
    for name, lines in case["pools"].items():
        share = number_of((lines or {}).get("share", 1))
        pools.append(_Sharer(
            name=name,
            sharing=text_of((lines or {}).get("sharing") or ""),
            share=1.0 if share is None else share,
            others=tuple(words_of((lines or {}).get("with"))),
        ))
    faults = {pool.name: fault for pool in pools if (fault := _own_fault(pool, allowed))}
    found = list(faults.values())
    for members in _joined(pools):
        # A pool already at fault says nothing about what the others may take.
        if len(members) > 1 and not any(pool.name in faults for pool in members):
            fault = _group_fault(members)
            if fault:
                found.append(fault)
    return {"faults": [word for word, _ in found], "fits": not found, "says": found[0][1] if found else None}
