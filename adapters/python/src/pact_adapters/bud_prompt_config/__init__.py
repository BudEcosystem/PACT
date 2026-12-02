"""PACT ↔ Bud's prompt config, both ways: the Bud translation module (P22).

Bud (BudEcosystem's agent platform) imports a PACT workspace into its builder and exports a
Bud agent back as a workspace. Every conversion between the two lives here, beside the
grammar it follows, so a change to PACT's fields changes the translation in the same place.

* `facts(document)`: what Bud matches its project against, per agent and per workspace
  entity — model names, tool servers and the actions each agent wants, ports, skills,
  governance rule files, the settings the workspace sets, and every `alias`.
* `drafts(document)`: per agent, the Bud-shaped values the workspace alone decides — the
  Instructions, the Settings, native tools, trigger and channel drafts, `GovernanceConfig`
  drafts, an OpenAPI document per HTTP tool, the A2A card, how the agent is served, its voice
  block, the Knowledge tool's config — and `notes`, one per value left out or changed.
* `entries(bundles, original)`: the reverse, for export. It writes no `x-bud` (P24's fields
  hold what it carried), and returns `not_carried`, one line per value the export moved,
  left out or couldn't carry. Import still reads an earlier export's `x-bud` where a field
  is absent.

Like every adapter it reads only the loaded document (`pact show`), never an author's files
(docs/00-THESIS.md, P-1): skill bytes are handed to `entries`. It imports nothing from Bud,
opens no connection, and writes no Bud id — where Bud needs one, a draft carries the PACT
name and Bud resolves it. Every result is an envelope `{bud_draft_version, kind, payload}`.
"""

from __future__ import annotations

from collections.abc import Iterable, Mapping
from pathlib import Path
from typing import Any

from ._common import (
    BUD_DRAFT_VERSION,
    agents_of,
    as_list,
    envelope,
    norm_name,
    normalise_url,
)
from .export import entries, serialise
from .governance import governance_sources
from .instructions import card_draft, instructions_draft, schema_payload
from .models import model_match
from .ports import channel_drafts, port_facts, trigger_drafts
from .settings import serving_draft, settings_draft, voice_draft
from .tools import (
    bind_notes,
    knowledge_tool,
    native_tools_draft,
    openapi_drafts,
    tool_facts,
    tool_needs,
)

__all__ = [
    "BUD_DRAFT_VERSION",
    "drafts",
    "entries",
    "facts",
    "norm_name",
    "normalise_url",
    "schema_payload",
    "serialise",
    "target_table_path",
]


def target_table_path() -> Path:
    """`bud-target.yaml`, the loss table `pact check --target` reads for Bud."""
    return Path(__file__).with_name("bud-target.yaml")


def _uses(
    document: Mapping[str, Any], agent: Mapping[str, Any]
) -> dict[str, list[str]]:
    tools = document.get("tools") or {}
    skills = document.get("skills") or {}
    knowledge = document.get("knowledge") or {}
    out: dict[str, list[str]] = {"tools": [], "skills": [], "knowledge": []}
    for used in (str(u) for u in as_list(agent.get("uses"))):
        if used in tools:
            out["tools"].append(used)
        elif used in skills:
            out["skills"].append(used)
        elif used in knowledge:
            out["knowledge"].append(used)
    return out


def _skill_facts(document: Mapping[str, Any]) -> list[dict[str, Any]]:
    agents = agents_of(document)
    out = []
    for key, skill in (document.get("skills") or {}).items():
        if not isinstance(skill, Mapping):
            continue
        out.append(
            {
                "key": key,
                "name": skill.get("name") or key,
                "description": skill.get("description") or "",
                "agents": sorted(
                    k
                    for k, a in agents.items()
                    if key in [str(u) for u in as_list(a.get("uses"))]
                ),
                "alias": skill.get("alias"),
                "interface_only": bool(skill.get("interface"))
                and not skill.get("content"),
            }
        )
    return out


def _knowledge_facts(document: Mapping[str, Any]) -> list[dict[str, Any]]:
    out = []
    for key, kset in (document.get("knowledge") or {}).items():
        if not isinstance(kset, Mapping):
            continue
        files = []
        for field in ("documents", "files"):
            payload = kset.get(field)
            if isinstance(payload, Mapping):
                base = str(payload.get("$payload") or "")
                for f in payload.get("files") or []:
                    if isinstance(f, Mapping) and f.get("$file"):
                        files.append(
                            {
                                "path": f"{base}/{f['$file']}"
                                if base
                                else str(f["$file"]),
                                "name": str(f["$file"]),
                                "size": f.get("sizeBytes"),
                                "digest": f.get("digest"),
                                "content_type": f.get("contentType"),
                            }
                        )
        out.append(
            {
                "key": key,
                "passages_at_most": kset.get("passages-at-most"),
                "files": files,
            }
        )
    return out


def facts(document: Mapping[str, Any]) -> dict[str, Any]:
    """The matching facts Bud stores at Check, as one envelope."""
    agents_out: dict[str, Any] = {}
    for key, agent in agents_of(document).items():
        notes: list[dict[str, Any]] = []
        settings = settings_draft(document, key, agent)
        agents_out[key] = {
            "alias": agent.get("alias"),
            "name": agent.get("name") or key,
            "model_match": model_match(document, agent),
            "tool_needs": tool_needs(document, agent),
            "governance": [
                {k: v for k, v in src.items() if k not in ("config", "binding")}
                for src in governance_sources(document, key, agent, notes)
            ],
            "settings_from_workspace": settings["from_workspace"],
            "tool_choice": settings["tool_choice"],
            "uses": _uses(document, agent),
            "calls": [t for t in (agent.get("team") or {}) if t != key],
        }
    payload = {
        "workspace": {
            "name": document.get("name"),
            "workspace_id": document.get("workspace-id"),
            "description": document.get("description"),
            "owner": document.get("owner"),
            "template_language": document.get("template-language") or "holes",
        },
        "agents": agents_out,
        **tool_facts(document),
        "ports": port_facts(document),
        "skills": _skill_facts(document),
        "knowledge": _knowledge_facts(document),
    }
    return envelope("facts", payload)


def drafts(document: Mapping[str, Any], reserved: Iterable[str] = ()) -> dict[str, Any]:
    """Per agent, the Bud drafts the workspace alone decides, as one envelope. `reserved`
    are the input names the host reserves; such an input takes the suffix `_input`."""
    reserved = tuple(reserved)
    agents_out: dict[str, Any] = {}
    for key, agent in agents_of(document).items():
        instructions, notes = instructions_draft(document, key, agent, reserved)
        settings = settings_draft(document, key, agent)
        notes += settings["notes"]
        native = native_tools_draft(document, key, agent, notes)
        voice = voice_draft(agent, key, notes)
        openapi = openapi_drafts(document, key, agent, notes)
        notes += bind_notes(document, key, agent)
        gov = governance_sources(document, key, agent, notes)
        seen: set[tuple[str, str]] = set()
        notes = [n for n in notes if not ((n["row"], n["line"]) in seen or seen.add((n["row"], n["line"])))]
        agents_out[key] = {
            "instructions": instructions,
            "input_schema": schema_payload(instructions["input"]["variables"], "input"),
            "output_schema": schema_payload(
                instructions["output"]["variables"], "output"
            ),
            "settings": settings["values"],
            "native_tools": native,
            "knowledge_tool": knowledge_tool(document, agent),
            "a2a_card": card_draft(document, agent, reserved),
            "serving": serving_draft(agent),
            "voice": voice,
            "triggers": trigger_drafts(document, key),
            "channels": channel_drafts(document, key),
            "governance": [
                {
                    "file": s["file"],
                    "key": s["key"],
                    "alias": s.get("alias"),
                    "config": s["config"],
                    "binding": s["binding"],
                    "every_agent": s["every_agent"],
                }
                for s in gov
            ],
            "openapi": openapi,
            "notes": notes,
        }
    return envelope("drafts", {"agents": agents_out})
