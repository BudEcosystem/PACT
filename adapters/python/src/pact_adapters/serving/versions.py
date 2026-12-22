"""How a version range reads, and which versions it admits.

`spec/serving-fit.yaml` `versions:`. A range that does not read answers
`{"refused": <why, word for word>}`.

A decider takes one case and answers one JSON object. A number in a case may
arrive as a number or as its text, and both mean the same; an answer's numbers
are numbers, a yes or no is a boolean, and something unknown is `None`.
"""

from __future__ import annotations

import operator
import re
from collections.abc import Callable, Mapping
from typing import Any

from .amounts import SPACE, text_of

#: A version as its numbers, with the zeroes at its end left off: `1.0` and `1.0.0`
#: are one version, and `0.10` is above `0.9`.
Version = tuple[int, ...]

#: The comparisons, the two-letter ones first, so `>=` is never read as `>`.
_COMPARISONS: dict[str, Callable[[Version, Version], bool]] = {
    ">=": operator.ge, "<=": operator.le, "==": operator.eq, ">": operator.gt, "<": operator.lt,
}

#: Whole numbers joined by dots.
_DOTTED = re.compile(r"[0-9]+(?:\.[0-9]+)*")

_EVERYTHING = "a range that admits everything says nothing: leave `versions` out"
_NOTHING = "a range that admits no version says nothing: no build is ever in it"


class _Refused(Exception):
    """Why a range does not read, in the table's words."""


def _numbers(text: str) -> "list[int] | None":
    """The numbers of a version as written, or `None` when it is not one: each is kept in
    64 bits, as the checker keeps it."""
    if not _DOTTED.fullmatch(text):
        return None
    numbers = [int(n) for n in text.split(".")]
    return numbers if all(n < 2**64 for n in numbers) else None


def _held(numbers: list[int]) -> Version:
    while numbers and numbers[-1] == 0:
        numbers = numbers[:-1]
    return tuple(numbers)


def _next(mark: str, numbers: list[int]) -> str:
    """The version `~` or `^` stops before: `~1.0` at `1.1`, `^1.0` at `2`."""
    at = min(1, len(numbers) - 1)
    if mark == "^":
        at = next((i for i, n in enumerate(numbers) if n), len(numbers) - 1)
    return ".".join(str(n) for n in [*numbers[:at], numbers[at] + 1])


def _why_no_comparison(part: str) -> str:
    """Why a part that starts with none of the comparisons is refused."""
    if part.startswith("="):
        return f"one `=` is not a comparison: write `=={part[1:].lstrip(SPACE)}`"
    mark = re.match(rf"[^0-9A-Za-z.{SPACE}]*", part).group()
    if mark:
        numbers = _numbers(part[len(mark):])
        write = f": write `>={part[1:]},<{_next(mark, numbers)}`" if mark in ("~", "^") and numbers else ""
        return f"`{mark}` is not one of `>=`, `<=`, `>`, `<`, `==`{write}"
    return f"a bare version says no comparison: write `=={part}`" if _numbers(part) else _why_no_version(part)


def _why_no_version(text: str) -> str:
    if _DOTTED.fullmatch(text):
        return "a number too big to count with"
    if re.search(r"[^0-9.]", text):
        return "a version is whole numbers joined by dots, with no letters"
    return "every part of a version between dots is a whole number"


def _part(written: str) -> tuple[str, list[int]]:
    comparison = next((c for c in _COMPARISONS if written.startswith(c)), None)
    if comparison is None:
        raise _Refused(_why_no_comparison(written))
    version = written[len(comparison):]
    if not version:
        raise _Refused("a comparison needs a version after it")
    if any(c in SPACE for c in version):
        joined = re.sub(rf"(?<=[0-9A-Za-z.])[{SPACE}]+(?=[<>=~^!])", ",", written)
        closed = re.sub(f"[{SPACE}]+", "", joined)
        if "," in closed:
            raise _Refused(f"parts are joined by a comma: write `{closed}`")
        raise _Refused(f"no space inside a part: write `{closed}`")
    numbers = _numbers(version)
    if numbers is None:
        raise _Refused(_why_no_version(version))
    return comparison, numbers


def _admits_none(parts: list[tuple[str, Version]]) -> bool:
    """Whether no version is in the range. There is a version between any two that
    differ, so only its two ends decide; and no version is below 0."""
    low, low_left_out = max(
        ((v, c == ">") for c, v in parts if c in (">=", ">", "==")), default=((), False)
    )
    ends = [(v, c != "<") for c, v in parts if c in ("<=", "<", "==")]
    if not ends:
        return False
    high, high_let_in = min(ends)
    return low > high or (low == high and (low_left_out or not high_let_in))


def _range(written: str) -> list[tuple[str, list[int]]]:
    if not written:
        raise _Refused("an empty range says nothing")
    if written == "*":
        raise _Refused(_EVERYTHING)
    pieces = [p.strip(SPACE) for p in written.split(",")]
    if not pieces[-1]:
        raise _Refused("a comma joins two parts, so it never ends a range")
    if "" in pieces:
        raise _Refused("a comma joins two parts, so there is one on each side of it")
    parts = [_part(p) for p in pieces]
    held = [(c, _held(n)) for c, n in parts]
    if all(p == (">=", ()) for p in held):
        raise _Refused(_EVERYTHING)
    if _admits_none(held):
        raise _Refused(_NOTHING)
    return parts


def decide_version(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{written, against: [version, …]}` → `{reads: [part, …], admits: [bool, …]}`, one
    answer for each version of `against`, in its order; `None` for one that is no version."""
    try:
        parts = _range(text_of(case["written"]))
    except _Refused as why:
        return {"refused": str(why)}
    admits: "list[bool | None]" = []
    for version in case.get("against") or []:
        numbers = _numbers(text_of(version))
        admits.append(
            None if numbers is None
            else all(_COMPARISONS[c](_held(numbers), _held(bound)) for c, bound in parts)
        )
    return {"reads": [f"{c} {'.'.join(map(str, n))}" for c, n in parts], "admits": admits}
