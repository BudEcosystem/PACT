"""The Bud module exports no `x-bud` (Bud spec 035 D-53): every value goes to a PACT field, P24's
included, or to a `not_carried` line, and import reads the P24 fields back.
"""

from __future__ import annotations

import json
import subprocess
from pathlib import Path


from pact_adapters import bud_prompt_config as bud
from pact_adapters.loader import pact_binary
from test_a_bud_agent_comes_back_as_entries_pact_reads import (
    CLOUD_DEP,
    ORIGINAL,
    _bundle,
    _payload,
    _write,
)


def _everything() -> dict:
    b = _bundle()
    pc = dict(b["prompt_config"])
    pc["model_settings"] = {
        "temperature": 0.4,
        "max_tokens": 500,
        "max_completion_tokens": 900,
        "timeout": 2.5,
        "logprobs": True,
        "reasoning": {"enabled": True, "effort": "xhigh", "budget_tokens": 4096},
    }
    pc.update(
        {
            "stream": True,
            "allow_multiple_calls": False,
            "llm_retry_limit": 5,
            "tool_retry_limit": 3,
            "context_management": {
                "compaction": "auto",
                "compact_threshold": 24000,
                "fold_style": "gist",
            },
            "input_validation": {
                "Input": {"customer_id": {"prompt": "must start with C-"}}
            },
            "output_validation": {
                "Output": {"decision": {"prompt": "approved only for a valid ticket"}}
            },
            "a2a_card": {
                "name": "Desk",
                "description": "Answers tickets.",
                "skills": [
                    {
                        "id": "refunds",
                        "name": "Refunds",
                        "description": "Handles refunds",
                        "tags": ["billing"],
                        "examples": ["refund my order"],
                        "input_modes": ["text/plain"],
                        "output_modes": ["text/plain"],
                    }
                ],
                "provider": {"organization": "Acme", "url": "https://acme.example"},
                "documentation_url": "https://docs.acme.example",
                "icon_url": "https://acme.example/i.png",
            },
            "voice": {
                "enabled": True,
                "stt": {"endpoint_id": "e1", "language": "en"},
                "tts": {"endpoint_id": "e2", "voice": "af_heart", "speed": 1.1},
                "instructions": "Speak warmly.",
                "greeting": {"mode": "static", "text": "Hello!"},
                "turn_detection": {
                    "type": "semantic",
                    "eagerness": "auto",
                    "silence_ms": 700,
                },
                "interruption": {"enabled": True},
                "idle": {"end_after_silence_ms": 30000},
                "limits": {"max_session_seconds": 600},
            },
        }
    )
    b.update(
        prompt_config=pc,
        deployment=dict(CLOUD_DEP),
        concurrency=[2, 8],
        rate_limit=60,
        auto_scale=True,
        caching=True,
        voice_deployments={
            "stt": {"name": "whisper-prod", "model_uri": "openai/whisper-1"},
            "tts": {"name": "kokoro-prod", "model_uri": "hexgrad/kokoro-82m"},
        },
        triggers=[
            {
                "name": "tickets",
                "provider": "zendesk",
                "category": None,
                "event_types": ["zen:event-type:ticket.created"],
                "grouping_label": "$.ticket.id",
                "connection_name": "Zendesk prod",
                "join": {
                    "require_all": ["zen:event-type:ticket.created"],
                    "timeout_seconds": 60,
                    "on_timeout": "cancel",
                },
                "ttl_seconds": 900,
            }
        ],
        external_agents=[
            {
                "name": "billing-agent",
                "description": "Billing",
                "url": "https://billing.example/a2a?x=1",
            }
        ],
    )
    return b


def _check(root: Path) -> list:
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


def test_every_value_bud_holds_lands_in_a_pact_field_and_comes_back(
    tmp_path: Path,
):  # TC-EXPORT-26
    p = _payload([_everything()], None)
    assert b"x-bud" not in b"".join(bud.serialise(p).values())
    a = p["files"]["agents/desk.yaml"]
    assert a["settings"] == {
        "max-tokens": 500,
        "temperature": 0.4,
        "thinking": "very-high",
        "thinking-at-most": 4096,
        "call-times-out-after": "2500ms",
        "logprobs": "yes",
    }
    assert a["limits"] == {
        "steps-at-most": 1,
        "when-it-runs-out": "answer-with-what-it-has",
    }
    assert (a["checks-at-most"], a["tool-tries-at-most"]) == (6, 4)
    assert a["serving"] == {
        "runs-at-once-at-most": 8,
        "kept-ready-for": 2,
        "grows-with-demand": "yes",
        "runs-per-minute-at-most": 60,
        "streams-the-answer": "yes",
    }
    assert a["card"]["skills"]["refunds"]["takes"] == ["text/plain"]
    assert a["card"]["made-by"] == {
        "organisation": "Acme",
        "website": "https://acme.example",
    }
    assert a["voice"]["hears-with"] == {"id": "whisper-1", "alias": "whisper-prod"}
    assert (a["voice"]["opens-with"], a["voice"]["turn-ends-after"]) == (
        "Hello!",
        "700ms",
    )
    assert a["checked-by"] == [
        {"judged": "approved only for a valid ticket", "about": "decision"}
    ]
    assert a["checks-what-it-is-sent"] == [
        {"judged": "must start with C-", "about": "customer-id"}
    ]
    assert p["files"]["context-policies/desk-context.yaml"] == {
        "when-longer-than": 24000,
        "when-full": "95%",
        "then": [{"what": "summarise-older", "folds-into": "a-summary-each-time"}],
    }
    port = p["files"]["ports/desk-zendesk.yaml"]
    assert (
        port["same-conversation-when"] == ["event.ticket.id"]
        and port["conversation-ends-after"] == "900s"
    )
    assert port["arrives-as"] == ["ticket.created"] and port["category"] == "tickets"
    assert port["gathers"] == {
        "arrivals": ["ticket.created"],
        "within": "60s",
        "if-some-never-come": "start-nothing",
    }
    assert (
        p["files"]["resources/billing-agent.yaml"]["endpoint"]
        == "https://billing.example/a2a"
    )
    assert p["files"]["models/catalog.yaml"]["version"] == 1
    rows = {n["row"]: n for n in p["not_carried"]}
    assert (
        rows["caching"]["kind"] == "not_carried"
        and rows["max-tokens"]["kind"] == "left_out"
    )

    doc = _write(tmp_path / "w", p)
    assert _check(tmp_path / "w") == []
    d = bud.drafts(doc)["payload"]["agents"]["desk"]
    s = d["settings"]
    assert (
        s["reasoning_effort"],
        s["reasoning_budget_tokens"],
        s["timeout"],
        s["logprobs"],
    ) == ("xhigh", 4096, 2.5, True)
    assert (
        s["max_tokens"],
        s["allow_multiple_calls"],
        s["llm_retry_limit"],
        s["tool_retry_limit"],
    ) == (500, False, 5, 3)
    assert (s["stream"], s["compact_at"], s["fold_style"]) == (
        True,
        {"unit": "tokens", "value": 24000},
        "gist",
    )
    assert d["serving"] == {
        "concurrency": [2, 8],
        "auto_scale": True,
        "rate_limit_value": 60,
    }
    assert d["a2a_card"]["provider"] == {
        "organization": "Acme",
        "url": "https://acme.example",
    }
    assert (
        d["voice"]["stt"]["deployment"] == "whisper-prod"
        and d["voice"]["tts"]["speed"] == 1.1
    )
    trig = d["triggers"]["desk-zendesk"]
    # The workspace names the event the PACT way; budapp maps it back to Zendesk's id through budevent's descriptors.
    assert trig["join"] == {
        "require_all": ["ticket.created"],
        "timeout_seconds": 60,
        "on_timeout": "cancel",
    }
    assert trig["ttl_seconds"] == 900 and trig["same_conversation_when"] == [
        "event.ticket.id"
    ]
    vals = {
        v["name"]: v.get("validation")
        for side in ("input", "output")
        for v in d["instructions"][side]["variables"]
    }
    assert vals == {
        "customer_id": "must start with C-",
        "decision": "approved only for a valid ticket",
    }


def test_each_thinking_level_and_compaction_style_round_trips(
    tmp_path: Path,
):  # TC-EXPORT-26
    cases = [
        ({"enabled": True, "effort": "auto"}, "the-model-picks", "auto"),
        ({"enabled": True}, "the-model-picks", "auto"),
        ({"enabled": True, "effort": "minimal"}, "minimal", "minimal"),
        ({"enabled": True, "effort": "medium"}, "medium", "medium"),
    ]
    for i, (reasoning, word, back) in enumerate(cases):
        b = _bundle()
        pc = {**b["prompt_config"], "model_settings": {"reasoning": reasoning}}
        b["prompt_config"] = pc
        p = _payload([b], None)
        assert p["files"]["agents/desk.yaml"]["settings"]["thinking"] == word
        d = bud.drafts(_write(tmp_path / f"t{i}", p))["payload"]["agents"]["desk"][
            "settings"
        ]
        assert d["reasoning"] is True and d["reasoning_effort"] == back
    for i, (style, then) in enumerate(
        [
            ("briefing", [{"what": "summarise-older"}]),
            ("extractive", [{"what": "quote-older"}]),
        ]
    ):
        b = _bundle()
        b["prompt_config"] = {
            **b["prompt_config"],
            "context_management": {
                "compaction": "auto",
                "compact_threshold": 0.7,
                "fold_style": style,
            },
        }
        p = _payload([b], None)
        cp = p["files"]["context-policies/desk-context.yaml"]
        assert cp == {"when-full": "70%", "then": then}
        d = bud.drafts(_write(tmp_path / f"c{i}", p))["payload"]["agents"]["desk"][
            "settings"
        ]
        assert d.get("fold_style", "briefing") == style
        assert (d.get("compact_at") or {}).get("unit") != "tokens"


def test_an_earlier_exports_x_bud_is_not_carried_forward_but_untouched_files_keep_theirs():  # TC-EXPORT-22
    original = {
        **ORIGINAL,
        "agents": {
            "desk": {
                **ORIGINAL["agents"]["desk"],
                "x-bud": {"settings": {"stream": True}, "notes": ["old"]},
            }
        },
        "ports": {
            "other": {
                "kind": "event",
                "through": "github",
                "answers": "desk",
                "x-bud": {"ttl_seconds": 5},
            }
        },
    }
    p = _payload([_bundle()], {"document": original, "keys": {}})
    assert "x-bud" not in p["files"]["agents/desk.yaml"]
    assert "ports/other.yaml" not in p["files"]


def test_what_pact_cant_hold_is_a_not_carried_line():  # TC-EXPORT-23, TC-EXPORT-25, TC-RT-12
    b = _bundle(
        native_tools={
            "atlas_knowledge": {"max_passages": 7, "exposed_tools": ["search"]}
        },
        external_agents=[
            {"name": "no-address", "description": "Somewhere", "url": None}
        ],
    )
    b["prompt_config"] = {
        **b["prompt_config"],
        "output_schema": None,
        "llm_retry_limit": 6,
    }
    p = _payload([b], None)
    rows = {n["row"]: n for n in p["not_carried"]}
    assert (
        rows["knowledge-tool"]["kind"] == "not_carried"
        and "7" in rows["knowledge-tool"]["what"]
    )
    assert rows["a2a-no-address"]["kind"] == "left_out"
    assert p["files"]["resources/no-address.yaml"]["endpoint"].startswith("host/")
    retry = next(n for n in p["not_carried"] if n.get("field") == "llm_retry_limit")
    assert retry["value"] == 6
    assert "checks-at-most" not in p["files"]["agents/desk.yaml"]
    for n in p["not_carried"]:
        assert {"agent", "entity", "kind", "row", "what", "why"} <= set(n) and n[
            "kind"
        ] in (
            "not_carried",
            "left_out",
            "moved",
        )


def test_sampling_stays_while_thinking_unless_the_rows_model_ignores_it(
    tmp_path: Path,
):  # TC-EXPORT-04, TC-EXPORT-24
    b = _bundle(deployment=dict(CLOUD_DEP))
    b["prompt_config"] = {
        **b["prompt_config"],
        "model_settings": {
            "temperature": 0.3,
            "top_p": 0.9,
            "reasoning": {"enabled": True, "effort": "high"},
        },
    }
    p = _payload([b], None)
    s = p["files"]["agents/desk.yaml"]["settings"]
    assert (s["thinking"], s["temperature"], s["top-p"]) == ("high", 0.3, 0.9)
    _write(tmp_path / "kept", p)
    assert _check(tmp_path / "kept") == []

    original = {
        **ORIGINAL,
        "models": {
            "models": {
                "deep": {
                    "also-known-as": ["acme/deep"],
                    "capabilities": {"ignores-while-thinking": ["temperature"]},
                }
            }
        },
    }
    b2 = _bundle(deployment={"name": "deep-prod", "model_uri": "acme/deep"})
    b2["prompt_config"] = b["prompt_config"]
    p2 = _payload([b2], {"document": original, "keys": {}})
    s2 = p2["files"]["agents/desk.yaml"]["settings"]
    assert "temperature" not in s2 and s2["top-p"] == 0.9
    line = next(n for n in p2["not_carried"] if n["row"] == "sampling-ignored")
    assert line["kind"] == "left_out" and "emperature" in line["what"]


def test_an_older_exports_x_bud_still_imports_and_p24_wins_when_both_are_there(
    tmp_path: Path,
):  # TC-RT-15
    doc = {
        **ORIGINAL,
        "agents": {
            "desk": {
                **ORIGINAL["agents"]["desk"],
                "settings": {"call-times-out-after": "45s"},
                "x-bud": {
                    "settings": {
                        "stream": True,
                        "timeout": 30,
                        "logprobs": True,
                        "tool_retry_limit": 4,
                    }
                },
            }
        },
    }
    s = bud.drafts(doc)["payload"]["agents"]["desk"]["settings"]
    assert (s["timeout"], s["stream"], s["logprobs"], s["tool_retry_limit"]) == (
        45,
        True,
        True,
        4,
    )


def _act(*patterns: str) -> list:
    return [{"kind": "action", "patterns": list(patterns)}]


def test_bud_governance_comes_out_as_p24_and_back_as_the_same_rules(tmp_path: Path):  # TC-EXPORT-27, TC-EXPORT-28
    rules = [
        {"name": "no-reply-on-slack", "verdict": "deny", "guard_types": ["pre_tool"], "checks": _act("zendesk__reply"),
         "guidance": "Replies go out through the desk.", "conditions": [{"key": "bud.channel", "op": "is", "value": "slack"}]},
        {"name": "tell-replies", "verdict": "notify", "guard_types": ["pre_tool"], "checks": _act("zendesk__reply")},
        {"name": "review-answers", "verdict": "require_approval", "guard_types": ["post_tool"], "checks": _act("zendesk__reply"),
         "guidance": "Check the reply before it goes."},
        {"name": "search-needs-yes", "verdict": "require_approval", "guard_types": ["pre_tool"], "checks": _act("web_search")},
        {"name": "no-injection", "verdict": "deny", "guard_types": ["pre_request"],
         "checks": [{"kind": "detector", "ref": "r9", "ref_name": "Prompt injection"}], "guidance": "That looks like a takeover."},
        {"name": "card-in-calls", "verdict": "deny", "guard_types": ["pre_tool"],
         "checks": [{"kind": "detector", "ref": "r1", "pii_entity": "card_number"}], "guidance": "No card numbers."},
        {"name": "ask-on-ssn", "verdict": "require_approval", "guard_types": ["post_request"],
         "checks": [{"kind": "detector", "ref": "r2", "pii_entity": "social_security_number"}]},
        {"name": "off", "verdict": "deny", "enabled": False, "checks": _act("zendesk__reply")},
        {"name": "exempt", "verdict": "allow", "checks": _act("zendesk__reply")},
    ]
    redact = {"policy_name": "pii-shadow", "policy_id": "p-3", "mode": "shadow", "config": {"policy": {"rules": [
        {"name": "hide-email", "verdict": "transform", "guard_types": ["post_tool", "after_agent"],
         "checks": [{"kind": "detector", "ref": "r3", "pii_entity": "email_address"}]}]}}}
    b = _bundle(native_tools={"web_search": {"max_results": 3}}, bindings=[
        {"policy_name": "desk-rules", "policy_id": "p-1", "mode": "active", "approver_emails": ["lead@example.com"],
         "config": {"policy": {"rules": rules}}},
        {"policy_name": "tool-escalation", "policy_id": "p-2", "mode": "active", "preset": True, "config": None,
         "approver_emails": ["lead@example.com"]},
        redact,
    ])
    p = _payload([b], None)
    f = p["files"]
    pol = f["policies/desk-rules.yaml"]
    # P26: one Bud policy is one file; each rule on its verdict's list, in the runtime's own words.
    assert pol["refuse"] == [
        {"name": "no-reply-on-slack", "patterns": ["zendesk__reply"],
         "applies-when": [{"fact": "channel", "op": "is", "value": "slack"}], "because": "Replies go out through the desk."},
        {"name": "no-injection", "detects": ["prompt-injection"], "runs-at": ["model-input"],
         "because": "That looks like a takeover."},
        {"name": "card-in-calls", "detects": ["card number"], "runs-at": ["tool-call"], "because": "No card numbers."},
        {"name": "off", "patterns": ["zendesk__reply"], "enabled": "no"},
    ]
    assert pol["tell-a-person"] == [{"name": "tell-replies", "patterns": ["zendesk__reply"]}]
    assert pol["ask-a-person"] == [
        {"name": "review-answers", "patterns": ["zendesk__reply"], "runs-at": ["tool-result"],
         "because": "Check the reply before it goes."},
        {"name": "search-needs-yes", "patterns": ["web_search"]},
        {"name": "ask-on-ssn", "detects": ["social security number"], "runs-at": ["model-output"]},
    ]
    assert pol["allow"] == [{"name": "exempt", "patterns": ["zendesk__reply"]}]
    assert f["policies/pii-shadow.yaml"]["hide-values"] == [
        {"name": "hide-email", "detects": ["email address"], "runs-at": ["tool-result", "run-end"]}]
    assert f["policies/tool-escalation.yaml"]["provided-by"] == "the-runtime"
    assert f["detectors/prompt-injection.yaml"] == {
        "description": "Prompt injection, as the runtime recognises it.", "provided-by": "the-runtime",
        "alias": "Prompt injection"}
    assert not any(k.startswith("interceptors/") for k in f)
    agent = f["agents/desk.yaml"]
    assert agent["policy"] == ["desk-rules", "tool-escalation", "pii-shadow"]
    settings = agent["policy-settings"]
    assert settings["pii-shadow"]["mode"] == "observe" and "asks" not in settings["pii-shadow"]
    assert settings["desk-rules"]["asks"] == "desk-rules-approvers"
    assert f["questions/desk-rules-approvers.yaml"]["asked-of"] == ["lead@example.com"]
    assert settings["tool-escalation"]["asks"] == "tool-escalation-approvers"
    rows = {n["row"] for n in p["not_carried"]}
    assert not {"governance-rule-off", "governance-rules"} & rows

    doc = _write(tmp_path / "w", p)
    assert _check(tmp_path / "w") == []
    drafts = {g["key"]: g for g in bud.drafts(doc)["payload"]["agents"]["desk"]["governance"]}
    facts = {g["key"]: g for g in bud.facts(doc)["payload"]["agents"]["desk"]["governance"]}
    back = {(r["verdict"], tuple(r["guard_types"])) for g in drafts.values() for r in g["config"]["policy"]["rules"]}
    assert back >= {("deny", ("pre_tool",)), ("notify", ("pre_tool",)), ("require_approval", ("post_tool",)),
                    ("deny", ("pre_request",)), ("require_approval", ("post_request",)), ("allow", ("pre_tool",)),
                    ("transform", ("post_tool", "after_agent"))}
    desk = {r["name"]: r for r in drafts["desk-rules"]["config"]["policy"]["rules"]}
    assert desk["no-reply-on-slack"]["conditions"] == [{"key": "bud.channel", "op": "is", "value": "slack"}]
    assert desk["no-injection"]["checks"] == [{"kind": "detector", "ref": None, "detector_alias": "Prompt injection"}]
    assert desk["off"]["enabled"] is False and desk["exempt"]["verdict"] == "allow"
    assert facts["tool-escalation"]["provided_by"] == "the-runtime"
    assert drafts["pii-shadow"]["binding"]["mode"] == "observe"
    patterns = {p for r in desk.values() for c in r["checks"] if c["kind"] == "action" for p in c["patterns"]}
    assert "web_search" in patterns and "desk-web-search" not in patterns
    assert desk["review-answers"]["guidance"] == "Check the reply before it goes."
    assert facts["desk-rules"]["recipients"]["names"] == ["lead@example.com"]


def test_a_policy_shared_by_two_agents_is_one_file_with_both_their_tools():  # TC-EXPORT-28
    rules = [{"name": "ask", "verdict": "require_approval", "guard_types": ["pre_tool"],
              "checks": _act("zendesk__reply", "crm__update")}]
    binding = {"policy_name": "shared", "policy_id": "p-9", "config": {"policy": {"rules": rules}}}
    one = _bundle(key="desk", bindings=[binding])
    two = _bundle(key="mate", bud_name="mate-bud", display_name="Mate", bindings=[binding],
                  connections=[{"slug": "crm", "name": "CRM", "description": "Customers",
                                "tools": [{"name": "update", "bud_tool_name": "crm__update"}]}])
    p = _payload([one, two], None)
    # P26: the patterns are Bud's own words, one file for the whole team.
    assert p["files"]["policies/shared.yaml"]["ask-a-person"] == [
        {"name": "ask", "patterns": ["zendesk__reply", "crm__update"]}]
    for agent in ("desk", "mate"):
        assert "shared" in p["files"][f"agents/{agent}.yaml"]["policy"]


def test_a_re_export_writes_over_the_native_tool_it_was_imported_from():  # TC-EXPORT-30
    import copy

    doc = copy.deepcopy(ORIGINAL)
    doc.setdefault("resources", {})["desk-web"] = {
        "resource-kind": "host-tool", "capability": "web-search", "description": "The desk's web search."}
    doc.setdefault("tools", {})["web"] = {"description": "Searches the web.", "connect": "desk-web"}
    doc["agents"]["desk"]["uses"] = [*(doc["agents"]["desk"].get("uses") or []), "web"]
    rule = {"name": "ask", "verdict": "require_approval", "guard_types": ["pre_tool"], "checks": _act("web_search")}
    b = _bundle(native_tools={"web_search": {"max_results": 3}}, bindings=[
        {"policy_name": "web-rules", "policy_id": "p-9", "mode": "active", "config": {"policy": {"rules": [rule]}}}])
    f = _payload([b], {"document": doc, "keys": {}})["files"]
    assert "tools/desk-web-search.yaml" not in f and "resources/desk-web-search.yaml" not in f
    assert f["tools/web.yaml"] == {"description": "Searches the web.", "connect": "desk-web"}
    res = f["resources/desk-web.yaml"]
    assert (res["capability"], res["settings"], res["description"]) == (
        "web-search", {"max-results": 3}, "The desk's web search.")
    uses = f["agents/desk.yaml"]["uses"]
    assert uses.count("web") == 1 and "desk-web-search" not in uses
    assert f["policies/web-rules.yaml"]["ask-a-person"] == [{"name": "ask", "patterns": ["web_search"]}]

    fresh = _payload([b], None)["files"]
    assert "tools/desk-web-search.yaml" in fresh
