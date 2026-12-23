"""The tables a live change, the eval gate and the optimiser IR are read from.

`spec/serving-change.yaml`, `spec/serving-gate.yaml` and `spec/serving-ir.yaml`. A
case carries the whole parsed table as `table`, so each function is the table's
meaning and holds no copy of it.

There are two pattern languages here and they stay two functions. A pattern of a
live change (`_holds`) has `*` for one segment and `**` for any number, and the
first row that holds a path wins. A pattern of the IR (`_begins`) has `*` alone,
and the longest row wins.

A decider takes one case and answers one JSON object. A number in a case may
arrive as a number or as its text, and both mean the same; an answer's numbers
are numbers, a yes or no is a boolean, and something unknown is `None`.
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from typing import Any

from ..limits import seconds
from ..machine import SPACE
from .curve import whole_of

#: The gates a change may need, lightest first, and the one each row's word asks
#: for: a `key` row's own run is the whole of the suites bound now.
_GATES = ("none", "smoke", "full")
_ASKS_FOR = {"none": "none", "smoke": "smoke", "full": "full", "key": "full"}


def _word(row: Mapping[str, Any], key: str) -> "str | None":
    """What a row writes under `key`, or `None` where it writes nothing."""
    written = row.get(key)
    return None if written is None else str(written).strip(SPACE)


def _whole(written: Any) -> int:
    """A whole number written as a number or as its text."""
    count = whole_of(written)
    if count is None:
        raise ValueError(f"`{written}` is not a whole number")
    return count


# --------------------------------------------------------------------------
# A live change: `spec/serving-change.yaml`.


def _holds(pattern: str, path: str, by: str = ".") -> bool:
    """Whether a live-change pattern holds `path`: `*` is one segment, `**` any number of
    them, none included, and a pattern that ends first holds everything below it."""

    def go(p: Sequence[str], s: Sequence[str]) -> bool:
        if not p:
            return True
        if p[0] == "**":
            return any(go(p[1:], s[k:]) for k in range(len(s) + 1))
        return bool(s) and p[0] in ("*", s[0]) and go(p[1:], s[1:])

    return go(
        [x for x in pattern.strip(SPACE).split(by) if x],
        [x for x in path.split(by) if x],
    )


def _any_holds(table: Mapping[str, Any], section: str, path: str, by: str = ".") -> bool:
    return any(_holds(pattern, path, by) for pattern in table.get(section) or ())


def decide_change_class(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{path, bound-at, table}` → `{is}`: the class of a changed field.

    A path of `topology:` is `T` whenever it is bound. Otherwise the first row that
    holds it, by its path or by when it is bound; where none does, `U`: replacing a
    unit is never wrong, only dearer.
    """
    path, bound_at, table = case["path"], case.get("bound-at"), case["table"]
    if _any_holds(table, "topology", path):
        return {"is": "T"}
    for row in table.get("classes") or ():
        pattern, when = _word(row, "path"), _word(row, "bound-at")
        if (pattern is not None and _holds(pattern, path)) or (when is not None and when == bound_at):
            return {"is": _word(row, "class")}
    return {"is": "U"}


def decide_topology(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{path, table}` → `{is}`: whether a change of `path` is a change of topology."""
    return {"is": _any_holds(case["table"], "topology", case["path"])}


def decide_platform_input(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{path, table}` → `{is}`: whether a lock input (`engines/<name>`) is the platform's."""
    return {"is": _any_holds(case["table"], "platform-inputs", case["path"], "/")}


def decide_lock_input(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{path, table}` → `{class, pools}`: what a moved lock input does to what runs.

    The platform's is `P` on the pools whose `engine` it is. Otherwise the first row of
    `lock-inputs:` that holds it; a `no-change:` row has no class and touches `none`. An
    input neither list holds is `P` on `every` pool: never wrong, only dearer.
    """
    path, table = case["path"], case["table"]
    if _any_holds(table, "platform-inputs", path, "/"):
        return {"class": "P", "pools": "engine"}
    for row in table.get("lock-inputs") or ():
        if _holds(row["key"], path, "/"):
            return {"class": _word(row, "class"), "pools": _word(row, "pools") or "none"}
    return {"class": "P", "pools": "every"}


def decide_starts_nothing(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{path, table}` → `{is}`: whether a field bound at start starts no unit, so that a
    change to it, which names no pool, replaces none."""
    return {"is": _any_holds(case["table"], "starts-nothing", case["path"])}


def decide_diffed(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{path, table}` → `{is}`: whether a diff of two revisions compares `path` at all."""
    return {"is": not _any_holds(case["table"], "not-diffed", case["path"])}


def decide_drift_family(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{path, table}` → `{family, default}`: how an out-of-band write is reported and met.

    The first row that holds the path; where none does, what the path means has changed,
    and it is put back."""
    for row in case["table"].get("drift-families") or ():
        if _holds(row["path"], case["path"]):
            return {"family": _word(row, "family"), "default": _word(row, "default")}
    return {"family": "meaning", "default": "revert"}


def decide_writer(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{path, how, table}` → `{is}`: the one writer of a field while it serves.

    `how` is what `decided:` says of the field, when it says. A row with a `how:` holds
    only a field chosen that way, and is written against the field's line in `decided:`.
    Where no row holds the field, the revision writes it."""
    path, how = case["path"], case.get("how")
    for row in case["table"].get("writers") or ():
        only = _word(row, "how")
        if _holds(row["path"], path) if only is None else how == only and _holds(row["path"], f"decided.{path}"):
            return {"is": _word(row, "writer")}
    return {"is": "revision"}


# --------------------------------------------------------------------------
# The eval gate: `spec/serving-gate.yaml`.


def decide_gate_need(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{facts, table}` → `{gate, dark, reasons}`: what a change has to pass.

    The heaviest gate a matched row asks for; dark when a matched row of that weight says
    so; and every matched row as `<when>: <says>`, in the table's order. A fact no row is
    about is refused: passed over, a misspelt one would ask for no gate."""
    rows, facts = case["table"]["triggers"], {str(f).strip(SPACE) for f in case["facts"]}
    if unknown := sorted(facts - {row["when"] for row in rows}):
        raise ValueError(f"`{unknown[0]}` is no fact the gate table has a row for")
    matched = [(row, _ASKS_FOR[row["gate"]]) for row in rows if row["when"] in facts]
    gate = max((asks for _, asks in matched), key=_GATES.index, default="none")
    return {
        "gate": gate,
        "dark": gate != "none" and any(a == gate and r.get("dark") == "yes" for r, a in matched),
        "reasons": [f"{row['when']}: {row['says']}" for row, _ in matched],
    }


def decide_minimum_cases(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{table}` → `{cases}`: the fewest cases a suite needs to vouch for a change, where
    the site names no figure of its own."""
    return {"cases": _whole(case["table"]["minimum-cases"])}


# --------------------------------------------------------------------------
# The optimiser's IR: `spec/serving-ir.yaml`.


def _begins(pattern: Sequence[str], path: Sequence[str]) -> bool:
    """Whether an IR pattern is a prefix of `path`, segment by segment, `*` being any one."""
    return len(pattern) <= len(path) and all(p in ("*", s) for p, s in zip(pattern, path))


def decide_ir_row(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{path, table}` → `{spec}`: the pattern of `spec-to-ir` that reads `path`; the longest
    wins, and between equals the first written. `None` when none does."""
    path = case["path"].split(".")
    specs = [row["spec"].strip(SPACE) for row in case["table"].get("spec-to-ir") or ()]
    # `max` keeps the first of equals.
    return {"spec": max(
        (spec for spec in specs if _begins(spec.split("."), path)),
        key=lambda spec: spec.count("."), default=None,
    )}


def decide_backoff(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{attempts, table}` → `{seconds}`: how long before a refused patch is proposed again:
    `first` × `factor` for each attempt after the first, and never more than `at-most`."""
    attempts, written = _whole(case["attempts"]), case["table"]["backoff"]
    if not 1 <= attempts < 2**32:
        raise ValueError("a patch that was turned down was tried at least once, and fewer than 2^32 times")
    first, at_most = seconds(written["first"]), seconds(written["at-most"])
    if first is None or at_most is None:
        raise ValueError("`backoff:` is written with a length of time that does not read")
    factor, wait, cap = _whole(written["factor"]), int(first), int(at_most)
    # A factor of nothing or one never reaches the cap, so it is not counted out.
    for _ in range(attempts - 1 if factor > 1 else min(attempts - 1, 1)):
        if wait == 0 or wait >= cap:
            break
        wait *= factor
    return {"seconds": min(wait, cap)}


def decide_ceiling(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{word, table}` → `{reads}`: the measured quantity an agent's ceiling word is held on,
    or `None` for a word that is no ceiling."""
    return {"reads": _word(case["table"].get("ceilings") or {}, case["word"])}


def decide_worth_it_over(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{table}` → `{share}`: the least share of the objective a proposal has to improve by,
    where a deployment names none of its own."""
    return {"share": float(case["table"]["worth-it-over-default"])}


def decide_proposal_target(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{level, into, table}` → `{merged-by, auto-accept}`: who merges a proposal at a level
    written into a deployment, a record, a binding or a workspace, and when it may land
    without them (`no`, or `tuned-and-free`).

    The row of that level and that target. Where there is none, the first row of that
    target says whose it is, since what a patch is written into says who owns it, and a
    person always merges it."""
    rows = [r for r in case["table"].get("proposal-targets") or () if case["into"] in r["into"]]
    exact = next((r for r in rows if case["level"] in r["levels"]), None)
    row = exact or (rows[0] if rows else {})
    return {
        "merged-by": _word(row, "merged-by") or "field-owner",
        "auto-accept": (_word(exact, "auto-accept") if exact else None) or "no",
    }
