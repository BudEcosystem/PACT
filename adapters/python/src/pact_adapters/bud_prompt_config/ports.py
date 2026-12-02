"""Ports as the facts Bud matches its event connections against, and as trigger and channel
drafts (Bud spec 035 FRD §5.6). Which provider a port lands on, its event types and its
grouping key come from budevent's own tables, so the host resolves them; a draft carries
only what the port says. A `same-conversation-when:` entry `event.<path>` is passed as it is
written: the host reads the grouping key from it.

A trigger draft's `join` and `ttl_seconds` come from P24's `gathers:` and
`conversation-ends-after:`, else from an earlier export's `x-bud`."""

from __future__ import annotations

from collections.abc import Mapping
from typing import Any

from ._common import as_list, duration_seconds, x_bud

TRIGGER_KINDS = ("inbound-call", "event")
CHANNEL_KINDS = ("conversation",)


def _answers(port: Mapping[str, Any]) -> list[str]:
    return [str(a) for a in as_list(port.get("answers"))]


def port_facts(document: Mapping[str, Any]) -> list[dict[str, Any]]:
    out = []
    for key, port in (document.get("ports") or {}).items():
        if not isinstance(port, Mapping):
            continue
        xb = x_bud(port)
        out.append(
            {
                "key": key,
                "kind": port.get("kind") or ("schedule" if port.get("every") else None),
                "answers": _answers(port),
                "through": port.get("through"),
                "category": port.get("category"),
                "arrives_as": [str(e) for e in as_list(port.get("arrives-as"))],
                "reached_in": port.get("reached-in"),
                "same_conversation_when": [
                    str(s) for s in as_list(port.get("same-conversation-when"))
                ],
                "description": port.get("description"),
                "alias": port.get("alias"),
                "x_bud": xb or None,
            }
        )
    return out


def _whole_seconds(value: Any) -> "int | None":
    secs = duration_seconds(value)
    return max(1, round(secs)) if secs is not None and secs > 0 else None


def _join(gathers: Any) -> "dict[str, Any] | None":
    """`gathers:` as Bud's join: `{require_all: <the arrives-as names>, timeout_seconds, on_timeout}`.
    The host maps each name to its event type, as it does `arrives-as`."""
    if not isinstance(gathers, Mapping) or not gathers.get("arrivals"):
        return None
    return {
        "require_all": [str(a) for a in as_list(gathers.get("arrivals"))],
        "timeout_seconds": _whole_seconds(gathers.get("within")),
        "on_timeout": "cancel" if gathers.get("if-some-never-come") == "start-nothing" else "partial",
    }


def trigger_drafts(document: Mapping[str, Any], key: str) -> dict[str, Any]:
    out = {}
    ports = document.get("ports") or {}
    for fact in port_facts(document):
        if key not in fact["answers"] or fact["kind"] not in TRIGGER_KINDS:
            continue
        xb = fact["x_bud"] or {}
        port = ports.get(fact["key"]) if isinstance(ports.get(fact["key"]), Mapping) else {}
        ttl = _whole_seconds(port.get("conversation-ends-after"))
        join = _join(port.get("gathers"))
        out[fact["key"]] = {
            "port": fact["key"],
            "kind": fact["kind"],
            "name": fact["description"] or fact["key"],
            "through": fact["through"],
            "category": fact["category"],
            "arrives_as": fact["arrives_as"],
            "same_conversation_when": fact["same_conversation_when"],
            "reached_in": fact["reached_in"],
            "join": join if join is not None else xb.get("join"),
            "ttl_seconds": ttl if ttl is not None else xb.get("ttl_seconds"),
            "alias": fact["alias"],
        }
    return out


def channel_drafts(document: Mapping[str, Any], key: str) -> dict[str, Any]:
    out = {}
    for fact in port_facts(document):
        if key not in fact["answers"] or fact["kind"] not in CHANNEL_KINDS:
            continue
        out[fact["key"]] = {
            "port": fact["key"],
            "through": fact["through"],
            "category": fact["category"],
            "reached_in": fact["reached_in"],
            "alias": fact["alias"],
        }
    return out
