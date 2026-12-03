"""`pact-import --json`: what an import did not carry, in the shape `pact check --json` prints.

A host that imports a Pydantic AI agent spec for somebody shows them what did not come
across, in its own screens. The words `in_words()` prints are for a person and are
reworded when they read badly, so the host reads the same report as data: one object,
`{diagnostics, errors, warnings, notes, egress}`, each key that did not come across a
diagnostic with the stable rule id, the source file and the line the key is on. The
exit code is the same as without `--json`: 1 only for a key left out with no note.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from pact_adapters.importing import ImportReport, main as pact_import, where_in  # noqa: E402

SPEC = """\
name: support
model: openai:gpt-4o
instructions: Help the customer.
retries: 4
capabilities:
  - WebSearch
  - ReinjectSystemPrompt
"""


def _spec(tmp_path: Path) -> Path:
    path = tmp_path / "support.yaml"
    path.write_text(SPEC, encoding="utf-8")
    return path


def _object(capsys: pytest.CaptureFixture[str]) -> dict:
    out = capsys.readouterr().out
    try:
        return json.loads(out)
    except json.JSONDecodeError:
        pytest.fail(f"stdout is not one JSON object:\n{out}")


def test_what_did_not_come_across_is_a_diagnostic_on_the_line_it_was_written(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = _spec(tmp_path)
    assert pact_import([str(source), "--as", "pydantic-ai-spec", "--json"]) == 0
    said = _object(capsys)
    assert set(said) >= {
        "diagnostics",
        "errors",
        "warnings",
        "notes",
        "egress",
        "imported",
    }
    assert said["errors"] == 0 and said["egress"] is None
    by_rule = {}
    for d in said["diagnostics"]:
        assert set(d) == {
            "severity",
            "rule",
            "message",
            "fix",
            "file",
            "line",
            "column",
            "related",
            "agent",
        }
        by_rule.setdefault(d["rule"], []).append(d)
    lost = {d["message"].split("`")[1]: d for d in by_rule["import/cannot-come-across"]}
    assert lost["retries"]["line"] == 4 and lost["retries"]["column"] == 1
    assert lost["capabilities.ReinjectSystemPrompt"]["line"] == 7
    assert all(
        d["severity"] == "warning" and d["agent"] == "support" for d in lost.values()
    )
    assert all(d["severity"] == "note" for d in by_rule["import/still-to-write"])
    assert said["warnings"] == sum(
        1 for d in said["diagnostics"] if d["severity"] == "warning"
    )
    assert said["imported"]["name"] == "support"


def test_with_out_the_object_names_the_files_written_and_the_agent(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    tree = tmp_path / "tree"
    tree.mkdir()
    (tree / "workspace.yaml").write_text(
        "name: t\ndescription: A tree.\n", encoding="utf-8"
    )
    assert (
        pact_import(
            [
                str(_spec(tmp_path)),
                "--as",
                "pydantic-ai-spec",
                "--out",
                str(tree),
                "--json",
            ]
        )
        == 0
    )
    said = _object(capsys)
    assert said["written"] == ["agents/support.yaml"]
    assert {d["agent"] for d in said["diagnostics"]} == {"support"}


def test_a_refused_import_is_one_object_with_one_error(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    bad = tmp_path / "bad.yaml"
    bad.write_text("- just\n- a list\n", encoding="utf-8")
    assert pact_import([str(bad), "--as", "pydantic-ai-spec", "--json"]) == 1
    said = _object(capsys)
    assert (
        said["errors"] == 1
        and said["diagnostics"][0]["rule"] == "import/nothing-imported"
    )


def test_a_key_left_out_with_no_note_is_an_error() -> None:
    report = ImportReport(
        kind="x", seen=("kept", "forgotten"), mapped={"kept": "agent `name:`"}
    )
    said = report.diagnostics("x.yaml", "kept: 1\nforgotten: 2\n")
    assert said["errors"] == 1
    assert said["diagnostics"][0]["rule"] == "import/left-out-with-no-note"
    assert said["diagnostics"][0]["line"] == 2


def test_a_key_that_is_not_in_the_file_has_no_line() -> None:
    assert where_in("a: 1\n", "b") == (None, None)
    assert where_in("", "a") == (None, None)
    assert where_in("a:\n  b: 1\n", "a.b") == (2, 3)
