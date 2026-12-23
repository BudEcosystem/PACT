"""What decides a run can be metered and what bills its calls read a price alike.

`prices.can_price` promises a cap before the run and `resolve.price_of` bills each call
during it. Each had a reader of its own. Measured on a row with no `per:`, for 1,500
tokens in and 200 out:

    $400 / $1200          can_price yes   price_of None     the cap is promised and never counts
    400 USD / 1200 EUR    can_price no    price_of 0.84     a sum of two currencies
    400 USD per million   can_price no    price_of 0.84     words nobody reads
    -1 USD                can_price no    price_of 0.2385   a call that pays the caller
    above-tokens: "5"     the tier applied by one, dropped by the other

Every case of `prices.json` with nothing but text in it is asked of `price_of` here, so
a spelling added there is held here too.

Mutation, measured: `Catalogue.price_of` multiplying the row's own figures instead of
asking `prices.bill`, and a tier's length taken only where it is a number, each fail this.
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

import pytest
import yaml

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

import serving_kit as kit  # noqa: E402
from pact_adapters.resolve import price_of  # noqa: E402
from pact_adapters.transports._metering import can_price  # noqa: E402

TEXT_ALONE = [
    c for c in kit.cases("prices", "bill")
    if c["case"]["cost"] and "per" not in c["case"]["cost"] and not c["case"]["counted"]["quantities"]
    and c["case"]["counted"]["counts"] == ["text-tokens"]
]


def test_there_are_spellings_to_ask_about() -> None:
    assert len(TEXT_ALONE) >= 15, len(TEXT_ALONE)


@pytest.mark.parametrize("held", TEXT_ALONE, ids=lambda c: c["name"])
def test_a_call_is_billed_as_the_shared_case_says(held: dict[str, Any], tmp_path: Path) -> None:
    cost, counted = held["case"]["cost"], held["case"]["counted"]
    folder = tmp_path / "models"
    folder.mkdir()
    rows = {"row-a": {"served-by": [{"runtime": "anthropic-api"}], "cost": cost}}
    (folder / "catalog.yaml").write_text(yaml.safe_dump({"models": rows}, allow_unicode=True), encoding="utf-8")
    read, wrote = counted["cache-read"] or 0, counted["cache-write"] or 0
    said = price_of(
        "row-a", counted["prompt"] - read - wrote, counted["completion"], workspace=str(tmp_path),
        cache_read_tokens=read, cache_write_tokens=wrote,
    )
    assert said == (pytest.approx(held["expect"]["money"]) if "money" in held["expect"] else None)
    if can_price("row-a", str(tmp_path)):
        assert said is not None, "a cap that was promised, and a call that cannot count towards it"
