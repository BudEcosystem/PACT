"""A call whose prompt is longer than a row's `long-prompt:` length is billed at the tier.

Some providers publish two prices for one model: Anthropic bills Claude Haiku 5.5
at 0.10 USD per million input tokens for a prompt up to 100,000 tokens and 0.50
USD above it, and OpenAI bills gpt-5.4 at 2.50 USD up to 272,000 tokens and 5.00
above. `cost:` held one number per direction, so such a row either under-billed
every long call or over-billed every short one, and gpt-5.4 was left `unknown`.

`cost.long-prompt` now holds the second set of prices and the length they start
after. The whole call is billed at the tier once its prompt (plain input plus
cache reads and writes) is longer than that length, and an `unknown` tier price
leaves a long call unpriced, as an `unknown` base price leaves every call.
"""

from __future__ import annotations

import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from anthropic.types import Usage as AnthropicUsage  # noqa: E402

from pact_adapters.resolve import PriceTier, load_catalogue, price_of  # noqa: E402
from pact_adapters.script import Script  # noqa: E402
from pact_adapters.transports.anthropic_transport import AnthropicTransport  # noqa: E402

CATALOGUE = """\
models:
  tiered:
    served-by: [{ runtime: anthropic-api }]
    cost:
      input-per-mtok: 0.10 USD
      output-per-mtok: 0.50 USD
      cache-read-per-mtok: 0.01 USD
      cache-write-per-mtok: 0.125 USD
      long-prompt:
        above-tokens: 100000
        input-per-mtok: 0.50 USD
        output-per-mtok: 2.50 USD
        cache-read-per-mtok: 0.05 USD
        cache-write-per-mtok: 0.625 USD
  tier-without-cache-prices:
    served-by: [{ runtime: anthropic-api }]
    cost:
      input-per-mtok: 1.00 USD
      output-per-mtok: 5.00 USD
      long-prompt: { above-tokens: 10, input-per-mtok: 2.00 USD, output-per-mtok: 10.00 USD }
  unknown-tier:
    served-by: [{ runtime: anthropic-api }]
    cost:
      input-per-mtok: 1.00 USD
      output-per-mtok: 5.00 USD
      long-prompt: { above-tokens: 10, input-per-mtok: unknown, output-per-mtok: unknown }
  no-length:
    served-by: [{ runtime: anthropic-api }]
    cost:
      input-per-mtok: 1.00 USD
      output-per-mtok: 5.00 USD
      long-prompt: { input-per-mtok: 2.00 USD, output-per-mtok: 10.00 USD }
"""


@pytest.fixture
def workspace(tmp_path: Path) -> Path:
    (tmp_path / "models").mkdir()
    (tmp_path / "models" / "catalog.yaml").write_text(CATALOGUE)
    return tmp_path


def test_the_tier_is_read_into_the_row(workspace: Path) -> None:
    entry = load_catalogue(workspace=workspace).get("tiered")
    assert entry is not None
    assert entry.long_prompt == PriceTier(
        above_tokens=100_000,
        cost=pytest.approx(0.0005),
        output_cost=pytest.approx(0.0025),
        cache_read_cost=pytest.approx(0.00005),
        cache_write_cost=pytest.approx(0.000625),
    )
    assert load_catalogue(workspace=workspace).get("unknown-tier").long_prompt.cost is None


def test_a_prompt_at_the_length_is_billed_at_the_base_prices(workspace: Path) -> None:
    # 100,000 tokens in, 1,000,000 out: 0.01 + 0.50 USD.
    assert price_of("tiered", 100_000, 1_000_000, workspace=workspace) == pytest.approx(0.51)


def test_a_longer_prompt_is_billed_wholly_at_the_tier(workspace: Path) -> None:
    # 100,001 tokens in, 1,000,000 out: every input token at 0.50 USD per million.
    assert price_of("tiered", 100_001, 1_000_000, workspace=workspace) == pytest.approx(
        100_001 * 0.50 / 1e6 + 2.50
    )


def test_cache_tokens_count_toward_the_length_and_bill_at_the_tier(workspace: Path) -> None:
    # 1,000 plain + 60,000 read + 40,000 written = 101,000 prompt tokens.
    bill = price_of(
        "tiered", 1_000, 0, workspace=workspace, cache_read_tokens=60_000, cache_write_tokens=40_000
    )
    assert bill == pytest.approx((1_000 * 0.50 + 60_000 * 0.05 + 40_000 * 0.625) / 1e6)
    short = price_of(
        "tiered", 1_000, 0, workspace=workspace, cache_read_tokens=59_000, cache_write_tokens=40_000
    )
    assert short == pytest.approx((1_000 * 0.10 + 59_000 * 0.01 + 40_000 * 0.125) / 1e6)


def test_a_tier_that_writes_no_cache_price_bills_cached_tokens_at_its_input_price(workspace: Path) -> None:
    bill = price_of(
        "tier-without-cache-prices", 0, 0, workspace=workspace,
        cache_read_tokens=1_000_000, cache_write_tokens=1_000_000,
    )
    assert bill == pytest.approx(4.00)


def test_an_unknown_tier_price_prices_no_long_call(workspace: Path) -> None:
    assert price_of("unknown-tier", 11, 0, workspace=workspace) is None
    # A call at the length is still billed at the base prices.
    assert price_of("unknown-tier", 10, 0, workspace=workspace) == pytest.approx(10 * 1.00 / 1e6)


def test_a_tier_without_a_length_is_read_as_no_tier(workspace: Path) -> None:
    # `pact check` refuses it; a reader that meets one anyway bills the row's own prices.
    entry = load_catalogue(workspace=workspace).get("no-length")
    assert entry is not None and entry.long_prompt is None
    assert price_of("no-length", 1_000_000, 0, workspace=workspace) == pytest.approx(1.00)


def test_the_anthropic_transport_bills_a_long_call_at_the_tier(workspace: Path) -> None:
    transport = AnthropicTransport(Script([]), model="tiered", workspace=str(workspace))
    transport._counted = AnthropicUsage(
        input_tokens=2_000,
        output_tokens=1_000,
        cache_read_input_tokens=150_000,
        cache_creation_input_tokens=None,
    )
    tokens, money = transport.usage()
    assert tokens == 153_000
    assert money == pytest.approx((2_000 * 0.50 + 1_000 * 2.50 + 150_000 * 0.05) / 1e6)


def test_the_shipped_claude_haiku_5_5_row_carries_its_long_prompt_tier() -> None:
    entry = load_catalogue().get("claude-haiku-5-5")
    assert entry is not None and entry.long_prompt is not None
    assert entry.long_prompt.above_tokens == 100_000
    assert price_of("claude-haiku-5-5", 1_000_000, 0) == pytest.approx(0.50)
    assert price_of("claude-haiku-5-5", 100_000, 0) == pytest.approx(0.01)


def test_the_shipped_gpt_5_4_row_is_priced_at_both_lengths() -> None:
    assert price_of("gpt-5.4", 272_000, 0) == pytest.approx(272_000 * 2.50 / 1e6)
    assert price_of("gpt-5.4", 272_001, 1_000_000) == pytest.approx(272_001 * 5.00 / 1e6 + 22.50)
