"""A measured figure at several input lengths, and how a length of time is written.

A measurement records times or rates at lengths. Between two points the figure is
read in a straight line; below the lowest point the lowest point's figure is read,
since neither curve gets better as the input grows; above the top point there is
no figure, because nobody measured one. The rules are
`crates/pact-control/src/figures/curve.rs`'s.
"""

from __future__ import annotations

import math
import re
from collections.abc import Mapping
from dataclasses import dataclass
from typing import Any

from ..machine import SPACE

#: A figure as text: digits, a point, an exponent. Python's own reader also takes
#: `1_000`, which no other port does.
_FIGURE = re.compile(r"[+-]?([0-9]+\.?[0-9]*|\.[0-9]+)([eE][+-]?[0-9]+)?")
_WHOLE = re.compile(r"\+?[0-9]+")

#: One past the largest count a figure is kept in.
_TOP = 2**64


def text_of(written: Any) -> "str | None":
    """A value as an author writes it, trimmed; `None` for a list, a map or nothing."""
    if isinstance(written, bool):
        return "yes" if written else "no"
    if isinstance(written, str):
        return written.strip(SPACE)
    if isinstance(written, float) and written.is_integer():
        return str(int(written))
    if isinstance(written, int | float):
        return repr(written)
    return None


def whole_of(written: Any) -> "int | None":
    """A whole number at or above nothing, from a number or its text."""
    text = text_of(written)
    if text is None or not _WHOLE.fullmatch(text) or int(text) >= _TOP:
        return None
    return int(text)


def _figure_of(written: Any) -> "float | None":
    text = text_of(written)
    if text is None or not _FIGURE.fullmatch(text):
        return None
    read = float(text)
    return read if math.isfinite(read) and read >= 0.0 else None


@dataclass(frozen=True)
class Curve:
    """Points `(length, figure)`, sorted by length, every length distinct."""

    points: tuple[tuple[float, float], ...]

    @staticmethod
    def read(written: "Mapping[str, Any] | None") -> "Curve | None":
        """A measurement's map of figures keyed by input length, or `None` when it is
        not written, any entry does not read, or one length is written twice
        (`"4000"` and `"04000"`): nothing says which of the two was measured."""
        if not isinstance(written, Mapping) or not written:
            return None
        points: dict[float, float] = {}
        for key, entry in written.items():
            length, figure = whole_of(key), _figure_of(entry)
            if length is None or figure is None or float(length) in points:
                return None
            points[float(length)] = figure
        return Curve(tuple(sorted(points.items())))

    @property
    def top(self) -> float:
        """The longest input measured."""
        return self.points[-1][0]

    def at(self, length: float) -> "float | None":
        """The figure at `length`; `None` above the top point, never extrapolated."""
        if not math.isfinite(length) or length > self.top:
            return None
        if length <= self.points[0][0]:
            return self.points[0][1]
        i = next(i for i, (x, _) in enumerate(self.points) if x >= length)
        x1, y1 = self.points[i]
        if x1 == length:
            return y1
        x0, y0 = self.points[i - 1]
        return y0 + (y1 - y0) * (length - x0) / (x1 - x0)


def seconds_text(seconds: float) -> str:
    """A length of time as a figure is written: up to the millisecond, `412ms`, `1.2s`.

    Held to the microsecond first, so arithmetic's last bit never adds a millisecond
    nobody measured.
    """
    scaled = seconds * 1e6
    if not math.isfinite(scaled):
        ms = _TOP - 1 if scaled > 0 else 0
    else:
        # A half goes up; Python's own `round` sends it to the even neighbour.
        low = math.floor(scaled)
        micros = float(low + (scaled - low >= 0.5))
        ms = min(max(math.ceil(micros / 1e3), 0), _TOP - 1)
    if ms < 1000:
        return f"{ms}ms"
    text = f"{ms // 1000}.{ms % 1000:03d}".rstrip("0").rstrip(".")
    return f"{text}s"
