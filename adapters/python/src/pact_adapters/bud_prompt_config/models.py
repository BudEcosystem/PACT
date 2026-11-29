"""Which model an agent asks for, as the facts Bud matches its deployments against
(Bud spec 035 FRD §5.5), and a Bud model uri back as a catalogue id, for export."""

from __future__ import annotations

from collections.abc import Mapping
from functools import lru_cache
from pathlib import Path
from typing import Any

import yaml

from ..resolve import BUILTIN_CATALOGUE, _tokens
from ._common import as_list, model_name

_IMAGES = ("images",)
_FILES = ("documents", "file")


@lru_cache(maxsize=1)
def _builtin() -> dict[str, Any]:
    try:
        data = yaml.safe_load(Path(BUILTIN_CATALOGUE).read_text(encoding="utf-8")) or {}
    except OSError:
        return {}
    return dict(data.get("models") or {})


def catalogue(document: "Mapping[str, Any] | None" = None) -> dict[str, Any]:
    """PACT's shipped catalogue, plus the rows a workspace added (`models/catalog.yaml`,
    which the loader prints under `models`)."""
    rows = dict(_builtin())
    extra = (document or {}).get("models")
    if isinstance(extra, Mapping) and isinstance(extra.get("models"), Mapping):
        extra = extra["models"]  # the loader prints the whole file: `{version?, models: {...}}`
    if isinstance(extra, Mapping):
        rows.update({k: v for k, v in extra.items() if isinstance(v, Mapping)})
    return rows


def names_of(model_id: str, rows: Mapping[str, Any]) -> list[str]:
    """A catalogue id and its `also-known-as` names, as Bud compares them."""
    out: list[str] = []
    for name in [model_id, *as_list((rows.get(model_id) or {}).get("also-known-as"))]:
        n = model_name(name)
        if n and n not in out:
            out.append(n)
    return out


def _shapes_of(lines: Any) -> list[str]:
    out: list[str] = []
    for line in (lines or {}).values() if isinstance(lines, Mapping) else []:
        s = " ".join(str(line).lower().replace(", optional", "").split())
        out.append(s[len("list of ") :] if s.startswith("list of ") else s)
    return out


def model_match(
    document: Mapping[str, Any], agent: Mapping[str, Any]
) -> dict[str, Any]:
    """`{models: [{id, names, alias}], needs: {tool_calling, images, files, context_at_least}}`."""
    rows = catalogue(document)
    models = []
    for entry in as_list(agent.get("model")):
        if isinstance(entry, Mapping):
            mid, alias = str(entry.get("id") or ""), entry.get("alias")
        else:
            mid, alias = str(entry), None
        if mid:
            models.append({"id": mid, "names": names_of(mid, rows), "alias": alias})
    needs = agent.get("needs") or {}
    accepted = _shapes_of(agent.get("accepts"))
    tool_calling = str(needs.get("tool-calling") or "no").strip().lower()
    return {
        "models": models,
        "needs": {
            "tool_calling": tool_calling
            if tool_calling in ("no", "yes", "parallel")
            else "yes",
            "images": str(needs.get("images") or "").lower() == "yes"
            or any(s in _IMAGES for s in accepted),
            "files": str(needs.get("documents") or "").lower() == "yes"
            or any(s in _FILES for s in accepted),
            "context_at_least": _tokens(needs.get("context-at-least")),
        },
    }


def catalogue_id_for(
    uri: str, document: "Mapping[str, Any] | None" = None
) -> "str | None":
    """For export: the catalogue id whose id or `also-known-as` names a Bud model uri, else
    `None` (the export then writes a catalogue row for it)."""
    want = model_name(uri)
    for mid in catalogue(document):
        if want in names_of(mid, catalogue(document)):
            return mid
    return None
