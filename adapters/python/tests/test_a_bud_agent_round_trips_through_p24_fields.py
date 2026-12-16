"""The Bud module after P24: export writes no `x-bud`, and import reads P24's fields back.

What an earlier export kept under `x-bud` — how hard the model thinks and for how long, a
call's timeout, serving, the A2A card, voice, validation prompts, a trigger's grouping and
join — now goes to PACT's own fields, or to a `not_carried` line the Export drawer shows.
Each mapping is checked the way Bud uses it: export a bundle, write the tree, let the real
loader check it, and read the drafts back from what `pact show` prints. Import still reads
an earlier export's `x-bud` where a P24 field is absent.
"""

from __future__ import annotations

import json
import subprocess
from pathlib import Path
from typing import Any

import pytest
import yaml

from pact_adapters import bud_prompt_config as bud
from pact_adapters.loader import pact_binary

INPUT = {
    "$defs": {
        "Input": {
            "type": "object",
            "title": "InputSchema",
            "required": ["email"],
            "properties": {
                "email": {"type": "string"},
                "order_ref": {"type": "string"},
            },
        }
    },
    "properties": {"content": {"$ref": "#/$defs/Input"}},
    "required": ["content"],
    "type": "object",
}
OUTPUT = {
    "$defs": {
        "Output": {
            "type": "object",
            "title": "OutputSchema",
            "required": ["decision", "spoken"],
            "properties": {
                "decision": {"type": "string", "pattern": "^(approved|declined)$"},
                "spoken": {"type": "string"},
                "address": {"$ref": "#/$defs/Address"},
            },
        },
        "Address": {
            "type": "object",
            "properties": {"postcode": {"type": "string"}},
            "required": ["postcode"],
        },
    },
    "properties": {"content": {"$ref": "#/$defs/Output"}},
    "required": ["content"],
    "type": "object",
}
VOICE = {
    "enabled": True,
    "interaction": False,
    "stt": {
        "endpoint_id": "00000000-0000-0000-0000-000000000001",
        "language": "en",
        "keyterms": ["Bud"],
    },
    "tts": {
        "endpoint_id": "00000000-0000-0000-0000-000000000002",
        "voice": "alloy",
        "speed": 1.2,
        "language": "en",
    },
    "instructions": "Warm and brief.",
    "turn_detection": {
        "type": "server_vad",
        "eagerness": "auto",
        "silence_ms": 600,
        "max_endpointing_ms": 3000,
    },
    "interruption": {"enabled": False, "min_words": 2},
    "greeting": {
        "mode": "static",
        "text": "Hello, this is the desk.",
        "interruptible": False,
    },
    "structured_output": {"speak_field": "spoken"},
    "idle": {"end_after_silence_ms": 45000},
    "limits": {"max_session_seconds": 900},
    "session_overrides": ["tts.voice"],
}
VOICE_DEPLOYMENTS = {
    "stt": {"name": "prod-stt", "model_uri": "openai/whisper-1"},
    "tts": {"name": "prod-tts", "model_uri": "openai/tts-1"},
}


def _bundle(**over: Any) -> dict[str, Any]:
    config = {
        "system_prompt": "Answer the ticket.",
        "model_settings": {"temperature": 0.4, "reasoning": {"enabled": False}},
        "context_management": {"compaction": "off"},
    }
    config.update(over.pop("config", {}))
    bundle: dict[str, Any] = {
        "bud_name": "desk",
        "display_name": "Desk",
        "description": "Answers tickets.",
        "prompt_config": config,
        "deployment": {"name": "qwen-prod", "model_uri": "qwen2.5-7b-instruct"},
    }
    bundle.update(over)
    return bundle


def _export(
    bundles: list[dict[str, Any]], original: "dict[str, Any] | None" = None
) -> dict[str, Any]:
    env = bud.entries(
        bundles, original, workspace={"name": "desk", "workspace-id": "w-1"}
    )
    assert env["bud_draft_version"] == 2 and env["kind"] == "entries"
    return env["payload"]


def _tree(root: Path, payload: dict[str, Any]) -> tuple[list[str], dict[str, Any]]:
    """The payload as a tree: `pact check`'s errors, and the document `pact show` prints."""
    root.mkdir(parents=True)
    (root / "workspace.yaml").write_text(
        yaml.safe_dump(payload["workspace"] or {"name": "desk", "workspace-id": "w-1"})
    )
    for path, data in bud.serialise(payload).items():
        f = root / path
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_bytes(data)
    pact = str(pact_binary())
    table = str(bud.target_table_path())
    report = json.loads(
        subprocess.run(
            [pact, "check", "--json", "--target", table, str(root)],
            capture_output=True,
            text=True,
        ).stdout
    )
    errors = [
        f"{d['rule']}: {d['message']}"
        for d in report.get("diagnostics", [])
        if d["severity"] == "error"
    ]
    assert report["target"]["silent_losses"] == [], report["target"]["silent_losses"]
    shown = subprocess.run([pact, "show", str(root)], capture_output=True, text=True)
    return errors, (json.loads(shown.stdout) if shown.returncode == 0 else {})


def _round_trip(
    tmp_path: Path, bundle: dict[str, Any]
) -> tuple[dict[str, Any], dict[str, Any], dict[str, Any]]:
    """`(payload, agent as written, drafts read back)`, the tree checked clean on the way."""
    payload = _export([bundle])
    errors, doc = _tree(tmp_path / "tree", payload)
    assert errors == []
    return (
        payload,
        payload["files"]["agents/desk.yaml"],
        bud.drafts(doc)["payload"]["agents"]["desk"],
    )


def _rows(payload: dict[str, Any]) -> dict[str, dict[str, Any]]:
    return {line["row"]: line for line in payload["not_carried"]}


def _x_bud_anywhere(value: Any) -> bool:
    if isinstance(value, dict):
        return "x-bud" in value or any(_x_bud_anywhere(v) for v in value.values())
    if isinstance(value, list):
        return any(_x_bud_anywhere(v) for v in value)
    return False


def _everything() -> dict[str, Any]:
    return _bundle(
        config={
            "input_schema": INPUT,
            "output_schema": OUTPUT,
            "model_settings": {
                "temperature": 0.4,
                "top_p": 0.9,
                "max_tokens": 900,
                "max_completion_tokens": 500,
                "reasoning": {"enabled": True, "effort": "xhigh", "budget_tokens": 400},
                "timeout": 2.5,
                "logprobs": True,
            },
            "stream": True,
            "llm_retry_limit": 4,
            "tool_retry_limit": 2,
            "allow_multiple_calls": False,
            "context_management": {
                "compaction": "auto",
                "compact_threshold": 24000,
                "fold_style": "gist",
            },
            "media_inputs": {"image": {}},
            "a2a_card": {
                "skills": [
                    {
                        "id": "triage",
                        "name": "Triage",
                        "description": "Says how urgent a ticket is.",
                    }
                ],
                "provider": {
                    "organization": "Example Support",
                    "url": "https://support.example.com",
                },
            },
            "voice": VOICE,
            "input_validation": {
                "Input": {"email": {"prompt": "It is a real email address."}}
            },
            "output_validation": {
                "Output": {"decision": {"prompt": "The decision follows the policy."}}
            },
        },
        voice_deployments=VOICE_DEPLOYMENTS,
        concurrency=[2, 8],
        rate_limit=120,
        auto_scale=True,
        caching=True,
        native_tools={
            "atlas_knowledge": {"max_passages": 7},
            "web_search": {"max_results": 3},
        },
        skills=[
            {
                "name": "refunds",
                "files": {
                    "SKILL.md": b"---\nname: refunds\ndescription: How.\nversion: 2\n---\nBody\n"
                },
            }
        ],
        external_agents=[
            {
                "name": "Remote",
                "url": "https://remote.example.com/a2a/",
                "description": "Far away.",
            }
        ],
        triggers=[
            {
                "name": "Tickets",
                "provider": "zendesk",
                "event_types": ["ticket.created", "comment.created"],
                "grouping_label": "$.ticket.id",
                "ttl_seconds": 7200,
                "join": {
                    "require_all": ["ticket.created", "comment.created"],
                    "timeout_seconds": 300,
                    "on_timeout": "partial",
                },
                "connection_name": "zendesk-prod",
            }
        ],
        channels=[{"provider": "slack", "reached_in": "#support"}],
    )


# ── 1. nothing under x-bud ────────────────────────────────────────────────────────────────


def test_a_bundle_that_sets_everything_writes_no_x_bud_and_checks_clean(tmp_path: Path):
    payload = _export([_everything()])
    assert not any(
        _x_bud_anywhere(v) for v in payload["files"].values() if isinstance(v, dict)
    )
    assert not any(b"x-bud" in v for v in bud.serialise(payload).values())
    errors, _ = _tree(tmp_path / "tree", payload)
    assert errors == []
    for line in payload["not_carried"]:
        assert set(line) >= {"agent", "entity", "kind", "row", "what", "why"}, line
        assert (
            line["kind"] in ("not_carried", "left_out", "moved")
            and line["agent"] == "desk"
        )


def test_an_original_agents_x_bud_is_not_carried_forward_and_an_untouched_port_keeps_its_own():
    original = {
        "name": "desk",
        "workspace-id": "w-1",
        "agents": {
            "desk": {
                "description": "Answers tickets.",
                "instructions": "Hi",
                "x-bud": {"settings": {"stream": True}, "notes": ["old"]},
            }
        },
        "ports": {
            "old-hook": {
                "kind": "event",
                "through": "github",
                "answers": "desk",
                "x-bud": {"ttl_seconds": 60},
            },
        },
    }
    payload = _export([_bundle(key="desk")], {"document": original, "keys": {}})
    assert "x-bud" not in payload["files"]["agents/desk.yaml"]
    assert "ports/old-hook.yaml" not in payload["files"]
    assert {"kind": "ports", "key": "old-hook"} not in payload["remove"]


# ── 2. the catalogue ──────────────────────────────────────────────────────────────────────


def test_a_catalogue_the_export_makes_says_version_1_and_leaves_the_originals_rows_alone():
    original = {
        "name": "desk",
        "workspace-id": "w-1",
        "agents": {"desk": {"description": "d", "instructions": "Hi"}},
        "models": {
            "version": 1,
            "default": "mine",
            "models": {"mine": {"also-known-as": ["acme/mine"], "x-bud": {}}},
        },
    }
    bundle = _bundle(
        key="desk", deployment={"name": "gpt", "model_uri": "openai/gpt-4.1"}
    )
    catalog = _export([bundle], {"document": original, "keys": {}})["files"][
        "models/catalog.yaml"
    ]
    assert catalog == {
        "version": 1,
        "models": {"gpt-4-1": {"also-known-as": ["openai/gpt-4.1"]}},
    }


# ── 3. each P24 mapping, out and back ─────────────────────────────────────────────────────


@pytest.mark.parametrize(
    "reasoning, word, effort",
    [
        ({"enabled": False}, "none", None),
        ({"enabled": True, "effort": "minimal"}, "minimal", "minimal"),
        ({"enabled": True, "effort": "low"}, "low", "low"),
        ({"enabled": True, "effort": "medium"}, "medium", "medium"),
        ({"enabled": True, "effort": "high"}, "high", "high"),
        ({"enabled": True, "effort": "xhigh"}, "very-high", "xhigh"),
        ({"enabled": True, "effort": "auto"}, "the-model-picks", "auto"),
        ({"enabled": True}, "the-model-picks", "auto"),
    ],
)
def test_every_thinking_word_comes_back_as_the_effort_it_was(
    tmp_path: Path, reasoning, word, effort
):
    _, agent, drafts = _round_trip(
        tmp_path, _bundle(config={"model_settings": {"reasoning": reasoning}})
    )
    assert agent["settings"]["thinking"] == word
    assert drafts["settings"]["reasoning"] is reasoning["enabled"]
    assert drafts["settings"].get("reasoning_effort") == effort


def test_a_budget_a_fractional_timeout_and_logprobs_come_back(tmp_path: Path):
    settings = {
        "reasoning": {"enabled": True, "effort": "low", "budget_tokens": 2048},
        "timeout": 2.5,
        "logprobs": True,
    }
    _, agent, drafts = _round_trip(
        tmp_path, _bundle(config={"model_settings": settings})
    )
    assert agent["settings"]["thinking-at-most"] == 2048
    assert agent["settings"]["call-times-out-after"] == "2500ms"
    assert agent["settings"]["logprobs"] == "yes"
    s = drafts["settings"]
    assert (s["reasoning_budget_tokens"], s["timeout"], s["logprobs"]) == (
        2048,
        2.5,
        True,
    )
    _, agent, drafts = _round_trip(
        tmp_path / "whole", _bundle(config={"model_settings": {"timeout": 30}})
    )
    assert (
        agent["settings"]["call-times-out-after"] == "30s"
        and drafts["settings"]["timeout"] == 30.0
    )


def test_a_budget_while_reasoning_is_off_is_a_line():
    payload = _export(
        [
            _bundle(
                config={
                    "model_settings": {
                        "reasoning": {"enabled": False, "budget_tokens": 4096}
                    }
                }
            )
        ]
    )
    assert "thinking-at-most" not in payload["files"]["agents/desk.yaml"]["settings"]
    line = _rows(payload)["thinking-budget-while-off"]
    assert (line["kind"], line["field"], line["value"]) == (
        "left_out",
        "reasoning_budget_tokens",
        4096,
    )


def test_max_tokens_is_one_limit_both_ways(tmp_path: Path):
    payload, agent, drafts = _round_trip(
        tmp_path / "completion",
        _bundle(config={"model_settings": {"max_completion_tokens": 500}}),
    )
    assert (
        agent["settings"]["max-tokens"] == 500
        and drafts["settings"]["max_tokens"] == 500
    )
    assert "max-tokens" not in _rows(payload)
    payload, agent, drafts = _round_trip(
        tmp_path / "plain", _bundle(config={"model_settings": {"max_tokens": 700}})
    )
    assert (
        agent["settings"]["max-tokens"] == 700
        and drafts["settings"]["max_tokens"] == 700
    )
    payload = _export(
        [
            _bundle(
                config={
                    "model_settings": {"max_tokens": 900, "max_completion_tokens": 500}
                }
            )
        ]
    )
    assert payload["files"]["agents/desk.yaml"]["settings"]["max-tokens"] == 500
    line = _rows(payload)["max-tokens"]
    assert (line["kind"], line["field"], line["value"]) == (
        "left_out",
        "max_tokens",
        900,
    )


def test_one_call_is_one_step_and_the_original_says_what_happens_then(tmp_path: Path):
    _, agent, drafts = _round_trip(
        tmp_path, _bundle(config={"allow_multiple_calls": False})
    )
    assert agent["limits"] == {
        "steps-at-most": 1,
        "when-it-runs-out": "answer-with-what-it-has",
    }
    assert drafts["settings"]["allow_multiple_calls"] is False
    original = {
        "name": "desk",
        "workspace-id": "w-1",
        "agents": {
            "desk": {
                "description": "d",
                "instructions": "Hi",
                "limits": {
                    "tokens-at-most": 9000,
                    "when-it-runs-out": "stop-and-say-so",
                },
            }
        },
    }
    agent = _export(
        [_bundle(key="desk", config={"allow_multiple_calls": False})],
        {"document": original, "keys": {}},
    )["files"]["agents/desk.yaml"]
    assert agent["limits"] == {
        "tokens-at-most": 9000,
        "when-it-runs-out": "stop-and-say-so",
        "steps-at-most": 1,
    }
    original["agents"]["desk"]["limits"] = {"steps-at-most": 1}
    agent = _export(
        [_bundle(key="desk", config={"allow_multiple_calls": True})],
        {"document": original, "keys": {}},
    )["files"]["agents/desk.yaml"]
    assert "limits" not in agent


def test_both_retry_limits_come_back(tmp_path: Path):
    bundle = _bundle(
        config={"output_schema": OUTPUT, "llm_retry_limit": 5, "tool_retry_limit": 3}
    )
    _, agent, drafts = _round_trip(tmp_path, bundle)
    assert (agent["checks-at-most"], agent["tool-tries-at-most"]) == (6, 4)
    assert (
        drafts["settings"]["llm_retry_limit"],
        drafts["settings"]["tool_retry_limit"],
    ) == (5, 3)


def _notes(doc: dict[str, Any]) -> list[dict[str, Any]]:
    return bud.drafts(doc)["payload"]["agents"]["desk"]["notes"]


def test_each_try_count_says_bud_counts_retries():
    doc = _old_export(**{"checks-at-most": 6, "tool-tries-at-most": 2})
    notes = [n for n in _notes(doc) if n["row"] == "tries-to-retries"]
    assert [(n["field"], n["line"]) for n in notes] == [
        (
            "llm_retry_limit",
            "checks-at-most 6 counts every try, the first one included. Bud counts only the "
            "retries after the first, so that's 5 retries.",
        ),
        (
            "tool_retry_limit",
            "tool-tries-at-most 2 counts every try, the first one included. Bud counts only "
            "the retries after the first, so that's 1 retry.",
        ),
    ]
    assert not [n for n in _notes(_old_export()) if n["row"] == "tries-to-retries"]


def test_tool_tries_outside_the_hosts_range_are_left_for_the_host_to_clamp():
    for tries, limit in ((15, 14), (1, 0)):
        doc = _old_export(**{"tool-tries-at-most": tries})
        s = bud.drafts(doc)["payload"]["agents"]["desk"]["settings"]
        assert s["tool_retry_limit"] == limit


def test_an_llm_retry_limit_with_nothing_checked_is_a_line():
    payload = _export([_bundle(config={"llm_retry_limit": 5})])
    assert "checks-at-most" not in payload["files"]["agents/desk.yaml"]
    line = _rows(payload)["llm-retry-limit"]
    assert (line["kind"], line["field"], line["value"]) == (
        "not_carried",
        "llm_retry_limit",
        5,
    )
    with_checks = _export(
        [
            _bundle(
                config={
                    "llm_retry_limit": 5,
                    "output_validation": {},
                    "input_schema": INPUT,
                    "input_validation": {"Input": {"email": {"prompt": "real"}}},
                }
            )
        ]
    )
    assert "llm-retry-limit" in _rows(with_checks)


@pytest.mark.parametrize(
    "threshold, style, policy, compact_at",
    [
        (
            0.7,
            "briefing",
            {"when-full": "70%", "then": [{"what": "summarise-older"}]},
            {"unit": "percent", "value": 70.0},
        ),
        (
            None,
            "gist",
            {
                "when-full": "80%",
                "then": [
                    {"what": "summarise-older", "folds-into": "a-summary-each-time"}
                ],
            },
            {"unit": "percent", "value": 80.0},
        ),
        (
            24000,
            "extractive",
            {
                "when-longer-than": 24000,
                "when-full": "95%",
                "then": [{"what": "quote-older"}],
            },
            {"unit": "tokens", "value": 24000},
        ),
        (
            8000,
            "gist",
            {
                "when-longer-than": 8000,
                "when-full": "95%",
                "then": [
                    {"what": "summarise-older", "folds-into": "a-summary-each-time"}
                ],
            },
            {"unit": "tokens", "value": 8000},
        ),
    ],
)
def test_compaction_comes_back_with_its_threshold_and_summary_style(
    tmp_path: Path, threshold, style, policy, compact_at
):
    cm = {"compaction": "auto", "fold_style": style}
    if threshold is not None:
        cm["compact_threshold"] = threshold
    payload, _, drafts = _round_trip(
        tmp_path, _bundle(config={"context_management": cm})
    )
    assert payload["files"]["context-policies/desk-context.yaml"] == policy
    assert drafts["settings"]["compaction"] is True
    assert (
        drafts["settings"]["compact_at"] == compact_at
        and drafts["settings"]["fold_style"] == style
    )


def test_the_originals_other_tidy_steps_stay(tmp_path: Path):
    original = {
        "name": "desk",
        "workspace-id": "w-1",
        "agents": {
            "desk": {"description": "d", "instructions": "Hi", "context-policy": "long"}
        },
        "context-policies": {
            "long": {
                "when-full": "85%",
                "then": [
                    {"what": "shorten-long-results", "down-to": "2k"},
                    {"what": "summarise-older"},
                ],
            }
        },
    }
    cm = {"compaction": "auto", "compact_threshold": 0.85, "fold_style": "extractive"}
    files = _export(
        [_bundle(key="desk", config={"context_management": cm})],
        {"document": original, "keys": {}},
    )["files"]
    assert files["context-policies/long.yaml"]["then"] == [
        {"what": "shorten-long-results", "down-to": "2k"},
        {"what": "quote-older"},
    ]


def test_serving_comes_back_and_caching_is_a_line(tmp_path: Path):
    bundle = _bundle(
        config={"stream": True},
        concurrency=[2, 8],
        rate_limit=120,
        auto_scale=True,
        caching=True,
    )
    payload, agent, drafts = _round_trip(tmp_path, bundle)
    assert agent["serving"] == {
        "runs-at-once-at-most": 8,
        "kept-ready-for": 2,
        "grows-with-demand": "yes",
        "runs-per-minute-at-most": 120,
        "streams-the-answer": "yes",
    }
    assert drafts["serving"] == {
        "concurrency": [2, 8],
        "auto_scale": True,
        "rate_limit_value": 120,
    }
    assert drafts["settings"]["stream"] is True
    line = _rows(payload)["caching"]
    assert (line["kind"], line["field"], line["value"]) == (
        "not_carried",
        "caching",
        True,
    )
    _, agent, drafts = _round_trip(tmp_path / "none", _bundle())
    assert "serving" not in agent and drafts["serving"] == {}


def test_the_card_comes_back_with_its_skills_and_provider(tmp_path: Path):
    card = {
        "name": "Something else",
        "description": "A different description.",
        "skills": [
            {
                "id": "triage",
                "name": "Triage",
                "description": "Says how urgent a ticket is.",
                "tags": ["support"],
                "examples": ["Is this urgent?"],
                "input_modes": ["text/plain"],
                "output_modes": ["application/json"],
            },
            {"name": "Look Up"},
        ],
        "provider": {
            "organization": "Example Support",
            "url": "https://support.example.com",
        },
        "documentation_url": "https://support.example.com/desk",
        "icon_url": "https://support.example.com/icon.png",
    }
    payload, agent, drafts = _round_trip(tmp_path, _bundle(config={"a2a_card": card}))
    assert agent["card"]["skills"]["triage"] == {
        "name": "Triage",
        "description": "Says how urgent a ticket is.",
        "tags": ["support"],
        "examples": ["Is this urgent?"],
        "takes": ["text/plain"],
        "gives": ["application/json"],
    }
    assert agent["card"]["skills"]["look-up"] == {
        "name": "Look Up",
        "description": "Look Up",
    }
    assert agent["card"]["made-by"] == {
        "organisation": "Example Support",
        "website": "https://support.example.com",
    }
    rows = _rows(payload)
    assert rows["card-skill-description"]["kind"] == "moved"
    assert (
        rows["card-name"]["kind"] == rows["card-description"]["kind"] == "not_carried"
    )
    a2a = drafts["a2a_card"]
    assert a2a["description"] == "Answers tickets."
    assert a2a["skills"][0] == {
        "id": "triage",
        "name": "Triage",
        "description": "Says how urgent a ticket is.",
        "tags": ["support"],
        "examples": ["Is this urgent?"],
        "input_modes": ["text/plain"],
        "output_modes": ["application/json"],
    }
    assert a2a["skills"][1]["id"] == "look-up" and a2a["skills"][1]["name"] == "Look Up"
    assert a2a["provider"] == {
        "organization": "Example Support",
        "url": "https://support.example.com",
    }
    assert (a2a["documentation_url"], a2a["icon_url"]) == (
        card["documentation_url"],
        card["icon_url"],
    )


def test_voice_comes_back_with_its_deployments_by_name(tmp_path: Path):
    bundle = _bundle(
        config={"output_schema": OUTPUT, "voice": VOICE},
        voice_deployments=VOICE_DEPLOYMENTS,
    )
    payload, agent, drafts = _round_trip(tmp_path, bundle)
    voice = agent["voice"]
    assert voice["hears-with"] == {"id": "whisper-1", "alias": "prod-stt"}
    assert voice["speaks-with"] == {"id": "tts-1", "alias": "prod-tts"}
    rows = payload["files"]["models/catalog.yaml"]["models"]
    assert rows["whisper-1"] == {
        "kind": "transcription",
        "also-known-as": ["openai/whisper-1"],
    }
    assert rows["tts-1"]["kind"] == "speech"
    assert {
        k: voice[k]
        for k in (
            "languages",
            "speaks-as",
            "speaks-at",
            "opens-with",
            "speaking-style",
            "speaks-field",
        )
    } == {
        "languages": ["en"],
        "speaks-as": "alloy",
        "speaks-at": 1.2,
        "opens-with": "Hello, this is the desk.",
        "speaking-style": "Warm and brief.",
        "speaks-field": "spoken",
    }
    assert (
        voice["turn-ends-after"],
        voice["may-be-interrupted"],
        voice["hangs-up-after"],
        voice["calls-last-at-most"],
    ) == ("600ms", "no", "45000ms", "900s")
    assert "endpoint_id" not in json.dumps(voice)
    back = drafts["voice"]
    expected = json.loads(json.dumps(VOICE))
    for leg, name in (("stt", "prod-stt"), ("tts", "prod-tts")):
        expected[leg].pop("endpoint_id")
        expected[leg]["deployment"] = name
    assert back == expected


def test_a_disabled_voice_is_not_written_and_says_nothing():
    payload = _export(
        [
            _bundle(
                config={"voice": {**VOICE, "enabled": False}},
                voice_deployments=VOICE_DEPLOYMENTS,
            )
        ]
    )
    assert "voice" not in payload["files"]["agents/desk.yaml"]
    assert not [
        line for line in payload["not_carried"] if line["row"].startswith("voice")
    ]


def test_a_voice_whose_pins_name_no_deployment_is_left_out_on_import():
    doc = {
        "name": "w",
        "workspace-id": "w-1",
        "agents": {
            "desk": {
                "description": "d",
                "instructions": "Hi",
                "voice": {"hears-with": "whisper-1", "speaks-with": {"id": "tts-1"}},
            }
        },
    }
    d = bud.drafts(doc)["payload"]["agents"]["desk"]
    assert d["voice"] is None and "voice-without-deployments" in {
        n["row"] for n in d["notes"]
    }


def test_validation_prompts_are_rules_about_one_line_and_come_back(tmp_path: Path):
    bundle = _bundle(
        config={
            "input_schema": INPUT,
            "output_schema": OUTPUT,
            "input_validation": {
                "Input": {"email": {"prompt": "It is a real email address."}}
            },
            "output_validation": {
                "Output": {"decision": {"prompt": "The decision follows the policy."}},
                "Address": {"postcode": {"prompt": "It is a real postcode."}},
            },
        }
    )
    payload, agent, drafts = _round_trip(tmp_path, bundle)
    assert agent["checks-what-it-is-sent"] == [
        {"judged": "It is a real email address.", "about": "email"}
    ]
    assert agent["checked-by"] == [
        {"judged": "The decision follows the policy.", "about": "decision"},
        {"judged": "It is a real postcode.", "about": "address.postcode"},
    ]
    ins = drafts["instructions"]
    assert {v["name"]: v["validation"] for v in ins["input"]["variables"]}[
        "email"
    ] == "It is a real email address."
    assert {v["name"]: v["validation"] for v in ins["output"]["variables"]}[
        "decision"
    ] == "The decision follows the policy."
    assert drafts["output_schema"]["validations"] == {
        "Output": {"decision": "The decision follows the policy."}
    }
    assert "checks-not-kept" in {n["row"] for n in drafts["notes"]}


def test_a_validation_on_a_field_the_schema_lacks_is_a_line():
    payload = _export(
        [
            _bundle(
                config={
                    "output_schema": OUTPUT,
                    "output_validation": {"Output": {"gone": {"prompt": "x"}}},
                }
            )
        ]
    )
    assert "checked-by" not in payload["files"]["agents/desk.yaml"]
    assert _rows(payload)["validation-field"]["kind"] == "not_carried"


@pytest.mark.parametrize(
    "on_timeout, word",
    [("partial", "start-with-what-came"), ("cancel", "start-nothing")],
)
def test_a_triggers_grouping_lifetime_and_join_come_back(
    tmp_path: Path, on_timeout, word
):
    trigger = {
        "name": "Tickets",
        "provider": "zendesk",
        "event_types": ["ticket.created", "comment.created"],
        "grouping_label": "$.ticket.id",
        "ttl_seconds": 7200,
        "join": {
            "require_all": ["ticket.created", "comment.created"],
            "timeout_seconds": 300,
            "on_timeout": on_timeout,
        },
    }
    payload, _, drafts = _round_trip(tmp_path, _bundle(triggers=[trigger]))
    port = payload["files"]["ports/desk-zendesk.yaml"]
    assert (
        port["same-conversation-when"] == ["event.ticket.id"]
        and port["conversation-ends-after"] == "7200s"
    )
    assert port["gathers"] == {
        "arrivals": ["ticket.created", "comment.created"],
        "within": "300s",
        "if-some-never-come": word,
    }
    t = drafts["triggers"]["desk-zendesk"]
    assert (
        t["same_conversation_when"] == ["event.ticket.id"] and t["ttl_seconds"] == 7200
    )
    assert t["join"] == trigger["join"]


def test_a_join_on_an_event_the_trigger_doesnt_take_is_a_line():
    trigger = {
        "name": "T",
        "provider": "github",
        "event_types": ["issue.opened"],
        "grouping_label": "$.issue.id",
        "join": {
            "require_all": ["issue.opened", "pr.opened"],
            "timeout_seconds": 60,
            "on_timeout": "cancel",
        },
    }
    payload = _export([_bundle(triggers=[trigger])])
    assert payload["files"]["ports/desk-github.yaml"]["gathers"]["arrivals"] == [
        "issue.opened"
    ]
    line = _rows(payload)["gathers-arrival"]
    assert line["kind"] == "left_out" and line["entity"] == "ports/desk-github.yaml"


def test_a_policys_description_is_its_own_line_and_the_interceptors(tmp_path: Path):
    rules = [
        {
            "name": "ask",
            "verdict": "require_approval",
            "checks": [{"kind": "action", "patterns": ["crm__update"]}],
        },
        {
            "name": "hide",
            "verdict": "transform",
            "guard_types": ["pre_request"],
            "checks": [{"kind": "detector", "pii_entity": "email_address"}],
        },
    ]
    binding = {
        "policy_name": "careful",
        "policy_id": "p-1",
        "description": "Ask before changing a customer.",
        "config": {"policy": {"rules": rules}},
    }
    connection = {
        "slug": "crm",
        "name": "CRM",
        "description": "Customers",
        "tools": [{"name": "update", "bud_tool_name": "crm__update"}],
    }
    payload = _export([_bundle(bindings=[binding], connections=[connection])])
    policy = payload["files"]["policies/careful.yaml"]
    assert policy["description"] == "Ask before changing a customer."
    # P26: one Bud policy is one policy file; its Redact rule is on `hide-values:`, not an interceptor.
    assert policy["hide-values"] == [{"name": "hide", "detects": ["email address"], "runs-at": ["model-input"]}]
    assert not any(k.startswith("interceptors/") for k in payload["files"])
    errors, _ = _tree(tmp_path / "tree", payload)
    assert errors == []


def test_a_remote_agent_carries_its_address_or_says_it_has_none():
    payload = _export(
        [
            _bundle(
                external_agents=[
                    {
                        "name": "Remote",
                        "url": "HTTPS://Remote.Example.com:443/a2a/",
                        "description": "Far.",
                    },
                    {"name": "Nowhere", "url": None},
                ]
            )
        ]
    )
    assert payload["files"]["resources/remote.yaml"] == {
        "resource-kind": "a2a-agent",
        "description": "Far.",
        "alias": "Remote",
        "endpoint": "https://remote.example.com/a2a",
    }
    assert payload["files"]["resources/nowhere.yaml"]["endpoint"] == "host/nowhere"
    line = _rows(payload)["a2a-no-address"]
    assert line["kind"] == "left_out" and line["entity"] == "resources/nowhere.yaml"


# ── 4. sampling while thinking ────────────────────────────────────────────────────────────

THINKING = {
    "temperature": 0.3,
    "top_p": 0.8,
    "reasoning": {"enabled": True, "effort": "high"},
}


def test_sampling_stays_while_thinking_on_buds_own_row(tmp_path: Path):
    dep = {
        "name": "gpt",
        "model_uri": "openai/gpt-5.4",
        "cloud": True,
        "source": "openai",
        "provider": "openai",
    }
    payload, agent, drafts = _round_trip(
        tmp_path, _bundle(config={"model_settings": THINKING}, deployment=dep)
    )
    assert (agent["settings"]["temperature"], agent["settings"]["top-p"]) == (0.3, 0.8)
    assert "sampling-ignored" not in _rows(payload)
    assert (drafts["settings"]["temperature"], drafts["settings"]["top_p"]) == (
        0.3,
        0.8,
    )


def test_sampling_a_shipped_row_ignores_while_thinking_is_left_out_with_a_line(
    tmp_path: Path,
):
    payload, agent, _ = _round_trip(
        tmp_path,
        _bundle(
            config={"model_settings": THINKING},
            deployment={"name": "gpt", "model_uri": "openai/gpt-5.4"},
        ),
    )
    assert agent["model"] == [{"id": "gpt-5.4", "alias": "gpt"}]
    assert "temperature" not in agent["settings"] and "top-p" not in agent["settings"]
    lines = [
        line for line in payload["not_carried"] if line["row"] == "sampling-ignored"
    ]
    assert {(line["field"], line["value"], line["kind"]) for line in lines} == {
        ("temperature", 0.3, "left_out"),
        ("top_p", 0.8, "left_out"),
    }
    assert all("while it thinks" in line["why"] for line in lines)
    off = {**THINKING, "reasoning": {"enabled": False}}
    payload, agent, _ = _round_trip(
        tmp_path / "off",
        _bundle(
            config={"model_settings": off},
            deployment={"name": "gpt", "model_uri": "openai/gpt-5.4"},
        ),
    )
    assert agent["settings"]["temperature"] == 0.3 and "sampling-ignored" not in _rows(
        payload
    )


def test_a_setting_the_default_model_always_ignores_is_left_out():
    """An agent with no deployment runs on the catalogue's `default:`; that row is the one PACT checks."""
    original = {
        "name": "desk",
        "workspace-id": "w-1",
        "agents": {"desk": {"description": "d", "instructions": "Hi"}},
        "models": {"default": "claude-opus-5"},
    }
    bundle = _bundle(
        key="desk",
        deployment={},
        config={
            "model_settings": {"temperature": 0.2, "reasoning": {"enabled": False}}
        },
    )
    payload = _export([bundle], {"document": original, "keys": {}})
    assert "temperature" not in payload["files"]["agents/desk.yaml"]["settings"]
    assert "while it thinks" not in _rows(payload)["sampling-ignored"]["why"]


# ── 5. knowledge, skills and the temporary governance lines ───────────────────────────────


def test_knowledge_skill_and_governance_lines():
    rules = [
        {
            "name": "ask",
            "verdict": "require_approval",
            "checks": [{"kind": "action", "patterns": ["gone__tool"]}],
        },
        {"name": "block-refunds", "verdict": "allow", "checks": [{"kind": "action", "patterns": ["gone__tool"]}]},
    ]
    bundle = _bundle(
        native_tools={"atlas_knowledge": {"max_passages": 7}},
        skills=[
            {"name": "gone", "files": {}},
            {
                "name": "refunds",
                "files": {
                    "SKILL.md": b"---\nname: refunds\ndescription: How.\nversion: 2\ncore: true\n---\nBody\n"
                },
            },
        ],
        bindings=[
            {
                "policy_name": "careful",
                "policy_id": "p-1",
                "mode": "observe",
                "config": {"policy": {"rules": rules}},
                "applies_when": [
                    {"key": "bud.connection_id", "op": "eq", "value": "c-1"}
                ],
            },
            {
                "policy_name": "preset",
                "policy_id": "p-2",
                "mode": "observe",
                "config": None,
            },
        ],
    )
    payload = _export([bundle])
    rows = _rows(payload)
    assert (
        rows["knowledge-tool"]["kind"] == "not_carried"
        and "Max Passages 7" in rows["knowledge-tool"]["what"]
    )
    assert (
        rows["skill-unreadable"]["entity"] == "skills/gone"
        and rows["skill-unreadable"]["kind"] == "left_out"
    )
    assert (
        rows["skill-frontmatter"]["kind"] == "moved"
        and "version, core" in rows["skill-frontmatter"]["what"]
    )
    # P26: a rule's patterns are Bud's own words, carried as written whatever the agent has,
    # and an Allow rule is on `allow:`.
    assert "approval-tool-not-exported" not in rows and "governance-rules" not in rows
    careful = payload["files"]["policies/careful.yaml"]
    assert careful["ask-a-person"] == [{"name": "ask", "patterns": ["gone__tool"]}]
    assert careful["allow"] == [{"name": "block-refunds", "patterns": ["gone__tool"]}]
    assert (
        rows["bud-id-condition"]["kind"] == "left_out"
        and "connection_id" in rows["bud-id-condition"]["what"]
    )
    # P24: a preset is kept by the runtime by name, and its settings name it.
    policy = payload["files"]["policies/preset.yaml"]
    assert (policy["provided-by"], policy["alias"]) == ("the-runtime", "preset")
    agent = payload["files"]["agents/desk.yaml"]
    assert set(agent["policy-settings"]) >= {"careful", "preset"}


# ── 6. an earlier export's x-bud still reads back ─────────────────────────────────────────


def _old_export(**agent: Any) -> dict[str, Any]:
    return {
        "name": "desk",
        "workspace-id": "w-1",
        "agents": {"desk": {"description": "d", "instructions": "Hi", **agent}},
    }


def test_an_earlier_exports_settings_still_come_back():
    doc = {
        **_old_export(
            settings={"thinking": "none", "max-tokens": 300},
            **{
                "context-policy": "c",
                "checks-at-most": 4,
                "x-bud": {
                    "settings": {
                        "reasoning": True,
                        "reasoning_effort": "auto",
                        "reasoning_budget_tokens": 2048,
                        "temperature": 0.2,
                        "stream": True,
                        "timeout": 30,
                        "max_completion_tokens": 400,
                        "logprobs": True,
                        "allow_multiple_calls": False,
                        "llm_retry_limit": 3,
                        "tool_retry_limit": 2,
                        "compact_at": {"unit": "tokens", "value": 9000},
                        "fold_style": "gist",
                    }
                },
            },
        ),
        "context-policies": {"c": {"when-full": "80%"}},
    }
    s = bud.drafts(doc)["payload"]["agents"]["desk"]["settings"]
    assert s["reasoning"] is False and s["max_tokens"] == 300
    assert (
        s["reasoning_budget_tokens"],
        s["temperature"],
        s["stream"],
        s["timeout"],
    ) == (2048, 0.2, True, 30)
    assert "max_completion_tokens" not in s
    assert (s["logprobs"], s["allow_multiple_calls"]) == (True, False)
    assert (s["llm_retry_limit"], s["tool_retry_limit"]) == (3, 2)
    assert (
        s["compact_at"] == {"unit": "tokens", "value": 9000}
        and s["fold_style"] == "gist"
    )


def test_an_earlier_exports_max_completion_tokens_is_the_one_limit():
    for written, expected in (
        ({}, 400),
        ({"max-tokens": 600}, 400),
        ({"max-tokens": 300}, 300),
    ):
        doc = _old_export(
            settings=written, **{"x-bud": {"settings": {"max_completion_tokens": 400}}}
        )
        s = bud.drafts(doc)["payload"]["agents"]["desk"]["settings"]
        assert s["max_tokens"] == expected and "max_completion_tokens" not in s


def test_p24_fields_win_over_an_earlier_exports_x_bud():
    doc = {
        **_old_export(
            settings={
                "thinking": "very-high",
                "thinking-at-most": 1024,
                "call-times-out-after": "45s",
                "logprobs": "no",
            },
            **{
                "context-policy": "c",
                "tool-tries-at-most": 5,
                "limits": {"steps-at-most": 1},
                "serving": {"streams-the-answer": "no"},
                "x-bud": {
                    "settings": {
                        "reasoning_effort": "low",
                        "reasoning_budget_tokens": 2048,
                        "timeout": 30,
                        "logprobs": True,
                        "tool_retry_limit": 1,
                        "allow_multiple_calls": True,
                        "stream": True,
                        "compact_at": {"unit": "tokens", "value": 9000},
                        "fold_style": "gist",
                    }
                },
            },
        ),
        "context-policies": {
            "c": {"when-longer-than": "12k", "then": [{"what": "quote-older"}]}
        },
    }
    s = bud.drafts(doc)["payload"]["agents"]["desk"]["settings"]
    assert (
        s["reasoning_effort"],
        s["reasoning_budget_tokens"],
        s["timeout"],
        s["logprobs"],
    ) == ("xhigh", 1024, 45.0, False)
    assert (s["tool_retry_limit"], s["allow_multiple_calls"], s["stream"]) == (
        4,
        False,
        False,
    )
    assert (
        s["compact_at"] == {"unit": "tokens", "value": 12000}
        and s["fold_style"] == "extractive"
    )


def test_an_earlier_exports_port_join_and_lifetime_still_come_back_and_p24_wins():
    old = {"require_all": ["a.created"], "timeout_seconds": 60, "on_timeout": "partial"}
    port = {
        "kind": "event",
        "through": "github",
        "answers": "desk",
        "arrives-as": ["a.created", "b.created"],
        "same-conversation-when": ["thread"],
        "x-bud": {"join": old, "ttl_seconds": 600, "grouping": "$.a.id"},
    }
    doc = {**_old_export(), "ports": {"hook": port}}
    t = bud.drafts(doc)["payload"]["agents"]["desk"]["triggers"]["hook"]
    assert (t["join"], t["ttl_seconds"], t["same_conversation_when"]) == (
        old,
        600,
        ["thread"],
    )
    port = {
        **port,
        "same-conversation-when": ["event.a.id"],
        "conversation-ends-after": "2 hours",
        "gathers": {
            "arrivals": ["a.created", "b.created"],
            "within": "5m",
            "if-some-never-come": "start-nothing",
        },
    }
    t = bud.drafts({**_old_export(), "ports": {"hook": port}})["payload"]["agents"][
        "desk"
    ]["triggers"]["hook"]
    assert t["ttl_seconds"] == 7200 and t["same_conversation_when"] == ["event.a.id"]
    assert t["join"] == {
        "require_all": ["a.created", "b.created"],
        "timeout_seconds": 300,
        "on_timeout": "cancel",
    }
