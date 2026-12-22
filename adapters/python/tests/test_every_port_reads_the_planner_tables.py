"""The tables of a live change, the eval gate and the optimiser's IR mean one thing.

`spec/serving-change.yaml`, `spec/serving-gate.yaml` and `spec/serving-ir.yaml` say
which class a changed field is in, who writes it, which gate a change runs and which
row of the IR reads a path. Every row of them is asked of both ports here, so a new row
is a new case; `tests/conformance/serving-tables.json` holds what lies on the edges, and
`crates/pact-control/tests/table_cases.rs` and `crates/pact-ir/tests/table_cases.rs`
replay the same file in Rust.

Mutations, each made in one port at a time and measured: `**` read as one segment; the
last row that matches winning instead of the first; the shortest IR pattern winning
instead of the longest, and the last of two equals; `dark` taken from any matched row;
the wait before a retry not capped. Each fails a case or a row below.
"""

from __future__ import annotations

import itertools
import json
import sys
from pathlib import Path
from typing import Any

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

import serving_kit as kit  # noqa: E402
from pact_adapters.serving import tables  # noqa: E402

CASES = kit.cases("serving-tables")
NAMES = sorted({c["decider"] for c in CASES})


# --------------------------------------------------------------------------
# The cases on the edges.


def test_every_decider_of_these_tables_has_a_case() -> None:
    assert NAMES == sorted(kit.FILES["serving-tables"])


@pytest.mark.parametrize("held", CASES, ids=lambda c: f"{c['decider']}: {c['name']}")
def test_this_port_answers_the_case(held: dict[str, Any]) -> None:
    assert kit.decide(held["decider"], held["case"]) == held["expect"]


@pytest.mark.parametrize("name", NAMES)
def test_the_second_port_answers_the_cases(name: str) -> None:
    held = [c for c in CASES if c["decider"] == name]
    answers = kit.typescript(name, [c["case"] for c in held])
    assert {c["name"]: a for c, a in zip(held, answers)} == {c["name"]: c["expect"] for c in held}


# --------------------------------------------------------------------------
# Every row of the tables.


def under(pattern: str) -> str:
    """A path the pattern holds: a name for each `*`, and two for a `**`."""
    return pattern.replace("**", "x.y").replace("*", "x")


def every_row() -> "list[tuple[str, dict[str, Any], dict[str, Any]]]":
    """`(decider, case, answer)` for each row, asked where no row above it answers."""
    asked: list[tuple[str, dict[str, Any], dict[str, Any]]] = []

    def ask(name: str, table: str, case: dict[str, Any], answer: dict[str, Any]) -> None:
        asked.append((name, {**case, "table": table}, answer))

    for row in kit.rows("change", "classes"):
        path = under(row["path"]) if "path" in row else "a-field-no-row-names"
        ask("change-class", "change", {"path": path, "bound-at": row.get("bound-at")}, {"is": row["class"]})
    for pattern in kit.rows("change", "topology"):
        ask("topology", "change", {"path": under(pattern)}, {"is": True})
        ask("change-class", "change", {"path": under(pattern), "bound-at": "live"}, {"is": "T"})
    for pattern in kit.rows("change", "platform-inputs"):
        ask("platform-input", "change", {"path": under(pattern)}, {"is": True})
        ask("lock-input", "change", {"path": under(pattern)}, {"class": "P", "pools": "engine"})
    for row in kit.rows("change", "lock-inputs"):
        ask("lock-input", "change", {"path": under(row["key"])},
            {"class": row.get("class"), "pools": row.get("pools", "none")})
    for pattern in kit.rows("change", "starts-nothing"):
        ask("starts-nothing", "change", {"path": under(pattern)}, {"is": True})
    for pattern in kit.rows("change", "not-diffed"):
        ask("diffed", "change", {"path": under(pattern)}, {"is": False})
    for row in kit.rows("change", "drift-families"):
        ask("drift-family", "change", {"path": under(row["path"])},
            {"family": row["family"], "default": row["default"]})
    for row in kit.rows("change", "writers"):
        path, how = under(row["path"]), row.get("how")
        ask("writer", "change", {"path": path.removeprefix("decided.") if how else path, "how": how},
            {"is": row["writer"]})
    for row in kit.rows("gate", "triggers"):
        ask("gate-need", "gate", {"facts": [row["when"]]}, {
            "gate": "full" if row["gate"] == "key" else row["gate"],
            "dark": row["dark"] == "yes",
            "reasons": [f"{row['when']}: {row['says']}"],
        })
    for row in kit.rows("ir", "spec-to-ir"):
        ask("ir-row", "ir", {"path": under(row["spec"])}, {"spec": row["spec"]})
        ask("ir-row", "ir", {"path": under(row["spec"]) + ".z"}, {"spec": row["spec"]})
    for word, quantity in kit.rows("ir", "ceilings").items():
        ask("ceiling", "ir", {"word": word}, {"reads": quantity})
    return asked


ROWS = every_row()


@pytest.mark.parametrize("name", sorted({n for n, _, _ in ROWS}))
def test_every_row_is_answered_as_written_in_both_ports(name: str) -> None:
    asked = [(case, answer) for n, case, answer in ROWS if n == name]
    said = [(c, kit.decide(name, c)) for c, _ in asked]
    assert said == asked
    assert kit.typescript(name, [c for c, _ in asked]) == [a for _, a in asked]


def test_the_ports_agree_where_no_case_was_written() -> None:
    """Every path of up to three of the tables' own words, and every pair of facts.

    A sweep, so a corner nobody thought to write is still one answer: 1,110 paths of
    each path decider, and 67 sets of facts."""
    words = ["route", "admits", "callers", "rate", "pools", "runs", "unit", "decided", "x", ""]
    paths = [".".join(p) for n in (1, 2, 3) for p in itertools.product(words, repeat=n)]
    whens = [row["when"] for row in kit.rows("gate", "triggers")]
    asked: dict[str, list[dict[str, Any]]] = {
        "change-class": [{"path": p, "bound-at": "step", "table": "change"} for p in paths],
        "topology": [{"path": p, "table": "change"} for p in paths],
        "drift-family": [{"path": p, "table": "change"} for p in paths],
        "writer": [{"path": p, "how": "tuned", "table": "change"} for p in paths],
        "ir-row": [{"path": p, "table": "ir"} for p in paths],
        "gate-need": [{"facts": list(f), "table": "gate"}
                      for n in (0, 1, 2) for f in itertools.combinations(whens, n)],
    }
    for name, cases in asked.items():
        here = [kit.decide(name, c) for c in cases]
        there = kit.typescript(name, cases)
        apart = [(c, a, b) for c, a, b in zip(cases, here, there) if a != b]
        assert not apart, f"{name}: {len(apart)} apart, the first {apart[0]}"
        assert len({json.dumps(a) for a in here}) > 1, f"{name} answered one thing to everything"


# --------------------------------------------------------------------------
# What no case of the file can hold.


def test_of_two_ir_rows_of_one_length_the_first_written_reads_the_path() -> None:
    """No two rows of the shipped table meet at one length, so this writes two that do."""
    for first, second in [("a.*", "*.b"), ("*.b", "a.*")]:
        table = {"spec-to-ir": [{"spec": "*"}, {"spec": first}, {"spec": second}]}
        case = {"path": "a.b.c", "table": table}
        assert kit.decide("ir-row", case) == {"spec": first}
        assert kit.typescript("ir-row", [case]) == [{"spec": first}]


def test_a_factor_that_never_reaches_the_cap_still_ends() -> None:
    for factor, waits in [("1", 3600), ("0", 0)]:
        table = {"backoff": {"first": "1h", "factor": factor, "at-most": "7d"}}
        case = {"attempts": 4_000_000_000, "table": table}
        assert kit.decide("backoff", case) == {"seconds": waits}
        assert kit.typescript("backoff", [case]) == [{"seconds": waits}]


@pytest.mark.parametrize("name, case, why", [
    ("gate-need", {"facts": ["class-worsened"], "table": "gate"}, "class-worsened"),
    ("backoff", {"attempts": 0, "table": "ir"}, "tried at least once"),
    ("backoff", {"attempts": 2**32, "table": "ir"}, "fewer than 2\\^32 times"),
    ("backoff", {"attempts": "soon", "table": "ir"}, "not a whole number"),
])
def test_what_cannot_be_asked_is_refused_and_not_answered(name: str, case: dict[str, Any], why: str) -> None:
    """A misspelt fact passed over would ask for no gate at all."""
    with pytest.raises(ValueError, match=why):
        kit.decide(name, case)
    with pytest.raises(AssertionError, match=why):
        kit.typescript(name, [case])


#: Who merges a proposal at each level and target, written out from docs/102 §7.5. Where a
#: level has no row for what the patch is written into, the target's owner merges it, and
#: a person always does.
MERGED = {
    "binding": {"L0": ("agent-owner", "no"), "L3": ("agent-owner", "no")},
    "workspace": {"L1": ("agent-owner", "no"), "L6": ("agent-owner", "no")},
    "deployment": {
        "L0": ("field-owner", "no"), "L2": ("field-owner", "tuned-and-free"),
        "L3": ("field-owner", "tuned-and-free"), "L4": ("platform-team", "tuned-and-free"),
        "L6": ("platform-team", "tuned-and-free"), "O": ("field-owner", "no"),
    },
    "record": {"L2": ("platform-team", "no"), "L5": ("platform-team", "tuned-and-free")},
    "somewhere-else": {"L4": ("field-owner", "no")},
}


def test_who_merges_a_proposal_and_when_it_lands_alone() -> None:
    """Mutation, measured in each port: finding the row by its level alone lets an L2
    patch of a record land without a person, and fails this."""
    asked = [
        ({"level": level, "into": into, "table": tables.ir()}, {"merged-by": by, "auto-accept": auto})
        for into, levels in MERGED.items() for level, (by, auto) in levels.items()
    ]
    for row in kit.rows("ir", "proposal-targets"):
        asked += [
            ({"level": level, "into": into, "table": tables.ir()},
             {"merged-by": row["merged-by"], "auto-accept": row["auto-accept"]})
            for level in row["levels"] for into in row["into"]
        ]
    assert [kit.decide("proposal-target", c) for c, _ in asked] == [a for _, a in asked]
    assert kit.typescript("proposal-target", [c for c, _ in asked]) == [a for _, a in asked]


def test_the_two_figures_that_stand_where_nobody_wrote_one() -> None:
    """The fewest cases a suite needs, and the least a proposal has to save: numbers, and
    not the text they are written in."""
    gate, ir = {"table": tables.gate()}, {"table": tables.ir()}
    cases = {"cases": int(tables.gate()["minimum-cases"])}
    share = {"share": float(tables.ir()["worth-it-over-default"])}
    assert (kit.decide("minimum-cases", gate), kit.decide("worth-it-over", ir)) == (cases, share)
    assert type(kit.decide("minimum-cases", gate)["cases"]) is int
    assert kit.typescript("minimum-cases", [gate]) == [cases]
    assert kit.typescript("worth-it-over", [ir]) == [share]
