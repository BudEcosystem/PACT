"""The serving tables this package carries, read as the text they are written in.

Each is read with YAML's base reader, which makes every scalar text. The full
reader turns `on:` (a key of `units:`) into `True`, `0.10` into `0.1` and a
version into a number, and a port that decided on those would be deciding on
what YAML made of a line rather than on the line. So a figure, a `yes` and a
version all arrive as text, and each decider reads its own.

A table is read once and shared: read it, never write to it.
"""

from __future__ import annotations

from functools import lru_cache
from typing import Any

import yaml

from ..loader import shipped


@lru_cache(maxsize=None)
def _spec(name: str) -> dict[str, Any]:
    """`spec/<name>.yaml` of the checkout or of the installed package, every scalar text."""
    # The C reader where libyaml is there: the same rules, and the schema is
    # long enough for the difference to be felt.
    base = getattr(yaml, "CBaseLoader", yaml.BaseLoader)
    return yaml.load(shipped("spec", f"{name}.yaml").read_text(encoding="utf-8"), Loader=base)


def fit() -> dict[str, Any]:
    """`spec/serving-fit.yaml`: how a deployment's figures, ranges and counts read."""
    return _spec("serving-fit")


def hardware() -> dict[str, Any]:
    """`spec/hardware-fit.yaml`: sizes, memories, and what a machine or a unit holds."""
    return _spec("hardware-fit")


def change() -> dict[str, Any]:
    """`spec/serving-change.yaml`: the class, drift family and writer of a changed field."""
    return _spec("serving-change")


def gate() -> dict[str, Any]:
    """`spec/serving-gate.yaml`: which change runs which eval gate."""
    return _spec("serving-gate")


def ir() -> dict[str, Any]:
    """`spec/serving-ir.yaml`: which spec path becomes which node, edge or attribute."""
    return _spec("serving-ir")


def _choices(group: str, field: str) -> tuple[str, ...]:
    """The words of a `list of one-of` or `one-of` field of the schema, in its order."""
    written = _spec("schema")["groups"][group]["fields"][field]
    return tuple(written["choices"])


def cadence_order() -> tuple[str, ...]:
    """How often something is handed on, coarsest first: the schema's own list."""
    return _choices("work", "hands-on-every")


def quantity_order() -> tuple[str, ...]:
    """The quantities a request is sized and billed in, in the schema's own order."""
    return _choices("work-kind-token", "sized-by")
