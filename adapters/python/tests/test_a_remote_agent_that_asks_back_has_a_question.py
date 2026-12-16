"""An agent reached over A2A that asks back partway through a task (WP-100).

A2A's `input-required` is a remote agent saying it cannot go on without an
answer. `resource.asks-back:` names the question put to a person then, and that
question's own `asked-of:`, `answer-within:` and `if-nobody-answers:` say who
answers it, by when and what follows. The rule is read off the document the way
every other reason's is (`PauseRule.from_document`), under the reason
`x-input-required`, so a runtime that calls remote agents parks with an audience
and a deadline instead of hanging or failing the call.
"""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from pact_adapters.suspension import (  # noqa: E402
    ASKED_BACK,
    NEEDS_PERMISSION,
    PauseRule,
    check_reason,
    question_for,
    remote_agents_asking_back,
    rule_for,
    suspend,
)


def booking_desk(kind: str = "a2a-agent", **resource: str) -> dict:
    """A desk whose `bookings` tool reaches the remote agent `booker`."""
    return {
        "questions": {
            "what-does-booker-need": {
                "says": "The booking agent needs an answer before it can go on.",
                "answer": {"reply": "text"},
                "asked-of": ["front-desk"],
                "answer-within": "30m",
                "if-nobody-answers": "decline",
            },
            "may-we-ask-booker": {
                "says": "May the desk ask the booking agent?",
                "answer": {"approved": "yes or no"},
                "asked-of": ["leads"],
                "answer-within": "1h",
                "if-nobody-answers": "stop-and-say-so",
            },
        },
        "resources": {"booker": {"resource-kind": kind, **resource}},
        "tools": {"bookings": {"connect": "booker"}, "notes": {}},
        "agents": {"desk": {"uses": ["notes", "bookings"]}, "clerk": {"uses": ["notes"]}},
    }


def test_the_question_a_remote_agent_asks_back_through_governs_the_wait() -> None:
    doc = booking_desk(**{"asks-back": "what-does-booker-need"})

    rule = rule_for(PauseRule.from_document(doc, "desk"), ASKED_BACK)

    assert rule is not None
    assert rule.who_can_answer == ("front-desk",)
    assert rule.waits_for == 1800.0
    assert rule.answer_within == "30m"
    assert rule.if_nobody_answers == "decline"
    parked = suspend(ASKED_BACK, at=3, about=["bookings"], now=0.0, rule=rule)
    assert [e.name for e in parked.asks] == ["reply"]
    assert parked.expired(now=1801.0)


def test_asking_back_is_its_own_reason_beside_the_consent_to_connect() -> None:
    doc = booking_desk(**{
        "asks-back": "what-does-booker-need",
        "asks-to-connect": "may-we-ask-booker",
    })

    assert check_reason(ASKED_BACK) == "x-input-required"
    assert question_for(doc, "desk", ASKED_BACK) == "what-does-booker-need"
    assert question_for(doc, "desk", NEEDS_PERMISSION) == "may-we-ask-booker"


def test_only_an_agent_that_reaches_the_remote_agent_waits_for_it() -> None:
    doc = booking_desk(**{"asks-back": "what-does-booker-need"})

    assert remote_agents_asking_back(doc, "desk") == {"bookings": "what-does-booker-need"}
    assert remote_agents_asking_back(doc, "clerk") == {}
    assert question_for(doc, "clerk", ASKED_BACK) is None


def test_the_line_on_a_resource_that_is_not_a_remote_agent_asks_nothing() -> None:
    # `pact check` refuses it there (`loader/a-line-only-a-remote-agent-has`);
    # a document that skipped the check still parks nobody under it.
    doc = booking_desk("mcp-server", **{"asks-back": "what-does-booker-need"})

    assert remote_agents_asking_back(doc, "desk") == {}
    assert rule_for(PauseRule.from_document(doc, "desk"), ASKED_BACK) is None


def test_a_remote_agent_with_no_asks_back_line_has_no_rule() -> None:
    doc = booking_desk()

    assert remote_agents_asking_back(doc, "desk") == {}
    assert question_for(doc, "desk", ASKED_BACK) is None
