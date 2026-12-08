"""A prompt the provider served from its cache is billed at the cache price.

Anthropic counts prompt-cache reads and writes apart from `input_tokens`, so a
transport that priced `input_tokens` alone dropped every cached token from the
bill, and OpenAI counts them inside `input_tokens`, so a transport that priced
that figure charged a cache read at the full input price. A spend cap measured
either way is measured against a number the provider never charged.

`cost:` now holds the two prices a provider publishes for its prompt cache,
`cache-read-per-mtok` and `cache-write-per-mtok`. A row that leaves them out
says the provider bills cached tokens at the input price, and a row that writes
`unknown` cannot price a call that used the cache, for the reason a row that
writes `unknown` for its output cannot price any call.
"""

from __future__ import annotations

import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from anthropic.types import Usage as AnthropicUsage  # noqa: E402
from agents.usage import InputTokensDetails, OutputTokensDetails, Usage as AgentsUsage  # noqa: E402

from pact_adapters.resolve import load_catalogue, price_of  # noqa: E402
from pact_adapters.script import Script  # noqa: E402
from pact_adapters.transports.anthropic_transport import AnthropicTransport  # noqa: E402
from pact_adapters.transports.openai_agents_transport import OpenAIAgentsTransport  # noqa: E402

CATALOGUE = """\
models:
  cached:
    served-by: [{ runtime: anthropic-api }]
    cost:
      input-per-mtok: 1.00 USD
      output-per-mtok: 5.00 USD
      cache-read-per-mtok: 0.10 USD
      cache-write-per-mtok: 1.25 USD
  uncached:
    served-by: [{ runtime: anthropic-api }]
    cost: { input-per-mtok: 1.00 USD, output-per-mtok: 5.00 USD }
  unknown-reads:
    served-by: [{ runtime: anthropic-api }]
    cost: { input-per-mtok: 1.00 USD, output-per-mtok: 5.00 USD, cache-read-per-mtok: unknown }
"""


@pytest.fixture
def workspace(tmp_path: Path) -> Path:
    (tmp_path / "models").mkdir()
    (tmp_path / "models" / "catalog.yaml").write_text(CATALOGUE)
    return tmp_path


def test_each_kind_of_prompt_token_is_billed_at_its_own_price(workspace: Path) -> None:
    # 1M plain input, 1M output, 1M cache reads and 1M cache writes:
    # 1.00 + 5.00 + 0.10 + 1.25 USD.
    bill = price_of(
        "cached", 1_000_000, 1_000_000, workspace=workspace,
        cache_read_tokens=1_000_000, cache_write_tokens=1_000_000,
    )
    assert bill == pytest.approx(7.35)


def test_a_row_that_writes_no_cache_price_bills_cached_tokens_at_the_input_price(workspace: Path) -> None:
    entry = load_catalogue(workspace=workspace).get("uncached")
    assert entry is not None
    assert entry.cache_read_cost == entry.cost == entry.cache_write_cost
    bill = price_of(
        "uncached", 0, 0, workspace=workspace,
        cache_read_tokens=1_000_000, cache_write_tokens=1_000_000,
    )
    assert bill == pytest.approx(2.00)


def test_an_unknown_cache_price_prices_no_call_that_read_the_cache(workspace: Path) -> None:
    entry = load_catalogue(workspace=workspace).get("unknown-reads")
    assert entry is not None and entry.cache_read_cost is None
    assert price_of("unknown-reads", 10, 10, workspace=workspace, cache_read_tokens=1) is None
    # A call that never touched the cache is still priced, and a cache write,
    # which the row did not mark unknown, is billed at the input price.
    assert price_of("unknown-reads", 1_000_000, 0, workspace=workspace) == pytest.approx(1.00)
    assert price_of("unknown-reads", 0, 0, workspace=workspace, cache_write_tokens=1_000_000) == pytest.approx(1.00)


def test_the_anthropic_transport_bills_the_cache_tokens_anthropic_counts_apart(workspace: Path) -> None:
    transport = AnthropicTransport(Script([]), model="cached", workspace=str(workspace))
    transport._counted = AnthropicUsage(
        input_tokens=1_000_000,
        output_tokens=0,
        cache_read_input_tokens=1_000_000,
        cache_creation_input_tokens=1_000_000,
    )
    tokens, money = transport.usage()
    assert tokens == 3_000_000
    assert money == pytest.approx(1.00 + 0.10 + 1.25)


def test_the_anthropic_transport_reads_a_call_that_used_no_cache_as_none(workspace: Path) -> None:
    transport = AnthropicTransport(Script([]), model="cached", workspace=str(workspace))
    transport._counted = AnthropicUsage(input_tokens=1_000_000, output_tokens=1_000_000)
    assert transport.usage() == (2_000_000, pytest.approx(6.00))


def test_the_openai_agents_transport_takes_cached_tokens_out_of_the_input_count(workspace: Path) -> None:
    transport = OpenAIAgentsTransport(Script([]), model="cached", workspace=str(workspace))
    transport._model.usage = AgentsUsage(
        requests=1,
        input_tokens=3_000_000,
        input_tokens_details=InputTokensDetails(cached_tokens=1_000_000, cache_write_tokens=1_000_000),
        output_tokens=0,
        output_tokens_details=OutputTokensDetails(reasoning_tokens=0),
        total_tokens=3_000_000,
    )
    tokens, money = transport.usage()
    assert tokens == 3_000_000
    assert money == pytest.approx(1.00 + 0.10 + 1.25)
