"""Every section of a serving table is decided in every port, or says why it is not.

`spec/serving-fit.yaml`, `spec/hardware-fit.yaml`, `spec/serving-change.yaml`,
`spec/serving-gate.yaml` and `spec/serving-ir.yaml` are read by three languages. A
section that decides something is decided by all three; one that only a host's piece
consults is not, and that is a decision too. This is the register of which is which, so
that a section added to a table is not quietly read by Rust alone.

A section in neither list, in both, or no longer in its table fails; so does a decider
missing from either port, one that no section names, and a Rust file that is gone or
never reads the section it is said to read.

Mutations, measured: a section added to a copy of a table, one listed twice, and one
taken out of its table each fail `faults`, which `test_the_register_notices` repeats.
"""

from __future__ import annotations

import importlib
import re
import sys
from collections.abc import Mapping
from pathlib import Path
from typing import Any

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

import serving_kit as kit  # noqa: E402
from pact_adapters import slo  # noqa: E402
from pact_adapters.limits import seconds  # noqa: E402
from pact_adapters.serving import tables  # noqa: E402

#: Sections every port decides, and the deciders that do, as `<module>.<function>` of
#: `pact_adapters/serving/`. The second port has the same function in the module of the
#: same name, spelt its way.
DECIDED: dict[str, dict[str, tuple[str, ...]]] = {
    "fit": {
        "quantities": ("amounts.decide_quantity",),
        "rates": ("amounts.decide_rate",),
        "admission": ("amounts.decide_admission",),
        "pace": ("amounts.decide_pace",),
        "layouts": ("layouts.decide_layout",),
        "shares": ("shares.decide_share",),
        "replicas": ("replicas.decide_replicas",),
        "devices": ("devices.decide_device",),
        "versions": ("versions.decide_version",),
        "cadences": ("cadences.decide_cadence",),
    },
    "hardware": {
        # A size is read wherever a parameter count is, and a memory wherever an
        # amount is; what does not read is the same reader's answer.
        "sizes": ("budget.decide_weights",),
        "not-sizes": ("budget.decide_weights",),
        "memories": ("budget.decide_hardware", "budget.decide_unit"),
        "not-memories": ("budget.decide_hardware", "budget.decide_unit"),
        "fits": ("budget.decide_hardware",),
        # The sides, the rounding and what an unknown term does. Which terms a pool
        # has is worked out from its catalogue, and the case is handed them.
        "budget": ("budget.decide_unit", "budget.decide_weights"),
        "weights": ("budget.decide_weights",),
        "units": ("budget.decide_unit",),
    },
    "change": {
        "classes": ("planner.decide_change_class",),
        "topology": ("planner.decide_topology", "planner.decide_change_class"),
        "platform-inputs": ("planner.decide_platform_input", "planner.decide_lock_input"),
        "lock-inputs": ("planner.decide_lock_input",),
        "starts-nothing": ("planner.decide_starts_nothing",),
        "not-diffed": ("planner.decide_diffed",),
        "drift-families": ("planner.decide_drift_family",),
        "writers": ("planner.decide_writer",),
    },
    "gate": {
        "triggers": ("planner.decide_gate_need",),
        "minimum-cases": ("planner.decide_minimum_cases",),
    },
    "ir": {
        "spec-to-ir": ("planner.decide_ir_row",),
        "ceilings": ("planner.decide_ceiling",),
        "proposal-targets": ("planner.decide_proposal_target",),
        "backoff": ("planner.decide_backoff",),
        "worth-it-over-default": ("planner.decide_worth_it_over",),
    },
}

#: Sections only a host's own pieces consult: the Rust file that reads each, and why no
#: other port decides it.
HOST_ONLY: dict[str, dict[str, tuple[str, str]]] = {
    "fit": {
        "carriers": (
            "crates/pact-render/src/harness.rs",
            "which thin piece of `pact` may carry a field a render target cannot hold; only "
            "a render asks, and no port renders",
        ),
        "launch-variables": (
            "crates/pact-render/src/launch.rs",
            "the closed list of what a substrate tells a process as it starts, written into "
            "an engine's command by a render, and no port writes one",
        ),
        "references": (
            "crates/pact-render/src/launch.rs",
            "the roots a value of an engine's launch may refer to, followed while its command "
            "is written; a port is never handed an engine record to follow them in",
        ),
        "feels": (
            "crates/pact-control/src/demand/derive.rs",
            "the lengths one word of `feel:` stands for: a list and no rule. The Python port "
            "reports a run against the same lengths as `slo.FEELS`, held equal below, and the "
            "TypeScript port names `feel` as a line it enforces nothing from",
        ),
        "served-first-feels": (
            "crates/pact-loader/src/serving/callers.rs",
            "which feels go ahead when calls wait: a list the checker derives a deployment's "
            "caller classes from, and no port checks a catalogue",
        ),
        "kind-answers": (
            "crates/pact-ir/src/plan/recommend.rs",
            "which calls a deployment of each kind of model answers: read while `pact plan` "
            "composes an arrangement, and no port composes one",
        ),
        "stage-contract": (
            "crates/pact-control/src/walker/dispatch.rs",
            "the envelope the walker writes between two stages of a served route; a port calls "
            "a served model at its front door and never one stage of it",
        ),
    },
    "hardware": {},
    "change": {
        "fencing": (
            "crates/pact-control/src/change/classes.rs",
            "how the writers of a running deployment take turns, by leases, generations and "
            "clocks; `change/fence.rs` applies it to one write, and no port writes to one",
        ),
    },
    "gate": {},
    "ir": {
        "ir-version": (
            "crates/pact-ir/tests/table_cases.rs",
            "the version of the compiled IR, which no port builds or reads. The crate writes "
            "its own constant, `IR_VERSION`, and the test named here is what reads the line "
            "and holds the two equal",
        ),
        "namespaces": (
            "crates/pact-ir/src/ir/mod.rs",
            "the op namespaces a compiled IR states and its consumer admits; no port builds an "
            "IR or takes one in",
        ),
        "levels": (
            "crates/pact-ir/src/ir/mod.rs",
            "the lowering order and what the nodes of each level are, read while the IR is "
            "built from a resolved deployment, which no port has",
        ),
        "agent-ops": (
            "crates/pact-ir/src/ir/mod.rs",
            "what each element of a workspace is as a reference at the top of the IR, read by "
            "the builder alone",
        ),
        "predictors": (
            "crates/pact-ir/src/ir/mod.rs",
            "the closed list of what may predict, each a body of code in Rust that a row only "
            "names; a port that listed them could run none",
        ),
    },
}


def faults(
    read: Mapping[str, Mapping[str, Any]],
    decided: Mapping[str, Mapping[str, Any]],
    host_only: Mapping[str, Mapping[str, Any]],
) -> list[str]:
    """What is wrong between the tables and the register, one line for each section."""
    wrong: list[str] = []
    for table in sorted({*read, *decided, *host_only}):
        written = set(read.get(table, {}))
        by_all, by_host = set(decided.get(table, {})), set(host_only.get(table, {}))
        wrong += [f"{table} `{s}:` is in neither list" for s in sorted(written - by_all - by_host)]
        wrong += [f"{table} `{s}:` is in both lists" for s in sorted(by_all & by_host)]
        wrong += [f"{table} `{s}:` is not in its table" for s in sorted((by_all | by_host) - written)]
    return wrong


def the_tables() -> dict[str, dict[str, Any]]:
    return {name: dict(read()) for name, read in kit.TABLES.items()}


def test_every_section_is_in_one_list_and_in_its_table() -> None:
    assert not (wrong := faults(the_tables(), DECIDED, HOST_ONLY)), "\n".join(wrong)


def test_the_register_notices() -> None:
    more = the_tables()
    more["change"]["a-section-somebody-added"] = []
    assert faults(more, DECIDED, HOST_ONLY) == ["change `a-section-somebody-added:` is in neither list"]
    fewer = the_tables()
    del fewer["ir"]["predictors"]
    assert faults(fewer, DECIDED, HOST_ONLY) == ["ir `predictors:` is not in its table"]
    twice = {**HOST_ONLY, "gate": {"triggers": ("", "")}}
    assert faults(the_tables(), DECIDED, twice) == ["gate `triggers:` is in both lists"]


def deciders() -> list[str]:
    return sorted({d for sections in DECIDED.values() for named in sections.values() for d in named})


@pytest.mark.parametrize("name", deciders())
def test_a_named_decider_is_in_both_ports(name: str) -> None:
    module, function = name.split(".")
    here = importlib.import_module(f"pact_adapters.serving.{module}")
    assert callable(getattr(here, function, None)), f"the Python port has no `{name}`"
    there = "decide" + "".join(w.capitalize() for w in function.removeprefix("decide_").split("_"))
    source = (kit.PORT / "src" / "serving" / f"{module}.ts").read_text(encoding="utf-8")
    assert re.search(rf"^export function {there}\(", source, re.M), f"the TypeScript port has no `{there}`"


def test_no_decider_of_these_tables_is_left_out() -> None:
    """The other way round: a decider no section names decides nothing anybody listed."""
    there_are = {
        f"{module}.{function}"
        for module in {d.split(".")[0] for d in deciders()}
        for function in vars(importlib.import_module(f"pact_adapters.serving.{module}"))
        if function.startswith("decide_")
    }
    assert there_are == set(deciders())


@pytest.mark.parametrize(
    "section, file, why",
    [(s, f, w) for sections in HOST_ONLY.values() for s, (f, w) in sections.items()],
)
def test_a_host_only_section_has_a_reader_and_a_reason(section: str, file: str, why: str) -> None:
    """The section is asked for by name in the file's code: a comment about it reads
    nothing."""
    code = re.sub(r"//.*", "", (kit.REPO / file).read_text(encoding="utf-8"))
    assert f'"{section}"' in code, f"{file} never reads `{section}:`"
    assert len(why.split()) >= 10, f"`{section}:` needs a reason and not a word"


def test_a_reason_is_given_once() -> None:
    reasons = [why for sections in HOST_ONLY.values() for _, why in sections.values()]
    assert len(set(reasons)) == len(reasons)


def test_a_feel_is_the_same_lengths_in_the_table_and_in_a_report() -> None:
    """Mutation, measured: one figure of `slo.FEELS` changed fails this."""
    written = {
        row["feel"]: (seconds(row["first-reply-within"]), seconds(row["finishes-within"]))
        for row in tables.fit()["feels"]
    }
    assert written == slo.FEELS
    assert len(written) == len(tables.fit()["feels"]), "a feel is written once"


def test_the_feels_served_first_are_feels() -> None:
    first = tables.fit()["served-first-feels"]
    assert first
    assert set(first) <= set(slo.FEELS)
