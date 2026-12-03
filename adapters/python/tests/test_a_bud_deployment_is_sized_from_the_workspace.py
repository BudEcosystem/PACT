"""P25: what Bud's Deploy form sizes a deployment by comes from the workspace (`serving.typical-*` and the targets
PACT already has), and an export writes the deployment's figures back there."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path

from pact_adapters import bud_prompt_config as bud
from pact_adapters.bud_prompt_config.models import deploy_figures
from pact_adapters.loader import pact_binary
from test_a_bud_agent_comes_back_as_entries_pact_reads import (
    CLOUD_DEP,
    LOCAL_DEP,
    _bundle,
    _payload,
    _write,
)

ALL = {
    "serving": {
        "typical-input": "2k",
        "typical-output": 300,
        "typical-at-once": 10,
        "runs-at-once-at-most": 20,
    },
    "limits": {"first-reply-within": "1s", "per-word-under": "50ms"},
    "settings": {"call-times-out-after": "30s"},
}


def _values(figures: dict) -> dict:
    return {k: v["value"] for k, v in figures.items()}


def _errors(root: Path) -> list:
    r = subprocess.run(
        [str(pact_binary()), "check", "--json", str(root)],
        capture_output=True,
        text=True,
    )
    return [
        d
        for d in json.loads(r.stdout or "{}").get("diagnostics", [])
        if d["severity"] == "error"
    ]


def test_every_figure_the_agent_states_reaches_the_deploy_form_with_where_it_came_from():  # TC-DEP-46
    figures = deploy_figures(ALL)
    assert _values(figures) == {
        "concurrent_requests": 10,
        "avg_context_length": 2000,
        "avg_sequence_length": 300,
        "ttft": 1000,
        "e2e_latency": 30,
        "per_session_tokens_per_sec": 27,
    }
    assert figures["concurrent_requests"]["from"] == "serving.typical-at-once"
    assert figures["ttft"]["from"] == "limits.first-reply-within: 1s"


def test_the_ceiling_sizes_concurrency_only_when_no_typical_is_written():  # TC-DEP-47
    assert deploy_figures({"serving": {"runs-at-once-at-most": 4}}) == {
        "concurrent_requests": {"value": 4, "from": "serving.runs-at-once-at-most"}
    }
    assert (
        deploy_figures({"serving": {"runs-at-once-at-most": 4, "typical-at-once": 2}})[
            "concurrent_requests"
        ]["value"]
        == 2
    )
    assert deploy_figures({}) == {}
    assert (
        deploy_figures(
            {
                "serving": {"typical-input": "a lot"},
                "limits": {"first-reply-within": "soon"},
            }
        )
        == {}
    )


def test_model_match_carries_the_figures():  # TC-DEP-46
    doc = {
        "name": "w",
        "workspace-id": "w",
        "agents": {"a": {"description": "d", **ALL}},
    }
    assert (
        _values(
            bud.facts(doc)["payload"]["agents"]["a"]["model_match"]["deploy_figures"]
        )["ttft"]
        == 1000
    )


def test_an_export_writes_the_deployments_figures_back_unless_the_agent_says_its_own(
    tmp_path: Path,
):  # TC-EXPORT-31
    local = {
        **LOCAL_DEP,
        "deploy_config": {
            "concurrent_requests": 8,
            "avg_context_length": 4000,
            "avg_sequence_length": 500,
            "ttft": [800, 1000],
            "per_session_tokens_per_sec": [20, 30],
            "e2e_latency": [20, 30],
        },
    }
    p = _payload([_bundle(deployment=local)], None)
    agent = p["files"]["agents/desk.yaml"]
    assert agent["serving"]["typical-input"] == 4000
    assert agent["serving"]["typical-output"] == 500
    assert agent["serving"]["typical-at-once"] == 8
    assert agent["limits"]["first-reply-within"] == "1000ms"
    assert agent["limits"]["per-word-under"] == "67ms"
    assert agent["settings"]["call-times-out-after"] == "30s"

    doc = _write(tmp_path / "w", p)
    assert _errors(tmp_path / "w") == []
    back = _values(
        bud.facts(doc)["payload"]["agents"]["desk"]["model_match"]["deploy_figures"]
    )
    assert back == {
        "concurrent_requests": 8,
        "avg_context_length": 4000,
        "avg_sequence_length": 500,
        "ttft": 1000,
        "e2e_latency": 30,
        "per_session_tokens_per_sec": 20,
    }

    timed = _bundle(deployment=local)
    timed["prompt_config"] = {
        **timed["prompt_config"],
        "model_settings": {**(timed["prompt_config"].get("model_settings") or {}), "timeout": 12},
    }
    agent = _payload([timed], None)["files"]["agents/desk.yaml"]
    assert agent["settings"]["call-times-out-after"] == "12s"


def test_a_cloud_deployment_carries_only_what_bud_keeps_for_it():  # TC-EXPORT-31
    cloud = {
        **CLOUD_DEP,
        "deploy_config": {
            "concurrent_requests": 5,
            "avg_context_length": 1000,
            "avg_sequence_length": 200,
        },
    }
    agent = _payload([_bundle(deployment=cloud)], None)["files"]["agents/desk.yaml"]
    assert {
        k: agent["serving"][k]
        for k in ("typical-input", "typical-output", "typical-at-once")
    } == {
        "typical-input": 1000,
        "typical-output": 200,
        "typical-at-once": 5,
    }
    assert "first-reply-within" not in (agent.get("limits") or {})
    assert (
        _payload([_bundle(deployment=CLOUD_DEP)], None)["files"]["agents/desk.yaml"]
        .get("serving", {})
        .get("typical-input")
        is None
    )


def test_a_typical_figure_above_the_agents_own_ceiling_is_written_as_the_deployment_has_it(tmp_path: Path):  # TC-EXPORT-32
    local = {
        **LOCAL_DEP,
        "deploy_config": {"concurrent_requests": 50, "avg_context_length": 40000, "avg_sequence_length": 32000},
    }
    b = _bundle(deployment=local, concurrency=[1, 4])
    b["prompt_config"] = {
        **b["prompt_config"],
        "model_settings": {**(b["prompt_config"].get("model_settings") or {}), "max_tokens": 4096},
    }
    p = _payload([b], None)
    serving = p["files"]["agents/desk.yaml"].get("serving") or {}
    assert (serving["typical-input"], serving["typical-output"], serving["typical-at-once"]) == (40000, 32000, 50)
    assert not [n for n in p["not_carried"] if str(n.get("field") or "").startswith("serving.typical-")]

    _write(tmp_path / "w", p)
    r = subprocess.run([str(pact_binary()), "check", "--json", str(tmp_path / "w")], capture_output=True, text=True)
    diagnostics = json.loads(r.stdout or "{}").get("diagnostics", [])
    p25 = {"loader/usually-more-at-once-than-it-may-run", "loader/a-typical-answer-longer-than-it-may-be",
           "loader/a-typical-call-bigger-than-the-model-holds"}
    assert {d["rule"] for d in diagnostics if d["rule"] in p25} == p25
    assert {d["severity"] for d in diagnostics if d["rule"] in p25} == {"warning"}
    assert not [d["rule"] for d in diagnostics if d["severity"] == "error"]
