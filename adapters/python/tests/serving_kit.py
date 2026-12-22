"""One question put to every port of the serving tables.

A **decider** is a function from one JSON case to one JSON answer, under one name
in every port (`docs/101-SERVING-THE-MODELS-AGENTS-BIND.md` §11). This file is how a
test asks the Python port and the TypeScript port the same thing:

* `decide(name, case)` asks this port, through the function a host or a run calls;
* `typescript(name, cases)` asks the other one, through `read-serving.mts`;
* `rows(table, section)` is a section of a spec table as written, and
  `cases(fixture)` the shared cases of `tests/conformance/<fixture>.json`.

A case may name a whole table by its word: `"table": "change"` is
`spec/serving-change.yaml` parsed, because a fixture that carried a copy of a
table would go on passing after the table changed. `answered` turns
a row's text (`yes`, `unknown`, `0.10`) into the value an answer holds.
"""

from __future__ import annotations

import json
import shutil
import subprocess
from collections.abc import Callable, Iterable, Mapping
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import pytest

from pact_adapters import selection
from pact_adapters.harness import RunResult
from pact_adapters.limits import seconds
from pact_adapters.serving import (
    amounts, binding, budget, cadences, devices, layouts, planner, prices, replicas, shares,
    statistic, tables, trace, versions,
)
from pact_adapters.serving.counted import Counted

REPO = Path(__file__).resolve().parents[3]
FIXTURES = REPO / "tests" / "conformance"
PORT = REPO / "adapters" / "typescript"

#: The tables a case may name, and what reads each.
TABLES: dict[str, Callable[[], dict[str, Any]]] = {
    "fit": tables.fit,
    "hardware": tables.hardware,
    "change": tables.change,
    "gate": tables.gate,
    "ir": tables.ir,
}

#: The fixtures, and the deciders each may hold cases for.
FILES: dict[str, frozenset[str]] = {
    "serving-fit": frozenset({
        "quantity", "rate", "admission", "pace", "version", "cadence", "layout", "share",
        "replicas", "device", "weights", "unit", "hardware",
    }),
    "statistics": frozenset({"statistic", "speed-line"}),
    "prices": frozenset({"bill", "can-price"}),
    "traces": frozenset({"trace"}),
    "bindings": frozenset({"bind"}),
    "serving-tables": frozenset({
        "change-class", "topology", "platform-input", "lock-input", "starts-nothing", "diffed", "drift-family", "writer",
        "gate-need", "ir-row", "backoff", "ceiling", "minimum-cases", "worth-it-over",
        "proposal-target",
    }),
}


def _not_here(name: str) -> NotImplementedError:
    return NotImplementedError(f"`{name}` is not decided here yet")


def _statistic(case: Mapping[str, Any]) -> dict[str, Any]:
    said = statistic.held(case["measured"], case["promised"])
    if said is None:
        raise _not_here("statistic")
    return {"holds": said.holds, "coverage": said.coverage, "says": said.says}


def _speed_line(case: Mapping[str, Any]) -> dict[str, Any]:
    # Through the door a run uses, so the figure is judged before its statistic.
    value = case["value"]
    entry = SimpleNamespace(
        first_words_ms=None if value is None else seconds(value) * 1000.0,
        first_words_statistic=case["statistic"] or "",
    )
    line = selection.parse(case["written"], benchmarks={})
    holds, says = selection.held_before(line, entry, case["measured-at"])
    return {"holds": holds, "says": says}


def _bill(case: Mapping[str, Any]) -> dict[str, Any]:
    said = prices.bill(case["cost"] or {}, Counted.from_json(case["counted"]))
    if said is None:
        raise _not_here("bill")
    if said.money is None:
        return {"unpriced": said.unpriced}
    return {"money": said.money, "currency": said.currency}


def _can_price(case: Mapping[str, Any]) -> dict[str, Any]:
    said = prices.can_price(case["cost"] or {}, frozenset(case["counts"]))
    if said is None:
        raise _not_here("can-price")
    return {"prices": said.prices, "unpriced": None if said.prices else said.unpriced}


def _trace(case: Mapping[str, Any]) -> "dict[str, Any] | None":
    ran = RunResult(output="")
    for call in case["calls"]:
        counted = None if call["counted"] is None else Counted.from_json(call["counted"])
        transport = SimpleNamespace(counted=lambda counted=counted: counted)
        trace.record(ran, transport, call["started"], call["ended"])
    return trace.run_of(case["case"], case["agent"], ran)


def _bind(case: Mapping[str, Any]) -> dict[str, Any]:
    return binding.bind(case["demand"], case["catalogue"], case["row"], case["reuse"])


#: Every decider, by the name it has in `adapters/typescript/src/serving/index.ts`.
DECIDERS: dict[str, Callable[[Mapping[str, Any]], "dict[str, Any] | None"]] = {
    "quantity": amounts.decide_quantity,
    "rate": amounts.decide_rate,
    "admission": amounts.decide_admission,
    "pace": amounts.decide_pace,
    "version": versions.decide_version,
    "cadence": cadences.decide_cadence,
    "layout": layouts.decide_layout,
    "share": shares.decide_share,
    "replicas": replicas.decide_replicas,
    "device": devices.decide_device,
    "weights": budget.decide_weights,
    "unit": budget.decide_unit,
    "hardware": budget.decide_hardware,
    "statistic": _statistic,
    "speed-line": _speed_line,
    "bill": _bill,
    "can-price": _can_price,
    "trace": _trace,
    "bind": _bind,
    "change-class": planner.decide_change_class,
    "topology": planner.decide_topology,
    "platform-input": planner.decide_platform_input,
    "lock-input": planner.decide_lock_input,
    "starts-nothing": planner.decide_starts_nothing,
    "diffed": planner.decide_diffed,
    "drift-family": planner.decide_drift_family,
    "writer": planner.decide_writer,
    "gate-need": planner.decide_gate_need,
    "ir-row": planner.decide_ir_row,
    "backoff": planner.decide_backoff,
    "ceiling": planner.decide_ceiling,
    "minimum-cases": planner.decide_minimum_cases,
    "worth-it-over": planner.decide_worth_it_over,
    "proposal-target": planner.decide_proposal_target,
}


def _with_table(case: Mapping[str, Any]) -> dict[str, Any]:
    """`case`, with a table named by its word put in as the table itself."""
    named = case.get("table")
    return {**case, "table": TABLES[named]()} if isinstance(named, str) else dict(case)


#: The maps whose written order is part of an answer.
_IN_ORDER = ("classes", "pools", "parallel")


def _in_order(case: Mapping[str, Any]) -> dict[str, Any]:
    """`case` with those maps as lists of `[name, value]` where a name is all digits:
    JavaScript would list that name first, wherever it was written."""
    return {k: [list(e) for e in v.items()]
            if k in _IN_ORDER and isinstance(v, Mapping) and any(n.isdigit() for n in v) else v
            for k, v in case.items()}


def decide(name: str, case: Mapping[str, Any]) -> "dict[str, Any] | None":
    """What the Python port answers to `case`."""
    return DECIDERS[name](_with_table(case))


def typescript(
    name: str, cases: Iterable[Mapping[str, Any]], data: "Mapping[str, Any] | None" = None
) -> list[Any]:
    """What the TypeScript port answers to each of `cases`, in order.

    `data` is what every case shares; a case's own entry of the same name wins. A
    table every case names crosses once.
    """
    if shutil.which("node") is None:
        pytest.skip("node is not on PATH, so the second port cannot be asked")
    asked = [dict(c) for c in cases]
    shared = dict(data or {})
    named = {c["table"] for c in asked if isinstance(c.get("table"), str)}
    if len(named) == 1 and all(isinstance(c.get("table"), str) for c in asked):
        shared["table"] = TABLES[named.pop()]()
        for case in asked:
            del case["table"]
    ran = subprocess.run(
        ["node", "--experimental-strip-types", "--no-warnings", str(PORT / "read-serving.mts")],
        input=json.dumps({"decider": name, "cases": [_in_order(_with_table(c)) for c in asked], "data": shared}),
        capture_output=True, text=True, timeout=120,
    )
    assert ran.returncode == 0, ran.stderr
    answers = json.loads(ran.stdout)
    assert len(answers) == len(asked), f"{len(asked)} cases asked, {len(answers)} answered"
    return answers


def rows(table: str, section: str) -> Any:
    """A section of a spec table, every scalar the text it is written as."""
    return TABLES[table]()[section]


def cases(fixture: str, *deciders: str) -> list[dict[str, Any]]:
    """The cases of `tests/conformance/<fixture>.json`, or those of some deciders."""
    held = json.loads((FIXTURES / f"{fixture}.json").read_text(encoding="utf-8"))["cases"]
    return [c for c in held if not deciders or c["decider"] in deciders]


def answered(written: Any) -> Any:
    """What a table's text means in an answer: `yes` is true, `unknown` is null, and a
    figure is a number. Any other word, and every list and map of them, stays itself."""
    if isinstance(written, Mapping):
        return {k: answered(v) for k, v in written.items()}
    if isinstance(written, list):
        return [answered(v) for v in written]
    if written in ("yes", "no"):
        return written == "yes"
    if written == "unknown":
        return None
    try:
        return float(written)
    except (TypeError, ValueError):
        return written
