"""Every operation of the kernel is something a person can write (`docs/100` §9.2).

The operations of the seven primitives are listed in `spec/kernel.yaml`, and
the number of them is taken from there. A Rust test
already holds each to a field of the schema or to a place in the syntax
(`every_kernel_operation_is_written_somewhere.rs`). That is a claim about the
specification. This is the claim about what an author can actually do: for
every operation there is a workspace, shipped in this repository and loading
under `pact check`, in which it is written.

Measured the first time this ran (16 November 2026): 72 of 76. Four were
written in no shipped tree at all: `shape.validate`, `shape.parse`
(`answers-with-mode:`), `allowance.period` (`counted-per:`, `resets-every:`)
and `allowance.value` (`cost-per-request-from:`). `examples/core/refund-desk`
now writes them, so an operation that loses its last written example fails
here.

Serving added eleven that only a host's catalogue writes (21 December 2026), so
the shipped catalogues are read too: `examples/serving` and the trees under
`tests/trees/serving-*` that load on their own. In a catalogue an operation is
found by walking the schema's own groups down from `catalog`, not by the name of
a key: `at-most:` in an agent's limits says nothing about devices, and `memory:`
in one group is not `memory:` in another. For the same reason a key of an
agent's tree vouches only for a field an agent's tree can hold.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path
from typing import Any

import pytest
import yaml

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

sys.path.insert(0, str(Path(__file__).resolve().parent))

from pact_adapters.loader import pact_binary  # noqa: E402
from schema_groups import fields as fields_of  # noqa: E402
from schema_groups import groups, host_only_groups  # noqa: E402

REPO = Path(__file__).resolve().parents[3]

#: An operation an author writes as syntax inside a value rather than as a
#: field of its own (`written-in:` in the kernel), and how it is recognised.
IN_A_VALUE = {
    "shape.one-of": r"\bone of \w",
    "shape.record": r"\blist of \w",
    "shape.stream": r"\bstream of \w",
    "shape.reference": r"\bagent\b",
    "store.read": r"\b(input|steps|remembers)\.\w",
    "shape.render": r"\{\{",
}


def _operations(spec: dict[str, Any]) -> list[str]:
    ops = spec.get("kernel-op", [])
    return [ops] if isinstance(ops, str) else list(ops)


def _fields_by_operation() -> dict[str, set[str]]:
    """For each operation, the fields an agent's own files can write it in."""
    schema = groups()
    hosts = host_only_groups(schema)
    out: dict[str, set[str]] = {}
    for group in schema:
        for name, spec in fields_of(schema, group).items():
            if group not in hosts and not spec.get("host-only"):
                for op in _operations(spec):
                    out.setdefault(op, set()).add(name)
    return out


def _written_in_a_catalogue(shown: Any) -> set[str]:
    """The operations one shown `catalog.yaml` writes, by the group each line is in."""
    schema = groups()
    found: set[str] = set()

    def walk(node: Any, group: str) -> None:
        if not isinstance(node, dict):
            return
        for name, value in node.items():
            spec = fields_of(schema, group).get(name)
            if spec is None:
                continue
            found.update(_operations(spec))
            kind = re.match(r"((?:map of |list of )*)group:([a-z0-9-]+)$", str(spec.get("type")))
            if kind is None:
                continue
            items = [value]
            for layer in re.findall(r"map|list", kind.group(1)):
                items = [below for item in items
                         for below in (item.values() if layer == "map" and isinstance(item, dict)
                                       else item if layer == "list" and isinstance(item, list) else ())]
            for item in items:
                walk(item, kind.group(2))

    walk(shown, "catalog")
    return found


def _catalogues() -> tuple[set[str], int]:
    """The operations written in the shipped host catalogues, and how many of those loaded.

    An overlay tree (one meant to be laid over another by a Rust test) has no
    `catalog.yaml` or does not load alone; neither counts.
    """
    binary = pact_binary()
    if binary is None:
        pytest.skip("build the CLI first: cargo build -p pact-cli")
    found: set[str] = set()
    loaded = 0
    for file in [REPO / "examples/serving/catalog.yaml", *sorted(REPO.glob("tests/trees/serving-*/catalog.yaml"))]:
        shown = subprocess.run([str(binary), "show", str(file.parent)], capture_output=True, text=True)
        if shown.returncode == 0:
            found |= _written_in_a_catalogue(json.loads(shown.stdout))
            loaded += 1
    return found, loaded


def _written() -> tuple[set[str], str, int]:
    """Every setting name, and every text value, of every shipped tree that loads."""
    binary = pact_binary()
    if binary is None:
        pytest.skip("build the CLI first: cargo build -p pact-cli")
    globs = ("examples/**/workspace.yaml", "examples/**/*.pact",
             "tests/conformance/trees/*/*.pact", "tests/trees/*/workspace.yaml")
    roots = sorted({p.parent for g in globs for p in REPO.glob(g)})
    keys: set[str] = set()
    texts: list[str] = []

    def walk(node: Any) -> None:
        if isinstance(node, dict):
            for key, value in node.items():
                keys.add(key)
                walk(value)
        elif isinstance(node, list):
            for item in node:
                walk(item)
        elif isinstance(node, str):
            texts.append(node)

    loaded = 0
    for root in roots:
        shown = subprocess.run([str(binary), "show", str(root)], capture_output=True, text=True)
        if shown.returncode == 0:
            walk(json.loads(shown.stdout))
            loaded += 1
    return keys, "\n".join(texts), loaded


def test_every_operation_is_written_in_a_shipped_tree_that_loads() -> None:
    kernel = yaml.safe_load((REPO / "spec/kernel.yaml").read_text())["ops"]
    fields = _fields_by_operation()
    keys, texts, loaded = _written()
    in_catalogues, catalogues = _catalogues()
    # Floors on what was READ, so a glob that stops matching cannot pass quietly.
    # Counted on 22 December 2026: 75 trees and 25 catalogues.
    assert kernel and loaded >= 70 and catalogues >= 20, (len(kernel), loaded, catalogues)
    unwritten = [
        op for op in kernel
        if not (fields.get(op, set()) & keys)
        and op not in in_catalogues
        and not (op in IN_A_VALUE and re.search(IN_A_VALUE[op], texts, re.M))
    ]
    assert not unwritten, (
        f"{len(kernel) - len(unwritten)} of {len(kernel)} operations are written in a shipped "
        f"tree that loads. Not written anywhere: "
        + "; ".join(f"{op} ({', '.join(sorted(fields.get(op, ()))) or kernel[op].get('written-in', '?')})"
                    for op in unwritten)
        + ". Write each in a workspace under `examples/` — `examples/core/refund-desk` is the "
          "one that exists to hold what nothing else writes, and `examples/serving` is it for "
          "what a host's catalogue writes."
    )


def test_a_line_counts_only_in_the_group_it_belongs_to() -> None:
    """The guard's own teeth: a name in the wrong place writes nothing."""
    devices = {"deployments": {"a": {"pools": {"p": {"runs-on": {"devices": [{"class": "x", "count": 1}]}}}}}}
    assert "allowance.devices" in _written_in_a_catalogue(devices)
    # The same words, one group too high, are nobody's line.
    assert "allowance.devices" not in _written_in_a_catalogue({"deployments": {"a": {"devices": [{"count": 1}]}}})
    # And an agent's tree cannot vouch for what only a host writes.
    agents = _fields_by_operation()
    assert "allowance.devices" not in agents and "actor.unit" not in agents
    assert "at-most" in {f for names in agents.values() for f in names}


def test_the_four_that_nothing_wrote_are_written_in_the_core_example() -> None:
    binary = pact_binary()
    if binary is None:
        pytest.skip("build the CLI first: cargo build -p pact-cli")
    shown = subprocess.run([str(binary), "show", str(REPO / "examples/core/refund-desk")],
                           capture_output=True, text=True, check=True)
    cashier = json.loads(shown.stdout)["agents"]["cashier"]
    assert cashier["answers-with-mode"] == "prompted"
    assert cashier["limits"]["cost-per-request-from"] == "run-inputs.budget"
    assert cashier["limits"]["counted-per"] == "run" and cashier["limits"]["resets-every"] == "1 day"
