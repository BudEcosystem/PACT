"""Which groups of `spec/schema.yaml` a host alone can write, worked out from the file.

Three guards need the same walk: what an operation is written in, who reads a
field, and who honours a word. It is one walk so they cannot disagree, and it is
a computation so nobody can put a group on a list to excuse it.
"""

from __future__ import annotations

import re
from pathlib import Path
from typing import Any, Iterator

import yaml

REPO = Path(__file__).resolve().parents[3]


def groups() -> dict[str, dict[str, Any]]:
    return yaml.safe_load((REPO / "spec/schema.yaml").read_text())["groups"]


def held(kind: Any) -> list[str]:
    """The groups a field's type names: `map of group:pool` → `pool`."""
    return re.findall(r"group:([a-z0-9-]+)", str(kind))


def fields(schema: dict[str, Any], group: str) -> dict[str, dict[str, Any]]:
    return schema[group].get("fields") or {}


def _closure(schema: dict[str, Any], roots: list[str], through_host_only: bool) -> set[str]:
    seen: set[str] = set()
    todo = list(roots)
    while todo:
        group = todo.pop()
        if group in seen:
            continue
        seen.add(group)
        for spec in fields(schema, group).values():
            if through_host_only or not spec.get("host-only"):
                todo += held(spec.get("type"))
    return seen


def host_only_groups(schema: dict[str, Any]) -> set[str]:
    """Groups that can be reached ONLY through a `host-only: yes` line.

    A group an agent's own files reach by any other way (`figure`, `provenance`)
    is not one, and neither is a group nothing reaches at all.
    """
    named = {g for body in schema for s in fields(schema, body).values() for g in held(s.get("type"))}
    behind = [g for body in schema for s in fields(schema, body).values()
              if s.get("host-only") for g in held(s.get("type"))]
    open_to_all = _closure(schema, [g for g in schema if g not in named], through_host_only=False)
    return _closure(schema, behind, through_host_only=True) - open_to_all


def paths_to(schema: dict[str, Any], root: str, group: str, field: str) -> set[str]:
    """Every way from `root` down to `group.field`, as `pools.*.runs-on.sharing`.

    A map's keys are `*`; a list adds nothing, as `carriers:` patterns are
    written. A group is not entered twice on one way down, so a recursive group
    ends the walk instead of running for ever.
    """
    def down(at: str, way: tuple[str, ...], through: tuple[str, ...]) -> Iterator[str]:
        for name, spec in fields(schema, at).items():
            here = (*way, name)
            if (at, name) == (group, field):
                yield ".".join(here)
            stars = ("*",) * str(spec.get("type")).count("map of ")
            for below in held(spec.get("type")):
                if below not in through:
                    yield from down(below, (*here, *stars), (*through, below))

    return set(down(root, (), (root,)))
