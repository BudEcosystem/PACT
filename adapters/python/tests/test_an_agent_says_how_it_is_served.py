"""P24: what an agent now says about how it is called, served, published and talked to, as an
adapter is handed it.

`serving:`, `card:`, `tool-tries-at-most:` and `checks-what-it-is-sent:` on `AgentSpec`; the
three new `settings:` keys and `thinking:`'s seven words, on the two transports that take
them; a rule's `about:`; a port's `gathers:` and `conversation-ends-after:`; and the voice
lines a call needs. What it is sent is held before the first model call: a request that
breaks a rule is refused with the rule's `because:`, and a judged rule, which this loop has
nothing to grade, is said rather than passed.
"""

from __future__ import annotations

import asyncio
import json
import subprocess
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from pact_adapters.evals import first_broken  # noqa: E402
from pact_adapters.harness import REFUSED_AT_THE_DOOR, RunResult, run  # noqa: E402
from pact_adapters.ir import AgentSpec, Card, PortSpec, Serving  # noqa: E402
from pact_adapters.script import Script, Turn  # noqa: E402
from pact_adapters.transports.mock import ReferenceTransport  # noqa: E402
from pact_adapters.voice import plan_for  # noqa: E402

REPO = Path(__file__).resolve().parents[3]
PACT_BIN = REPO / "target" / "debug" / "pact"

AGENT = {
    "description": "Answers.",
    "instructions": "Answer briefly.",
    "accepts": {"message": "text", "email": "text"},
    "answers-with": {"decision": "one of approved, declined", "note": "text, optional"},
    "settings": {
        "thinking": "very-high",
        "call-times-out-after": "45s",
        "logprobs": "yes",
    },
    "tool-tries-at-most": 3,
    "serving": {
        "runs-at-once-at-most": 8,
        "kept-ready-for": 2,
        "grows-with-demand": "yes",
        "runs-per-minute-at-most": 120,
    },
    "card": {
        "skills": {
            "triage": {
                "description": "Says how urgent a ticket is.",
                "tags": ["support"],
                "takes": ["text/plain"],
                "gives": ["application/json"],
            }
        },
        "made-by": {
            "organisation": "Example Support",
            "website": "https://support.example.com",
        },
        "documentation": "https://support.example.com/desk",
    },
    "checks-what-it-is-sent": [
        {"must-not-contain": ["password"], "because": "nobody sends us a password"},
        {"judged": "it is a real request"},
    ],
}


def _spec(agent: dict) -> AgentSpec:
    return AgentSpec.from_document({"agents": {"desk": agent}}, "desk")


def test_how_it_is_served_and_what_its_card_says_are_carried() -> None:
    spec = _spec(AGENT)
    assert spec.serving == Serving(
        runs_at_once_at_most=8,
        kept_ready_for=2,
        grows_with_demand=True,
        runs_per_minute_at_most=120,
    )
    assert spec.tool_tries_at_most == 3
    assert spec.settings["logprobs"] is True, (
        "a yes-no setting is a tick, not the author's word"
    )
    card = spec.card
    assert isinstance(card, Card)
    assert (card.organisation, card.website, card.documentation) == (
        "Example Support",
        "https://support.example.com",
        "https://support.example.com/desk",
    )
    assert card.skills[0].id == "triage" and card.skills[0].name == "triage"
    assert card.skills[0].takes == ("text/plain",) and card.skills[0].gives == (
        "application/json",
    )
    bare = _spec({"description": "x", "instructions": "y"})
    assert (
        bare.serving,
        bare.card,
        bare.tool_tries_at_most,
        bare.checks_what_it_is_sent,
    ) == (None, None, 2, ())


def test_the_real_loader_hands_the_same_lines_over(tmp_path: Path) -> None:
    if not PACT_BIN.exists():
        pytest.skip("build the CLI first: cargo build -p pact-cli")
    (tmp_path / "agents" / "desk").mkdir(parents=True)
    (tmp_path / "workspace.yaml").write_text("name: served\ndescription: One agent.\n")
    (tmp_path / "agents" / "desk" / "agent.yaml").write_text(json.dumps(AGENT))
    shown = subprocess.run(
        [str(PACT_BIN), "show", str(tmp_path)], capture_output=True, text=True
    )
    assert shown.returncode == 0, shown.stderr
    spec = AgentSpec.from_document(json.loads(shown.stdout), "desk")
    assert spec.serving is not None and spec.serving.runs_at_once_at_most == 8
    assert (
        spec.card is not None
        and spec.card.skills[0].description == "Says how urgent a ticket is."
    )
    assert [r.kind for r in spec.checks_what_it_is_sent] == [
        "must-not-contain",
        "judged",
    ]


def _ran(spec: AgentSpec, message: str, **kw: object) -> tuple[RunResult, Script]:
    script = Script([Turn("decision: approved")])
    return asyncio.run(run(spec, ReferenceTransport(script), message, {}, **kw)), script


def test_a_request_that_breaks_a_rule_is_refused_before_any_work() -> None:
    spec = _spec(AGENT)
    refused, script = _ran(spec, "my password is hunter2, refund me")
    assert refused.halted == REFUSED_AT_THE_DOOR
    assert refused.output == "nobody sends us a password"
    assert script.calls == 0, "no run starts"
    taken, script = _ran(spec, "refund order 7 please")
    assert taken.halted != REFUSED_AT_THE_DOOR and script.calls >= 1
    assert any(
        "`judged: it is a real request` was not applied" in u for u in taken.unenforced
    )


def test_a_rule_about_one_line_reads_that_line() -> None:
    about_email = {
        "checks-what-it-is-sent": [
            {
                "must-contain": ["@"],
                "about": "email",
                "because": "an email has an at sign",
            }
        ],
    }
    spec = _spec({**AGENT, **about_email})
    assert spec.checks_what_it_is_sent[0].about == "email"
    refused, _ = _ran(spec, "hello", run_inputs={"email": "nobody"})
    assert refused.output == "an email has an at sign"
    taken, _ = _ran(spec, "hello", run_inputs={"email": "me@example.com"})
    assert taken.halted != REFUSED_AT_THE_DOOR
    unhanded, _ = _ran(spec, "hello")
    assert unhanded.halted != REFUSED_AT_THE_DOOR
    assert any("was not handed `email`" in u for u in unhanded.unenforced)

    rules = _spec(
        {
            **AGENT,
            "checked-by": [
                {"must-say-one-of": ["approved", "declined"], "about": "decision"}
            ],
        }
    ).checked_by
    assert first_broken(
        rules,
        RunResult(output="approved", answer={"decision": "maybe", "note": "approved"}),
    )
    assert (
        first_broken(rules, RunResult(output="x", answer={"decision": "declined"}))
        == ""
    )


def test_a_port_gathers_and_says_when_a_conversation_ends() -> None:
    port = PortSpec.read(
        {
            "ports": {
                "linear": {
                    "description": "Issues.",
                    "kind": "event",
                    "answers": "desk",
                    "arrives-as": ["issue.created", "comment.created"],
                    "same-conversation-when": ["event.issue.key"],
                    "conversation-ends-after": "2 hours",
                    "gathers": {
                        "arrivals": ["issue.created", "comment.created"],
                        "within": "10 minutes",
                        "if-some-never-come": "start-with-what-came",
                    },
                }
            }
        },
        "linear",
    )
    assert port.same_conversation_when == ("event.issue.key",)
    assert port.conversation_ends_after == "2 hours"
    assert port.gathers is not None and port.gathers.arrivals == (
        "issue.created",
        "comment.created",
    )
    assert (port.gathers.within, port.gathers.if_some_never_come) == (
        "10 minutes",
        "start-with-what-came",
    )


def test_the_new_settings_reach_pydantic_ai_in_its_own_shape() -> None:
    pytest.importorskip("pydantic_ai")
    from pact_adapters.transports.pydantic_ai_transport import _SETTINGS, _translated

    assert _SETTINGS["call-times-out-after"] == "timeout"
    assert _translated("call-times-out-after", "2 minutes") == 120.0
    assert [
        _translated("thinking", w)
        for w in ("none", "minimal", "very-high", "the-model-picks")
    ] == [False, "minimal", "xhigh", True]
    assert "thinking-at-most" not in _SETTINGS and "logprobs" not in _SETTINGS


def test_openai_agents_is_asked_for_the_nearest_effort_and_says_when_it_has_none() -> (
    None
):
    pytest.importorskip("agents")
    from pact_adapters.transports.openai_agents_transport import _effort

    assert [_effort(w) for w in ("none", "minimal", "high", "very-high")] == [
        "none",
        "minimal",
        "high",
        "xhigh",
    ]
    assert _effort("the-model-picks") is None


def test_a_call_says_how_it_goes() -> None:
    doc = {
        "agents": {
            "desk": {
                "model": "qwen2.5-7b-instruct",
                "voice": {
                    "pipeline": "transcribe-think-speak",
                    "hears-with": {"id": "whisper-large-v3", "alias": "prod-stt"},
                    "speaks-at": 1.2,
                    "opens-with": "Hello, {{run-inputs.shop}}.",
                    "speaking-style": "warm",
                    "speaks-field": "reply",
                    "hangs-up-after": "30s",
                    "calls-last-at-most": "15 minutes",
                    "settings": {"noise-cancellation": "strong"},
                },
            }
        }
    }
    plan = plan_for(doc, "desk")
    assert plan is not None
    assert (plan.hears_with, plan.hears_with_alias) == ("whisper-large-v3", "prod-stt")
    assert (
        plan.speaks_at,
        plan.speaks_field,
        plan.hangs_up_after,
        plan.calls_last_at_most,
    ) == (1.2, "reply", 30.0, 900.0)
    assert (
        plan.opens_with == "Hello, {{run-inputs.shop}}."
        and plan.speaking_style == "warm"
    )
    assert plan.settings == {"noise-cancellation": "strong"}
