"""P26: a policy file written in a runtime's own words comes into Bud as the policy it stands for —
every rule with its name, verdict, moments, patterns, detector checks, conditions, guidance, priority
and on/off, the policy's conflict strategy — and each agent's escalation comes from the question its
`policy-settings` names (`asks:`)."""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from pact_adapters.bud_prompt_config.governance import governance_sources  # noqa: E402


def _doc(settings: dict, question: dict) -> dict:
    return {
        "agents": {"a": {"policy": ["gv-ask"], "policy-settings": {"gv-ask": settings}}},
        "policies": {
            "gv-ask": {
                "alias": "gv-ask",
                "when-rules-conflict": "highest-priority",
                "ask-a-person": [
                    {"name": "ask-web-search", "patterns": ["web_search"], "priority": 10,
                     "applies-when": [{"fact": "channel", "op": "is", "value": "slack"}],
                     "because": "A search leaves the building."},
                    {"name": "escalate-jailbreak", "detects": ["jailbreak"],
                     "runs-at": ["run-start", "model-output", "run-end"]},
                ],
                "allow": [{"name": "reads", "patterns": ["github__get*"], "enabled": "no"}],
                "hide-values": [{"name": "redact", "detects": ["card number"], "runs-at": ["model-input"]}],
            }
        },
        "detectors": {"jailbreak": {"provided-by": "the-runtime", "alias": "Jailbreak Detection",
                                    "scanner": "jailbreak", "level": "probe"}},
        "questions": {"gv-requester-ok": question},
    }


def _source(settings: dict, question: dict) -> dict:
    notes: list[dict] = []
    doc = _doc(settings, question)
    [src] = governance_sources(doc, "a", doc["agents"]["a"], notes)
    return src


def test_every_rule_is_the_bud_rule_it_stands_for() -> None:
    src = _source({"asks": "gv-requester-ok"}, {"asked-of": ["the-requester"]})
    config = src["config"]
    assert config["conflict_strategy"] == "priority_first_match"
    rules = {r["name"]: r for r in config["policy"]["rules"]}
    ask = rules["ask-web-search"]
    assert (ask["verdict"], ask["guard_types"], ask["priority"]) == ("require_approval", ["pre_tool"], 10)
    assert ask["checks"] == [{"kind": "action", "patterns": ["web_search"]}]
    assert ask["conditions"] == [{"key": "bud.channel", "op": "is", "value": "slack"}]
    assert ask["guidance"] == "A search leaves the building."
    assert "approval_policy" not in ask and "min_approvals" not in ask
    jb = rules["escalate-jailbreak"]
    assert jb["guard_types"] == ["before_agent", "post_request", "after_agent"] and jb["priority"] == 50
    assert jb["checks"] == [{"kind": "detector", "ref": None, "detector_alias": "Jailbreak Detection",
                             "detector_scanner": "jailbreak", "detector_level": "probe"}]
    assert (rules["reads"]["verdict"], rules["reads"]["enabled"]) == ("allow", False)
    assert rules["redact"]["verdict"] == "transform"
    assert rules["redact"]["checks"] == [{"kind": "detector", "ref": None, "pii_entity": "card_number"}]


def test_the_escalation_is_the_question_the_agent_asks() -> None:
    src = _source(
        {"mode": "observe", "asks": "gv-requester-ok"},
        {"asked-of": ["the-requester", "lead@acme.com"], "answered-by": "enough-of-them", "enough-is": 2,
         "remember-approval": "yes", "answer-within": "30m"},
    )
    assert src["recipients"]["invoker"] and src["recipients"]["names"] == ["lead@acme.com"]
    assert src["quorum"] == {"mode": "enough-of-them", "n": 2}
    assert src["binding"] == {"mode": "observe", "sticky_approval": True}
    assert src["answer_within"] is None


def test_the_caller_by_voice_is_the_invoker_on_a_call() -> None:
    src = _source({"asks": "gv-requester-ok"}, {"asked-of": ["the-caller-by-voice"]})
    assert src["recipients"]["caller_by_voice"] and src["recipients"]["invoker"]
    assert src["binding"]["sticky_approval"] is False


def test_no_question_named_is_bud_s_default() -> None:
    src = _source({"mode": "enforce"}, {"asked-of": ["lead@acme.com"]})
    assert src["recipients"]["names"] == [] and "sticky_approval" not in src["binding"]
