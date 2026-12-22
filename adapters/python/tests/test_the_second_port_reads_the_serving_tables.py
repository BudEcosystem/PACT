"""The TypeScript port decides every row of the serving tables as they are written.

`adapters/typescript/src/serving/` was written from the rows and header comments of
`spec/serving-fit.yaml` and `spec/hardware-fit.yaml` before the checker was read, so a
line that two readers take two ways shows here (docs/101 §11, test 5). Every row of every
deciding section is put to it, then every case of `tests/conformance/serving-fit.json`,
and a whole answer is compared: a key too many is as wrong as a word too few.

That port has no YAML reader. A row reaches it as the text it is written as, through
`adapters/typescript/read-serving.mts`. Without `node` these tests skip, as every test
of that port does; a section that gives no rows fails.
"""

from __future__ import annotations

import sys
from collections.abc import Callable, Mapping
from pathlib import Path
from typing import Any

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

import serving_kit as kit  # noqa: E402
from pact_adapters.serving import cadence_order  # noqa: E402

Row = Mapping[str, Any]

#: What each section's rows expect; everything else in a row but `because:` is the case.
EXPECTED: dict[str, tuple[str, ...]] = {
    "layout": ("fills", "faults", "fits", "says", "fix"),
    "share": ("faults", "fits", "says"),
    "replicas": ("holds", "narrows-to", "conflict"),
    "device": ("matches", "unreadable"),
    "weights": ("bytes",),
    "unit": ("fits", "on", "says"),
    "hardware": ("fits", "says"),
}


def section(table: str, name: str) -> list[dict[str, Any]]:
    rows = kit.rows(table, name)
    assert isinstance(rows, list) and rows, f"`{name}:` of the {table} table has no rows"
    return rows


def why(row: Row) -> str:
    """A row's whole `because:`. Five are written with a comma and no quotes inside
    `{…}`, where YAML ends the value and makes a key with nothing in it of the rest."""
    rest = [key for key, value in row.items() if value == "" and key != "written"]
    return ", ".join([row["because"], *rest])


def asked(decider: str, row: Row) -> dict[str, Any]:
    return {k: v for k, v in row.items() if k not in (*EXPECTED[decider], "because")}


def answers(decider: str, cases: list[dict[str, Any]], wanted: list[Any]) -> None:
    """Every case answered whole, with every wrong one named and not only the first."""
    wrong = [
        f"{case}\n  answered {got}\n  expected {want}"
        for case, got, want in zip(cases, kit.typescript(decider, cases), wanted, strict=True)
        if got != want
    ]
    assert not wrong, f"{len(wrong)} of {len(cases)}:\n" + "\n".join(wrong)


def read(row: Row) -> dict[str, Any]:
    """`reads:` is what a row that reads says; `because:`, one that is refused."""
    assert ("reads" in row) != ("because" in row), row
    return {"reads": kit.answered(row["reads"])} if "reads" in row else {"refused": why(row)}


# ---------------------------------------------------------------------------
# Figures, ranges and cadences.


@pytest.mark.parametrize(("name", "decider"), [("quantities", "quantity"), ("pace", "pace")])
def test_a_figure_reads_or_is_refused_as_its_row_says(name: str, decider: str) -> None:
    """Mutation, measured: reading a figure with `parseFloat` fails `quantities:`."""
    rows = section("fit", name)
    cases = [{k: v for k, v in row.items() if k in ("quantity", "written")} for row in rows]
    answers(decider, cases, [read(row) for row in rows])


def test_a_rate_reads_or_is_refused_as_its_row_says() -> None:
    rows = section("fit", "rates")
    wanted = [kit.answered(row["reads"]) if "reads" in row else read(row) for row in rows]
    answers("rate", [{"written": row["written"]} for row in rows], wanted)


def test_admission_draws_the_line_its_rows_say() -> None:
    rows = section("fit", "admission")
    asks = [row for row in rows if "grows" in row]
    lines = [row for row in rows if "written" in row]
    assert asks and lines and len(asks) + len(lines) == len(rows)
    answers("admission", [{"grows": r["grows"]} for r in asks],
            [{"needs-line": kit.answered(r["needs-line"])} for r in asks])
    answers("admission", [{"written": r["written"]} for r in lines], [read(r) for r in lines])


def test_a_version_range_reads_and_admits_as_its_row_says() -> None:
    """Mutation, measured: comparing the numbers of a version as text fails here."""
    cases, wanted = [], []
    for row in section("fit", "versions"):
        inside, outside = row.get("admits", []), row.get("not-admit", [])
        cases.append({"written": row["written"], "against": [*inside, *outside]})
        admits = [True] * len(inside) + [False] * len(outside)
        wanted.append({"reads": row["reads"], "admits": admits} if "reads" in row else {"refused": why(row)})
    answers("version", cases, wanted)


def test_a_step_between_two_pools_crosses_as_its_row_says() -> None:
    """Mutation, measured: taking the finer of the two ends fails here."""
    rows, order = section("fit", "cadences"), cadence_order()
    cases = [{"from": row["from"], "to": row["to"], "order": list(order)} for row in rows]
    answers("cadence", cases, [
        {"crosses": kit.answered(row["crosses"]), "coarser": min(row["from"], row["to"], key=order.index)}
        for row in rows
    ])


# ---------------------------------------------------------------------------
# Layouts, shares, replicas, devices, weights, units and machines.


DECIDED = pytest.mark.parametrize(
    ("table", "name", "decider"),
    [
        ("fit", "layouts", "layout"), ("fit", "shares", "share"), ("fit", "replicas", "replicas"),
        ("fit", "devices", "device"), ("hardware", "weights", "weights"),
        ("hardware", "units", "unit"), ("hardware", "fits", "hardware"),
    ],
)


def said(decider: str, row: Row, got: Mapping[str, Any]) -> dict[str, Any]:
    """The answer `row` asks for: its own words, and for a key it leaves out what was
    answered. `test_both_ports_give_every_row_one_answer` holds those."""
    want = {
        key: row[key] if key in ("says", "fix", "faults", "conflict", "matches") else kit.answered(row[key])
        for key in EXPECTED[decider] if key in row
    }
    if "narrows-to" in want:
        assert set(got["narrows-to"]) == set(row["pools"]), "every pool, and not only those the row names"
        bounds = {pool: [int(b) if b else None for b in pair] for pool, pair in row["narrows-to"].items()}
        want["narrows-to"] = {**got["narrows-to"], **bounds}
    if decider == "device":
        return want
    return {key: want.get(key, got.get(key)) for key in EXPECTED[decider]}


@DECIDED
def test_a_row_is_decided_as_it_says(table: str, name: str, decider: str) -> None:
    """Mutations, measured: letting an axis `within` another multiply fails `layouts:`;
    not joining pools through a third fails `shares:`; leaving out of a conflict the
    bounds a count was raised from fails `replicas:`; ignoring a class's `facts:` fails
    `devices:`; holding a machine's term to the device fails `units:`."""
    rows = section(table, name)
    cases = [asked(decider, row) for row in rows]
    got = kit.typescript(decider, cases)
    answers(decider, cases, [said(decider, row, g) for row, g in zip(rows, got, strict=True)])


@DECIDED
def test_both_ports_give_every_row_one_answer(table: str, name: str, decider: str) -> None:
    """A row may leave out `says:` or `fix:`; the ports may not then say two things.

    Mutation, measured: a fix worked out from the first axis rather than the last fails."""
    cases = [asked(decider, row) for row in section(table, name)]
    answers(decider, cases, [kit.decide(decider, case) for case in cases])


# ---------------------------------------------------------------------------
# Sizes and memories, which this port reads nowhere else.


def test_a_size_reads_or_is_refused_as_its_row_says() -> None:
    """At eight bits a model's weights are one byte a parameter."""
    reads, not_read = section("hardware", "sizes"), section("hardware", "not-sizes")
    wanted = [{"bytes": kit.answered(row["reads"])} for row in reads] + [{"refused": why(r)} for r in not_read]
    answers("weights", [{"parameters": r["written"], "bits": "8"} for r in (*reads, *not_read)], wanted)


def in_mb(amount: int) -> str:
    return f"{amount // 10**6}.{amount % 10**6:06} MB"


def test_a_memory_reads_to_the_byte_its_row_says() -> None:
    """A machine of exactly that size holds it, and one a byte smaller does not.

    Mutations, measured: `GiB` read as `GB`, and `<` for `<=`, each fail."""
    rows = section("hardware", "memories")
    known = [row for row in rows if row["reads"] != "unknown"]
    assert known and len(known) < len(rows), "`unknown` is one of the readings"
    exact = [{"memory": r["written"], "machine": {"memory": in_mb(int(r["reads"]))}} for r in known]
    short = [{"memory": r["written"], "machine": {"memory": in_mb(int(r["reads"]) - 1)}} for r in known]
    unknown = [{"memory": "unknown", "machine": {"memory": "1 MB"}}, {"memory": "1 TB", "machine": {"memory": "unknown"}}]
    holds = {"fits": True, "says": None}
    answers("hardware", [*exact, *unknown], [holds] * (len(exact) + 2))
    assert [a["fits"] for a in kit.typescript("hardware", short)] == [False] * len(short)


def test_an_amount_that_is_not_one_is_refused_as_its_row_says() -> None:
    rows = section("hardware", "not-memories")
    machine = {"memory": "8 GB"}
    answers("hardware", [{"memory": r["written"], "machine": machine} for r in rows],
            [{"refused": why(r)} for r in rows])
    answers("hardware", [{"memory": "1 GB", "machine": {"memory": r["written"]}} for r in rows],
            [{"refused": why(r)} for r in rows])


@pytest.mark.parametrize(
    ("case", "says"),
    [
        ({"memory": "16 GiB", "machine": {"memory": "16 GiB"}}, None),
        ({"memory": "16 GiB", "machine": {"memory": "16 GB"}},
         "needs 16 GiB of memory, and this machine has 16 GB"),
        # A machine's figure is printed in GB, whatever it was given in.
        ({"memory": "20 GB", "machine": {"memory": "16 GiB"}},
         "needs 20 GB of memory, and this machine has 17.2 GB"),
        # Nothing is known of the machine, or of its accelerator.
        ({"memory": "900 GB"}, None),
        ({"memory": "900 GB", "machine": {}}, None),
        ({"memory": "900 GB", "accelerator": "gpu", "machine": {"memory": "8 GB"}}, None),
        # `none`: a row that asks for no accelerator is held to the machine's own
        # memory, and a machine that has none runs no row that asks for one.
        ({"memory": "9 GB", "accelerator": "none", "machine": {"memory": "8 GB", "accelerator-memory": "80 GB"}},
         "needs 9 GB of memory, and this machine has 8 GB"),
        ({"memory": "9 GB", "accelerator": "none", "machine": {"memory": "16 GB", "accelerator-memory": "none"}}, None),
        ({"memory": "unknown", "accelerator": "gpu", "machine": {"accelerator-memory": "none"}},
         "runs only on an accelerator, and this machine has none"),
        ({"accelerator": "gpu", "machine": {"accelerator-memory": "none"}},
         "runs only on an accelerator, and this machine has none"),
        ({"memory": "8 GB", "accelerator": "gpu", "machine": {"accelerator-memory": "8 GB"}}, None),
    ],
)
def test_a_machine_is_known_only_as_far_as_it_says(case: dict[str, Any], says: "str | None") -> None:
    want = {"fits": says is None, "says": says}
    answers("hardware", [case], [want])
    assert kit.decide("hardware", case) == want


# ---------------------------------------------------------------------------
# The shared cases, and what neither they nor the rows hold.


@pytest.mark.parametrize("decider", sorted(kit.FILES["serving-fit"]))
def test_every_shared_case_is_answered_whole(decider: str) -> None:
    held = kit.cases("serving-fit", decider)
    answers(decider, [c["case"] for c in held], [c["expect"] for c in held])


def test_the_shared_cases_are_there_to_ask() -> None:
    """The one above would pass over an empty file."""
    assert kit.cases("serving-fit")


def as_numbers(written: Any) -> Any:
    """The same case with each figure a number, where a number says all its text says."""
    if isinstance(written, Mapping):
        return {k: as_numbers(v) for k, v in written.items()}
    if isinstance(written, list):
        return [as_numbers(v) for v in written]
    for kind in (int, float):
        try:
            if str(kind(written)) == written:
                return kind(written)
        except ValueError:
            continue
    return written


@pytest.mark.parametrize(
    ("table", "name", "decider", "keep"),
    [
        ("fit", "quantities", "quantity", lambda r: {"quantity": r["quantity"], "written": r["written"]}),
        ("fit", "pace", "pace", lambda r: {"written": r["written"]}),
        *(("fit", name, decider, None) for name, decider in
          [("layouts", "layout"), ("shares", "share"), ("replicas", "replicas"), ("devices", "device")]),
        ("hardware", "weights", "weights", None),
        ("hardware", "units", "unit", None),
    ],
)
def test_a_number_and_its_text_are_one_case(
    table: str, name: str, decider: str, keep: "Callable[[Row], dict[str, Any]] | None"
) -> None:
    cases = [keep(row) if keep else asked(decider, row) for row in section(table, name)]
    numbers = [as_numbers(case) for case in cases]
    assert numbers != cases, "no row here writes a number"
    answers(decider, numbers, kit.typescript(decider, cases))


def test_a_conflict_does_not_depend_on_the_order_pools_arrive_in() -> None:
    """An object's keys are in no order a decision may rest on.

    Mutation, measured: walking the pools as they came fails this."""
    cases = [asked("replicas", row) for row in section("fit", "replicas")]
    turned = [{**c, "pools": dict(reversed(c["pools"].items()))} for c in cases]
    assert any(list(t["pools"]) != list(c["pools"]) for t, c in zip(turned, cases, strict=True))
    answers("replicas", turned, kit.typescript("replicas", cases))


@pytest.mark.parametrize(
    ("decider", "case", "want"),
    [
        # What JavaScript reads as a number and nobody wrote as one.
        ("quantity", {"quantity": "steps", "written": ""}, {"refused": "not a number"}),
        ("pace", {"written": "0x5"}, {"refused": "a pace is a ratio to real time, written as a number — `1.2`"}),
        ("pace", {"written": "1.2x"}, {"refused": "a pace is a ratio to real time, written as a number — `1.2`"}),
        ("pace", {"written": "1_000"}, {"refused": "a pace is a ratio to real time, written as a number — `1.2`"}),
        ("pace", {"written": "\u0665"}, {"refused": "a pace is a ratio to real time, written as a number — `1.2`"}),
        # A byte order mark is no space, and the next line control is one.
        ("quantity", {"quantity": "steps", "written": "\ufeff600"}, {"refused": "not a number"}),
        ("quantity", {"quantity": "steps", "written": "\u0085600\u3000"}, {"reads": 600}),
        # Names every object has are not units, comparisons or facts.
        ("weights", {"parameters": "7 constructor", "bits": 8}, {"refused": "not a count"}),
        ("hardware", {"memory": "7 toString"}, {"refused": "not an amount of memory"}),
        ("device", {"needs": {"toString": "!= x"}, "classes": {"c": {"facts": {}}}}, {"matches": []}),
        # A half goes up, where it is written as one: 1250 MB is 1.3 GB.
        ("unit", {"unit": {"devices": 1, "memory": "1250 MB"}, "terms": [{"what": "weights", "amount": "1450 MB"}]},
         {"fits": False, "on": "device",
          "says": "Pool 'p' needs 1.5 GB of device memory on 'c' — weights 1.5 GB — and one member has 1.3 GB: "
                  "1 device × 1.3 GB."}),
    ],
)
def test_what_javascript_makes_of_a_line_is_not_what_it_says(
    decider: str, case: dict[str, Any], want: dict[str, Any]
) -> None:
    """Mutations, measured: `Number` alone for a figure, `String.trim` for the spaces
    around it, `in` for a unit's name and `toFixed` for a printed amount each fail."""
    answers(decider, [case], [want])


def test_two_devices_given_out_twice_are_two_faults_in_one_order() -> None:
    """A device's fault stands where the pool its others were last joined to stands: `c`
    before `d`. Mutation, measured: ordering them by their first pool fails this."""
    pools = {
        "a": {"sharing": "fraction", "share": 0.6, "with": ["d"]},
        "b": {"sharing": "fraction", "share": 0.7, "with": ["c", "gone"]},
        "c": {"sharing": "fraction", "share": 0.7},
        "d": {"sharing": "fraction", "share": 0.6},
    }
    case = {"cluster": ["exclusive", "fraction"], "pools": pools}
    want = {
        "faults": ["over", "over"], "fits": False,
        "says": "Pools 'b' and 'c' share their devices and take 0.7 + 0.7 = 1.4 of each, "
                "which is more than all of it.",
    }
    answers("share", [case], [want])
    assert kit.decide("share", case) == want


def test_a_ratio_caps_a_count_exactly() -> None:
    """0.29 of a hundred members is twenty-nine. Mutation, measured: the product taken
    in floating point is a hair under it, and caps the pool at twenty-eight."""
    case = {"pools": {"a": {}, "b": {"at-most": 100}}, "ratio": [{"of": "a", "to": "b", "at-most": 0.29}]}
    want = {"holds": True, "narrows-to": {"a": [1, 29], "b": [4, 100]}, "conflict": None}
    answers("replicas", [case], [want])
    assert kit.decide("replicas", case) == want


def test_what_nobody_can_count_never_agrees_with_itself() -> None:
    """Mutation, measured: comparing the two products as they come out says this fits."""
    many = 10**9
    [got] = kit.typescript("layout", [{"parallel": {"dp": many, "tp": many}, "pods": many, "devices-per-pod": many}])
    assert (got["fills"], got["fits"]) == (None, False)
    assert got == kit.decide("layout", {"parallel": {"dp": many, "tp": many}, "pods": many, "devices-per-pod": many})


@pytest.mark.parametrize(
    ("decider", "case", "want"),
    [
        ("quantity", {"quantity": "steps", "written": "nan"}, {"refused": "not a number"}),
        ("rate", {"written": "1e999 per minute"}, {"refused": "a number too big to count with"}),
        ("pace", {"written": "1e999"}, {"refused": "a number too big to count with"}),
        ("version", {"written": "<0", "against": []},
         {"refused": "a range that admits no version says nothing: no build is ever in it"}),
        ("weights", {"parameters": "1.005K", "bits": 4}, {"bytes": 503}),
        ("unit", {"unit": {"devices": 1, "memory": "24 GB", "device-fraction": 0.7},
                  "terms": [{"what": "weights", "amount": "16.8 GB"}]},
         {"fits": True, "on": None, "says": None}),
    ],
)
def test_where_the_checker_says_otherwise_the_table_is_followed(
    decider: str, case: dict[str, Any], want: dict[str, Any]
) -> None:
    """The checker works these out in floating point, or gives a reason that is not the
    true one. They cannot be shared cases while it does. Mutation, measured: a capacity
    multiplied out in floating point refuses 16.8 GB on 0.7 of 24 GB."""
    answers(decider, [case], [want])
