"""A demand is bound against a row's measured figures with one report in every port.

`tests/conformance/bindings.json` holds a catalogue, a demand, the row asked for and
the whole report `figures::bind` prints; `crates/pact-control/tests/binding_cases.rs`
replays it in Rust. Here the same catalogue is read through `pact show`, as a host in
another language reads it, and both ports bind on that document.

Mutations, each made in one port at a time and measured: a curve that goes on past its
longest input; the optimistic run deciding whatever the reuse; a measurement read
without its harness; an unstated statistic that keeps a promise. Each fails a case.
"""

from __future__ import annotations

import json
import math
import shutil
import subprocess
import sys
from functools import lru_cache
from pathlib import Path
from typing import Any

import pytest
import yaml

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

import serving_kit as kit  # noqa: E402
from pact_adapters.loader import pact_binary  # noqa: E402
from pact_adapters.resolve import bind_measured, load_catalogue  # noqa: E402
from pact_adapters.serving import binding  # noqa: E402
from pact_adapters.serving.counted import Counted  # noqa: E402
from pact_adapters.serving.curve import Curve, seconds_text  # noqa: E402

CASES = kit.cases("bindings")
MEASURED = "measurements/"


def laid_out(case: dict[str, Any], at: Path, edits: list[dict[str, str]]) -> Path:
    """The case's catalogue in the folder `at`, with `edits` applied."""
    if case["over"]:
        shutil.copytree(kit.REPO / case["over"], at)
    shutil.copytree(kit.REPO / "tests" / "trees" / case["tree"], at, dirs_exist_ok=True)
    for edit in edits:
        file = at / edit["file"]
        if not edit["find"]:
            assert not file.exists(), f"{edit['file']} is there already"
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(edit["replace"], encoding="utf-8")
            continue
        text = file.read_text(encoding="utf-8")
        assert text.count(edit["find"]) == 1, f"{edit['file']} holds {edit['find']!r} once"
        file.write_text(text.replace(edit["find"], edit["replace"]), encoding="utf-8")
    return at


@lru_cache(maxsize=None)
def shown(tree: Path) -> tuple[int, str, str]:
    ran = subprocess.run([str(pact_binary()), "show", str(tree)], capture_output=True, text=True)
    return ran.returncode, ran.stdout, ran.stderr


def catalogue(case: dict[str, Any], tmp: Path) -> dict[str, Any]:
    """The document a host hands the ports.

    `pact show` prints nothing of a catalogue the checker refuses. For those cases it
    is asked of the tree as it was, and the edited measurement is put in as it is
    written: what a host holds that kept a record nobody checked.
    """
    if "catalogue" in case:
        return case["catalogue"]
    code, out, said = shown(laid_out(case, tmp / "asked", case["edits"]))
    refused = case.get("refused-by", [])
    if not refused:
        assert code == 0, said
        return json.loads(out)
    assert code == 1 and all(f"rule: {rule}" in said for rule in refused), said
    files = {e["file"] for e in case["edits"]}
    assert all(f.startswith(MEASURED) for f in files), "only a measurement can be put back in"
    code, out, said = shown(laid_out(case, tmp / "unedited", []))
    assert code == 0, said
    document = json.loads(out)
    for file in files:
        written = yaml.safe_load((tmp / "asked" / file).read_text(encoding="utf-8"))
        document["measurements"][Path(file).stem] = written
    return document


@pytest.fixture(scope="module")
def asked(tmp_path_factory: pytest.TempPathFactory) -> list[dict[str, Any]]:
    """Every case, with its catalogue read as a host reads it."""
    return [
        {
            "catalogue": catalogue(c["case"], tmp_path_factory.mktemp("binding")),
            **{k: c["case"][k] for k in ("demand", "row", "reuse")},
        }
        for c in CASES
    ]


def held_to(expected: dict[str, Any], answered: dict[str, Any], name: str) -> None:
    """The whole report, its keys in the order `pact` prints them."""
    assert answered == expected, name
    assert json.dumps(answered) == json.dumps(expected), f"{name}: the keys are in another order"


def test_this_port_binds_as_rust_does(asked: list[dict[str, Any]]) -> None:
    """Through the door a host opens, `resolve.bind_measured`."""
    for c, case in zip(CASES, asked, strict=True):
        report = bind_measured(case["catalogue"], case["demand"], case["row"], case["reuse"])
        held_to(c["expect"], report, c["name"])


def test_the_second_port_binds_as_rust_does(asked: list[dict[str, Any]]) -> None:
    for c, report in zip(CASES, kit.typescript("bind", asked), strict=True):
        held_to(c["expect"], report, c["name"])


def test_the_cases_reach_every_word_and_every_verdict() -> None:
    """A case taken out leaves a rule nobody holds, so what they cover is counted."""
    reports = [c["expect"] for c in CASES]
    refused = {w for r in reports for w in r["refused-on"]}
    assert refused == set(binding.CHECKED)
    assert {c["case"]["reuse"].get(d, {}).get("reuse") for c in CASES for d in c["case"]["reuse"]} == set(
        binding.REUSE
    )
    deciding = [r["pessimistic"] if r["pessimistic"]["decides"] else r["optimistic"] for r in reports]
    assert {r["optimistic"]["decides"] for r in reports} == {True, False}
    assert {v["holds"] for b in deciding for v in b["verdicts"].values()} == {True, False, None}
    assert {(r["binds"], r["provisional"]) for r in reports} == {
        (b, p) for b in (True, False) for p in (True, False)
    }


# ── what no case holds: a sentence that is wrong, and what only a port is handed ─


ONE = next(c["case"] for c in CASES if c["name"] == "a parser anybody may use lifts the gate")


def both(case: dict[str, Any]) -> list[dict[str, Any]]:
    return [kit.decide("bind", case), *kit.typescript("bind", [case])]


def test_a_measurement_with_one_table_gives_no_figure() -> None:
    """No rate of answering, no sum of any kind, however fast the prompt is read. The
    report's sentence is not held: it says no harness is named, and one is
    (`binding_cases.rs`, `one_table_is_no_figure`)."""
    for table in ("input-seconds", "output-per-second"):
        record = {k: v for k, v in ONE["catalogue"]["measurements"]["far"].items() if k != table}
        case = {**ONE, "catalogue": {**ONE["catalogue"], "measurements": {"far": record}}}
        for report in both(case):
            assert report["binds"] is False and report["refused-on"] == ["first-reply-within"]
            assert report["pessimistic"]["first-reply"] == "unknown"
            assert report["pessimistic"]["run"] == "unknown"


def test_a_deployment_the_host_says_nothing_of_reuses_nothing() -> None:
    """Silence is `none`, and says so; a word that is none of the three is refused rather
    than read as no reuse."""
    for report in both({**ONE, "reuse": {}}):
        assert report["pessimistic"]["decides"] is True
        assert report["optimistic"]["says"].endswith(
            "reuse is none: nothing says how 'far' reuses a prefix, so no reuse is counted on"
        )
    odd = {**ONE, "reuse": {"far": {"reuse": "always", "because": "it is"}}}
    with pytest.raises(ValueError, match="which is none of guaranteed, opportunistic, none"):
        kit.decide("bind", odd)
    with pytest.raises(AssertionError, match="which is none of guaranteed, opportunistic, none"):
        kit.typescript("bind", [odd])


def test_the_parts_of_an_engine_record_are_the_schemas() -> None:
    """Which part is one capability, and which holds its maps of them a level down, is
    written in the ports because only one of them has the schema to read."""
    groups = kit.tables._spec("schema")["groups"]

    def one(kind: str) -> bool:
        of = kind.removeprefix("group:")
        return of != kind and "exposure" in groups[of]["fields"]

    fields = {name: field["type"] for name, field in groups["engine"]["fields"].items()}
    assert [name for name, kind in fields.items() if one(kind)] == [binding.ONE_CAPABILITY]
    below = {
        name: tuple(
            k
            for k, f in groups[kind.removeprefix("group:")]["fields"].items()
            if f["type"].startswith("map of ") and one(f["type"].removeprefix("map of "))
        )
        for name, kind in fields.items()
        if kind.startswith("group:") and not one(kind)
    }
    assert {name: held for name, held in below.items() if held} == binding.CAPABILITIES_BELOW
    source = (kit.PORT / "src" / "serving" / "binding.ts").read_text(encoding="utf-8")
    assert f'ONE_CAPABILITY = "{binding.ONE_CAPABILITY}"' in source
    for name, held in binding.CAPABILITIES_BELOW.items():
        assert f"{name}: {json.dumps(list(held))}" in source


# ── the curve and the length of time ────────────────────────────────────────


#: `binding_cases.rs` holds Rust to the same rows.
WRITTEN = [
    (0.0, "0ms"),
    (0.0000004, "0ms"),
    (0.0000005, "1ms"),
    (0.0000025, "1ms"),
    (0.02, "20ms"),
    (0.0200000001, "20ms"),
    (0.020001, "21ms"),
    (0.9999, "1s"),
    (1.0, "1s"),
    (1.05, "1.05s"),
    (10.0, "10s"),
    (17.3851, "17.386s"),
    (120.0, "120s"),
    (1e12, "1000000000000s"),
    (1e30, "18446744073709551.615s"),
    (math.inf, "18446744073709551.615s"),
]

#: Tables as a file may write them, and the points they read as. Rust's `Curve::read`
#: is held to the same rows.
TABLES: list[tuple[dict[str, Any], "list[list[float]] | None"]] = [
    ({"4000": 0.5, "1000": 0.25}, [[1000, 0.25], [4000, 0.5]]),
    ({" 1000 ": " .5 ", "+2000": "1e-1"}, [[1000, 0.5], [2000, 0.1]]),
    ({"1000": 0}, [[1000, 0]]),
    ({}, None),
    ({"1000": 1, "2000": "unknown"}, None),
    ({"1000": "1_0"}, None),
    ({"1000": "0x10"}, None),
    ({"1000": ""}, None),
    ({"1000": -0.1}, None),
    ({"1000": "1e999"}, None),
    ({"1000": [1]}, None),
    ({"1e3": 1}, None),
    ({"1000": 0.25, "01000": 0.5}, None),
    ({"-5": 1}, None),
    ({"18446744073709551616": 1}, None),
]


def second_curve(what: str, asked: list[Any]) -> list[Any]:
    """`what` of `curve.ts` on each of `asked`; infinity crosses as its name."""
    if shutil.which("node") is None:
        pytest.skip("node is not on PATH, so the second port cannot be asked")
    program = (
        f'import * as c from {json.dumps((kit.PORT / "src/serving/curve.ts").as_uri())};'
        'import { readFileSync } from "node:fs";'
        'const asked = JSON.parse(readFileSync(0, "utf8"), (_, v) => v === "inf" ? Infinity : v);'
        f"process.stdout.write(JSON.stringify(asked.map(({what}))));"
    )
    ran = subprocess.run(
        ["node", "--experimental-strip-types", "--no-warnings", "--input-type=module", "-e", program],
        input=json.dumps(asked), capture_output=True, text=True, timeout=60,
    )
    assert ran.returncode == 0, ran.stderr
    return json.loads(ran.stdout)


def test_a_length_of_time_is_written_one_way() -> None:
    assert [seconds_text(s) for s, _ in WRITTEN] == [w for _, w in WRITTEN]
    asked = ["inf" if math.isinf(s) else s for s, _ in WRITTEN]
    assert second_curve("(s) => c.secondsText(s)", asked) == [w for _, w in WRITTEN]


def test_a_table_reads_as_the_same_points_or_as_none() -> None:
    read = [Curve.read(written) for written, _ in TABLES]
    assert [None if r is None else [list(p) for p in r.points] for r in read] == [p for _, p in TABLES]
    points = second_curve("(t) => c.readCurve(t)?.points ?? null", [w for w, _ in TABLES])
    assert points == [p for _, p in TABLES]


def test_a_curve_answers_between_its_points_and_never_past_them() -> None:
    """In a straight line between two points, the lowest point's figure below them, and
    nothing a hair above the longest length measured."""
    curve = Curve.read({"1000": 0.12, "4000": 0.41, "16000": 1.9})
    assert curve is not None
    asked = [0.0, 999.0, 1000.0, 2500.0, 4000.0, 9999.5, 16000.0, 16000.5]
    here = [curve.at(x) for x in asked]
    assert here[:3] == [0.12, 0.12, 0.12]
    assert here[3] == pytest.approx(0.265)
    assert here[4] == 0.41 and here[6:] == [1.9, None]
    there = second_curve(
        "([points, x]) => c.curveAt({ points }, x)", [[[list(p) for p in curve.points], x] for x in asked]
    )
    assert there == here


# ── the row, as the resolver reads it ───────────────────────────────────────


ROWS = """\
models:
  self-served:
    description: Weights a host's own deployments serve.
    served-by:
      - {deployment: chat-a}
      - {deployment: chat-b}
  placed:
    description: The same, one of them in a region it names.
    served-by:
      - {deployment: chat-a}
      - {deployment: chat-b, endpoint: "https://models.example.org", region: us-east}
    cost:
      input-per-mtok: 0 USD
      output-per-mtok: 0 USD
      per: {images: 0.003 USD}
  on-the-desk:
    description: A model this machine runs.
    served-by:
      - {runtime: local-runner, endpoint: local}
"""


def rows_of(tmp_path: Path) -> Any:
    (tmp_path / "models").mkdir()
    (tmp_path / "models" / "catalog.yaml").write_text(ROWS, encoding="utf-8")
    return load_catalogue(workspace=tmp_path)


def test_a_row_only_a_deployment_serves_is_not_on_this_machine_and_in_no_region(tmp_path: Path) -> None:
    """A deployment is a host's fleet and not this machine, whatever it is called, and a
    line that names no region is in none: a workspace whose data may not leave the box is
    refused it, and a `data-stays-in:` compared with its regions finds nothing.

    Mutation, measured: reading a line with no `endpoint:` as local fails this.
    """
    rows = rows_of(tmp_path)
    served, placed, local = (rows.get(n) for n in ("self-served", "placed", "on-the-desk"))
    assert served is not None and placed is not None and local is not None
    assert served.deployments == ("chat-a", "chat-b") and local.deployments == ()
    assert served.served_locally is False and served.served_elsewhere is True
    assert served.regions == frozenset() and served.runtimes == frozenset()
    assert placed.regions == {("https://models.example.org", "us-east")}
    kept_here = {"must-stay-on-this-machine": True}
    ok, why = served.satisfies(kept_here)
    assert not ok and "is only reachable over the network" in why
    assert local.satisfies(kept_here) == (True, "")


def test_a_row_priced_by_the_unit_has_no_price_in_tokens_alone(tmp_path: Path) -> None:
    """Its tokens are free and its pictures are not, so two token figures cannot say what
    a call costs; a call that says what it carried can.

    Mutation, measured: billing the tokens alone answers 0, the price of a cap that can
    never be reached.
    """
    rows = rows_of(tmp_path)
    assert rows.price_of("placed", 1_000_000, 1_000_000) is None
    drawn = Counted(1000, 0, quantities={"images": 2}, counts=frozenset({"text-tokens", "images"}))
    assert rows.price_of("placed", 1000, 0, counted=drawn) == pytest.approx(0.006)
