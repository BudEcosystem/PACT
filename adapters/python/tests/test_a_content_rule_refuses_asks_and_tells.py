"""P24: an interceptor refuses a call, or puts a question to a person, on what a
moment carries. A refusal is carried out; a question this runtime can't put is
said in `unenforced`, never silently skipped.
"""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from pact_adapters.interceptors import Chain  # noqa: E402

CARD = "4111 1111 1111 1111"


def _chain(rules: list[str], when: list[str], may: list[str]) -> Chain:
    doc = {
        "agents": {"a": {}},
        "questions": {"is-this-ok": {"asked-of": ["the-requester"], "answer": {"approved": "yes or no"}}},
        "interceptors": {
            "content": {
                "applies-to": "every-agent",
                "when": when,
                "may": may,
                "rules": rules,
            }
        },
    }
    return Chain.from_document(doc, "a")


def test_a_call_carrying_a_card_number_is_refused_with_the_rules_words() -> None:
    chain = _chain(
        [
            'if anything looks like a card number, refuse the call and tell the model "No card numbers in a call."'
        ],
        ["step.tool.before"],
        ["refuse-the-call"],
    )
    _, decision = chain.run("step.tool.before", {"name": "pay", "args": {"card": CARD}})
    assert decision.refuse == "No card numbers in a call."
    _, clean = chain.run("step.tool.before", {"name": "pay", "args": {"card": "none"}})
    assert clean.refuse is None


def test_an_answer_carrying_a_card_number_is_kept_from_the_model() -> None:
    chain = _chain(
        [
            'if anything looks like a card number, refuse the call and tell the model "That answer held a card number."'
        ],
        ["step.tool.completed"],
        ["refuse-the-call"],
    )
    _, decision = chain.run(
        "step.tool.completed", {"name": "lookup", "content": f"card on file: {CARD}"}
    )
    assert decision.refuse == "That answer held a card number."


def test_a_question_this_runtime_cannot_put_is_said_not_skipped() -> None:
    chain = _chain(
        [
            "if anything looks like a card number, put is-this-ok to a person and wait",
            "if anything looks like a card number, put is-this-ok to a person and carry on",
        ],
        ["step.message.before"],
        ["ask-a-person", "tell-a-person"],
    )
    _, decision = chain.run("step.message.before", {"content": f"my card is {CARD}"})
    assert decision.asks == ("is-this-ok",) and decision.told == ("is-this-ok",)
    assert any("and wait" in u for u in chain.unenforced)
    assert any("and carry on" in u for u in chain.unenforced)
    before = list(chain.unenforced)
    chain.run("step.message.before", {"content": "nothing to see"})
    assert chain.unenforced == before
