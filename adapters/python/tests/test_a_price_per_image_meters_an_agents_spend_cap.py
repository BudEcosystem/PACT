"""A spend cap is metered in what the model is billed in, not in tokens alone.

docs/101 §11, acceptance test 38. A row may price a picture, a question, a second of
sound or a character under `cost.per`, and an agent that binds it is held to its
`cost-per-request-under:` by that price. A cap is promised only when the transport
counts every quantity the row prices: otherwise it is on `RunResult.unmetered`,
because a bill missing part of itself would read as a cap that was kept.

Mutation, measured: billing `prices.bill`'s text and none of its units leaves every
run here at 0 USD and fails `test_the_pictures_reach_the_cap_and_stop_the_run`.
"""

from __future__ import annotations

import asyncio
import math
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))
sys.path.insert(0, str(Path(__file__).resolve().parent))

import serving_kit as kit  # noqa: E402
from pact_adapters.harness import RunResult, ToolCall, run  # noqa: E402
from pact_adapters.ir import AgentSpec, ToolSpec  # noqa: E402
from pact_adapters.limits import Limits  # noqa: E402
from pact_adapters.resolve import load_catalogue, price_of  # noqa: E402
from pact_adapters.script import Script, Turn  # noqa: E402
from pact_adapters.serving import prices  # noqa: E402
from pact_adapters.serving.counted import Counted  # noqa: E402
from pact_adapters.transports import _metering  # noqa: E402
from pact_adapters.transports.anthropic_transport import AnthropicTransport  # noqa: E402
from pact_adapters.transports.autogen_transport import AutoGenTransport  # noqa: E402
from pact_adapters.transports.langchain_transport import LangChainTransport  # noqa: E402
from pact_adapters.transports.langgraph_transport import LangGraphTransport  # noqa: E402
from pact_adapters.transports.openai_agents_transport import OpenAIAgentsTransport  # noqa: E402
from pact_adapters.transports.pydantic_ai_transport import PydanticAITransport  # noqa: E402

COUNTING = [
    AnthropicTransport, AutoGenTransport, LangChainTransport, LangGraphTransport,
    OpenAIAgentsTransport, PydanticAITransport,
]
CAP = "cost-per-request-under"

CATALOGUE = """\
models:
  draws:
    kind: language
    cost: {per: {images: 0.003 USD}}
  talks-and-draws:
    kind: language
    cost:
      input-per-mtok: 0.40 USD
      output-per-mtok: 1.20 USD
      per: {images: 0.003 USD}
  decides:
    kind: decision
    cost: {per: {questions: 0.0001 USD}}
  listens:
    kind: transcription
    cost: {per: {audio-seconds: 0.0002 USD}}
  reads-aloud:
    kind: speech
    cost: {per: {characters: 0.00001 USD}}
  by-the-token:
    kind: language
    cost: {per: {text-tokens: 0.000002 USD, cached-text-tokens: 0.0000005 USD}}
  draws-at-no-known-price:
    kind: language
    cost: {per: {images: unknown}}
"""


@pytest.fixture
def workspace(tmp_path: Path) -> str:
    (tmp_path / "models").mkdir()
    (tmp_path / "models" / "catalog.yaml").write_text(CATALOGUE, encoding="utf-8")
    return str(tmp_path)


def drawing(uses: "dict[str, float] | None" = None) -> Script:
    """A model that goes on drawing until something stops it, two pictures a call."""
    using = {"images": 2} if uses is None else uses
    return Script([Turn("another", (ToolCall("sketch", {}),), uses=using)])


def go(transport: object, cap: str = "0.01 USD") -> RunResult:
    spec = AgentSpec(
        name="artist", description="Draws", instructions="Draw.",
        tools=(ToolSpec("sketch", "put a picture on the page"),), max_steps=6,
        limits=Limits.from_mapping({CAP: cap}),
    )
    return asyncio.run(run(spec, transport, "a cat", {"sketch": lambda a: "kept"}))


@pytest.mark.parametrize("target", COUNTING, ids=lambda t: t.name)
def test_the_pictures_reach_the_cap_and_stop_the_run(target: type, workspace: str) -> None:
    """Two calls of two pictures are 0.012 USD, so the second breaks a cap of 0.01."""
    script = drawing()
    out = go(target(script, model="draws", workspace=workspace))
    assert out.stopped_by is not None, out.halted
    assert out.stopped_by.ceiling.field == CAP
    assert script.calls == 2
    assert out.spent == pytest.approx(0.012)
    assert CAP not in out.unmetered


def test_a_row_that_prices_text_and_pictures_is_billed_for_both(workspace: str) -> None:
    transport = LangGraphTransport(drawing(), model="talks-and-draws", workspace=workspace)
    out = go(transport)
    said = [s.counted for s in out.asked_of_the_model]
    text = sum(c.prompt * 0.40e-6 + c.completion * 1.20e-6 for c in said)
    assert len(said) == 2 and text > 0
    assert out.spent == pytest.approx(0.012 + text)


@pytest.mark.parametrize("model", ["draws", "talks-and-draws"])
def test_a_transport_that_counts_no_pictures_says_the_cap_is_not_held(model: str, workspace: str) -> None:
    """The text half is countable, and is not billed alone under the whole bill's name.

    Mutation, measured: `can_price` leaving out whether each unit is counted takes
    the cap off `unmetered` and fails both.
    """
    transport = LangGraphTransport(drawing(uses={}), model=model, workspace=workspace)
    assert transport.prices_money is False
    out = go(transport)
    assert CAP in out.unmetered
    assert out.stopped_by is None or out.stopped_by.ceiling.field != CAP
    assert transport.usage()[1] is None and transport.usage()[0] > 0, "counted, and no bill"
    assert out.spent == 0.0


def test_a_script_that_may_carry_what_nothing_prices_says_the_cap_is_not_held(workspace: str) -> None:
    """Every such call has no bill. Mutation, measured: `can_price` leaving out what the
    row cannot price ends the run at its step limit, 0 USD metered and nothing said."""
    out = go(LangGraphTransport(drawing({"images": 2, "questions": 1}), model="draws", workspace=workspace))
    assert out.spent == 0.0
    assert CAP in out.unmetered


def test_a_price_nobody_knows_holds_no_cap(workspace: str) -> None:
    transport = LangGraphTransport(drawing(), model="draws-at-no-known-price", workspace=workspace)
    assert transport.prices_money is False
    assert CAP in go(transport).unmetered


@pytest.mark.parametrize("model, uses, a_call", [
    ("decides", {"questions": 12}, 0.0012),
    ("listens", {"audio-seconds": 42.5}, 0.0085),
    ("reads-aloud", {"characters": 420}, 0.0042),
])
def test_each_kind_of_row_is_metered_in_its_own_unit(
    model: str, uses: dict, a_call: float, workspace: str
) -> None:
    """A cap of a call and a half is broken by the second call, whatever the unit."""
    script = drawing(uses)
    out = go(LangGraphTransport(script, model=model, workspace=workspace), cap=f"{a_call * 1.5:.6f} USD")
    assert out.stopped_by is not None and out.stopped_by.ceiling.field == CAP
    assert script.calls == 2 and out.spent == pytest.approx(a_call * 2)


def test_cache_reads_by_the_token_are_billed_at_their_own_price(workspace: str) -> None:
    """Anthropic counts them, so a row that prices them can be held; a transport that
    counts none cannot say how much of the prompt was the cheaper kind."""
    from anthropic.types import Usage

    transport = AnthropicTransport(Script([Turn("done")]), model="by-the-token", workspace=workspace)
    assert transport.prices_money is True
    transport._counted = Usage(
        input_tokens=400, output_tokens=500, cache_read_input_tokens=600, cache_creation_input_tokens=0
    )
    assert transport.usage() == (1500, pytest.approx(900 * 2e-6 + 600 * 5e-7))
    assert LangGraphTransport(Script([Turn("done")]), model="by-the-token", workspace=workspace).prices_money is False


def test_a_call_nobody_counted_has_no_bill_on_a_row_priced_by_the_unit(workspace: str) -> None:
    """Nor has a price asked for by tokens alone, which would call a cap out of reach that
    the pictures break. Mutation, measured: `price_of` going on to the per-million
    arithmetic bills the text alone, 0.0016 USD, and fails."""
    assert price_of("talks-and-draws", 1000, 1000, workspace=workspace) is None
    assert _metering.priced("talks-and-draws", 1000, 1000, workspace) == (2000, None)
    assert _metering.can_price("talks-and-draws", workspace) is False
    assert _metering.can_price("talks-and-draws", workspace, frozenset({"text-tokens", "images"})) is True


@pytest.mark.parametrize("case", kit.cases("prices"), ids=lambda c: c["name"])
def test_every_shared_case_is_billed_as_written(case: dict) -> None:
    """`tests/conformance/prices.json`, which the other two ports replay.

    Mutations, measured: letting an unlisted quantity through, reading a silent
    cache as an uncounted one, and billing only the tokens past a tier's length
    each fail the case that names it.
    """
    answer, expected = dict(kit.decide(case["decider"], case["case"])), dict(case["expect"])
    money, wanted = answer.pop("money", None), expected.pop("money", None)
    assert answer == expected
    assert (money is None) == (wanted is None)
    assert money is None or math.isclose(money, wanted, rel_tol=1e-9)


def test_text_by_the_million_is_billed_as_the_catalogue_bills_it(workspace: str) -> None:
    """The two readers of a text price agree on every shipped row, cache and all."""
    asked = 0
    for row in load_catalogue(workspace=workspace).entries:
        if not row.cost_written or row.cost_written.get("per"):
            continue
        for plain, read, written in ((900, 0, 0), (100, 700, 100), (150_000, 60_000, 0)):
            old = load_catalogue().price_of(row.name, plain, 50, read, written)
            new = prices.bill(row.cost_written, Counted(plain + read + written, 50, read, written)).money
            assert (old is None) == (new is None), row.name
            assert old is None or math.isclose(old, new, rel_tol=1e-9), row.name
            asked += 1
    assert asked > 20
