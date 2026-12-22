"""One line of a deployment means one thing, whichever port reads it (docs/101 §11, tests 5 and 22).

Every row of `spec/serving-fit.yaml` and `spec/hardware-fit.yaml` that decides something
is put to this port, with `says:`, `fix:` and `because:` compared as text; then the
shared cases of `tests/conformance/serving-fit.json`, which hold what the rows leave
out. `crates/pact-loader/tests/serving_fit_cases.rs` replays the same cases through the
checker.
"""

from __future__ import annotations

import sys
from collections.abc import Mapping
from pathlib import Path
from typing import Any

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

import serving_kit as kit  # noqa: E402
from pact_adapters import machine  # noqa: E402
from pact_adapters.serving import cadence_order  # noqa: E402


def every(table: str, section: str) -> list[Any]:
    """A section's rows, each under a name a failure can print. A section with none is a
    failure here, because a parametrised test over nothing is skipped and reads as green."""
    rows = kit.rows(table, section)
    assert isinstance(rows, list) and rows, f"`{section}:` of the {table} table has no rows"
    return [pytest.param(row, id=f"{section}-{i}") for i, row in enumerate(rows)]


def asked(row: Mapping[str, Any], *expectations: str) -> dict[str, Any]:
    """The row as a case: without what it expects, and without why."""
    return {k: v for k, v in row.items() if k not in (*expectations, "because")}


def why(row: Mapping[str, Any]) -> str:
    """The whole of a row's `because:`. Three rows of `versions:` write a comma in one
    without quotes, and YAML ends the value there and reads the rest as a key of its own."""
    return ", ".join([row["because"], *(key for key, value in row.items() if value == "" and key != "written")])


def reads_or_refuses(decider: str, row: Mapping[str, Any], want: Any) -> None:
    """A row that reads gives `reads:`; one that does not gives `because:` as its reason."""
    assert ("reads" in row) != ("because" in row), row
    got = kit.decide(decider, asked(row, "reads"))
    assert got == (want if "reads" in row else {"refused": row["because"]}), row


@pytest.mark.parametrize("row", every("fit", "quantities"))
def test_a_figure_of_a_request_reads_as_its_row_says(row: dict[str, Any]) -> None:
    reads_or_refuses("quantity", row, {"reads": kit.answered(row.get("reads"))})


@pytest.mark.parametrize("row", every("fit", "rates"))
def test_a_promised_rate_reads_as_its_row_says(row: dict[str, Any]) -> None:
    reads_or_refuses("rate", row, kit.answered(row.get("reads")))


@pytest.mark.parametrize("row", every("fit", "admission"))
def test_admission_draws_the_line_its_row_says(row: dict[str, Any]) -> None:
    if "grows" in row:
        assert kit.decide("admission", {"grows": row["grows"]}) == {"needs-line": kit.answered(row["needs-line"])}
    else:
        reads_or_refuses("admission", row, {"reads": kit.answered(row.get("reads"))})


@pytest.mark.parametrize("row", every("fit", "pace"))
def test_a_promised_pace_reads_as_its_row_says(row: dict[str, Any]) -> None:
    reads_or_refuses("pace", row, {"reads": kit.answered(row.get("reads"))})


@pytest.mark.parametrize("row", every("fit", "versions"))
def test_a_version_range_reads_and_admits_as_its_row_says(row: dict[str, Any]) -> None:
    """Mutation, measured: comparing versions as text fails the rows of `>0.9` and `>=1.1`."""
    inside, outside = row.get("admits", []), row.get("not-admit", [])
    case = {"written": row["written"], "against": [*inside, *outside]}
    if "because" in row:
        assert kit.decide("version", case) == {"refused": why(row)}
    else:
        assert inside and outside, "a row that reads says what it admits and what it does not"
        assert kit.decide("version", case) == {
            "reads": row["reads"], "admits": [True] * len(inside) + [False] * len(outside),
        }


@pytest.mark.parametrize("row", every("fit", "cadences"))
def test_a_step_between_two_pools_crosses_as_its_row_says(row: dict[str, Any]) -> None:
    order = cadence_order()
    got = kit.decide("cadence", {"from": row["from"], "to": row["to"], "order": list(order)})
    coarser = min(row["from"], row["to"], key=order.index)
    assert got == {"crosses": kit.answered(row["crosses"]), "coarser": coarser}, row["because"]


@pytest.mark.parametrize("row", every("fit", "layouts"))
def test_a_layout_fills_its_unit_as_its_row_says(row: dict[str, Any]) -> None:
    """Mutation, measured: letting an axis `within` another multiply fails these rows."""
    expects = ("fills", "faults", "fits", "says", "fix")
    got = kit.decide("layout", asked(row, *expects))
    assert tuple(got) == expects
    for key in expects:
        if key in row:
            want = row[key] if key in ("faults", "says", "fix") else kit.answered(row[key])
            assert got[key] == want, (key, row["because"])


@pytest.mark.parametrize("row", every("fit", "shares"))
def test_pools_share_a_device_as_their_row_says(row: dict[str, Any]) -> None:
    got = kit.decide("share", asked(row, "faults", "fits", "says"))
    assert got["faults"] == row["faults"], row["because"]
    assert got["fits"] is kit.answered(row["fits"]), row["because"]
    assert (got["says"] is None) is got["fits"]
    assert got["says"] == row.get("says", got["says"])


@pytest.mark.parametrize("row", every("fit", "replicas"))
def test_replica_bounds_hold_or_conflict_as_their_row_says(row: dict[str, Any]) -> None:
    """Mutation, measured: naming only the ratio that raised a count, and not the bounds it
    was raised from, fails the row whose conflict runs through a second pool."""
    got = kit.decide("replicas", asked(row, "holds", "narrows-to", "conflict"))
    assert got["holds"] is kit.answered(row["holds"]), row["because"]
    assert got["conflict"] == row.get("conflict"), row["because"]
    if got["holds"]:
        assert set(got["narrows-to"]) == set(row["pools"])
        for pool, bounds in row.get("narrows-to", {}).items():
            assert got["narrows-to"][pool] == [int(b) if b else None for b in bounds], row["because"]


@pytest.mark.parametrize("row", every("fit", "devices"))
def test_a_device_asked_for_finds_the_classes_its_row_says(row: dict[str, Any]) -> None:
    got = kit.decide("device", asked(row, "matches", "unreadable"))
    want = {"unreadable": True} if row.get("unreadable") == "yes" else {"matches": row["matches"]}
    assert got == want, row["because"]


@pytest.mark.parametrize("row", every("hardware", "weights"))
def test_weights_come_to_the_bytes_their_row_says(row: dict[str, Any]) -> None:
    assert kit.decide("weights", asked(row, "bytes")) == {"bytes": int(row["bytes"])}


@pytest.mark.parametrize("row", every("hardware", "units"))
def test_a_unit_holds_its_terms_as_its_row_says(row: dict[str, Any]) -> None:
    """Mutation, measured: holding every term to the device fails the rows of the machine."""
    got = kit.decide("unit", asked(row, "fits", "on", "says"))
    assert got["fits"] == kit.answered(row["fits"]), row["because"]
    assert got["on"] == row.get("on"), row["because"]
    assert (got["says"] is None) is (got["fits"] is not False)
    assert got["says"] == row.get("says", got["says"])


@pytest.mark.parametrize("row", every("hardware", "fits"))
def test_a_machine_runs_a_model_as_its_row_says(row: dict[str, Any]) -> None:
    got = kit.decide("hardware", asked(row, "fits", "says"))
    assert got == {"fits": kit.answered(row["fits"]), "says": row.get("says")}, row["because"]


@pytest.mark.parametrize(
    ("section", "read"),
    [("sizes", machine.parameters_of), ("not-sizes", machine.parameters_of),
     ("memories", machine.bytes_of), ("not-memories", machine.bytes_of)],
)
def test_a_size_and_a_memory_read_as_their_rows_say(section: str, read: Any) -> None:
    """The readings `weights:` and `units:` stand on, from the table as text."""
    for row in (p.values[0] for p in every("hardware", section)):
        assert ("reads" in row) is not section.startswith("not-"), row
        assert read(row["written"]) == kit.answered(row.get("reads", "unknown")), row


@pytest.mark.parametrize("case", kit.cases("serving-fit"), ids=lambda c: f"{c['decider']}: {c['name']}")
def test_a_shared_case_is_answered_whole(case: dict[str, Any]) -> None:
    """Mutations, measured: a ratio multiplied in floating point turns fifty-five members
    into fifty-six; reading a figure with `float()` alone takes `1_000`."""
    assert kit.decide(case["decider"], case["case"]) == case["expect"]


def test_every_decider_of_this_file_has_a_case_the_rows_lack() -> None:
    assert {c["decider"] for c in kit.cases("serving-fit")} == kit.FILES["serving-fit"]


# ---------------------------------------------------------------------------
# What a case replayed through the checker cannot hold: it refuses a figure where it is
# written, before any of these is asked, and it knows no machine.

@pytest.mark.parametrize("section", ["not-sizes", "not-memories"])
def test_a_figure_that_does_not_read_is_refused_and_not_taken_for_unknown(section: str) -> None:
    """`unknown` is a figure nobody has; `7.6 GB` parameters is a mistake somebody made.
    Mutation, measured: a term that does not read taken as `unknown` fails this."""
    for row in kit.rows("hardware", section):
        written, refused = row["written"], {"refused": why(row)}
        if section == "not-sizes":
            asked = [("weights", {"parameters": written, "bits": 16})]
        else:
            unit = {"unit": {"devices": 1, "memory": "8 GB"}, "terms": [{"what": "w", "amount": written}]}
            asked = [("unit", unit), ("hardware", {"memory": written, "machine": {"memory": "8 GB"}}),
                     ("hardware", {"memory": "1 GB", "machine": {"memory": written}})]
        for decider, case in asked:
            assert kit.decide(decider, case) == refused, (decider, written)
            assert kit.typescript(decider, [case]) == [refused], (decider, written)
    assert kit.decide("weights", {"parameters": "unknown", "bits": 16}) == {"bytes": None}


def test_a_figure_is_read_in_plain_digits_and_a_half_goes_up() -> None:
    from pact_adapters import machine

    assert (machine.bytes_of("٨ GB"), machine.parameters_of("٧B")) == (None, None)
    assert machine.bytes_of("1.0005 KB") == 1001
    assert (machine.shown(8_250_000_000), machine.shown(8_000_000_000)) == ("8.3 GB", "8 GB")


def test_a_conflict_lists_its_pools_by_name_however_they_were_written() -> None:
    pools = {"b": {"at-least": 5}, "a": {"at-most": 2}}
    case = {"pools": pools, "ratio": [{"of": "a", "to": "b", "at-least": 1}]}
    got = kit.decide("replicas", case)
    assert got["conflict"] == ["a.at-most", "b.at-least", "ratio.0.at-least"]
    assert kit.typescript("replicas", [case]) == [got]


def test_a_layout_past_counting_is_refused_as_one() -> None:
    """Two counts nobody has never agree, however equal."""
    many = 10**9
    got = kit.decide("layout", {"parallel": {"dp": many, "tp": many}, "pods": many, "devices-per-pod": many})
    assert (got["fills"], got["fits"]) == (None, False)
    assert got["says"].startswith("'devices-per-pod' × 'pods' multiplies to more devices than can be counted")
