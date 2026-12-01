"""A Bud agent team back as PACT entries (Bud spec 035 FRD §5.16).

`entries(bundles, original)` takes one bundle per agent in the team closure — the version's
stored prompt config plus the NAMES of everything its ids refer to — and, when the export
starts from an imported workspace, the original document and the key map. It returns the
files to write over the base tree, the entities to remove, and the fields to set in
`workspace.yaml`. The host explodes the base tree, writes these, runs `pact check` and zips.
"""

from __future__ import annotations

import json
import re
from collections.abc import Mapping
from typing import Any

import yaml

from ._common import BUD_DRAFT_VERSION, as_list, envelope, x_bud
from .governance import CALLERS, MODES, PII_THINGS
from .instructions import LITERAL_OPEN, input_names, unrewrite_holes
from .models import catalogue_id_for
from .tools import CODE_INTERPRETER_DEFAULT

#: The inverse of the §5.12 hook table, for interceptors.
HOOK_MOMENTS = {
    "pre_request": "step.message.before",
    "pre_tool": "step.tool.before",
    "post_tool": "step.tool.after",
    "post_request": "step.message.after",
}
NATIVE_CAPABILITY = {
    "web_search": "web-search",
    "web_fetch": "web-fetch",
    "task_planner": "planner",
    "await_completion": "await",
}
PII_SENTENCES = {
    "card_number": 'replace anything that looks like a card number with "[card number removed]"',
    "bank_account": 'replace anything that looks like a bank account with "[bank account removed]"',
    "email_address": 'replace anything that looks like an email address with "[email address removed]"',
    "phone_number": 'replace anything that looks like a phone number with "[phone number removed]"',
    "social_security_number": "replace anything that looks like a social security number with "
    '"[social security number removed]"',
}
#: Settings PACT holds a thinking model to: moved to `x-bud` while reasoning is on.
_DROPPED_WHILE_THINKING = (
    "temperature",
    "top_p",
    "frequency_penalty",
    "presence_penalty",
)
#: Facts whose values are Bud ids: never exported.
_ID_FACTS = ("connection_id", "project_id")
#: Prompt-config keys that never leave Bud.
NEVER_EXPORTED = (
    "client_metadata",
    "env_id",
    "server_url",
    "connector_id",
    "gateway_config",
    "server_config",
)


def _kebab(name: str) -> str:
    s = re.sub(r"([a-z0-9])([A-Z])", r"\1-\2", str(name))
    s = re.sub(r"[^0-9A-Za-z]+", "-", s).strip("-").lower()
    return s or "x"


def _uses_jinja(text: str) -> bool:
    return "{%" in text or bool(
        re.search(r"\{\{[^}]*(\||\bbud\.|\(|\[)", text.replace(LITERAL_OPEN, ""))
    )


def _schema_props(
    schema: "Mapping[str, Any] | None", side: str
) -> tuple[dict[str, Any], list[str], dict[str, Any]]:
    """`(properties, required, $defs)` of a stored Bud schema, under the `content` wrapper."""
    if not isinstance(schema, Mapping):
        return {}, [], {}
    defs = dict(schema.get("$defs") or {})
    key = "Input" if side == "input" else "Output"
    body = defs.pop(key, None)
    if body is None:
        ref = ((schema.get("properties") or {}).get("content") or {}).get("$ref") or ""
        body = defs.pop(ref.rsplit("/", 1)[-1], None) if ref else None
    if (
        body is None
        and "properties" in schema
        and "content" not in (schema.get("properties") or {})
    ):
        body = schema
    body = body or {}
    return dict(body.get("properties") or {}), list(body.get("required") or []), defs


def _line(
    prop: Mapping[str, Any], defs: Mapping[str, Any], shapes: dict[str, Any]
) -> str:
    """A Bud field schema as a PACT shape line, adding named shapes to `shapes`."""
    ref = prop.get("$ref")
    if isinstance(ref, str) and ref.startswith("#/$defs/"):
        name = ref.rsplit("/", 1)[-1]
        shape_key = _kebab(name)
        if shape_key not in shapes:
            body = defs.get(name) or {}
            shapes[shape_key] = {}
            req = set(body.get("required") or [])
            shapes[shape_key] = {
                str(p): _line(v, defs, shapes) + ("" if p in req else ", optional")
                for p, v in (body.get("properties") or {}).items()
            }
        return shape_key
    t = prop.get("type")
    if t == "string":
        pattern = prop.get("pattern")
        m = re.match(r"^\^\((.*)\)\$$", str(pattern or ""))
        if m:
            return "one of " + ", ".join(
                re.sub(r"\\(.)", r"\1", c) for c in m.group(1).split("|")
            )
        fmt = prop.get("format")
        return {"date": "date", "time": "time", "date-time": "date and time"}.get(
            str(fmt), "text"
        )
    if t == "boolean":
        return "yes or no"
    if t == "integer":
        return "whole number"
    if t == "number":
        return "number"
    if t == "array":
        return "list of " + _line(prop.get("items") or {"type": "string"}, defs, shapes)
    return "text"


def _lines(
    schema: Any, side: str, shapes: dict[str, Any], back: Mapping[str, str]
) -> dict[str, str]:
    props, required, defs = _schema_props(schema, side)
    out = {}
    for name, prop in props.items():
        pact = back.get(name, _kebab(name))
        out[pact] = _line(prop if isinstance(prop, Mapping) else {}, defs, shapes) + (
            "" if name in required else ", optional"
        )
    return out


def _reverse_names(
    original_agent: "Mapping[str, Any] | None", reserved: tuple[str, ...]
) -> dict[str, str]:
    if not original_agent:
        return {}
    return {bud: pact for pact, bud in input_names(original_agent, reserved).items()}


def _remembered(original_agent: "Mapping[str, Any] | None") -> list[str]:
    text = str((original_agent or {}).get("instructions") or "")
    return re.findall(r"\{\{\s*remembers\.([A-Za-z0-9_.-]+)\s*\}\}", text)


def _settings(
    cfg: Mapping[str, Any], xb: dict[str, Any], notes: list[str]
) -> tuple[dict[str, Any], "str | None"]:
    ms = dict(cfg.get("model_settings") or {})
    out: dict[str, Any] = {}
    for bud, pact in (
        ("max_tokens", "max-tokens"),
        ("temperature", "temperature"),
        ("top_p", "top-p"),
        ("seed", "seed"),
        ("presence_penalty", "presence-penalty"),
        ("frequency_penalty", "frequency-penalty"),
        ("parallel_tool_calls", "parallel-tool-calls"),
    ):
        if ms.get(bud) is not None:
            out[pact] = ms[bud]
    if ms.get("stop_sequences"):
        out["stop-sequences"] = list(ms["stop_sequences"])
    if ms.get("tool_choice") is not None and isinstance(ms["tool_choice"], str):
        out["tool-choice"] = ms["tool_choice"]
    reasoning = ms.get("reasoning") or {"enabled": False}
    effort = reasoning.get("effort")
    if not reasoning.get("enabled"):
        out["thinking"] = "none"
    elif effort in ("low", "medium", "high"):
        out["thinking"] = effort
    if reasoning.get("enabled") and (
        effort not in ("low", "medium", "high") or reasoning.get("budget_tokens")
    ):
        xb.setdefault("settings", {})["reasoning"] = True
        xb["settings"]["reasoning_effort"] = effort or "auto"
        if reasoning.get("budget_tokens"):
            xb["settings"]["reasoning_budget_tokens"] = reasoning["budget_tokens"]
    if reasoning.get("enabled"):
        moved = [k for k in _DROPPED_WHILE_THINKING if ms.get(k) is not None]
        for k in moved:
            out.pop(
                {
                    "top_p": "top-p",
                    "frequency_penalty": "frequency-penalty",
                    "presence_penalty": "presence-penalty",
                }.get(k, k),
                None,
            )
            xb.setdefault("settings", {})[k] = ms[k]
        if moved:
            notes.append(
                f"{', '.join(moved)} moved to x-bud: a model that is thinking drops them in PACT."
            )
    for bud in ("stream", "timeout", "max_completion_tokens", "logprobs"):
        value = cfg.get(bud) if bud == "stream" else ms.get(bud)
        if value not in (None, False, 0):
            xb.setdefault("settings", {})[bud] = value
    if cfg.get("allow_multiple_calls") is False:
        xb.setdefault("settings", {})["allow_multiple_calls"] = False
    for k in ("llm_retry_limit", "tool_retry_limit"):
        if cfg.get(k) is not None:
            xb.setdefault("settings", {})[k] = cfg[k]
    cm = cfg.get("context_management") or {}
    policy = None
    if (cm.get("compaction") or "auto") == "auto":
        threshold = cm.get("compact_threshold")
        if threshold is None or 0 < float(threshold) <= 1:
            policy = f"{int(round(float(threshold or 0.8) * 100))}%"
        else:
            xb.setdefault("settings", {})["compact_at"] = {
                "unit": "tokens",
                "value": threshold,
            }
            policy = "80%"
        if cm.get("fold_style") not in (None, "briefing"):
            xb.setdefault("settings", {})["fold_style"] = cm["fold_style"]
    return out, policy


#: Bud providers whose PACT runtime isn't `<provider>-api`.
_RUNTIMES = {"gemini": "google-api"}


def _runtime_for(provider: Any) -> str:
    p = str(provider or "").strip().lower()
    return _RUNTIMES.get(p, f"{p}-api") if p else "openai-compatible"


def _number(value: float) -> str:
    text = f"{float(value):.6f}".rstrip("0").rstrip(".")
    return text or "0"


def _catalogue_row(dep: Mapping[str, Any], uri: str) -> dict[str, Any]:
    """A full workspace catalogue row from what Bud knows of the deployment's model (Bud spec 035 FRD §5.16, D-52).

    Bud records no reasoning rung, so `reasoning` says `unknown`. `ignores` and `ignores-while-thinking` are never
    written: Bud can't know them, and PACT would hold the agent's settings against them.
    """
    provenance: dict[str, Any] = {"source": f"Bud model registry ({uri})"}
    if dep.get("as_of"):
        provenance["as-of"] = str(dep["as_of"])
    names = [str(uri)]
    if dep.get("model_name") and str(dep["model_name"]) not in names:
        names.append(str(dep["model_name"]))
    row: dict[str, Any] = {"also-known-as": names}
    cloud = dep.get("cloud")
    family = dep.get("family") or (str(uri).rsplit("/", 1)[-1] if cloud else None)
    if family:
        row["family"] = str(family)
    size = dep.get("model_size")
    if cloud is False and isinstance(size, (int, float)) and not isinstance(size, bool) and size > 0:
        row["tier"] = "small" if size <= 15_000_000_000 else "mid"
    if cloud:
        row["served-by"] = [{"runtime": _runtime_for(dep.get("source") or dep.get("provider"))}]
    elif cloud is False:
        row["served-by"] = [{"runtime": str(dep.get("engine_type") or "vllm"), "endpoint": "local"}]
    caps: dict[str, Any] = {}
    if dep.get("tool_calling") is True:
        caps["tool-calling"] = "parallel"
    elif dep.get("tool_calling") is False:
        caps["tool-calling"] = "none"
    modality = {str(m) for m in dep.get("modality") or []}
    modality_in = [m for m in ("text", "image", "audio") if f"{m}_input" in modality]
    if "/v1/documents" in (dep.get("supported_endpoints") or []):
        modality_in.append("document")
    if modality_in:
        caps["modality-in"] = modality_in
    modality_out = [m for m in ("text", "image", "audio") if f"{m}_output" in modality]
    if modality_out:
        caps["modality-out"] = modality_out
    window = dep.get("context_length")
    if isinstance(window, (int, float)) and not isinstance(window, bool) and window > 0:
        caps["context-window"] = {"value": int(window), "provenance": dict(provenance)}
    if cloud is False and dep.get("reasoning") is True:
        caps["thinks-unless-told"] = "yes"
    if caps:
        row["capabilities"] = caps
    row["reasoning"] = {"value": "unknown", "provenance": dict(provenance)}
    if dep.get("cost_in") is not None and dep.get("cost_out") is not None:
        row["cost"] = {
            "input-per-mtok": f"{_number(dep['cost_in'])} USD",
            "output-per-mtok": f"{_number(dep['cost_out'])} USD",
        }
    row["x-bud"] = {"model_uri": str(uri)}
    if dep.get("provider"):
        row["x-bud"]["provider"] = dep["provider"]
    return row


def _model(
    bundle: Mapping[str, Any], files: dict[str, Any], original: Mapping[str, Any]
) -> "list[Any] | None":
    dep = bundle.get("deployment") or {}
    uri = dep.get("model_uri")
    if not uri:
        return None
    mid = catalogue_id_for(str(uri), original)
    if "cloud" in dep:
        # D-52: Bud sent what it knows of the model, so the workspace gets a full row, even over a shipped id.
        mid = mid or _kebab(str(uri).rsplit("/", 1)[-1])
        files.setdefault("models/catalog.yaml", {"models": {}})["models"][mid] = _catalogue_row(dep, str(uri))
    elif mid is None:
        mid = _kebab(str(uri).rsplit("/", 1)[-1])
        row = {"also-known-as": [str(uri)], "x-bud": {"model_uri": str(uri)}}
        if dep.get("provider"):
            row["x-bud"]["provider"] = dep["provider"]
        files.setdefault("models/catalog.yaml", {"models": {}})["models"][mid] = row
    entry: dict[str, Any] = {"id": mid}
    if dep.get("name"):
        entry["alias"] = dep["name"]
    return [entry]


#: The SKILL.md frontmatter keys PACT's `skill` has fields for (spec/schema.yaml `skill`); others go into metadata.
SKILL_FRONTMATTER = frozenset(
    ("name", "alias", "description", "use-when", "do-not-use-when", "if-unsure", "costs-about", "available-when",
     "content", "references", "scripts", "assets", "license", "compatibility", "metadata", "allowed-tools",
     "implements", "interface", "chosen-by")
)


def _skill_bytes(skill: Mapping[str, Any]) -> tuple[dict[str, bytes], "str | None"]:
    """The skill's files with the two frontmatter edits: a top-level `version:` moves to
    `metadata.version`, and `alias:` is added."""
    files: dict[str, bytes] = {}
    note_text = None
    for rel, data in (skill.get("files") or {}).items():
        files[str(rel)] = data if isinstance(data, bytes) else str(data).encode()
    raw = files.get("SKILL.md")
    if raw is not None:
        text = raw.decode("utf-8", errors="replace")
        m = re.match(r"^---\r?\n(.*?)\r?\n---\r?\n?", text, re.S)
        if m:
            try:
                front = yaml.safe_load(m.group(1)) or {}
            except yaml.YAMLError:
                front = None
            if isinstance(front, dict):
                if "version" in front:
                    meta = dict(front.get("metadata") or {})
                    meta["version"] = str(front.pop("version"))
                    front["metadata"] = meta
                    note_text = (
                        f"{skill.get('name')}: version moved to metadata.version"
                    )
                extra = {k: front.pop(k) for k in list(front) if k not in SKILL_FRONTMATTER}
                if extra:
                    meta = dict(front.get("metadata") or {})
                    for k, v in extra.items():
                        meta[str(k)] = v if isinstance(v, str) else json.dumps(v, ensure_ascii=False)
                    front["metadata"] = meta
                    moved = f"{', '.join(map(str, extra))} moved to metadata"
                    note_text = f"{note_text}; {moved}" if note_text else f"{skill.get('name')}: {moved}"
                front["alias"] = skill.get("name")
                body = text[m.end() :]
                files["SKILL.md"] = (
                    "---\n"
                    + yaml.safe_dump(front, sort_keys=False, allow_unicode=True)
                    + "---\n"
                    + body
                ).encode()
    return files, note_text


def _approval_entities(
    policy_key: str,
    binding: Mapping[str, Any],
    rules: list[Mapping[str, Any]],
    tool_names: Mapping[str, str],
    unmapped: list[str],
) -> tuple[dict[str, Any], dict[str, Any]]:
    """A Bud approval policy as a PACT policy and its question. A rule's tool that the
    exported agent has no PACT tool for goes to `unmapped` instead of the policy."""
    asks = []
    question = f"{policy_key}-approval"
    for rule in rules:
        for check in rule.get("checks") or []:
            if check.get("kind") != "action":
                continue
            for pattern in as_list(check.get("patterns")):
                tool = tool_names.get(str(pattern))
                if tool is None:
                    unmapped.append(str(pattern))
                    continue
                asks.append(
                    {
                        "when": [{"tool": tool}],
                        "because": rule.get("guidance") or f"{rule.get('name')}",
                        "question": question,
                    }
                )
    target = binding.get("escalation_target") or {}
    asked_of = [str(e) for e in as_list(binding.get("approver_emails"))]
    if target.get("include_invoker") or not asked_of:
        asked_of.append("the-requester")
    q: dict[str, Any] = {
        "description": f"Approval for {binding.get('policy_name') or policy_key}.",
        "says": "Approve this call?",
        "answer": {"approved": "yes or no"},
        "asked-of": asked_of,
    }
    ttl = target.get("ttl_secs") or next(
        (
            ((r.get("approval_policy") or {}).get("ttl_secs"))
            for r in rules
            if (r.get("approval_policy") or {}).get("ttl_secs")
        ),
        None,
    )
    if ttl:
        q["answer-within"] = f"{int(ttl)}s"
    expiry = next(
        (
            (r.get("approval_policy") or {}).get("on_expiry")
            for r in rules
            if r.get("approval_policy")
        ),
        None,
    )
    if expiry:
        q["if-nobody-answers"] = "decline"
    n = int(binding.get("min_approvals") or 1)
    if n > 1:
        q.update({"answered-by": "enough-of-them", "enough-is": n})
    policy: dict[str, Any] = {"ask-a-person": asks}
    if binding.get("policy_name"):
        policy["alias"] = binding["policy_name"]
    if binding.get("description"):
        policy["x-bud"] = {"description": binding["description"]}
    return policy, {question: q}


def _policy_settings(
    binding: Mapping[str, Any], xnotes: list[str], policy_label: str
) -> dict[str, Any]:
    out: dict[str, Any] = {}
    mode = {"active": "enforce", "shadow": "observe"}.get(
        str(binding.get("mode")), binding.get("mode")
    )
    if mode in MODES.values():
        out["mode"] = mode
    inv_callers = {v: k for k, v in CALLERS.items()}
    callers = [
        inv_callers[c] for c in as_list(binding.get("applies_to")) if c in inv_callers
    ]
    if callers:
        out["callers"] = callers
    when = []
    for clause in as_list(binding.get("applies_when")):
        if not isinstance(clause, Mapping):
            continue
        fact = str(clause.get("key") or "")
        fact = fact[len("bud.") :] if fact.startswith("bud.") else fact
        if fact in _ID_FACTS:
            xnotes.append(
                f"{policy_label}: the condition on {fact} names a Bud id, so it's left out."
            )
            continue
        entry = {"fact": fact, "op": clause.get("op")}
        if "value" in clause:
            entry["value"] = clause["value"]
        if "presence" in clause:
            entry["presence"] = clause["presence"]
        when.append(entry)
    if when:
        out["when"] = when
    if binding.get("sticky_approval") is not None:
        out["remember-approval"] = "yes" if binding.get("sticky_approval") else "no"
    return out


def _governance(
    agent_key: str,
    bundle: Mapping[str, Any],
    files: dict[str, Any],
    agent: dict[str, Any],
    xb: dict[str, Any],
    every: set[str],
    keys: Mapping[str, Any],
    tool_names: Mapping[str, str],
    existing: "set[str] | None" = None,
) -> None:
    policy_settings: dict[str, Any] = {}
    xnotes = xb.setdefault("notes", [])
    interceptors = []
    for binding in bundle.get("bindings") or []:
        name = str(binding.get("policy_name") or "policy")
        mapped = (keys.get("governance") or {}).get(str(binding.get("policy_id"))) or {}
        pkey = str(mapped.get("key") or _kebab(name))
        config = binding.get("config") or {}
        rules = list(((config.get("policy") or {}).get("rules")) or [])
        approval = [r for r in rules if r.get("verdict") == "require_approval"]
        hiding = [
            r
            for r in rules
            if r.get("verdict") == "transform"
            and any(c.get("kind") == "detector" for c in r.get("checks") or [])
        ]
        other = [r for r in rules if r not in approval and r not in hiding]
        unmapped: list[str] = []
        policy, questions = (
            _approval_entities(pkey, binding, approval, tool_names, unmapped)
            if approval
            else ({}, {})
        )
        if unmapped:
            xnotes.append(
                f"{name}: approvals for {', '.join(sorted(set(unmapped)))} name tools "
                "this export doesn't write, so they're kept here."
            )
            xb.setdefault("governance", []).append(
                {"policy": name, "unmapped_actions": sorted(set(unmapped))}
            )
        if approval and not policy.get("ask-a-person"):
            approval = []
        if approval:
            if name in every:
                policy["applies-to"] = "every-agent"
            files[f"policies/{pkey}.yaml"] = policy
            for qk, qv in questions.items():
                files[f"questions/{qk}.yaml"] = qv
            if name not in every:
                agent["policy"] = pkey
        if hiding:
            hooks = []
            sentences = []
            for r in hiding:
                for g in r.get("guard_types") or []:
                    moment = HOOK_MOMENTS.get(str(g))
                    if moment and moment not in hooks:
                        hooks.append(moment)
                for c in r.get("checks") or []:
                    thing = c.get("pii_entity") or _thing_of(
                        str(c.get("ref_name") or "")
                    )
                    s = PII_SENTENCES.get(str(thing))
                    if s and s not in sentences:
                        sentences.append(s)
            ikey = pkey if not approval else f"{pkey}-hiding"
            icp: dict[str, Any] = {
                "description": f"Imported from Bud policy {name}.",
                "when": hooks or ["step.message.before"],
                "may": ["hide-values"],
                "rules": sentences
                or ['replace anything that looks like a card number with "[removed]"'],
                "alias": name,
            }
            if name in every:
                icp["applies-to"] = "every-agent"
            else:
                interceptors.append(ikey)
            files[f"interceptors/{ikey}.yaml"] = icp
        if other:
            xb.setdefault("governance", []).append({"policy": name, "rules": other})
        ps = _policy_settings(binding, xnotes, name)
        if ps:
            written = (
                f"policies/{pkey}.yaml" in files
                or f"interceptors/{pkey}.yaml" in files
                or pkey in (existing or set())
            )
            if written:
                policy_settings[pkey] = ps
            else:
                # A preset (no body in Bud) or rules PACT has no words for: no file to name, so the
                # binding's settings travel with the rules in x-bud.
                xb.setdefault("governance", []).append({"policy": name, "settings": ps})
    if interceptors:
        agent["interceptors"] = interceptors
    if policy_settings:
        agent["policy-settings"] = policy_settings
    if not xnotes:
        xb.pop("notes", None)


#: P10's words for what makes a conversation, on a port that answers an agent.
CONVERSATION_WORDS = (("direct", "direct-message"), ("dm", "direct-message"), ("thread", "thread"),
                      ("channel", "channel"), ("sender", "sender"), ("user", "sender"), ("author", "sender"))


def _conversation_word(label: Any) -> "str | None":
    s = str(label or "").lower()
    return next((word for hint, word in CONVERSATION_WORDS if hint in s), None)


def _thing_of(text: str) -> "str | None":
    for pattern, thing in PII_THINGS:
        if pattern.search(text):
            return thing
    return None


def _native(
    agent_key: str, tool: str, config: Mapping[str, Any], files: dict[str, Any]
) -> "str | None":
    cfg = {k: v for k, v in (config or {}).items() if k != "env_id"}
    if tool == "code_interpreter":
        res: dict[str, Any] = {
            "resource-kind": "sandbox",
            "description": "Code Interpreter, from Bud.",
        }
        langs = [str(x) for x in as_list(cfg.get("languages"))]
        res["engines"] = [
            {"python": "python", "javascript": "typescript"}[x]
            for x in langs
            if x in ("python", "javascript")
        ] or ["python"]
        if cfg.get("cpu") is not None or cfg.get("ram_gb") is not None:
            cpus = cfg.get("cpu") if cfg.get("cpu") is not None else CODE_INTERPRETER_DEFAULT["cpu"]
            ram = cfg.get("ram_gb") if cfg.get("ram_gb") is not None else CODE_INTERPRETER_DEFAULT["ram_gb"]
            res["size"] = {"cpus": cpus, "memory": f"{ram}GB"}
        exp = cfg.get("container_expiry_seconds", 1200)
        res["idle-timeout"] = "never" if exp is None else f"{int(exp)}s"
        np_ = cfg.get("network_policy") or {}
        t = np_.get("type", "disabled")
        if t == "filtered":
            res["network"] = {
                "mode": "filtered",
                "allow": list(np_.get("allow_out") or []),
                "block": list(np_.get("deny_out") or []),
            }
        else:
            res["network"] = "open" if t == "open" else "off"
        name = f"{agent_key}-sandbox"
    elif tool in NATIVE_CAPABILITY:
        cap = NATIVE_CAPABILITY[tool]
        res = {
            "resource-kind": "host-tool",
            "capability": cap,
            "description": f"Bud's {cap}.",
        }
        settings = {_kebab(k): v for k, v in cfg.items() if v is not None}
        if settings:
            res["settings"] = settings
        name = f"{agent_key}-{cap}"
    else:
        return None
    files[f"resources/{name}.yaml"] = res
    files[f"tools/{name}.yaml"] = {"description": res["description"], "connect": name}
    return name


def _agent_entries(
    bundle: Mapping[str, Any],
    original: Mapping[str, Any],
    files: dict[str, Any],
    shapes: dict[str, Any],
    every: set[str],
    key_of: Mapping[str, str],
    reserved: tuple[str, ...],
) -> tuple[str, dict[str, Any], bool]:
    keys = bundle.get("keys") or {}
    doc = original.get("document") or {}
    agent_key = str(
        bundle.get("key")
        or key_of.get(str(bundle.get("bud_name")))
        or _kebab(bundle.get("bud_name") or "agent")
    )
    orig_agent = (doc.get("agents") or {}).get(agent_key) if bundle.get("key") else None
    cfg = dict(bundle.get("prompt_config") or {})
    agent: dict[str, Any] = {k: v for k, v in (orig_agent or {}).items()}
    xb: dict[str, Any] = x_bud(agent)
    notes: list[str] = []
    agent.pop("x-bud", None)
    agent["name"] = (
        (orig_agent or {}).get("name")
        or bundle.get("display_name")
        or bundle.get("bud_name")
    )
    agent["alias"] = bundle.get("bud_name")
    if bundle.get("description"):
        agent["description"] = bundle["description"]
    back = _reverse_names(orig_agent, reserved)
    system = str(cfg.get("system_prompt") or "")
    jinja = _uses_jinja(system)
    names = dict(back)
    props, _, _ = _schema_props(cfg.get("input_schema"), "input")
    for bud in props:
        names.setdefault(bud, _kebab(bud))
    remembered = _remembered(orig_agent)

    def holes_back(text: str) -> str:
        if not jinja:
            return unrewrite_holes(text, names, remembered)
        for bud in names:
            text = re.sub(
                r"(\{\{-?|\{%-?[^%]*?)\s*\b" + re.escape(bud) + r"\b",
                lambda m: m.group(0)[: -len(bud)] + "run_inputs." + bud,
                text,
            )
        return text

    if str(system or "").strip():
        agent["instructions"] = holes_back(system)
    turns = []
    for msg in cfg.get("messages") or []:
        content = msg.get("content")
        if isinstance(content, list):
            content = "\n".join(
                str(p.get("text") or "") for p in content if isinstance(p, Mapping)
            )
        if not content or msg.get("role") not in ("user", "assistant"):
            continue
        turns.append(
            {
                "from": "agent" if msg["role"] == "assistant" else "user",
                "says": holes_back(str(content)),
            }
        )
    if turns:
        agent["turns"] = turns
    else:
        agent.pop("turns", None)
    run_inputs_orig = set(((orig_agent or {}).get("run-inputs") or {}).keys())
    said = agent.get("instructions", "") + "".join(t["says"] for t in turns)
    run_inputs_orig |= set(re.findall(r"\{\{\s*run[-_]inputs\.([A-Za-z0-9_-]+)", said))
    lines = _lines(cfg.get("input_schema"), "input", shapes, back)
    accepts = {k: v for k, v in lines.items() if k not in run_inputs_orig}
    run_inputs = {k: v for k, v in lines.items() if k in run_inputs_orig}
    if "message" in ((orig_agent or {}).get("accepts") or {}) or not cfg.get(
        "input_schema"
    ):
        accepts = {"message": "text", **accepts}
    media = cfg.get("media_inputs") or {}
    if media.get("image"):
        accepts["images"] = "list of images" + (
            "" if media["image"].get("required") else ", optional"
        )
    if media.get("file"):
        accepts["documents"] = "documents" + (
            "" if media["file"].get("required") else ", optional"
        )
    if media:
        xb["media-inputs"] = media
    agent["accepts"] = accepts
    if run_inputs:
        agent["run-inputs"] = run_inputs
    else:
        agent.pop("run-inputs", None)
    answers = _lines(cfg.get("output_schema"), "output", shapes, {})
    if answers:
        agent["answers-with"] = answers
        if cfg.get("llm_retry_limit") is not None:
            agent["checks-at-most"] = int(cfg["llm_retry_limit"]) + 1
    else:
        agent.pop("answers-with", None)
        agent.pop("checks-at-most", None)
    settings, policy = _settings(cfg, xb, notes)
    if settings:
        agent["settings"] = {
            **{
                k: v
                for k, v in ((orig_agent or {}).get("settings") or {}).items()
                if k in ("top-k", "service-tier")
            },
            **settings,
        }
    if policy is not None:
        cp_name = (orig_agent or {}).get("context-policy") or f"{agent_key}-context"
        orig_cp = (
            ((doc.get("context-policies") or {}).get(cp_name) or {})
            if orig_agent
            else {}
        )
        files[f"context-policies/{cp_name}.yaml"] = {**orig_cp, "when-full": policy}
        agent["context-policy"] = cp_name
    else:
        agent.pop("context-policy", None)
    model = _model(bundle, files, doc)
    if model:
        agent["model"] = model
    uses: list[str] = [
        u
        for u in as_list((orig_agent or {}).get("uses"))
        if u in (doc.get("knowledge") or {})
    ]
    tool_names: dict[str, str] = {}
    for conn in bundle.get("connections") or []:
        slug = str(conn.get("slug") or _kebab(conn.get("name") or "server"))
        mapped_tool = conn.get("pact_tool")
        tkey = str(mapped_tool or slug)
        actions: dict[str, Any] = {}
        orig_tool = (doc.get("tools") or {}).get(tkey) if mapped_tool else None
        for t in conn.get("tools") or []:
            akey = str(t.get("pact_action") or _kebab(t.get("name") or "call"))
            base = dict(((orig_tool or {}).get("actions") or {}).get(akey) or {})
            base.setdefault("description", t.get("description") or akey)
            if not t.get("pact_action") and akey != t.get("name"):
                base["calls"] = t.get("name")
            actions[akey] = base
            tool_names[str(t.get("bud_tool_name") or t.get("name"))] = f"{tkey}/{akey}"
        rkey = str((orig_tool or {}).get("connect") or f"{slug}-server")
        tool = {
            **{k: v for k, v in (orig_tool or {}).items() if k not in ("actions",)},
            "description": conn.get("description")
            or (orig_tool or {}).get("description")
            or slug,
            "connect": rkey,
            "actions": actions,
        }
        if not orig_tool:
            tool["schemas-from"] = "the-server"
        files[f"tools/{tkey}.yaml"] = tool
        orig_res = (doc.get("resources") or {}).get(rkey) if orig_tool else None
        res = {
            **(orig_res or {}),
            "resource-kind": "mcp-server",
            "description": conn.get("description")
            or (orig_res or {}).get("description")
            or slug,
            "alias": slug,
        }
        if not orig_res:
            res["endpoint"] = f"host/{slug}"
            res["auth"] = {"by-reference": f"host/{slug}-credential"}
        files[f"resources/{rkey}.yaml"] = res
        uses.append(tkey)
    for tool_name, config in (bundle.get("native_tools") or {}).items():
        if tool_name == "atlas_knowledge":
            if not any(u in (doc.get("knowledge") or {}) for u in uses):
                xb["knowledge-tool"] = {
                    k: v for k, v in (config or {}).items() if v is not None
                }
            continue
        name = _native(agent_key, str(tool_name), config or {}, files)
        if name:
            uses.append(name)
    for skill in bundle.get("skills") or []:
        skey = str(skill.get("pact_key") or skill.get("name"))
        data, nt = _skill_bytes(skill)
        if "SKILL.md" not in data and skey not in (doc.get("skills") or {}):
            notes.append(f"{skill.get('name')}: not exported, because Bud couldn't read its files.")
            continue
        for rel, b in data.items():
            files[f"skills/{skey}/{rel}"] = b
        if nt:
            notes.append(nt)
        uses.append(skey)
    team = {}
    for mate in bundle.get("teammates") or []:
        mk = str(
            mate.get("pact_key")
            or key_of.get(str(mate.get("bud_name")))
            or _kebab(mate.get("bud_name") or "")
        )
        team[mk] = (
            ((orig_agent or {}).get("team") or {}).get(mk)
            or mate.get("description")
            or mk
        )
    for ext in bundle.get("external_agents") or []:
        rk = _kebab(ext.get("name") or "remote-agent")
        files[f"resources/{rk}.yaml"] = {
            "resource-kind": "a2a-agent",
            "endpoint": f"host/{rk}",
            "description": ext.get("description") or rk,
            "x-bud": {"name": ext.get("name"), "url": ext.get("url")},
        }
    if team:
        agent["team"] = team
    else:
        agent.pop("team", None)
    removed = set(
        as_list(((original.get("keys") or {}).get("removed") or {}).get("uses"))
    )
    kept = [
        u
        for u in as_list((orig_agent or {}).get("uses"))
        if u not in uses and u not in removed
    ]
    agent["uses"] = list(dict.fromkeys(uses + kept))
    if not agent["uses"]:
        agent.pop("uses")
    existing = set(doc.get("policies") or {}) | set(doc.get("interceptors") or {})
    _governance(agent_key, bundle, files, agent, xb, every, keys, tool_names, existing)
    for port in bundle.get("channels") or []:
        provider = str(port.get("provider") or "slack")
        pk = str(port.get("pact_key") or f"{agent_key}-{provider}")
        entry = {
            "description": port.get("description")
            or f"Talk to {agent['name']} on {provider}.",
            "kind": "conversation",
            "through": provider,
            "answers": agent_key,
        }
        if port.get("reached_in"):
            entry["reached-in"] = port["reached_in"]
        files[f"ports/{pk}.yaml"] = entry
    for trig in bundle.get("triggers") or []:
        pk = str(
            trig.get("pact_key")
            or f"{agent_key}-{_kebab(trig.get('name') or 'trigger')}"
        )
        entry = {
            "description": trig.get("name") or pk,
            "kind": "event",
            "through": trig.get("provider"),
            "answers": agent_key,
            "arrives-as": [str(e) for e in as_list(trig.get("event_types"))],
        }
        if trig.get("category"):
            entry["category"] = trig["category"]
        word = _conversation_word(trig.get("grouping_label"))
        if word:
            entry["same-conversation-when"] = [word]
        elif trig.get("grouping_label"):
            trig = {**trig, "grouping": trig["grouping_label"]}
        if trig.get("connection_name"):
            entry["alias"] = trig["connection_name"]
        pxb = {k: trig[k] for k in ("join", "ttl_seconds", "grouping") if trig.get(k) is not None}
        if pxb:
            entry["x-bud"] = pxb
        files[f"ports/{pk}.yaml"] = entry
    for k in ("concurrency", "rate_limit", "auto_scale", "caching"):
        if bundle.get(k) is not None:
            xb[k.replace("_", "-")] = bundle[k]
    if cfg.get("voice"):
        xb["voice"] = cfg["voice"]
    if cfg.get("a2a_card"):
        xb["a2a-card"] = cfg["a2a_card"]
    for side in ("input", "output"):
        val = cfg.get(f"{side}_validation") or cfg.get(f"{side}_validations")
        if val:
            xb[f"{side}-validation"] = val
    if notes:
        xb.setdefault("notes", []).extend(notes)
    if xb:
        agent["x-bud"] = xb
    else:
        agent.pop("x-bud", None)
    return agent_key, agent, jinja


def entries(
    bundles: list[Mapping[str, Any]],
    original: "Mapping[str, Any] | None" = None,
    *,
    reserved: tuple[str, ...] = (),
    workspace: "Mapping[str, Any] | None" = None,
) -> dict[str, Any]:
    """The PACT entries for a Bud team, as one envelope whose payload is
    `{files: {path: mapping | bytes}, remove: [{kind, key}], workspace: {field: value}}`.

    A mapping is written as YAML. `original` is `{document, keys}` from the imported
    source, or `None`; `workspace` gives a fresh tree's `name`, `workspace-id` and
    `description`."""
    original = original or {}
    doc = original.get("document") or {}
    files: dict[str, Any] = {}
    shapes: dict[str, Any] = {}
    key_of = {
        str(b.get("bud_name")): str(b.get("key")) for b in bundles if b.get("key")
    }
    policy_counts: dict[str, int] = {}
    for b in bundles:
        for binding in b.get("bindings") or []:
            policy_counts[str(binding.get("policy_name"))] = (
                policy_counts.get(str(binding.get("policy_name")), 0) + 1
            )
    every = {
        p for p, n in policy_counts.items() if n == len(bundles) and len(bundles) > 1
    }
    jinja_any = False
    agent_keys = []
    for bundle in bundles:
        key, agent, jinja = _agent_entries(
            bundle, original, files, shapes, every, key_of, reserved
        )
        files[f"agents/{key}.yaml"] = agent
        agent_keys.append(key)
        jinja_any = jinja_any or jinja
    ws: dict[str, Any] = {}
    if not doc:
        ws.update({k: v for k, v in (workspace or {}).items() if v is not None})
    if shapes:
        ws["shapes"] = {**(doc.get("shapes") or {}), **shapes}
    if jinja_any:
        ws["template-language"] = "jinja"
    remove = []
    for kind, mapped in ((original.get("keys") or {}).get("removed") or {}).items():
        for key in as_list(mapped):
            remove.append({"kind": kind, "key": key})
    return envelope(
        "entries",
        {
            "files": files,
            "remove": remove,
            "workspace": ws,
            "agents": agent_keys,
            "bud_draft_version": BUD_DRAFT_VERSION,
        },
    )


def serialise(payload: Mapping[str, Any]) -> dict[str, bytes]:
    """`entries()`'s files as bytes: a mapping as YAML, bytes as they are."""
    out: dict[str, bytes] = {}
    for path, content in (payload.get("files") or {}).items():
        if isinstance(content, bytes):
            out[path] = content
        elif isinstance(content, str):
            out[path] = content.encode()
        else:
            out[path] = yaml.safe_dump(
                content, sort_keys=False, allow_unicode=True, width=100
            ).encode()
    return out
