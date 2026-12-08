"""An agent's tools, as the facts Bud matches its connections against, its native tools
(P20 host tools and the sandbox), and an OpenAPI document per HTTP tool
(Bud spec 035 FRD §5.6)."""

from __future__ import annotations

import re
from collections.abc import Mapping
from typing import Any

from ..questions import Rejected, Shape
from ._common import (
    as_list,
    jinja_name,
    norm_name,
    normalise_url,
    note,
    said_yes,
    x_bud,
)
from .instructions import shape_schema

_GROUP = "Tools"

#: P20 `capability` → Bud's native tool.
HOST_TOOLS = {
    "web-search": "web_search",
    "web-fetch": "web_fetch",
    "planner": "task_planner",
    "await": "await_completion",
}
#: The form fields each native tool has, under their Bud names.
FORM_FIELDS = {
    "web_search": {"max_results"},
    "web_fetch": {
        "max_content_length",
        "allow_local_urls",
        "timeout",
        "allowed_domains",
        "blocked_domains",
        "headers",
    },
    "task_planner": set(),
    "await_completion": {"max_wait_seconds"},
}
#: The builder's Code Interpreter sizes, as `(cpus, memory in GB)`.
SANDBOX_SIZES = {"small": (2, 2), "medium": (4, 8), "large": (4, 16)}
CODE_INTERPRETER_DEFAULT = {
    "languages": ["python", "javascript"],
    "cpu": 2,
    "ram_gb": 2,
    "container_expiry_seconds": 1200,
    "network_policy": {"type": "disabled", "allow_out": [], "deny_out": []},
}
ATLAS_DEFAULT_TOOLS = ["search_knowledge", "ask_knowledge"]


def resources(document: Mapping[str, Any]) -> dict[str, Mapping[str, Any]]:
    return {
        k: v
        for k, v in (document.get("resources") or {}).items()
        if isinstance(v, Mapping)
    }


def kind_of(resource: "Mapping[str, Any] | None") -> str:
    return str((resource or {}).get("resource-kind") or "")


def is_native(document: Mapping[str, Any], tool: Mapping[str, Any]) -> bool:
    """A tool that `connect:`s to a host tool or a sandbox is one of Bud's native tools."""
    connect = tool.get("connect")
    return bool(connect) and kind_of(resources(document).get(str(connect))) in (
        "host-tool",
        "sandbox",
    )


def _endpoint(resource: Mapping[str, Any]) -> tuple["str | None", "str | None"]:
    endpoint = resource.get("endpoint")
    if not isinstance(endpoint, str):
        return None, None
    url = normalise_url(endpoint)
    if url:
        return None, url
    if endpoint.startswith("host/"):
        return endpoint[len("host/") :].split("/", 1)[0] or None, None
    return None, None


def wire_name(key: str, action: Mapping[str, Any]) -> str:
    return str(action.get("calls") or key)


def tool_facts(document: Mapping[str, Any]) -> dict[str, Any]:
    """`{tool_servers, tools}` for `inventory`. Tools on a host tool or a sandbox are left out."""
    servers = []
    for key, res in resources(document).items():
        if kind_of(res) != "mcp-server":
            continue
        name, url = _endpoint(res)
        servers.append(
            {
                "key": key,
                "kind": "mcp-server",
                "endpoint_name": name,
                "endpoint_url": url,
                "alias": res.get("alias"),
            }
        )
    tools = []
    for key, tool in (document.get("tools") or {}).items():
        if not isinstance(tool, Mapping) or is_native(document, tool):
            continue
        reaches = (
            "connect"
            if tool.get("connect")
            else "url"
            if tool.get("url")
            else "says"
            if tool.get("says")
            else "program"
            if tool.get("program") or tool.get("runs")
            else "other"
        )
        actions = []
        for akey, action in (tool.get("actions") or {}).items():
            action = action if isinstance(action, Mapping) else {}
            actions.append(
                {
                    "key": akey,
                    "wire_name": wire_name(akey, action),
                    "needs_a_person": said_yes(action.get("needs-a-person")),
                    "bind": sorted((action.get("bind") or {}).keys()),
                }
            )
        tools.append(
            {
                "key": key,
                "reaches": reaches,
                "resource": tool.get("connect"),
                "url": tool.get("url"),
                "method": tool.get("method"),
                "actions": actions,
            }
        )
    return {"tool_servers": servers, "tools": tools}


def tool_needs(
    document: Mapping[str, Any], agent: Mapping[str, Any]
) -> list[dict[str, Any]]:
    """Per tool server (or HTTP tool) the agent uses, the normalised wire names it wants.
    One case per server: two PACT tools on one server share it."""
    by_case: dict[str, dict[str, Any]] = {}
    tools = document.get("tools") or {}
    for used in as_list(agent.get("uses")):
        tool = tools.get(str(used))
        if not isinstance(tool, Mapping) or is_native(document, tool):
            continue
        if tool.get("connect"):
            res = str(tool["connect"])
            if kind_of(resources(document).get(res)) != "mcp-server":
                continue
            case_id = f"connections:{res}"
        elif tool.get("url"):
            res = None
            case_id = f"connections:http:{used}"
        else:
            continue
        entry = by_case.setdefault(
            case_id,
            {
                "case_id": case_id,
                "tool": str(used),
                "tools": [],
                "resource": res,
                "wanted": [],
                "actions": {},
            },
        )
        if str(used) not in entry["tools"]:
            entry["tools"].append(str(used))
        for akey, action in (tool.get("actions") or {}).items():
            action = action if isinstance(action, Mapping) else {}
            wn = norm_name(wire_name(akey, action))
            if wn not in entry["wanted"]:
                entry["wanted"].append(wn)
            entry["actions"][wn] = f"{used}/{akey}"
    return list(by_case.values())


def _memory_gb(value: Any) -> "int | None":
    m = re.match(r"^\s*(\d+(?:\.\d+)?)\s*([a-z]*)\s*$", str(value or "").lower())
    if not m:
        return None
    n, unit = float(m.group(1)), m.group(2)
    if unit in ("mb", "mib", "m"):
        n /= 1024
    elif unit in ("tb", "tib", "t"):
        n *= 1024
    return max(1, round(n))


def _settings_for(
    tool: str,
    settings: Mapping[str, Any],
    label: str,
    agent: str,
    notes: list[dict[str, Any]],
) -> dict[str, Any]:
    config: dict[str, Any] = {}
    for k, v in (settings or {}).items():
        field = jinja_name(str(k))
        if field in FORM_FIELDS.get(tool, set()):
            config[field] = v
        else:
            notes.append(
                note(
                    "host-tool-setting",
                    _GROUP,
                    f"{label}: {k} isn't a setting Bud has, so it's left out.",
                    agent=agent,
                    tool=label,
                    setting=str(k),
                )
            )
    return config


def sandbox_config(
    res: Mapping[str, Any], label: str, agent: str, notes: list[dict[str, Any]]
) -> dict[str, Any]:
    """A `sandbox` resource as Code Interpreter's form config."""
    config = {
        k: (dict(v) if isinstance(v, dict) else list(v) if isinstance(v, list) else v)
        for k, v in CODE_INTERPRETER_DEFAULT.items()
    }
    engines = [str(e).lower() for e in as_list(res.get("engines"))]
    languages = [
        lang
        for e, lang in (("python", "python"), ("typescript", "javascript"))
        if e in engines
    ]
    if languages:
        config["languages"] = languages
    if "wasm" in engines:
        notes.append(
            note(
                "sandbox-wasm",
                _GROUP,
                f"Code Interpreter runs Python and JavaScript, so {label}'s wasm programs won't run.",
                agent=agent,
                tool=label,
            )
        )
    size = res.get("size")
    if isinstance(size, Mapping):
        cpus = size.get("cpus")
        mem = _memory_gb(size.get("memory"))
        try:
            config["cpu"] = int(cpus) if cpus is not None else config["cpu"]
        except (TypeError, ValueError):
            pass
        if mem is not None:
            config["ram_gb"] = mem
    idle = res.get("idle-timeout")
    if idle is not None:
        from ._common import seconds

        config["container_expiry_seconds"] = (
            None if str(idle).strip().lower() == "never" else seconds(idle)
        )
    network = res.get("network")
    if isinstance(network, Mapping):
        mode = str(network.get("mode") or network.get("type") or "").lower()
        if not mode:
            mode = "filtered" if network.get("allow") or network.get("block") else "off"
        network_type = {"off": "disabled", "open": "open", "filtered": "filtered"}.get(
            mode, "disabled"
        )
        config["network_policy"] = {
            "type": network_type,
            "allow_out": [str(x) for x in as_list(network.get("allow"))]
            if network_type == "filtered"
            else [],
            "deny_out": [str(x) for x in as_list(network.get("block"))]
            if network_type == "filtered"
            else [],
        }
    elif network is not None:
        network_type = {"off": "disabled", "open": "open"}.get(
            str(network).lower(), "disabled"
        )
        config["network_policy"] = {
            "type": network_type,
            "allow_out": [],
            "deny_out": [],
        }
    for k in res:
        if k not in (
            "resource-kind",
            "engines",
            "size",
            "idle-timeout",
            "network",
            "description",
            "alias",
            "asks-to-run",
        ) and not str(k).startswith("x-"):
            notes.append(
                note(
                    "host-tool-setting",
                    _GROUP,
                    f"{label}: {k} isn't a setting Bud has, so it's left out.",
                    agent=agent,
                    tool=label,
                    setting=str(k),
                )
            )
    return config


def size_label(config: Mapping[str, Any]) -> str:
    for name, (cpu, ram) in SANDBOX_SIZES.items():
        if config.get("cpu") == cpu and config.get("ram_gb") == ram:
            return name.capitalize()
    return "Custom"


def native_tools_draft(
    document: Mapping[str, Any],
    key: str,
    agent: Mapping[str, Any],
    notes: list[dict[str, Any]],
) -> dict[str, Any]:
    """`yours.native_tools` from the resources the agent's tools `connect:` to."""
    out: dict[str, Any] = {}
    tools = document.get("tools") or {}
    res_all = resources(document)
    for used in as_list(agent.get("uses")):
        tool = tools.get(str(used))
        if not isinstance(tool, Mapping) or not is_native(document, tool):
            continue
        res = res_all[str(tool["connect"])]
        if kind_of(res) == "sandbox":
            out["code_interpreter"] = sandbox_config(res, str(used), key, notes)
            continue
        cap = str(res.get("capability") or "")
        bud = HOST_TOOLS.get(cap)
        if bud is None:
            continue
        out[bud] = _settings_for(bud, res.get("settings") or {}, str(used), key, notes)
    if "task_planner" in out and "code_interpreter" not in out:
        out["code_interpreter"] = sandbox_config({}, "planner", key, [])
    return out


def knowledge_tool(
    document: Mapping[str, Any], agent: Mapping[str, Any]
) -> "dict[str, Any] | None":
    """The Knowledge tool's config: on for an agent with a knowledge set, Max Passages the
    largest `passages-at-most`; or an earlier export's `x-bud.knowledge-tool`. Export no longer
    writes that block (a knowledge tool with no set is a `not_carried` line), so only a tree
    exported before P24 carries it."""
    earlier = x_bud(agent).get("knowledge-tool")
    if isinstance(earlier, Mapping):
        return dict(earlier)
    sets = document.get("knowledge") or {}
    used = [
        sets[u]
        for u in as_list(agent.get("uses"))
        if isinstance(sets.get(str(u)), Mapping)
    ]
    if not used:
        return None
    passages = [
        int(s["passages-at-most"])
        for s in used
        if isinstance(s.get("passages-at-most"), (int, float))
    ]
    config: dict[str, Any] = {"exposed_tools": list(ATLAS_DEFAULT_TOOLS)}
    if passages:
        config["max_passages"] = max(passages)
    return config


# ── OpenAPI 3.1 for an HTTP tool ────────────────────────────────────────────────────────────


def _schema_of(lines: Any, document: Mapping[str, Any]) -> dict[str, Any]:
    defs: dict[str, Any] = {}
    named: dict[str, str] = {}
    props: dict[str, Any] = {}
    required: list[str] = []
    for field, line in (lines or {}).items() if isinstance(lines, Mapping) else []:
        try:
            shape = Shape.parse(
                line, document.get("shapes") or {}, document.get("time-zone")
            )
        except Rejected:
            shape = Shape("text")
        props[str(field)] = shape_schema(shape, defs, named)
        if not shape.optional:
            required.append(str(field))
    schema: dict[str, Any] = {"type": "object", "properties": props}
    if required:
        schema["required"] = required
    if defs:
        schema["$defs"] = defs
    return schema


def openapi_for(
    document: Mapping[str, Any],
    key: str,
    tool: Mapping[str, Any],
    *,
    title: "str | None" = None,
    notes: "list[dict[str, Any]] | None" = None,
    agent: str = "",
) -> dict[str, Any]:
    """One operation per action at the tool's address, each `operationId` the action's
    wire name, so the generated tools tick by default."""
    url = str(tool.get("url") or "")
    server = re.match(r"^[a-z][a-z0-9+.-]*://[^/?#]+", url, re.IGNORECASE)
    path_part = url[server.end() :] if server else url.removeprefix("host/")
    segments = [s for s in path_part.split("?")[0].split("/") if s]
    kept = segments if server else segments[1:]
    base_path = "/" + "/".join(kept)
    query_tpl = (
        re.findall(r"\{([^}]+)\}", path_part.split("?", 1)[1])
        if "?" in path_part
        else []
    )
    paths: dict[str, Any] = {}
    for akey, action in (tool.get("actions") or {"call": {}}).items():
        action = action if isinstance(action, Mapping) else {}
        method = str(action.get("method") or tool.get("method") or "get").lower()
        path = base_path
        templated = re.findall(r"\{([^}]+)\}", path)
        path = re.sub(
            r"\{([^}]+)\}", lambda m: "{" + jinja_name(m.group(1)) + "}", path
        )
        if method in (paths.get(path) or {}):
            path = path.rstrip("/") + "/" + akey
        takes = action.get("takes") or {}
        body_schema = _schema_of(takes, document)
        params: list[dict[str, Any]] = []
        for name in templated:
            prop = body_schema["properties"].pop(name, {"type": "string"})
            params.append(
                {
                    "name": jinja_name(name),
                    "in": "path",
                    "required": True,
                    "schema": prop,
                }
            )
        for name in query_tpl:
            prop = body_schema["properties"].pop(name, {"type": "string"})
            params.append(
                {"name": name, "in": "query", "required": False, "schema": prop}
            )
        if "required" in body_schema:
            body_schema["required"] = [
                r for r in body_schema["required"] if r in body_schema["properties"]
            ] or None
            if body_schema["required"] is None:
                del body_schema["required"]
        srk = action.get("same-request-key")
        if srk:
            params.append(
                {
                    "name": "Idempotency-Key",
                    "in": "header",
                    "required": False,
                    "schema": {"type": "string"},
                    "description": f"Repeat-safe key, from {srk}",
                }
            )
            if notes is not None:
                notes.append(
                    note(
                        "http-repeat-key",
                        _GROUP,
                        f"{akey}'s repeat-safe key becomes an Idempotency-Key header that the model fills in.",
                        agent=agent,
                        action=f"{key}/{akey}",
                    )
                )
        op: dict[str, Any] = {
            "operationId": wire_name(akey, action),
            "summary": str(action.get("description") or akey),
        }
        if method in ("get", "delete"):
            for name, prop in body_schema["properties"].items():
                params.append(
                    {
                        "name": name,
                        "in": "query",
                        "required": name in (body_schema.get("required") or []),
                        "schema": prop,
                    }
                )
        elif body_schema["properties"]:
            op["requestBody"] = {
                "required": True,
                "content": {"application/json": {"schema": body_schema}},
            }
        if params:
            op["parameters"] = params
        answers = action.get("answers-with")
        response: dict[str, Any] = {"description": "OK"}
        if answers:
            response["content"] = {
                "application/json": {"schema": _schema_of(answers, document)}
            }
        op["responses"] = {"200": response}
        paths.setdefault(path, {})[method] = op
    out: dict[str, Any] = {
        "openapi": "3.1.0",
        "info": {
            "title": title or key,
            "version": "1.0.0",
            "description": str(tool.get("description") or ""),
        },
    }
    if server:
        out["servers"] = [{"url": server.group(0)}]
    out["paths"] = paths
    return out


def openapi_drafts(
    document: Mapping[str, Any],
    key: str,
    agent: Mapping[str, Any],
    notes: list[dict[str, Any]],
) -> dict[str, Any]:
    tools = document.get("tools") or {}
    out = {}
    for used in as_list(agent.get("uses")):
        tool = tools.get(str(used))
        if isinstance(tool, Mapping) and tool.get("url"):
            out[str(used)] = openapi_for(
                document, str(used), tool, notes=notes, agent=key
            )
    return out


def bind_notes(
    document: Mapping[str, Any], key: str, agent: Mapping[str, Any]
) -> list[dict[str, Any]]:
    out = []
    tools = document.get("tools") or {}
    for used in as_list(agent.get("uses")):
        tool = tools.get(str(used))
        if not isinstance(tool, Mapping) or is_native(document, tool):
            continue
        for akey, action in (tool.get("actions") or {}).items():
            for arg in (
                ((action or {}).get("bind") or {})
                if isinstance(action, Mapping)
                else {}
            ):
                out.append(
                    note(
                        "bind-arguments",
                        _GROUP,
                        f"{arg} is filled by your system in PACT. In Bud the model sees it and supplies it.",
                        agent=key,
                        action=f"{used}/{akey}",
                        arg=str(arg),
                    )
                )
    return out
