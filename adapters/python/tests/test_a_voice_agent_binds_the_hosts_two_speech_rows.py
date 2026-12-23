"""A voice cascade is two speech deployments and one agent, joined by the agent.

docs/101 §4.12h. The host serves a transcriber and a speaker under deployments of their
own; an agent's `voice:` block is where the three models meet, so `voice.plan_for` has
to find the two in the catalogue the host shows, and each is billed in its own unit.
Where the catalogue has no such row the plan says which half is missing and what to
write: it used to name a model called nothing and hand that to the phone line.
"""

from __future__ import annotations

import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))
sys.path.insert(0, str(Path(__file__).resolve().parent))

from pact_adapters.resolve import Catalogue, load_catalogue  # noqa: E402
from pact_adapters.serving.counted import Counted  # noqa: E402
from pact_adapters.serving.prices import bill  # noqa: E402
from pact_adapters.voice import VoicePlan, plan_for  # noqa: E402
from trees import REPO, shown  # noqa: E402


@pytest.fixture(scope="module")
def host() -> Catalogue:
    """The worked serving catalogue, as `pact show` prints it.

    That document is a catalogue, which is what a workspace holds under `models`.
    """
    return load_catalogue(document={"models": shown(REPO / "examples/serving")})


def plan(catalogue: "Catalogue | None" = None, **voice: str) -> VoicePlan:
    agent = {"model": "chat-model-b", "voice": {"talking": "takes-turns", **voice}}
    made = plan_for({"agents": {"desk": agent}}, "desk", catalogue)
    assert made is not None
    return made


def test_the_plan_picks_the_hosts_transcriber_and_speaker(host: Catalogue) -> None:
    """Mutation, measured: asking for `kind: language` in place of `transcription`
    names a chat model as the ear and fails."""
    made = plan(host)
    assert (made.pipeline, made.hears_with, made.thinks_with, made.speaks_with) == (
        "transcribe-think-speak", "listen-model-a", "chat-model-b", "speak-model-a",
    )
    assert "PACT picked them" in made.why
    assert host.get(made.hears_with).deployments == ("listen",)
    assert host.get(made.speaks_with).deployments == ("speak",)


def test_each_half_is_billed_in_its_own_unit(host: Catalogue) -> None:
    """Half a minute heard and 420 characters said; neither row has a price per token."""
    made = plan(host)
    heard = Counted(0, 0, quantities={"audio-seconds": 30}, counts=frozenset({"audio-seconds"}))
    said = Counted(0, 0, quantities={"characters": 420}, counts=frozenset({"characters"}))
    listens, speaks = (host.get(m).cost_written for m in (made.hears_with, made.speaks_with))
    assert bill(listens, heard).money == pytest.approx(0.006)
    assert bill(speaks, said).money == pytest.approx(0.0042)
    assert bill(listens, said).unpriced == "the row prices `audio-seconds`, which is not counted"


def test_the_shipped_catalogue_has_neither_half_and_the_plan_says_so() -> None:
    """Mutation, measured: without the branch the plan is `transcribe-think-speak`
    through a model named nothing, and this fails."""
    made = plan()
    assert (made.pipeline, made.hears_with, made.speaks_with) == ("", "", "")
    assert made.why == (
        "no model in the catalogue turns speech into words and none speaks, so this agent cannot "
        "be talked to yet; add a `kind: transcription` row and a `kind: speech` row, or name one in "
        "`voice.hears-with:` and `voice.speaks-with:`"
    )


@pytest.mark.parametrize("named, missing, other", [
    ({"hears-with": "our-ear"}, "`voice.speaks-with:`", "hears-with"),
    ({"speaks-with": "our-voice"}, "`voice.hears-with:`", "speaks-with"),
])
def test_one_half_named_leaves_the_other_to_be_said(named: dict, missing: str, other: str) -> None:
    made = plan(**named)
    assert made.pipeline == ""
    assert missing in made.why and other not in made.why
    assert (made.hears_with or made.speaks_with) == next(iter(named.values())), "what was named is kept"


def test_both_halves_named_are_kept_whatever_the_catalogue_holds() -> None:
    made = plan(**{"hears-with": "our-ear", "speaks-with": "our-voice"})
    assert (made.pipeline, made.hears_with, made.speaks_with) == (
        "transcribe-think-speak", "our-ear", "our-voice",
    )


def test_what_an_author_wrote_beats_what_the_host_offers(host: Catalogue) -> None:
    made = plan(host, **{"hears-with": "our-ear"})
    assert (made.hears_with, made.speaks_with) == ("our-ear", "speak-model-a")
