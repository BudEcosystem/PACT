"""What one model call carried, counted: the one shape every meter reads.

A transport that can count its last call answers `counted()` with a `Counted`,
and says in its `counts` attribute which quantities it can count at all. The two
are separate because "no pictures" and "nobody counts pictures here" are
different facts: a spend cap over a row priced per picture is kept by the first
and cannot be promised by the second.
"""

from __future__ import annotations

from collections.abc import Mapping
from dataclasses import dataclass, field
from typing import Any


def _whole(written: Any) -> "int | None":
    return None if written is None else int(written)


@dataclass(frozen=True)
class Counted:
    """One call. `cache_read` and `cache_write` are parts of `prompt`, never beside it."""

    #: Every token the request carried in: plain input, cache reads and cache writes.
    prompt: int
    completion: int
    #: Prompt tokens served from the provider's cache. `None` when the provider
    #: did not say, which is not zero.
    cache_read: "int | None" = None
    #: Prompt tokens written into the provider's cache; `None` when it did not say.
    cache_write: "int | None" = None
    #: What else the call carried, by the schema's quantity names: `{"images": 2}`.
    #: Tokens are the four figures above, never entries here.
    quantities: Mapping[str, float] = field(default_factory=dict)
    #: The quantity names this transport can count. One that is here and not in
    #: `quantities` was counted, and there were none.
    counts: frozenset[str] = frozenset()

    @staticmethod
    def from_json(written: Mapping[str, Any]) -> "Counted":
        """The same thing out of its JSON shape, `as_json`'s inverse."""
        return Counted(
            prompt=int(written["prompt"]),
            completion=int(written["completion"]),
            cache_read=_whole(written.get("cache-read")),
            cache_write=_whole(written.get("cache-write")),
            quantities=dict(written.get("quantities") or {}),
            counts=frozenset(written.get("counts") or ()),
        )

    def as_json(self) -> dict[str, Any]:
        """The shape that crosses a process or a port, every list and map sorted."""
        return {
            "prompt": self.prompt,
            "completion": self.completion,
            "cache-read": self.cache_read,
            "cache-write": self.cache_write,
            "quantities": dict(sorted(self.quantities.items())),
            "counts": sorted(self.counts),
        }
