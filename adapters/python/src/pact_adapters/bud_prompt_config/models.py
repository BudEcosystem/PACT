"""Which model an agent asks for, as the facts Bud matches its deployments against
(Bud spec 035 FRD §5.5), and a Bud model uri back as a catalogue id, for export."""

from __future__ import annotations

from collections.abc import Mapping
from functools import lru_cache
from pathlib import Path
from typing import Any

import yaml

from ..resolve import BUILTIN_CATALOGUE, _capabilities, _reasoning, _tokens, _window
from ..yes_no import said_yes
from ._common import as_list, duration_seconds, model_name

_IMAGES = ("images",)
_FILES = ("documents", "file")


@lru_cache(maxsize=1)
def _shipped() -> dict[str, Any]:
    """PACT's shipped catalogue file, read once."""
    try:
        data = yaml.safe_load(Path(BUILTIN_CATALOGUE).read_text(encoding="utf-8")) or {}
    except OSError:
        return {}
    return dict(data) if isinstance(data, Mapping) else {}


def _builtin() -> dict[str, Any]:
    return dict(_shipped().get("models") or {})


def _rows_of(document: "Mapping[str, Any] | None") -> dict[str, Any]:
    extra = (document or {}).get("models")
    if isinstance(extra, Mapping) and isinstance(extra.get("models"), Mapping):
        extra = extra["models"]
    return {k: v for k, v in extra.items() if isinstance(v, Mapping)} if isinstance(extra, Mapping) else {}


def catalogue(document: "Mapping[str, Any] | None" = None) -> dict[str, Any]:
    """PACT's shipped catalogue, plus the rows a workspace added (`models/catalog.yaml`,
    which the loader prints under `models`)."""
    rows = dict(_builtin())
    rows.update(_rows_of(document))  # the loader prints the whole file: `{version?, models: {...}}`
    return rows


def names_of(model_id: str, rows: Mapping[str, Any]) -> list[str]:
    """A catalogue id and its `also-known-as` names, as Bud compares them."""
    out: list[str] = []
    for name in [model_id, *as_list((rows.get(model_id) or {}).get("also-known-as"))]:
        n = model_name(name)
        if n and n not in out:
            out.append(n)
    return out


def _row_for(model_id: str, rows: Mapping[str, Any]) -> Mapping[str, Any]:
    """The catalogue row an id names: by its own key, else by one of a row's `also-known-as` names."""
    row = rows.get(model_id)
    if isinstance(row, Mapping):
        return row
    want = model_name(model_id)
    for key, candidate in rows.items():
        if isinstance(candidate, Mapping) and want in names_of(key, rows):
            return candidate
    return {}


def _served(written: Any) -> "tuple[bool | None, list[str]]":
    """`(local, runtimes)`: True when every `served-by` entry runs on this machine (`endpoint: local`), False when
    none does, None when the row says nothing or both."""
    entries = [e for e in written if isinstance(e, Mapping)] if isinstance(written, list) else []
    runtimes = [str(e.get("runtime") or "").strip() for e in entries if str(e.get("runtime") or "").strip()]
    here = [str(e.get("endpoint") or "").strip() == "local" for e in entries]
    if not here or (any(here) and not all(here)):
        return None, runtimes
    return all(here), runtimes


def model_facts(model_id: str, rows: Mapping[str, Any]) -> dict[str, Any]:
    """What a catalogue row says about a model, for Bud's deployment rules (Bud spec 035 FRD §5.5, D-51).

    A fact the row doesn't state is `None`: Bud never holds an unstated fact against a deployment.
    """
    row = _row_for(model_id, rows)
    caps = row.get("capabilities") if isinstance(row.get("capabilities"), Mapping) else {}
    flags = _capabilities(dict(caps))
    local, runtimes = _served(row.get("served-by"))
    calling = str(caps.get("tool-calling") or "").strip().lower()
    stated_in = isinstance(caps.get("modality-in"), list)
    window = _window("", [], model_id, caps.get("context-window"))[0] if "context-window" in caps else None
    family = str(row.get("family") or "").strip().lower()
    return {
        "family": family or None,
        "also_known_as": [str(n) for n in as_list(row.get("also-known-as")) if str(n).strip()],
        "local": local,
        "runtimes": runtimes,
        "tool_calling": calling if calling in ("none", "single", "parallel") else None,
        "images": ("images" in flags) if stated_in else None,
        "documents": ("documents" in flags) if stated_in else None,
        "context_window": window,
        "reasoning": _reasoning(row.get("reasoning")) or None,
        "thinks": said_yes(caps.get("thinks-unless-told")) if "thinks-unless-told" in caps else None,
    }


def workspace_default(document: "Mapping[str, Any] | None") -> "str | None":
    """The workspace catalogue's `default:` (PACT's shipped default is not the workspace's choice)."""
    models = (document or {}).get("models")
    value = models.get("default") if isinstance(models, Mapping) else None
    return str(value).strip() or None if value else None


def _shapes_of(lines: Any) -> list[str]:
    out: list[str] = []
    for line in (lines or {}).values() if isinstance(lines, Mapping) else []:
        s = " ".join(str(line).lower().replace(", optional", "").split())
        out.append(s[len("list of ") :] if s.startswith("list of ") else s)
    return out


#: How many words a token of English is, about: `limits.per-word-under` counts words, Bud counts tokens.
WORDS_PER_TOKEN = 0.75


def deploy_figures(agent: Mapping[str, Any]) -> dict[str, Any]:
    """What the agent states that Bud's Deploy form sizes a deployment by (P25 and the targets already in PACT),
    each as `{value, from}` under the form's own name. A figure the agent doesn't state is left out."""
    serving = agent.get("serving") if isinstance(agent.get("serving"), Mapping) else {}
    limits = agent.get("limits") if isinstance(agent.get("limits"), Mapping) else {}
    settings = agent.get("settings") if isinstance(agent.get("settings"), Mapping) else {}
    out: dict[str, Any] = {}

    def put(field: str, value: Any, source: str) -> None:
        if value is not None:
            out[field] = {"value": value, "from": source}

    at_once = serving.get("typical-at-once")
    if isinstance(at_once, int) and not isinstance(at_once, bool) and at_once > 0:
        put("concurrent_requests", at_once, "serving.typical-at-once")
    else:
        most = serving.get("runs-at-once-at-most")
        if isinstance(most, int) and not isinstance(most, bool) and most > 0:
            put("concurrent_requests", most, "serving.runs-at-once-at-most")
    put("avg_context_length", _tokens(serving.get("typical-input")), "serving.typical-input")
    put("avg_sequence_length", _tokens(serving.get("typical-output")), "serving.typical-output")
    first = duration_seconds(limits.get("first-reply-within"))
    if first:
        put("ttft", round(first * 1000), f"limits.first-reply-within: {limits['first-reply-within']}")
    call = duration_seconds(settings.get("call-times-out-after"))
    if call:
        put("e2e_latency", max(1, round(call)), f"settings.call-times-out-after: {settings['call-times-out-after']}")
    word = duration_seconds(limits.get("per-word-under"))
    if word:
        put(
            "per_session_tokens_per_sec",
            max(1, round(1 / word / WORDS_PER_TOKEN)),
            f"limits.per-word-under: {limits['per-word-under']}",
        )
    return out


def model_match(
    document: Mapping[str, Any], agent: Mapping[str, Any]
) -> dict[str, Any]:
    """`{models: [{id, names, alias, from_default, ...model_facts}], needs: {tool_calling, images, files,
    context_at_least}}`. An agent with no `model:` asks for the workspace catalogue's `default:`."""
    rows = catalogue(document)
    models = []
    entries, from_default = as_list(agent.get("model")), False
    if not entries and workspace_default(document):
        entries, from_default = [workspace_default(document)], True
    for entry in entries:
        if isinstance(entry, Mapping):
            mid, alias = str(entry.get("id") or ""), entry.get("alias")
        else:
            mid, alias = str(entry), None
        if mid:
            models.append(
                {"id": mid, "names": names_of(mid, rows), "alias": alias, "from_default": from_default}
                | model_facts(mid, rows)
            )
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
        "deploy_figures": deploy_figures(agent),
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


def rows_by_name(document: "Mapping[str, Any] | None" = None) -> dict[str, Mapping[str, Any]]:
    """Every catalogue row by its id and each of its `also-known-as` names, the shipped rows first and the
    workspace's over them: the lookup the loader's settings, voice and model-kind checks make
    (`crates/pact-loader/src/modelkinds.rs`, `catalogue`)."""
    out: dict[str, Mapping[str, Any]] = {}
    for rows in (_builtin(), _rows_of(document)):
        for name, row in rows.items():
            if not isinstance(row, Mapping):
                continue
            for n in [name, *as_list(row.get("also-known-as"))]:
                if str(n).strip():
                    out[str(n).strip()] = row
    return out


def default_model(document: "Mapping[str, Any] | None" = None) -> "str | None":
    """The model an agent that pins none runs on: the workspace catalogue's `default:`, else PACT's shipped one."""
    return workspace_default(document) or (str(_shipped().get("default") or "").strip() or None)
