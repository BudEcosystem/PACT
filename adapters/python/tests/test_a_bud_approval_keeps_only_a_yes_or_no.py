"""A Bud approver answers deny, allow once or allow always, and nothing else. A
question's `answer` field written `yes or no` is that answer; any other field (a
reason, a figure) is said as a "Set-the-figure question" Can't convert line,
naming the field.
"""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from pact_adapters.bud_prompt_config.governance import governance_sources  # noqa: E402


def _figures(answer: dict) -> list[str]:
    doc = {
        "agents": {"a": {"uses": ["web"], "policy": "ask"}},
        "tools": {"web": {"connect": "search"}},
        "resources": {"search": {"resource-kind": "host-tool", "capability": "web-search"}},
        "policies": {"ask": {"ask-a-person": [{"when": [{"tool": "web"}], "because": "x", "question": "ok"}]}},
        "questions": {"ok": {"asked-of": ["the-requester"], "answer": answer}},
    }
    notes: list[dict] = []
    governance_sources(doc, "a", doc["agents"]["a"], notes)
    return [n["line"] for n in notes if n["row"] == "Set-the-figure question"]


def test_a_yes_or_no_answer_is_the_approvers_own_and_says_nothing() -> None:
    assert _figures({"approved": "yes or no"}) == []


def test_a_reason_beside_the_yes_or_no_is_named() -> None:
    assert _figures({"approved": "yes or no", "because": "text"}) == ["ok: answer.because"]


def test_a_figure_the_person_sets_is_named() -> None:
    notes = _figures({"amount": "money"})
    assert notes == ["ok: answer.amount"]
