"""What a call costs on a catalogue row, from the row's own `cost:` block.

A row prices text per million tokens (`input-per-mtok` and its siblings) or per
unit (`per:`), and may price anything else a request carries per unit: a
picture, a second of sound, a question. These are the rules, and
`tests/conformance/prices.json` holds every port to them:

1. **Text.** A row that writes any per-million price needs both `input-per-mtok`
   and `output-per-mtok`. A prompt longer than `long-prompt.above-tokens` is
   billed wholly at that tier. Else, where the row writes `per.text-tokens`,
   every prompt and completion token is that price. Else text is not billed.
2. **A cache.** Tokens it served cost the row's cache-read price: the
   per-million one, or `per.cached-text-tokens` beside either text price.
   Tokens written into it cost `cache-write-per-mtok`. Without such a price, or
   when the provider did not say what its cache served, they cost what plain
   input costs. A long-prompt tier has its own cache prices, or its input price.
3. **Units.** Each other quantity written under `per` costs its price times its
   count. A quantity priced and not counted leaves the call unpriced, whatever
   it carried. So does an unknown price for something counted above zero.
4. **Something `per` does not write**, counted above zero, is covered by the
   text price when the row has one. Otherwise the call is unpriced.
5. A row with no price at all, or prices in two currencies, prices nothing.

A price is `0.003 USD`, `USD 0.003`, `$0.003`, or a number alone, which is in
USD. `resolve` ranks rows on the same reader (`read`), so a row is never offered on
a price it cannot be billed at. Anything else, `unknown` among it, is a price nobody knows, and unknown is
never zero. The first reason found, in the order above and then in the schema's
order of quantities, is the one said.
"""

from __future__ import annotations

import math
import re
from collections.abc import Iterable, Mapping, Set
from dataclasses import dataclass
from typing import Any

from .amounts import words_in
from .counted import Counted
from .curve import whole_of
from .tables import quantity_order

INPUT, OUTPUT = "input-per-mtok", "output-per-mtok"
CACHE_READ, CACHE_WRITE = "cache-read-per-mtok", "cache-write-per-mtok"
PER_MILLION = (INPUT, OUTPUT, CACHE_READ, CACHE_WRITE)
LONG_PROMPT = "long-prompt"
#: Text, told by a call's token figures and never by an entry of `quantities`.
TEXT, CACHED = "text-tokens", "cached-text-tokens"

_MILLION = 1e6
#: A number as every port reads one: ASCII digits, a point, an exponent.
_NUMBER = re.compile(r"[+-]?(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][+-]?[0-9]+)?")
_CURRENCY = re.compile(r"[A-Za-z]{3}")

NO_PRICE = "the row writes no price"


@dataclass(frozen=True)
class Bill:
    """What one call cost, or why nobody can say. Exactly one of the two is said."""

    #: The amount, or `None` when the call is unpriced.
    money: "float | None"
    currency: str = ""
    #: Why it is unpriced; empty when it is priced.
    unpriced: str = ""


@dataclass(frozen=True)
class CanPrice:
    """Whether a row can bill a transport's calls, and why not."""

    prices: bool
    unpriced: str = ""


class _Unpriced(Exception):
    """Why nothing can be billed, in words."""


def _amount(written: str) -> "float | None":
    if not _NUMBER.fullmatch(written):
        return None
    amount = float(written)
    return amount if math.isfinite(amount) and amount >= 0 else None


def read(written: Any) -> "tuple[float, str] | None":
    """`(amount, currency)` of a price as written, or `None` for one nobody knows."""
    if isinstance(written, bool) or not isinstance(written, (int, float, str)):
        return None
    words = words_in(written)
    if words and words[0].startswith("$"):
        words = [w for w in (words[0][1:], *words[1:]) if w] + ["USD"]
    elif len(words) == 1:
        words.append("USD")
    if len(words) != 2:
        return None
    if _amount(words[0]) is None:
        words.reverse()
    amount = _amount(words[0])
    if amount is None or not _CURRENCY.fullmatch(words[1]):
        return None
    return amount, words[1].upper()


def _known(block: Mapping[str, Any], key: str, shown: str = "") -> float:
    price = read(block.get(key))
    if price is None:
        raise _Unpriced(f"no price is known for `{shown}{key}`")
    return price[0]


def _in_order(names: Iterable[str]) -> list[str]:
    """`names` in the schema's order of quantities, any it does not know last."""
    order = {name: i for i, name in enumerate(quantity_order())}
    return sorted(names, key=lambda name: (order.get(name, len(order)), name))


class _Row:
    """A `cost:` block, its parts told apart. Raises when nothing on it can be billed."""

    def __init__(self, cost: Any) -> None:
        self.cost: Mapping[str, Any] = cost if isinstance(cost, Mapping) else {}
        per = self.cost.get("per")
        self.per: Mapping[str, Any] = per if isinstance(per, Mapping) else {}
        tier = self.cost.get(LONG_PROMPT)
        self.tier: Mapping[str, Any] = tier if isinstance(tier, Mapping) else {}
        self.per_million = any(key in self.cost for key in (*PER_MILLION, LONG_PROMPT))
        self.prices_text = self.per_million or TEXT in self.per
        self.units = _in_order(name for name in self.per if name not in (TEXT, CACHED))
        written = [block.get(key) for block in (self.cost, self.tier) for key in PER_MILLION]
        prices = [read(price) for price in (*written, *self.per.values())]
        currencies = sorted({price[1] for price in prices if price is not None})
        if not currencies:
            raise _Unpriced(NO_PRICE)
        if len(currencies) > 1:
            raise _Unpriced(f"the row is priced in {' and '.join(currencies)}")
        self.currency = currencies[0]

    def counted_in(self, name: str, counts: Set[str]) -> None:
        if name not in counts:
            raise _Unpriced(f"the row prices `{name}`, which is not counted")

    def text(self, counted: Counted) -> float:
        """What the tokens cost, cache and all."""
        prompt, completion = max(0, counted.prompt), max(0, counted.completion)
        read, written = max(0, counted.cache_read or 0), max(0, counted.cache_write or 0)
        plain = max(0, prompt - read - written)
        cached_by_unit = CACHED in self.per
        if self.per_million:
            block, shown, above = self.cost, "", starts_after(self.tier)
            if above is not None and prompt > above:
                block, shown, cached_by_unit = self.tier, f"{LONG_PROMPT}.", False
            into = _known(block, INPUT, shown) / _MILLION
            out_of = _known(block, OUTPUT, shown) / _MILLION
            reading = writing = into
            if CACHE_READ in block:
                cached_by_unit = False
                if read:
                    reading = _known(block, CACHE_READ, shown) / _MILLION
            if written and CACHE_WRITE in block:
                writing = _known(block, CACHE_WRITE, shown) / _MILLION
        else:
            into = 0.0
            if TEXT in self.per:
                self.counted_in(TEXT, counted.counts)
                into = _known(self.per, TEXT, "per.") if prompt + completion else 0.0
            out_of = reading = writing = into
        if cached_by_unit:
            self.counted_in(CACHED, counted.counts)
            if read:
                reading = _known(self.per, CACHED, "per.")
        return plain * into + completion * out_of + read * reading + written * writing


def starts_after(tier: Mapping[str, Any]) -> "int | None":
    """The prompt length a tier starts after, written as a number or as its text, or
    `None` for a tier without one."""
    return whole_of(tier.get("above-tokens")) or None


def bill(cost: Mapping[str, Any], counted: Counted) -> Bill:
    """What `counted` costs on `cost`, a row's `cost:` block as written."""
    try:
        row = _Row(cost)
        total = row.text(counted)
        for name in row.units:
            row.counted_in(name, counted.counts)
            count = counted.quantities.get(name, 0)
            if count > 0:
                total += _known(row.per, name, "per.") * count
        for name in _in_order(counted.quantities):
            if name in row.per or name in (TEXT, CACHED) or row.prices_text:
                continue
            if counted.quantities[name] > 0:
                raise _Unpriced(f"the call carried `{name}`, which the row writes no price for")
    except _Unpriced as why:
        return Bill(None, unpriced=str(why))
    return Bill(total, row.currency)


def can_price(cost: Mapping[str, Any], counts: Set[str]) -> CanPrice:
    """Whether the calls of a transport that counts `counts` can be billed on `cost`.

    True when at least one price is written, all in one currency, no written
    price is unknown, the text rule is complete or absent, every quantity written
    under `per` is one of `counts`, and nothing in `counts` can go unpriced. The
    last is for a row with no text price to cover it: a call that carried such a
    quantity would have no bill, and a cap over it would be broken in silence.
    """
    try:
        row = _Row(cost)
        if row.per_million:
            for block, shown in ((row.cost, ""), (row.tier, f"{LONG_PROMPT}.")):
                if not block:
                    continue
                for key in PER_MILLION:
                    if key in (INPUT, OUTPUT) or key in block:
                        _known(block, key, shown)
        for name in _in_order(row.per):
            row.counted_in(name, counts)
            _known(row.per, name, "per.")
        for name in _in_order(counts):
            if not (row.prices_text or name in row.per or name in (TEXT, CACHED)):
                raise _Unpriced(f"a call may carry `{name}`, which the row writes no price for")
    except _Unpriced as why:
        return CanPrice(False, str(why))
    return CanPrice(True)
