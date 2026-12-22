"""How the figures of a request's size, a rate, a memory line and a pace read.

`spec/serving-fit.yaml` `quantities:`, `rates:`, `admission:` and `pace:`. A value
that does not read answers `{"refused": <why, word for word>}`, and nothing else.

A decider takes one case and answers one JSON object. A number in a case may
arrive as a number or as its text, and both mean the same; an answer's numbers
are numbers, a yes or no is a boolean, and something unknown is `None`.

The readings the other tables share are here too: a line as text, a number, and a
number as the exact proportion it was written as.
"""

from __future__ import annotations

import math
import re
from collections.abc import Mapping
from decimal import Decimal
from fractions import Fraction
from typing import Any

from ..machine import SPACE

#: A number as the checker reads one. `float()` alone would take `1_000`, and the
#: digits of other scripts.
_NUMBER = re.compile(r"[+-]?(?:(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:e[+-]?[0-9]+)?|inf(?:inity)?)", re.I | re.A)

#: The most decimal places a proportion is read to.
_PLACES = 18

_LENGTHS = ("second", "minute", "hour")


def text_of(written: Any) -> str:
    """A line as text, without the spaces around it; a boolean is the word it was."""
    if isinstance(written, bool):
        return "yes" if written else "no"
    return str(written).strip(SPACE)


def words_in(written: Any) -> list[str]:
    """A line cut at its spaces."""
    return [w for w in re.split(f"[{SPACE}]+", text_of(written)) if w]


def words_of(written: Any) -> list[str]:
    """A line that is a list of words, or one word written alone."""
    if written is None:
        return []
    return [text_of(w) for w in (written if isinstance(written, list | tuple) else [written])]


def number_of(written: Any) -> "float | None":
    """A number as written, or `None`. One too big to hold is infinite, and `nan` is
    what it says: not a number."""
    text = text_of(written)
    return float(text) if _NUMBER.fullmatch(text) else None


def proportion_of(number: float) -> Fraction:
    """A ratio or a share as exactly the decimal it was written as: `0.25` is a quarter,
    not the double nearest it. Below nothing, or endless, it is nothing."""
    if not math.isfinite(number) or number <= 0:
        return Fraction(0)
    exact = Fraction(Decimal(repr(number)))
    return Fraction(math.floor(exact * 10**_PLACES), 10**_PLACES)


def plain(number: float) -> str:
    """A number as a reader would write it: `0.5`, `2`, never `5e-05`."""
    text = format(Decimal(repr(number)), "f")
    return text.removesuffix(".0")


def nearest(number: "float | Fraction") -> int:
    """The nearest whole number, a half going up. `round` sends a half to the even one."""
    whole = math.floor(number)
    return whole + (number - whole >= Fraction(1, 2))


def _refused(why: str) -> dict[str, Any]:
    return {"refused": why}


def _side(text: str) -> "int | str":
    """One side of a picture in pixels, or why it is not one."""
    if not re.fullmatch(r"[0-9]+", text):
        if number_of(text) is not None:
            return "a picture is a whole number of pixels each way"
        return "a picture's size is a width by a height: `1024x1024`"
    pixels = int(text)
    if pixels == 0:
        return "a picture is at least one pixel each way"
    return pixels if pixels < 2**64 else "a number too big to count with"


def _picture(text: str) -> dict[str, Any]:
    width, by, height = text.partition("x")
    if not by:
        if "X" in text:
            return _refused("written with a small `x`: `1024x1024`")
        return _refused("a picture's size is a width by a height: `1024x1024`")
    if any(c in SPACE for c in text):
        return _refused("written with no spaces: `1024x1024`")
    sides = [_side(width), _side(height)]
    for side in sides:
        if isinstance(side, str):
            return _refused(side)
    return {"reads": sides}


def decide_quantity(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{quantity, written}` → `{reads}`: a number, or `[width, height]` for `image-size`."""
    quantity, text = text_of(case["quantity"]), text_of(case["written"])
    if quantity == "image-size":
        return _picture(text)
    if "x" in text and all(_NUMBER.fullmatch(side) for side in text.split("x")):
        return _refused("only a picture's size is a width by a height")
    number = number_of(text)
    if number is None:
        if re.match(r"[0-9]", text):
            return _refused(
                f"a quantity is a bare number in its own unit; `{quantity}` already says what it counts"
            )
        return _refused("not a number")
    if math.isinf(number):
        return _refused("a number too big to count with")
    if number < 0:
        return _refused("a request never carries less than nothing")
    return {"reads": number}


def decide_rate(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{written}` → `{count, per, per-stream}`: `20 per minute`, `30 per second per stream`."""
    shape = "a rate is a count per length of time: `20 per minute`"
    words = words_in(case["written"])
    if not words:
        return _refused(shape)
    if "/" in words[0]:
        return _refused("written with the word `per`: `20 per minute`")
    count = number_of(words[0])
    if count is None:
        return _refused(shape)
    if len(words) == 1:
        return _refused("a rate says what it is counted over: `20 per minute`")
    if words[1] != "per" or len(words) < 3:
        return _refused(shape)
    per, after = words[2], words[3:]
    if per in [f"{length}s" for length in _LENGTHS]:
        return _refused("the length of time is one word, singular: `per minute`")
    if per not in _LENGTHS:
        return _refused("counted per second, per minute or per hour")
    if after not in ([], ["per", "stream"]):
        return _refused("the only thing a rate is counted per, after its length of time, is `per stream`")
    if count <= 0:
        return _refused("a rate of nothing promises nothing")
    if math.isinf(count):
        return _refused("a number too big to count with")
    return {"count": count, "per": per, "per-stream": bool(after)}


def decide_admission(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{grows}` → `{needs-line}`, or `{written}` → `{reads}`: whether admission needs a
    memory line, and what one may be."""
    if "grows" in case:
        return {"needs-line": text_of(case["grows"]) in ("yes", "true")}
    share = number_of(case["written"])
    if share is None:
        return _refused("not a number")
    if share > 1:
        return _refused("a share of memory is no more than all of it")
    if share < 0:
        return _refused("a share of memory is never below nothing")
    if share == 0:
        return _refused("a line at nothing lets no request in")
    return {"reads": share}


def decide_pace(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{written}` → `{reads}`: media seconds handled per second, never below 1.0."""
    pace = number_of(case["written"])
    if pace is None:
        return _refused("a pace is a ratio to real time, written as a number — `1.2`")
    if pace < 1:
        return _refused(
            "a pace below 1.0 handles sound slower than it arrives, so a live stream falls behind"
        )
    if math.isinf(pace):
        return _refused("a number too big to count with")
    return {"reads": pace}
