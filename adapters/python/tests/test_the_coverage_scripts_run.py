"""The two coverage scripts run to the end, on the schema as it is today.

`docs/97` rests on `scripts/primitive-coverage.py` (every keyword and every
closed word is assigned the primitives it is made of) and
`scripts/pattern-coverage.py` (every operation of the kernel earns its place).
Each is built to STOP when the schema or the kernel gains something nobody
decided about, and for the whole of the serving work nobody saw them stop: no
test ran them. One had stopped at 140 groups without a row and the other at
eleven operations no pattern uses.

`pattern-coverage.py` now excuses an operation only when every field that
carries it belongs to a host's catalogue, and works that out from the schema.
The tests below hold that computation as well as its result: an operation an
agent's files can write is never excused, and there is no list to add one to.
"""

from __future__ import annotations

import importlib.util
import re
import subprocess
import sys
from pathlib import Path
from types import ModuleType
from typing import Any

import pytest
import yaml

REPO = Path(__file__).resolve().parents[3]


def _run(script: str, *args: str, cwd: Path = REPO) -> subprocess.CompletedProcess[str]:
    return subprocess.run([sys.executable, str(REPO / "scripts" / script), *args],
                          cwd=cwd, capture_output=True, text=True)


def _patterns() -> ModuleType:
    spec = importlib.util.spec_from_file_location("pattern_coverage", REPO / "scripts/pattern-coverage.py")
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _schema() -> dict[str, Any]:
    return yaml.safe_load((REPO / "spec/schema.yaml").read_text())["groups"]


def test_every_keyword_and_every_closed_word_has_its_primitives() -> None:
    ran = _run("primitive-coverage.py")
    assert ran.returncode == 0, ran.stderr
    schema = _schema()
    keywords = sum(len(g.get("fields") or {}) for g in schema.values())
    closed = [f["choices"] for g in schema.values() for f in (g.get("fields") or {}).values() if f.get("choices")]
    words = sum(map(len, closed))
    assert f"keywords mapped: {keywords} unmapped: 0" in ran.stdout
    assert f"closed choices mapped: {words} " in ran.stdout
    # The docstring says how many, and a number in a docstring goes stale in silence.
    said = (REPO / "scripts/primitive-coverage.py").read_text()
    assert f"closes {len(closed)} of its fields over a fixed list of words ({words} words" in said, (
        f"the docstring's figures are not today's: {len(closed)} fields, {words} words")


def test_a_group_nobody_decided_about_stops_the_script(tmp_path: Path) -> None:
    (tmp_path / "spec").mkdir()
    (tmp_path / "spec/kernel.yaml").write_text((REPO / "spec/kernel.yaml").read_text())
    schema = yaml.safe_load((REPO / "spec/schema.yaml").read_text())
    schema["groups"]["invented-group"] = {"fields": {"invented": {"type": "text"}}}
    (tmp_path / "spec/schema.yaml").write_text(yaml.safe_dump(schema))
    ran = _run("primitive-coverage.py", cwd=tmp_path)
    assert ran.returncode != 0 and "invented-group" in ran.stderr


def test_every_operation_is_used_by_a_pattern_or_is_a_hosts_alone() -> None:
    ran = _run("pattern-coverage.py")
    assert ran.returncode == 0, ran.stderr
    kernel = yaml.safe_load((REPO / "spec/kernel.yaml").read_text())["ops"]
    counted = re.search(r"kernel operations: (\d+) used by a pattern: (\d+) only in a host's catalogue: (\d+)",
                        ran.stdout)
    assert counted, ran.stdout
    total, used, hosts = map(int, counted.groups())
    assert total == len(kernel) == used + hosts
    # The patterns used 76 before a host had a catalogue to write. Being a host's
    # is no reason for an operation a pattern DID use to stop being used.
    assert used >= 76, f"only {used} operations are used by a pattern; it was 76"


def test_one_line_an_agent_can_write_ends_the_excuse() -> None:
    patterns, schema = _patterns(), _schema()
    excused = patterns.catalogue_only(schema)
    assert "allowance.devices" in excused
    # An operation an agent's files write is not excused, whatever else carries it.
    assert not excused & {"allowance.quantity", "flow.then", "store.scope", "check.digest"}
    # An operation written as syntax has no field, and is never excused.
    assert "shape.one-of" not in excused
    schema["agent"]["fields"]["invented"] = {"type": "integer", "kernel-op": "allowance.devices"}
    assert "allowance.devices" not in patterns.catalogue_only(schema)


def test_an_operation_no_pattern_uses_stops_the_script(monkeypatch: pytest.MonkeyPatch) -> None:
    patterns = _patterns()
    monkeypatch.setitem(patterns.OPS, "flow.invented", ("Flow", "nothing", "nothing", []))
    with pytest.raises(AssertionError, match="flow.invented"):
        patterns.main([])
