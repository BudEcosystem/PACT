"""What every part of the Bud module shares: the envelope, names, durations and notes."""

from __future__ import annotations

import re
from collections.abc import Mapping
from typing import Any
from urllib.parse import urlsplit, urlunsplit

#: The draft format's version. budapp accepts only versions it knows, so a change to any
#: payload's shape is a new number, never an edit in place.
BUD_DRAFT_VERSION = 2


def envelope(kind: str, payload: Any) -> dict[str, Any]:
    """Every result of the module: `{bud_draft_version, kind, payload}`."""
    return {"bud_draft_version": BUD_DRAFT_VERSION, "kind": kind, "payload": payload}


def norm_name(name: Any) -> str:
    """A name compared the way Bud compares tool and provider names: lower case, with
    `-`, `_`, spaces and dots ignored."""
    return re.sub(r"[-_\s.]+", "", str(name or "").strip().lower())


def jinja_name(name: str) -> str:
    """A PACT input name as a Jinja variable: Jinja names can't hold a hyphen."""
    return re.sub(r"[^0-9A-Za-z_]", "_", str(name))


def model_name(name: Any) -> str:
    """A model id compared with Bud's: lower case, with any `provider/` prefix stripped."""
    s = str(name or "").strip().lower()
    return s.rsplit("/", 1)[-1] if "/" in s else s


_DEFAULT_PORTS = {"http": 80, "https": 443}


def normalise_url(url: Any) -> "str | None":
    """An http(s) address as both sides compare it: scheme and host lower-cased, and the
    default port, a trailing `/`, the query, the fragment and any user-info dropped.
    Anything that isn't an http(s) address gives `None`."""
    if not isinstance(url, str):
        return None
    s = url.strip()
    try:
        parts = urlsplit(s)
    except ValueError:
        return None
    scheme = parts.scheme.lower()
    if scheme not in _DEFAULT_PORTS or not parts.hostname:
        return None
    host = parts.hostname.lower()
    try:
        port = parts.port
    except ValueError:
        return None
    netloc = host if port in (None, _DEFAULT_PORTS[scheme]) else f"{host}:{port}"
    path = parts.path.rstrip("/")
    return urlunsplit((scheme, netloc, path, "", ""))


_UNITS = {
    "s": 1,
    "sec": 1,
    "secs": 1,
    "second": 1,
    "seconds": 1,
    "m": 60,
    "min": 60,
    "mins": 60,
    "minute": 60,
    "minutes": 60,
    "h": 3600,
    "hr": 3600,
    "hrs": 3600,
    "hour": 3600,
    "hours": 3600,
    "d": 86400,
    "day": 86400,
    "days": 86400,
    "w": 604800,
    "week": 604800,
    "weeks": 604800,
}


def seconds(value: Any) -> "int | None":
    """`30m`, `2h`, `1 day`, `90` (seconds) as a number of seconds, else `None`."""
    if value is None or isinstance(value, bool):
        return None
    if isinstance(value, (int, float)):
        return int(value)
    s = str(value).strip().lower()
    total = 0
    found = False
    for number, unit in re.findall(r"(\d+(?:\.\d+)?)\s*([a-z]*)", s):
        mult = _UNITS.get(unit or "s")
        if mult is None:
            return None
        total += int(float(number) * mult)
        found = True
    return total if found else None


_MILLIS = {"ms": 0.001, "msec": 0.001, "msecs": 0.001, "millisecond": 0.001, "milliseconds": 0.001}


def duration_seconds(value: Any) -> "float | None":
    """A PACT duration as seconds, a fraction kept: `2500ms`, `30s`, `1h 30m`, `2 hours`, or a bare
    number of seconds. `None` for anything else."""
    if value is None or isinstance(value, bool):
        return None
    if isinstance(value, (int, float)):
        return float(value)
    s = str(value).strip().lower()
    total = 0.0
    found = False
    for number, unit in re.findall(r"(\d+(?:\.\d+)?)\s*([a-z]*)", s):
        mult = _MILLIS.get(unit) or _UNITS.get(unit or "s")
        if mult is None:
            return None
        total += float(number) * mult
        found = True
    return total if found else None


def duration_text(secs: Any) -> "str | None":
    """Seconds as a PACT duration: `30s`, or `2500ms` when there's a fraction of a second. `None` for nothing,
    zero or less."""
    if secs is None or isinstance(secs, bool):
        return None
    try:
        value = float(secs)
    except (TypeError, ValueError):
        return None
    if value <= 0:
        return None
    if value.is_integer():
        return f"{int(value)}s"
    return f"{max(1, round(value * 1000))}ms"


def as_list(value: Any) -> list[Any]:
    """A lone value where a list is expected, as the loader reads it."""
    if value is None:
        return []
    return list(value) if isinstance(value, (list, tuple)) else [value]


def said_yes(value: Any) -> bool:
    return value is True or str(value).strip().lower() in ("yes", "true", "on")


def note(
    row: str, group: str, line: str, *, kind: str = "differently", **fields: Any
) -> dict[str, Any]:
    """One value left out or changed. `row` names its FRD §8 row, `kind` is `differently`
    (§8.2) or `cant_convert` (§8.1)."""
    return {"row": row, "group": group, "kind": kind, "line": line, **fields}


def agents_of(document: Mapping[str, Any]) -> dict[str, Mapping[str, Any]]:
    """The agents that run: base agents (`abstract`) never do."""
    agents = document.get("agents") or {}
    return {
        k: a
        for k, a in agents.items()
        if isinstance(a, Mapping) and not a.get("abstract")
    }


def x_bud(entity: Mapping[str, Any]) -> dict[str, Any]:
    """An entity's `x-bud` map, written by an earlier export."""
    value = entity.get("x-bud") if isinstance(entity, Mapping) else None
    return dict(value) if isinstance(value, Mapping) else {}
