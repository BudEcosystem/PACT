"""P24: a context policy tidies at a length the same on every model, a step may quote what
bears on the latest messages word for word, and a summary step says what it folds into.

`when-longer-than:` starts tidying at whichever comes first of it and `when-full:` — so a
length alone never lets a conversation past what the model holds. `quote-older` calls no
model. `folds-into: a-summary-each-time` writes one summary per tidy, the oldest cut to a
line, where `one-summary` (the default) rewrites one summary carrying the last one in.
"""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from pact_adapters.context_policy import (  # noqa: E402
    A_SUMMARY_EACH_TIME,
    ONE_SUMMARY,
    ContextPolicy,
    Message,
    Part,
    PartKind,
    Tidier,
)


def _policy(**raw: object) -> ContextPolicy:
    return ContextPolicy.from_document(
        {"context-policies": {"long": dict(raw)}}, "long"
    )


def _said(role: str, text: str) -> Message:
    return Message(role=role, parts=(Part(PartKind.TEXT, text),))


def test_a_length_and_a_share_tidy_at_whichever_comes_first() -> None:
    both = _policy(**{"when-full": "90%", "when-longer-than": "24k"})
    assert both.when_longer_than == 24_000
    assert Tidier(both, budget_tokens=128_000).threshold == 24_000
    assert Tidier(both, budget_tokens=20_000).threshold == 18_000
    alone = _policy(**{"when-longer-than": "1m"})
    assert Tidier(alone, budget_tokens=32_000).threshold == int(32_000 * 0.9), (
        "with a length alone, `when-full:` still stands at its default"
    )
    assert _policy().when_longer_than is None


def test_quoting_keeps_what_bears_on_the_latest_messages_word_for_word_and_calls_no_model() -> (
    None
):
    policy = _policy(
        **{
            "when-longer-than": "60",
            "then": [{"what": "quote-older", "down-to": "the last 1 messages"}],
        }
    )
    history = [
        _said(
            "user", "My kettle arrived with a cracked lid. The courier was late too."
        ),
        _said("assistant", "Sorry to hear that. What colour is the kettle?"),
        _said("user", "It is blue. Unrelated, but the weather here is lovely."),
        _said("user", "Can I get a refund for the cracked kettle lid?"),
    ]

    def never(folding: object, previous: str) -> str:
        raise AssertionError("quoting calls no model")

    tidied = Tidier(policy, budget_tokens=1_000, summarise=never).apply(history)
    assert tidied.fired == ["quote-older"]
    head, *rest = tidied.messages
    assert head.checkpoint
    quoted = head.text()
    assert "> My kettle arrived with a cracked lid." in quoted
    assert "> Sorry to hear that." not in quoted
    assert "weather" not in quoted
    assert rest[-1].text() == "Can I get a refund for the cracked kettle lid?"
    assert any(note.startswith("quoted ") for note in tidied.notes)


def test_a_summary_each_time_keeps_the_earlier_ones_and_cuts_the_oldest_to_a_line() -> (
    None
):
    def summary_of(folding: list[Message], previous: str) -> str:
        assert previous == "", "each summary stands alone"
        return f"Summary of {len(folding)} message(s).\nWith a second line."

    policy = _policy(
        **{
            "when-longer-than": "40",
            "then": [
                {
                    "what": "summarise-older",
                    "folds-into": "a-summary-each-time",
                    "down-to": "the last 1 messages",
                }
            ],
        }
    )
    assert policy.steps[0].folds_into == A_SUMMARY_EACH_TIME
    tidier = Tidier(policy, budget_tokens=1_000, summarise=summary_of)
    first = tidier.apply(
        [
            _said("user", "one " * 40),
            _said("assistant", "two " * 40),
            _said("user", "three"),
        ]
    )
    assert [m.checkpoint for m in first.messages] == [True, False]
    again = tidier.apply(
        [*first.messages, _said("assistant", "four " * 40), _said("user", "five")]
    )
    summaries = [m for m in again.messages if m.checkpoint]
    assert len(summaries) == 2, "one more per tidy"
    assert summaries[0].text() == "Summary of 2 message(s).", (
        "the oldest is cut to a line"
    )
    assert "\n" in summaries[1].text()


def test_one_summary_carries_the_last_one_in_as_before() -> None:
    carried: list[str] = []

    def summary_of(folding: list[Message], previous: str) -> str:
        carried.append(previous)
        return f"{previous} + {len(folding)}".strip(" +")

    policy = _policy(
        **{
            "when-longer-than": "40",
            "then": [{"what": "summarise-older", "down-to": "the last 1 messages"}],
        }
    )
    assert policy.steps[0].folds_into == ONE_SUMMARY
    tidier = Tidier(policy, budget_tokens=1_000, summarise=summary_of)
    first = tidier.apply(
        [
            _said("user", "one " * 40),
            _said("assistant", "two " * 40),
            _said("user", "three"),
        ]
    )
    again = tidier.apply(
        [*first.messages, _said("assistant", "four " * 40), _said("user", "five")]
    )
    assert sum(m.checkpoint for m in again.messages) == 1
    assert carried[-1] == "2", "the last summary is carried into the next"
