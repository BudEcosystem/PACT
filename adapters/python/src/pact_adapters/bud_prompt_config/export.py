"""A Bud agent team back as PACT entries (Bud spec 035 FRD §5.16).

`entries(bundles, original)` takes one bundle per agent in the team closure — the version's
stored prompt config plus the NAMES of everything its ids refer to — and, when the export
starts from an imported workspace, the original document and the key map. It returns the
files to write over the base tree, the entities to remove, the fields to set in
`workspace.yaml`, and `not_carried`: one line per value the export moved, left out or
couldn't carry. The host explodes the base tree, writes these, runs `pact check` and zips.

Nothing is written under `x-bud` (D-53): every value Bud holds goes to a PACT field, or to a
`not_carried` line.
"""

from __future__ import annotations

import copy
import json
import re
from collections.abc import Callable, Mapping
from typing import Any

import yaml

from ._common import BUD_DRAFT_VERSION, as_list, duration_text, envelope, jinja_name, normalise_url, said_yes
from .governance import CALLERS, MODES, PII_THINGS
from .instructions import LITERAL_OPEN, input_names, unrewrite_holes
from .models import WORDS_PER_TOKEN, catalogue_id_for, default_model, rows_by_name
from .tools import CODE_INTERPRETER_DEFAULT

#: The inverse of the §5.12 hook table, for interceptors.
HOOK_MOMENTS = {
    "pre_request": "step.message.before",
    "pre_tool": "step.tool.before",
    "post_tool": "step.tool.completed",
    "post_request": "step.message.after",
    "after_agent": "turn.message.after",
}
NATIVE_CAPABILITY = {
    "web_search": "web-search",
    "web_fetch": "web-fetch",
    "task_planner": "planner",
    "await_completion": "await",
}
#: Bud's reasoning effort as P24's `thinking:` word; `auto` (or none) is `the-model-picks`.
_THINKING_WORDS = {"minimal": "minimal", "low": "low", "medium": "medium", "high": "high", "xhigh": "very-high"}
#: `settings:` keys back to the builder's field and its label, for a line about a setting left out.
_SETTING_FIELDS = {
    "max-tokens": ("max_tokens", "Max Tokens"),
    "temperature": ("temperature", "Temperature"),
    "top-p": ("top_p", "Top P"),
    "seed": ("seed", "Seed"),
    "presence-penalty": ("presence_penalty", "Presence Penalty"),
    "frequency-penalty": ("frequency_penalty", "Frequency Penalty"),
    "stop-sequences": ("stop_sequences", "Stop Sequences"),
    "parallel-tool-calls": ("parallel_tool_calls", "Parallel Tool Calls"),
    "thinking-at-most": ("reasoning_budget_tokens", "Thinking budget"),
    "call-times-out-after": ("timeout", "Timeout"),
    "logprobs": ("logprobs", "Logprobs"),
}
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

#: Says one `not_carried` line: `(kind, row, what, why, **extra)`.
Say = Callable[..., None]


def _sayer(lines: list[dict[str, Any]], agent: str, entity: str) -> Say:
    """A `not_carried` line writer for one agent and, unless a line names another, one entity.

    `kind` is `not_carried` (Bud keeps it, PACT has no word), `left_out` (PACT would refuse or
    can't hold it as Bud has it) or `moved` (written, but somewhere else). A builder setting adds
    `field` and `value`, so the host can drop a line whose value is the builder's default."""

    def say(kind: str, row: str, what: str, why: str, *, entity: "str | None" = None, **extra: Any) -> None:
        line = {"agent": agent, "entity": entity or default, "kind": kind, "row": row, "what": what, "why": why}
        line.update(extra)
        lines.append(line)

    default = entity
    return say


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


_TEMPLATE_URL = re.compile(r"\{\{\s*([A-Za-z_][A-Za-z0-9_]*)\s*\}\}")


def _turns_back(cfg: Mapping[str, Any], holes_back: Callable[[str], str], say: Say) -> "tuple[list[dict[str, Any]], dict[str, str]]":
    """Bud's messages as turns. A user message's image and document parts are its `attaches:`: a written
    URL or data URI as `image:`/`document:`, a `{{ v }}` URL as `("var", v)` for the caller to name, and
    `by_url` says which kind each such `v` carries (`images`, `documents`, or `""` when it carries both)."""
    turns: list[dict[str, Any]] = []
    by_url: dict[str, str] = {}
    for n, msg in enumerate(cfg.get("messages") or [], 1):
        role, content = msg.get("role"), msg.get("content")
        if role not in ("user", "assistant"):
            continue
        parts = [p for p in content if isinstance(p, Mapping)] if isinstance(content, list) else []
        text = "\n".join(str(p.get("text") or "") for p in parts if p.get("type", "text") == "text") if parts else str(content or "")
        attaches: list[Any] = []
        for part in parts:
            kind, url, detail = None, None, None
            if part.get("type") == "image_url":
                image = part.get("image_url") if isinstance(part.get("image_url"), Mapping) else {}
                kind, url, detail = "image", image.get("url"), image.get("detail")
            elif part.get("type") == "input_file":
                kind, url = "document", part.get("file_url")
            if not kind or not isinstance(url, str) or not url.strip():
                continue
            url = url.strip()
            hole = _TEMPLATE_URL.fullmatch(url)
            if hole:
                want = "images" if kind == "image" else "documents"
                by_url[hole.group(1)] = want if by_url.get(hole.group(1), want) == want else ""
                attaches.append(("var", hole.group(1)))
                continue
            if "{{" in url or "{%" in url:
                say(
                    "not_carried",
                    "message-files",
                    f"Message {n}'s {kind}",
                    f"Its URL is the template {url}; PACT attaches a fixed URL, base64, or one run input.",
                )
                continue
            if kind == "image" and detail not in (None, "auto"):
                say("not_carried", "message-files", f"Message {n}'s image detail", f"PACT has no field for detail {detail!r}.")
            attaches.append({kind: url})
        turn: dict[str, Any] = {"from": "agent" if role == "assistant" else "user"}
        if text.strip():
            turn["says"] = holes_back(text)
        if attaches:
            turn["attaches"] = attaches
        turns.append(turn)
    return turns, by_url


def _attached_run_inputs(
    by_url: Mapping[str, str],
    props: Mapping[str, Any],
    names: Mapping[str, str],
    lines_in: Mapping[str, str],
    system: str,
    cfg: Mapping[str, Any],
    say: Say,
) -> dict[str, tuple[str, str]]:
    """Each Input variable a message part takes its URL from, as the run input it is in PACT:
    `{bud name: (pact name, "images" | "documents"[, optional])}`. A variable that is also read as text,
    or carries an image and a document, stays in `accepts:` and its parts are said not to come across."""
    words = system + "".join(
        str(p.get("text") or "") if isinstance(p, Mapping) else ""
        for m in cfg.get("messages") or []
        for p in (m.get("content") if isinstance(m.get("content"), list) else [{"text": m.get("content")}])
    )
    out: dict[str, tuple[str, str]] = {}
    for var, kind in by_url.items():
        pact = names.get(var, _kebab(var))
        read_as_text = re.search(r"\{[{%][^}]*\b" + re.escape(var) + r"\b", words)
        if var not in props or not kind or read_as_text:
            why = (
                "it is not an Input variable" if var not in props
                else "it carries both an image and a document" if not kind
                else "it is also read as text"
            )
            say("not_carried", "message-files", f"Files from {{{{ {var} }}}}", f"PACT attaches a run input only by itself, and {why}.")
            continue
        optional = str(lines_in.get(pact, "")).endswith(", optional")
        out[var] = (pact, kind + (", optional" if optional else ""))
    return out


def _remembered(original_agent: "Mapping[str, Any] | None") -> list[str]:
    text = str((original_agent or {}).get("instructions") or "")
    return re.findall(r"\{\{\s*remembers\.([A-Za-z0-9_.-]+)\s*\}\}", text)


def _positive(value: Any) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool) and value > 0


def _settings(cfg: Mapping[str, Any], say: Say) -> dict[str, Any]:
    """`model_settings` and the reasoning block as `settings:` (P24's `thinking`, `thinking-at-most`,
    `call-times-out-after` and `logprobs` among them). Sampling stays while the model thinks; a key
    the model's catalogue row says it ignores is taken out later, once the model is known."""
    ms = dict(cfg.get("model_settings") or {})
    out: dict[str, Any] = {}
    completion, most = ms.get("max_completion_tokens"), ms.get("max_tokens")
    limits = [
        (f, v)
        for f, v in (("max_tokens", most), ("max_completion_tokens", completion))
        if _positive(v)
    ]
    if limits:
        kept, limit = min(limits, key=lambda fv: fv[1])
        out["max-tokens"] = int(limit)
        for field, value in limits:
            if field != kept and value != limit:
                label = (
                    "Max Tokens" if field == "max_tokens" else "Max Completion Tokens"
                )
                say(
                    "left_out",
                    "max-tokens",
                    f"{label} ({value})",
                    f"Bud sends one limit, the smaller of the two, so max-tokens is {int(limit)}.",
                    field=field,
                    value=value,
                )
    elif most is not None:
        out["max-tokens"] = most
    for bud, pact in (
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
    budget = reasoning.get("budget_tokens")
    if not reasoning.get("enabled"):
        out["thinking"] = "none"
        if _positive(budget):
            say(
                "left_out",
                "thinking-budget-while-off",
                f"Thinking budget ({budget})",
                "Reasoning is off, and PACT refuses a thinking budget for a model that doesn't think.",
                field="reasoning_budget_tokens",
                value=budget,
            )
    else:
        out["thinking"] = _THINKING_WORDS.get(str(reasoning.get("effort") or "auto"), "the-model-picks")
        if _positive(budget):
            out["thinking-at-most"] = int(budget)
    timeout = duration_text(ms.get("timeout"))
    if timeout:
        out["call-times-out-after"] = timeout
    if ms.get("logprobs") is True:
        out["logprobs"] = "yes"
    return out


#: The summary style as the context policy's fold step.
_FOLDS = {
    "briefing": {"what": "summarise-older"},
    "gist": {"what": "summarise-older", "folds-into": "a-summary-each-time"},
    "extractive": {"what": "quote-older"},
}


def _context_policy(cfg: Mapping[str, Any], orig: Mapping[str, Any]) -> "dict[str, Any] | None":
    """`context_management` as a context policy over the original's, or `None` when compaction is off.

    A share is `when-full`; a token threshold is `when-longer-than`, with `when-full: 95%` as the ceiling.
    The summary style is always a step of `then:`, in place of the original's fold step; its other steps stay."""
    cm = cfg.get("context_management") or {}
    if (cm.get("compaction") or "auto") != "auto":
        return None
    out = {k: v for k, v in orig.items() if k not in ("when-full", "when-longer-than", "then")}
    threshold = cm.get("compact_threshold")
    try:
        share = float(threshold) if threshold is not None else None
    except (TypeError, ValueError):
        share = None
    if share is not None and share > 1:
        out["when-longer-than"] = int(share)
        out["when-full"] = "95%"
    else:
        out["when-full"] = f"{int(round((share if share and share > 0 else 0.8) * 100))}%"
    step = dict(_FOLDS.get(str(cm.get("fold_style") or "briefing"), _FOLDS["briefing"]))
    steps: list[Any] = []
    placed = False
    for old in as_list(orig.get("then")):
        what = old.get("what") if isinstance(old, Mapping) else None
        if what not in ("summarise-older", "quote-older"):
            steps.append(old)
            continue
        if not placed:
            kept = {k: v for k, v in old.items() if k not in ("what", "folds-into")} if what == step["what"] else {}
            steps.append({**step, **kept})
            placed = True
    if not placed:
        steps.append(step)
    out["then"] = steps
    return out


def _ignored_settings(
    agent: dict[str, Any], doc: Mapping[str, Any], files: Mapping[str, Any], say: Say
) -> None:
    """Take out each setting a model the agent can reach ignores, as `pact check` would refuse it
    (`crates/pact-loader/src/settings.rs`): the row the export writes into `models/catalog.yaml`, else
    the original's or PACT's shipped one; every model of `model:`, `model-for-checking:`, and the
    catalogue's `default:` for an agent that pins none. Bud's own rows never list what a model ignores."""
    settings = agent.get("settings")
    if not isinstance(settings, dict):
        return
    models = dict(doc.get("models") or {}) if isinstance(doc.get("models"), Mapping) else {}
    written = ((files.get("models/catalog.yaml") or {}).get("models")) or {}
    merged = {**models, "models": {**dict(models.get("models") or {}), **written}}
    rows = rows_by_name({"models": merged})
    ids = [str(e.get("id") if isinstance(e, Mapping) else e).strip() for e in as_list(agent.get("model"))]
    ids = [i for i in ids if i] or [m for m in [default_model({"models": merged})] if m]
    if agent.get("model-for-checking"):
        ids.append(str(agent["model-for-checking"]).strip())
    for mid in ids:
        caps = (rows.get(mid) or {}).get("capabilities")
        if not isinstance(caps, Mapping):
            continue
        always = [str(k).strip() for k in as_list(caps.get("ignores"))]
        thinking_only = [str(k).strip() for k in as_list(caps.get("ignores-while-thinking"))]
        word = settings.get("thinking")
        thinks = str(word).strip() != "none" if word is not None else said_yes(caps.get("thinks-unless-told"))
        for key in list(settings):
            while_thinking = key not in always and thinks and key in thinking_only
            if key not in always and not while_thinking:
                continue
            value = settings.pop(key)
            field, label = _SETTING_FIELDS.get(key, (key, key))
            say(
                "left_out",
                "sampling-ignored",
                f"{label} ({value})",
                f"{mid} takes no notice of it{' while it thinks' if while_thinking else ''}, "
                "and PACT refuses a setting its model ignores.",
                field=field,
                value=value,
            )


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
    row: dict[str, Any] = {}
    if dep.get("model_description"):
        row["description"] = str(dep["model_description"])
    row["also-known-as"] = names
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
    return row


def _catalogue(files: dict[str, Any]) -> dict[str, Any]:
    """The rows of the `models/catalog.yaml` this export writes; a file it creates starts at `version: 1`.
    The host merges them into the original's catalogue, whose own rows the module never touches."""
    return files.setdefault("models/catalog.yaml", {"version": 1, "models": {}})["models"]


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
        _catalogue(files)[mid] = _catalogue_row(dep, str(uri))
    elif mid is None:
        mid = _kebab(str(uri).rsplit("/", 1)[-1])
        _catalogue(files)[mid] = {"also-known-as": [str(uri)]}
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


def _skill_bytes(skill: Mapping[str, Any]) -> tuple[dict[str, bytes], list[str]]:
    """The skill's files with the two frontmatter edits: a top-level `version:`, and any key PACT's skill
    has no field for, move under `metadata`, and `alias:` is added. Also the keys that moved."""
    files: dict[str, bytes] = {}
    moved: list[str] = []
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
                    moved.append("version")
                extra = {k: front.pop(k) for k in list(front) if k not in SKILL_FRONTMATTER}
                if extra:
                    meta = dict(front.get("metadata") or {})
                    for k, v in extra.items():
                        meta[str(k)] = v if isinstance(v, str) else json.dumps(v, ensure_ascii=False)
                    front["metadata"] = meta
                    moved.extend(str(k) for k in extra)
                front["alias"] = skill.get("name")
                body = text[m.end() :]
                files["SKILL.md"] = (
                    "---\n"
                    + yaml.safe_dump(front, sort_keys=False, allow_unicode=True)
                    + "---\n"
                    + body
                ).encode()
    return files, moved


def _policy_settings(
    binding: Mapping[str, Any], say: Say, policy_label: str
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
            say(
                "left_out",
                "bud-id-condition",
                f"{policy_label}: the condition on {fact}",
                "It names a Bud id, which means nothing outside this project.",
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


#: How each PII thing is named in an interceptor sentence.
PII_WORDS = {
    "card_number": "a card number",
    "bank_account": "a bank account",
    "email_address": "an email address",
    "phone_number": "a phone number",
    "social_security_number": "a social security number",
}
_TOOL_MOMENTS = ("step.tool.before", "step.tool.completed")
#: What a Bud approval policy says that PACT has no words for (Bud spec 035 §5.16).
_APPROVAL_EXTRAS = ("roles", "ordered_tiers", "distinct_approvers", "store_content")


def _question(
    qkey: str, binding: Mapping[str, Any], rules: list[Mapping[str, Any]], waits: bool
) -> dict[str, Any]:
    """The question a policy's rules put to a person: who answers, and, when somebody waits,
    how long they have and what happens when nobody does."""
    target = binding.get("escalation_target") or {}
    asked_of = [str(e) for e in as_list(binding.get("approver_emails"))]
    if target.get("include_invoker") or not asked_of:
        asked_of.append("the-requester")
    name = binding.get("policy_name") or qkey
    q: dict[str, Any] = {
        "description": f"{'Approval' if waits else 'Notice'} for {name}.",
        "says": "Approve this call?" if waits else "This happened.",
        "answer": {"approved": "yes or no"},
        "asked-of": asked_of,
    }
    if not waits:
        return q
    ttl = target.get("ttl_secs") or next(
        (
            (r.get("approval_policy") or {}).get("ttl_secs")
            for r in rules
            if (r.get("approval_policy") or {}).get("ttl_secs")
        ),
        None,
    )
    if ttl:
        q["answer-within"] = f"{int(ttl)}s"
    # Bud's `on_expiry` is `deny` unless a rule says otherwise, and PACT's word for it is
    # `decline`; a question a rule waits on must say it (FRD §5.16).
    q["if-nobody-answers"] = "decline"
    n = int(binding.get("min_approvals") or 1)
    if n > 1:
        q.update({"answered-by": "enough-of-them", "enough-is": n})
    return q


def _applies_when(
    rule: Mapping[str, Any], say: Say, label: str
) -> list[dict[str, Any]]:
    """A Bud rule's conditions as P24 `applies-when:`, the fact without `bud.`; a fact whose
    value is a Bud id is left out."""
    out = []
    for c in as_list(rule.get("conditions")):
        if not isinstance(c, Mapping):
            continue
        fact = str(c.get("key") or "")
        fact = fact[len("bud.") :] if fact.startswith("bud.") else fact
        if fact in _ID_FACTS:
            say(
                "left_out",
                "bud-id-condition",
                f"{label}: the condition on {fact}",
                "It names a Bud id, which means nothing outside this project.",
            )
            continue
        entry: dict[str, Any] = {"fact": fact, "op": c.get("op")}
        if "value" in c:
            entry["value"] = c["value"]
        out.append(entry)
    return out


def _merge_into(files: dict[str, Any], path: str, new: dict[str, Any]) -> None:
    """Write `new`, or, when another agent of the team already wrote this file, add the
    rules it lacks: a shared policy is one file for the whole team."""
    old = files.get(path)
    if not isinstance(old, dict):
        files[path] = new
        return
    for key, value in new.items():
        if isinstance(value, list) and isinstance(old.get(key), list):
            for item in value:
                if item not in old[key]:
                    old[key].append(item)
        elif key not in old:
            old[key] = value


def _thing(check: Mapping[str, Any], files: dict[str, Any]) -> "str | None":
    """What a content rule names: a PII thing's words, else a detector the runtime keeps
    (written once, by its catalogue name only)."""
    pii = check.get("pii_entity") or _thing_of(str(check.get("ref_name") or ""))
    if pii in PII_WORDS:
        return PII_WORDS[str(pii)]
    name = str(check.get("ref_name") or "").strip()
    if not name:
        return None
    key = _kebab(name)
    files.setdefault(
        f"detectors/{key}.yaml",
        {
            "description": f"{name}, as the runtime recognises it.",
            "provided-by": "the-runtime",
            "alias": name,
        },
    )
    return key


def _content_sentence(
    verdict: str, thing: str, moment: str, because: str, ask_q: str, tell_q: str
) -> "tuple[str, str] | None":
    """`(sentence, power)` for a content rule at one moment, or `None` when PACT has none."""
    why = because.replace('"', "'")
    if verdict == "transform":
        removed = thing[2:] if thing.startswith("a ") else thing[3:] if thing.startswith("an ") else thing
        return f'replace anything that looks like {thing} with "[{removed} removed]"', "hide-values"
    if verdict == "deny":
        if moment in _TOOL_MOMENTS:
            return (
                f'if anything looks like {thing}, refuse the call and tell the model "{why}"',
                "refuse-the-call",
            )
        return f'if anything looks like {thing}, stop and say "{why}"', "stop-the-run"
    if verdict == "require_approval":
        return f"if anything looks like {thing}, put {ask_q} to a person and wait", "ask-a-person"
    if verdict == "notify":
        return f"if anything looks like {thing}, put {tell_q} to a person and carry on", "tell-a-person"
    return None


def _governance(
    agent_key: str,
    bundle: Mapping[str, Any],
    files: dict[str, Any],
    agent: dict[str, Any],
    say: Say,
    every: set[str],
    keys: Mapping[str, Any],
    tool_names: Mapping[str, str],
    existing: "set[str] | None" = None,
) -> None:
    """The bindings as P24 governance (Bud spec 035 §5.16, D-53): rules about calls in the
    policy file (`ask-a-person`, `refuse`, `tell-a-person`), rules about what a message or an
    answer carries as interceptor sentences, a preset (or a policy with no rule PACT can say)
    as a policy the runtime keeps. What PACT can't say is a `not_carried` line."""
    names = dict(tool_names)
    policies: list[str] = [str(p) for p in as_list(agent.get("policy"))]
    interceptors: list[str] = [str(i) for i in as_list(agent.get("interceptors"))]
    policy_settings: dict[str, Any] = {}
    for binding in bundle.get("bindings") or []:
        name = str(binding.get("policy_name") or "policy")
        mapped = (keys.get("governance") or {}).get(str(binding.get("policy_id"))) or {}
        pkey = str(mapped.get("key") or _kebab(name))
        entity = f"policies/{pkey}.yaml"
        shared = name in every
        config = binding.get("config") or {}
        rules = [r for r in ((config.get("policy") or {}).get("rules")) or [] if isinstance(r, Mapping)]
        ask_q, tell_q = f"{pkey}-approval", f"{pkey}-review"
        asks: list[dict[str, Any]] = []
        refuse: list[dict[str, Any]] = []
        tell: list[dict[str, Any]] = []
        content: dict[str, dict[str, Any]] = {}
        lost: list[str] = []
        unmapped: list[str] = []
        waits_on = []
        for rule in rules:
            label = str(rule.get("name") or rule.get("verdict") or "rule")
            if rule.get("enabled") is False:
                say("not_carried", "governance-rule-off", f"{name}: {label}", "It is switched off in Bud.",
                    entity=entity)
                continue
            verdict = str(rule.get("verdict") or "")
            if verdict == "allow":
                lost.append(f"{label} (Allow)")
                continue
            ap = rule.get("approval_policy") or {}
            extras = [k for k in _APPROVAL_EXTRAS if ap.get(k)]
            if ap.get("on_expiry") == "safe_default":
                extras.append("safe default when nobody answers")
            if rule.get("require_ack"):
                extras.append("acknowledgement")
            if extras:
                say("not_carried", "approval-extras", f"{name}: {label}'s {', '.join(extras)}",
                    "PACT asks one question with one deadline; tiers, roles and safe defaults stay in Bud.",
                    entity=entity)
            applies = _applies_when(rule, say, name)
            hooks = [str(g) for g in as_list(rule.get("guard_types"))] or ["pre_tool"]
            for g in hooks:
                if g not in HOOK_MOMENTS:
                    lost.append(f"{label} ({g.replace('_', ' ')})")
            because = str(rule.get("guidance") or label)
            for check in rule.get("checks") or []:
                kind = check.get("kind")
                if kind == "action":
                    for pattern in as_list(check.get("patterns")):
                        tool = names.get(str(pattern))
                        if tool is None:
                            unmapped.append(str(pattern))
                            continue
                        for hook in hooks:
                            if hook not in ("pre_tool", "post_tool"):
                                continue
                            entry: dict[str, Any] = {"when": [{"tool": tool}], "because": because}
                            if hook == "post_tool":
                                entry["about"] = "what-it-answered"
                            if applies:
                                entry["applies-when"] = applies
                            if verdict == "require_approval":
                                asks.append({**entry, "question": ask_q})
                                waits_on.append(rule)
                            elif verdict == "deny":
                                refuse.append(entry)
                            elif verdict == "notify":
                                tell.append({**entry, "question": tell_q})
                            elif f"{label} ({verdict})" not in lost:
                                lost.append(f"{label} ({verdict})")
                elif kind == "detector":
                    thing = _thing(check, files)
                    if thing is None:
                        lost.append(f"{label} (a detector with no name)")
                        continue
                    for hook in hooks:
                        moment = HOOK_MOMENTS.get(hook)
                        said = _content_sentence(verdict, thing, moment, because, ask_q, tell_q) if moment else None
                        if said is None:
                            continue
                        sentence, power = said
                        if power == "ask-a-person":
                            waits_on.append(rule)
                        group = "hiding" if power == "hide-values" else moment.replace(".", "-")
                        cond = json.dumps(applies, sort_keys=True)
                        slot = content.setdefault(
                            f"{group}|{cond}", {"when": [], "may": [], "rules": [], "applies-when": applies}
                        )
                        for field, value in (("when", moment), ("may", power), ("rules", sentence)):
                            if value not in slot[field]:
                                slot[field].append(value)
                elif f"{label} ({kind})" not in lost:
                    lost.append(f"{label} ({kind})")
        if (config.get("conflict_strategy") or "deny_overrides") != "deny_overrides" or any(
            r.get("priority") for r in rules
        ):
            lost.append("rule order")
        if config.get("domain_context_schema"):
            lost.append("its domain facts")
        if lost:
            say("not_carried", "governance-rules", f"{name}: {', '.join(lost)}",
                "PACT has no words for these; Bud keeps them.", entity=entity)
        if unmapped:
            say("left_out", "approval-tool-not-exported", f"{name}: rules about {', '.join(sorted(set(unmapped)))}",
                "No agent in this export has these tools.", entity=entity)

        written: list[tuple[str, str]] = []
        description = str(binding["description"]) if binding.get("description") else None
        if asks or refuse or tell:
            policy: dict[str, Any] = {}
            if description:
                policy["description"] = description
            for field, value in (("ask-a-person", asks), ("refuse", refuse), ("tell-a-person", tell)):
                if value:
                    policy[field] = value
            policy["alias"] = name
            if shared:
                policy["applies-to"] = "every-agent"
            _merge_into(files, entity, policy)
            written.append(("policy", pkey))
        many = len(content) > 1
        for slot_key, slot in content.items():
            group = slot_key.split("|", 1)[0]
            if group == "hiding":
                ikey = pkey if not written else f"{pkey}-hiding"
            else:
                ikey = f"{pkey}-{group}"
            if many and slot["applies-when"]:
                ikey = f"{ikey}-{len([w for w in written if w[0] == 'interceptor']) + 1}"
            icp: dict[str, Any] = {
                "description": description or f"Imported from Bud policy {name}.",
                "when": slot["when"],
                "may": slot["may"],
                "rules": slot["rules"],
                "alias": name,
            }
            if slot["applies-when"]:
                icp["applies-when"] = slot["applies-when"]
            if shared:
                icp["applies-to"] = "every-agent"
            _merge_into(files, f"interceptors/{ikey}.yaml", icp)
            written.append(("interceptor", ikey))
        if not written:
            # A preset, or a policy with no rule PACT can say: the runtime keeps it, by name.
            policy = {"description": description or f"{name}, kept by the runtime.", "alias": name,
                      "provided-by": "the-runtime"}
            if binding.get("approver_emails") or (binding.get("escalation_target") or {}):
                policy["asks"] = ask_q
                files.setdefault(f"questions/{ask_q}.yaml", _question(ask_q, binding, rules, True))
            if shared:
                policy["applies-to"] = "every-agent"
            files.setdefault(entity, policy)
            written.append(("policy", pkey))
        if waits_on:
            files.setdefault(f"questions/{ask_q}.yaml", _question(ask_q, binding, waits_on, True))
        if tell or any(tell_q in r for slot in content.values() for r in slot["rules"]):
            files.setdefault(f"questions/{tell_q}.yaml", _question(tell_q, binding, rules, False))
        ps = _policy_settings(binding, say, name)
        for kind, key in written:
            if not shared:
                target = policies if kind == "policy" else interceptors
                if key not in target:
                    target.append(key)
            if ps:
                policy_settings[key] = ps
    if policies:
        agent["policy"] = policies[0] if len(policies) == 1 else policies
    if interceptors:
        agent["interceptors"] = interceptors
    if policy_settings:
        agent["policy-settings"] = {**(agent.get("policy-settings") or {}), **policy_settings}


def _thing_of(text: str) -> "str | None":
    for pattern, thing in PII_THINGS:
        if pattern.search(text):
            return thing
    return None


def _original_native(
    kind: str, cap: "str | None", orig_agent: "Mapping[str, Any] | None", doc: Mapping[str, Any]
) -> "tuple[str, str] | None":
    """The tool (and its resource) the original agent already uses for this native tool, so a
    re-export writes over it instead of adding `<agent>-<capability>` beside it."""
    for key in as_list((orig_agent or {}).get("uses")):
        tool = (doc.get("tools") or {}).get(str(key))
        if not isinstance(tool, Mapping) or not tool.get("connect"):
            continue
        res = (doc.get("resources") or {}).get(str(tool["connect"]))
        if not isinstance(res, Mapping) or res.get("resource-kind") != kind:
            continue
        if cap is None or res.get("capability") == cap:
            return str(key), str(tool["connect"])
    return None


def _native(
    agent_key: str,
    tool: str,
    config: Mapping[str, Any],
    files: dict[str, Any],
    orig_agent: "Mapping[str, Any] | None" = None,
    doc: "Mapping[str, Any] | None" = None,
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
        mb = cfg.get("memory_mb")
        memory = f"{cfg['ram_gb']}GB" if cfg.get("ram_gb") is not None else None
        if memory is None and mb is not None:
            memory = f"{int(mb) // 1024}GB" if int(mb) % 1024 == 0 else f"{int(mb)}MB"
        if cfg.get("cpu") is not None or memory is not None:
            cpus = cfg.get("cpu") if cfg.get("cpu") is not None else CODE_INTERPRETER_DEFAULT["cpu"]
            res["size"] = {"cpus": cpus, "memory": memory or f"{CODE_INTERPRETER_DEFAULT['ram_gb']}GB"}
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
        kind, cap = "sandbox", None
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
        kind = "host-tool"
    else:
        return None
    doc = doc or {}
    found = _original_native(kind, cap, orig_agent, doc)
    if found is None:
        files[f"resources/{name}.yaml"] = res
        files[f"tools/{name}.yaml"] = {"description": res["description"], "connect": name}
        return name
    tkey, rkey = found
    orig_res = (doc.get("resources") or {}).get(rkey) or {}
    orig_tool = (doc.get("tools") or {}).get(tkey) or {}
    files[f"resources/{rkey}.yaml"] = {**res, "description": orig_res.get("description") or res["description"]}
    files[f"tools/{tkey}.yaml"] = {**orig_tool, "connect": rkey}
    return tkey


def _serving(bundle: Mapping[str, Any], cfg: Mapping[str, Any], say: Say) -> dict[str, Any]:
    """Concurrency, auto-scale, the rate limit and Stream as `serving:`; caching has no PACT word."""
    out: dict[str, Any] = {}
    conc = bundle.get("concurrency")
    low, high = (list(conc) + [None, None])[:2] if isinstance(conc, (list, tuple)) else (None, None)
    if _positive(high):
        out["runs-at-once-at-most"] = int(high)
    if _positive(low) and (not _positive(high) or low <= high):
        out["kept-ready-for"] = int(low)
    if bundle.get("auto_scale"):
        out["grows-with-demand"] = "yes"
    if _positive(bundle.get("rate_limit")):
        out["runs-per-minute-at-most"] = int(bundle["rate_limit"])
    if cfg.get("stream") is True:
        out["streams-the-answer"] = "yes"
    if bundle.get("caching"):
        say(
            "not_carried",
            "caching",
            "Caching",
            "PACT has no word for reusing answers; Bud keeps it.",
            field="caching",
            value=True,
        )
    return out


def _range_end(value: Any, slower: str) -> "float | None":
    """A Deploy figure `[low, high]` (or one number) at its slower end: `high` for a wait, `low` for a rate."""
    ends = [v for v in (value if isinstance(value, (list, tuple)) else [value]) if _positive(v)]
    if not ends:
        return None
    return max(ends) if slower == "high" else min(ends)


#: P25's typical figures: the Deploy form field each comes from, and the `serving:` line it is written as.
_TYPICAL = (
    ("avg_context_length", "typical-input"),
    ("avg_sequence_length", "typical-output"),
    ("concurrent_requests", "typical-at-once"),
)


def _sized_for(agent: dict[str, Any], bundle: Mapping[str, Any]) -> None:
    """The deployment's Deploy figures back into the agent: P25's typical call under `serving:`, and the targets
    PACT already has (first reply, words per second, one call's timeout). A line the agent already states wins. A
    typical figure is written as the deployment has it, even above the agent's own ceiling, where PACT warns."""
    dc = (bundle.get("deployment") or {}).get("deploy_config")
    if not isinstance(dc, Mapping):
        return
    serving = dict(agent.get("serving") or {})
    for field, line in _TYPICAL:
        if _positive(dc.get(field)) and line not in serving:
            serving[line] = int(dc[field])
    if serving:
        agent["serving"] = serving
    limits = dict(agent.get("limits") or {})
    ttft = _range_end(dc.get("ttft"), "high")
    if ttft:
        limits.setdefault("first-reply-within", f"{int(ttft)}ms")
    rate = _range_end(dc.get("per_session_tokens_per_sec"), "low")
    if rate:
        limits.setdefault("per-word-under", f"{round(1000 / (rate * WORDS_PER_TOKEN))}ms")
    if limits:
        agent["limits"] = limits
    e2e = _range_end(dc.get("e2e_latency"), "high")
    if e2e:
        agent["settings"] = {"call-times-out-after": f"{int(e2e)}s", **dict(agent.get("settings") or {})}


def _card(cfg: Mapping[str, Any], agent: Mapping[str, Any], bundle: Mapping[str, Any], say: Say) -> dict[str, Any]:
    """The A2A card's skills, provider, documentation and icon as `card:`. The card's own name and
    description are the agent's, so an override that differs is a line."""
    a2a = cfg.get("a2a_card") if isinstance(cfg.get("a2a_card"), Mapping) else {}
    out: dict[str, Any] = {}
    skills: dict[str, Any] = {}
    for skill in a2a.get("skills") or []:
        if not isinstance(skill, Mapping) or not (skill.get("id") or skill.get("name")):
            continue
        name = str(skill.get("name") or skill.get("id"))
        sid = str(skill.get("id") or name.lower().replace(" ", "-"))
        entry: dict[str, Any] = {"name": name}
        if skill.get("description"):
            entry["description"] = str(skill["description"])
        else:
            entry["description"] = name
            say(
                "moved",
                "card-skill-description",
                f"A2A card skill {name}",
                "PACT needs a description for each skill, so its name is written as one.",
            )
        for bud, pact in (("tags", "tags"), ("examples", "examples"), ("input_modes", "takes"), ("output_modes", "gives")):
            if skill.get(bud):
                entry[pact] = [str(x) for x in as_list(skill[bud])]
        skills[sid] = entry
    if skills:
        out["skills"] = skills
    provider = a2a.get("provider") if isinstance(a2a.get("provider"), Mapping) else {}
    if provider.get("organization"):
        out["made-by"] = {"organisation": str(provider["organization"])}
        if provider.get("url"):
            out["made-by"]["website"] = str(provider["url"])
    if a2a.get("documentation_url"):
        out["documentation"] = str(a2a["documentation_url"])
    if a2a.get("icon_url"):
        out["icon"] = str(a2a["icon_url"])
    own_names = {str(agent.get("name") or ""), str(bundle.get("bud_name") or "")}
    if a2a.get("name") and str(a2a["name"]) not in own_names:
        say(
            "not_carried",
            "card-name",
            f"A2A card name ({a2a['name']})",
            "PACT publishes the agent's own name on its card.",
        )
    if a2a.get("description") and str(a2a["description"]) != str(agent.get("description") or ""):
        say(
            "not_carried",
            "card-description",
            "A2A card description",
            "PACT publishes the agent's own description on its card.",
        )
    return out


#: A voice leg's model, the kind of catalogue row it needs, and the voice line that pins it.
_VOICE_LEGS = (("stt", "transcription", "hears-with", "speech-to-text"), ("tts", "speech", "speaks-with", "text-to-speech"))


def _voice_model(dep: Mapping[str, Any], kind: str, files: dict[str, Any], doc: Mapping[str, Any]) -> str:
    """The catalogue id for a speech deployment's model. A pin must name a catalogue row of the right kind
    (`crates/pact-loader/src/voice.rs`), and PACT ships none for speech, so the export writes a minimal one."""
    uri = str(dep.get("model_uri") or dep.get("name"))
    mid = catalogue_id_for(uri, doc)
    known = {**rows_by_name(doc), **{k: v for k, v in (files.get("models/catalog.yaml") or {}).get("models", {}).items()}}
    if mid and str((known.get(mid) or {}).get("kind") or "language").strip() == kind:
        return mid
    mid = _kebab(uri.rsplit("/", 1)[-1])
    _catalogue(files).setdefault(mid, {"kind": kind, "also-known-as": [uri]})
    return mid


def _voice(
    cfg: Mapping[str, Any],
    bundle: Mapping[str, Any],
    files: dict[str, Any],
    doc: Mapping[str, Any],
    answers: Mapping[str, Any],
    say: Say,
) -> "dict[str, Any] | None":
    """An enabled voice block as `voice:`: the speech deployments by name, and every setting PACT has a
    line for; the rest of Bud's block, in Bud's own keys, under `voice.settings`."""
    v = cfg.get("voice")
    if not isinstance(v, Mapping) or not v.get("enabled"):
        return None
    rest = copy.deepcopy({k: val for k, val in v.items() if k != "enabled"})
    out: dict[str, Any] = {"pipeline": "transcribe-think-speak"}
    deps = bundle.get("voice_deployments") or {}
    for leg, kind, line, label in _VOICE_LEGS:
        if isinstance(rest.get(leg), dict):
            rest[leg].pop("endpoint_id", None)
        dep = deps.get(leg) if isinstance(deps.get(leg), Mapping) else {}
        if not (dep.get("model_uri") or dep.get("name")):
            say(
                "not_carried",
                f"voice-{leg}",
                f"Voice: the {label} deployment",
                "Bud couldn't find it, so the workspace leaves the choice to whoever runs it.",
            )
            continue
        pin: dict[str, Any] = {"id": _voice_model(dep, kind, files, doc)}
        if dep.get("name"):
            pin["alias"] = str(dep["name"])
        out[line] = pin

    def take(group: str, key: str) -> Any:
        part = rest.get(group)
        return part.pop(key, None) if isinstance(part, dict) else None

    stt_lang, tts_lang = (rest.get("stt") or {}).get("language"), (rest.get("tts") or {}).get("language")
    if stt_lang and stt_lang == tts_lang and stt_lang != "multi":
        take("stt", "language")
        take("tts", "language")
        out["languages"] = [str(stt_lang)]
    voice_name = take("tts", "voice")
    if voice_name:
        out["speaks-as"] = str(voice_name)
    speed = take("tts", "speed")
    if speed is not None:
        out["speaks-at"] = speed
    greeting = rest.get("greeting") if isinstance(rest.get("greeting"), dict) else {}
    if greeting.get("mode") == "static" and str(greeting.get("text") or "").strip():
        out["opens-with"] = str(greeting.pop("text"))
        greeting.pop("mode")
    elif greeting.get("mode") in (None, "none") and not greeting.get("text"):
        greeting.pop("mode", None)
        greeting.pop("text", None)
    style = rest.pop("instructions", None)
    if str(style or "").strip():
        out["speaking-style"] = str(style)
    spoken = (rest.get("structured_output") or {}).get("speak_field")
    if spoken and _kebab(spoken) in answers:
        take("structured_output", "speak_field")
        out["speaks-field"] = _kebab(spoken)
    silence = take("turn_detection", "silence_ms")
    if _positive(silence):
        out["turn-ends-after"] = f"{int(silence)}ms"
    interrupt = take("interruption", "enabled")
    if isinstance(interrupt, bool):
        out["may-be-interrupted"] = "yes" if interrupt else "no"
    idle = take("idle", "end_after_silence_ms")
    if _positive(idle):
        out["hangs-up-after"] = f"{int(idle)}ms"
    longest = take("limits", "max_session_seconds")
    if _positive(longest):
        out["calls-last-at-most"] = f"{int(longest)}s"
    settings = {k: val for k, val in _without_none(rest).items() if val != {}}
    if settings:
        out["settings"] = settings
    return out


def _without_none(value: Any) -> Any:
    """Bud's block without its unset (`None`) values, however deep."""
    if isinstance(value, dict):
        return {k: _without_none(v) for k, v in value.items() if v is not None}
    return value


#: The top-level model key of a Bud validation, per side.
_TOP_MODELS = {"input": ("Input", "InputSchema", "content"), "output": ("Output", "OutputSchema", "content")}


def _ref_name(prop: Any) -> "str | None":
    if not isinstance(prop, Mapping):
        return None
    ref = prop.get("$ref")
    if ref is None and isinstance(prop.get("items"), Mapping):
        ref = prop["items"].get("$ref")
    return ref.rsplit("/", 1)[-1] if isinstance(ref, str) and ref.startswith("#/$defs/") else None


def _about(
    model: str, field: str, props: Mapping[str, Any], defs: Mapping[str, Any], back: Mapping[str, str], side: str
) -> "str | None":
    """The PACT line a Bud validation rule is about: a line of the side, or `line.part` of a named shape."""
    if field in props and (model in _TOP_MODELS[side] or model not in defs):
        return back.get(field, _kebab(field))
    frontier = [(back.get(n, _kebab(n)), p) for n, p in props.items()]
    seen: set[str] = set()
    while frontier:
        path, prop = frontier.pop(0)
        target = _ref_name(prop)
        if not target or target in seen:
            continue
        seen.add(target)
        parts = (defs.get(target) or {}).get("properties") or {}
        if target == model:
            return f"{path}.{field}" if field in parts else None
        frontier.extend((f"{path}.{p}", sub) for p, sub in parts.items())
    return None


def _validation_rules(
    cfg: Mapping[str, Any], side: str, back: Mapping[str, str], say: Say
) -> list[dict[str, Any]]:
    """The side's validation prompts (budapp hands over the prompts only, never the generated code) as
    judged rules, each `about:` the line it checks."""
    val = cfg.get(f"{side}_validation") or cfg.get(f"{side}_validations")
    if not isinstance(val, Mapping):
        return []
    props, _, defs = _schema_props(cfg.get(f"{side}_schema"), side)
    rules = []
    for model, fields in val.items():
        if not isinstance(fields, Mapping):
            continue
        for field, entry in fields.items():
            prompt = entry.get("prompt") if isinstance(entry, Mapping) else entry
            if not isinstance(prompt, str) or not prompt.strip():
                continue
            about = _about(str(model), str(field), props, defs, back, side)
            if about is None:
                say(
                    "not_carried",
                    "validation-field",
                    f"{side.capitalize()} validation on {field}",
                    f"The {side} schema has no such field for the rule to be about.",
                )
                continue
            rules.append({"judged": prompt, "about": about})
    return rules


def _with_rules(written: Any, rules: list[dict[str, Any]]) -> list[Any]:
    """An original's rule list with the judged rules Bud holds as validation replaced by `rules`. A judged
    rule about a part of a named shape was never Bud's, so it stays."""
    kept = [
        r
        for r in as_list(written)
        if not (isinstance(r, Mapping) and r.get("judged") and r.get("about") and "." not in str(r["about"]))
    ]
    seen = {(r.get("judged"), r.get("about")) for r in kept if isinstance(r, Mapping)}
    return kept + [r for r in rules if (r["judged"], r["about"]) not in seen]


def _event_path(key: Any) -> "str | None":
    """A Bud correlation key (`$.ticket.id`) as `same-conversation-when`'s `event.ticket.id`."""
    text = str(key or "").strip()
    path = text[1:] if text.startswith("$") else text
    path = path.lstrip(".")
    return f"event.{path}" if path else None


def _trigger_port(trig: Mapping[str, Any], pk: str, agent_key: str, say: Say) -> dict[str, Any]:
    events = [str(e) for e in as_list(trig.get("event_types"))]
    named = dict(zip(events, _event_names(events)))
    entry: dict[str, Any] = {
        "description": trig.get("name") or pk,
        "kind": "event",
        "through": trig.get("provider"),
    }
    category = trig.get("category") or _PROVIDER_CATEGORY.get(str(trig.get("provider") or "").lower())
    if category:
        entry["category"] = category
    entry["answers"] = agent_key
    entry["arrives-as"] = [named[e] for e in events]
    path = _event_path(trig.get("grouping_label"))
    if path:
        entry["same-conversation-when"] = [path]
    if trig.get("connection_name"):
        entry["alias"] = trig["connection_name"]
    entity = f"ports/{pk}.yaml"
    ttl = duration_text(trig.get("ttl_seconds"))
    if ttl and path:
        entry["conversation-ends-after"] = ttl
    elif ttl:
        say("not_carried", "port-no-key", f"{entry['description']}: how long a conversation lasts ({ttl})",
            "The trigger has no grouping key for a conversation to end on.", entity=entity)
    join = trig.get("join") if isinstance(trig.get("join"), Mapping) else {}
    wanted = [named.get(str(e), str(e)) for e in as_list(join.get("require_all"))]
    if wanted:
        arrivals = [e for e in wanted if e in entry["arrives-as"]]
        within = duration_text(join.get("timeout_seconds"))
        missing = [e for e in wanted if e not in arrivals]
        if missing:
            say("left_out", "gathers-arrival", f"{entry['description']}: waits for {', '.join(missing)}",
                "The trigger isn't subscribed to them, so they'd never arrive.", entity=entity)
        if path and arrivals and within:
            entry["gathers"] = {
                "arrivals": arrivals,
                "within": within,
                "if-some-never-come": "start-nothing" if join.get("on_timeout") == "cancel" else "start-with-what-came",
            }
        elif arrivals:
            say("not_carried", "port-no-key", f"{entry['description']}: waits for {', '.join(arrivals)}",
                "The trigger has no grouping key, or no timeout, for the arrivals to be gathered by.", entity=entity)
    return entry


def _without_x_bud(value: Any) -> Any:
    """`value` with every `x-bud` key taken out, however deep: the module writes none (D-53)."""
    if isinstance(value, dict):
        return {k: _without_x_bud(v) for k, v in value.items() if k != "x-bud"}
    if isinstance(value, list):
        return [_without_x_bud(v) for v in value]
    return value


#: A port's `category`, by the provider Bud reaches it through: the sort of system PACT names.
_PROVIDER_CATEGORY = {
    "zendesk": "tickets",
    "linear": "tickets",
    "jira": "tickets",
    "github": "webhook",
    "gitlab": "webhook",
    "alertmanager": "monitoring",
    "pagerduty": "monitoring",
    "slack": "chat",
    "teams": "chat",
    "msteams": "chat",
    "discord": "chat",
    "email": "email",
    "gmail": "email",
    "twilio": "phone",
}
#: A name PACT takes as a key as it is: lower-case letters, digits, `-` and `_`.
_KEY = re.compile(r"^[a-z0-9][a-z0-9_-]*$")


def _port_key(base: str, files: Mapping[str, Any]) -> str:
    """`base`, or `base-2`, `base-3`… when a port of that name is already written."""
    key, n = base, 2
    while f"ports/{key}.yaml" in files:
        key, n = f"{base}-{n}", n + 1
    return key


def _event_names(events: list[str]) -> list[str]:
    """Each event as its system names it (`ticket.created`, not Bud's `zen:event-type:ticket.created`); the full id
    stays when two would read the same."""
    short = [e.rsplit(":", 1)[-1] for e in events]
    return [n if short.count(n) == 1 else e for e, n in zip(events, short)]


def _http_tools(
    conn: Mapping[str, Any],
    tkey: str,
    files: dict[str, Any],
    tool_names: dict[str, str],
    shapes: dict[str, Any],
    say: Say,
) -> list[str]:
    """An HTTP API Bud generated tools from, written back as PACT HTTP tools: `url:` and `method:` with each call
    as an action. PACT gives a tool one address, so the calls are grouped by address and kind of call, and a second
    group is its own tool file."""
    groups: dict[tuple[str, str], list[Mapping[str, Any]]] = {}
    for t in conn.get("tools") or []:
        if not t.get("url") or not t.get("method"):
            say(
                "left_out",
                "http-tool-action",
                f"{tkey}: {t.get('name') or 'a call'}",
                "Bud holds no address for this call.",
            )
            continue
        groups.setdefault((str(t["url"]), str(t["method"]).lower()), []).append(t)
    keys: list[str] = []
    for (url, method), calls in groups.items():
        first = calls[0]
        key = tkey if len(groups) == 1 else f"{tkey}-{_kebab(first.get('operation') or first.get('name') or 'call')}"
        address = url
        actions: dict[str, Any] = {}
        for t in calls:
            akey = str(t.get("pact_action") or _kebab(t.get("operation") or t.get("name") or "call"))
            props, _, _ = _schema_props(t.get("input_schema"), "input")
            action: dict[str, Any] = {"description": t.get("title") or t.get("description") or akey}
            takes = _lines(t.get("input_schema"), "input", shapes, {n: n for n in props})
            if takes:
                action["takes"] = takes
            if t.get("reads_only"):
                action["reads-only"] = True
            actions[akey] = action
            tool_names[str(t.get("bud_tool_name") or t.get("name"))] = f"{key}/{akey}"
        files[f"tools/{key}.yaml"] = {
            "description": conn.get("description") or key,
            "url": address,
            "method": method,
            "actions": actions,
        }
        keys.append(key)
    return keys


def _agent_entries(
    bundle: Mapping[str, Any],
    original: Mapping[str, Any],
    files: dict[str, Any],
    shapes: dict[str, Any],
    every: set[str],
    key_of: Mapping[str, str],
    reserved: tuple[str, ...],
    lines: list[dict[str, Any]],
) -> tuple[str, dict[str, Any], bool]:
    keys = bundle.get("keys") or {}
    doc = original.get("document") or {}
    agent_key = str(
        bundle.get("key")
        or key_of.get(str(bundle.get("bud_name")))
        or _kebab(bundle.get("bud_name") or "agent")
    )
    say = _sayer(lines, agent_key, f"agents/{agent_key}.yaml")
    orig_agent = (doc.get("agents") or {}).get(agent_key) if bundle.get("key") else None
    cfg = {k: v for k, v in (bundle.get("prompt_config") or {}).items() if k not in NEVER_EXPORTED}
    agent: dict[str, Any] = {k: v for k, v in (orig_agent or {}).items() if k != "x-bud"}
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
    turns, by_url = _turns_back(cfg, holes_back, say)
    run_inputs_orig = set(((orig_agent or {}).get("run-inputs") or {}).keys())
    said = agent.get("instructions", "") + "".join(t.get("says", "") for t in turns)
    lines_in = _lines(cfg.get("input_schema"), "input", shapes, back)
    if jinja:
        # A template reads a run input as `run_inputs.<name>`, `-` written `_`, in `{{ }}` and `{% %}` alike.
        read = set(re.findall(r"\brun_inputs\.([A-Za-z0-9_]+)", said))
        run_inputs_orig |= {k for k in lines_in if jinja_name(k) in read}
    else:
        run_inputs_orig |= set(re.findall(r"\{\{\s*run[-_]inputs\.([A-Za-z0-9_-]+)", said))
    attached = _attached_run_inputs(by_url, props, names, lines_in, system, cfg, say)
    for turn in turns:
        kept = [
            f"run-inputs.{attached[e[1]][0]}" if isinstance(e, tuple) else e
            for e in turn.pop("attaches", [])
            if not isinstance(e, tuple) or e[1] in attached
        ]
        if kept:
            turn["attaches"] = kept
    turns = [t for t in turns if t.get("says") or t.get("attaches")]
    if turns:
        agent["turns"] = turns
    else:
        agent.pop("turns", None)
    moved = {pact for pact, _ in attached.values()}
    accepts = {k: v for k, v in lines_in.items() if k not in run_inputs_orig and k not in moved}
    run_inputs = {k: v for k, v in lines_in.items() if k in run_inputs_orig and k not in moved}
    run_inputs.update({pact: line for pact, line in attached.values()})
    if "message" in ((orig_agent or {}).get("accepts") or {}) or not accepts:
        accepts = {"message": "text", **accepts}
    media = cfg.get("media_inputs") or {}
    if media.get("image") is not None:
        accepts["images"] = "list of images" + (
            "" if (media["image"] or {}).get("required") else ", optional"
        )
    if media.get("file") is not None:
        accepts["documents"] = "documents" + (
            "" if (media["file"] or {}).get("required") else ", optional"
        )
    agent["accepts"] = accepts
    if run_inputs:
        agent["run-inputs"] = run_inputs
    else:
        agent.pop("run-inputs", None)
    answers = _lines(cfg.get("output_schema"), "output", shapes, {})
    if answers:
        agent["answers-with"] = answers
    else:
        agent.pop("answers-with", None)
    for side, field, back_names in (("output", "checked-by", {}), ("input", "checks-what-it-is-sent", back)):
        rules = _with_rules(agent.get(field), _validation_rules(cfg, side, back_names, say))
        if rules:
            agent[field] = rules
        else:
            agent.pop(field, None)
    llm = cfg.get("llm_retry_limit")
    if llm is not None and (answers or agent.get("checked-by")):
        agent["checks-at-most"] = int(llm) + 1
    else:
        agent.pop("checks-at-most", None)
        if llm is not None:
            say(
                "not_carried",
                "llm-retry-limit",
                f"LLM Retry Limit ({llm})",
                "PACT counts retries only for an answer it checks, and this agent has no output schema or checks.",
                field="llm_retry_limit",
                value=llm,
            )
    if cfg.get("tool_retry_limit") is not None:
        agent["tool-tries-at-most"] = max(1, int(cfg["tool_retry_limit"]) + 1)
    limits = dict(agent.get("limits") or {}) if isinstance(agent.get("limits"), Mapping) else {}
    if cfg.get("allow_multiple_calls") is False:
        limits["steps-at-most"] = 1
        limits["when-it-runs-out"] = limits.get("when-it-runs-out") or "answer-with-what-it-has"
    elif cfg.get("allow_multiple_calls") is True and limits.get("steps-at-most") == 1:
        limits.pop("steps-at-most")
    if limits:
        agent["limits"] = limits
    else:
        agent.pop("limits", None)
    settings = _settings(cfg, say)
    agent["settings"] = {
        **{
            k: v
            for k, v in ((orig_agent or {}).get("settings") or {}).items()
            if k in ("top-k", "service-tier")
        },
        **settings,
    }
    cp_name = (orig_agent or {}).get("context-policy") or f"{agent_key}-context"
    orig_cp = ((doc.get("context-policies") or {}).get(cp_name) or {}) if orig_agent else {}
    policy = _context_policy(cfg, orig_cp if isinstance(orig_cp, Mapping) else {})
    if policy is not None:
        files[f"context-policies/{cp_name}.yaml"] = policy
        agent["context-policy"] = cp_name
    else:
        agent.pop("context-policy", None)
    model = _model(bundle, files, doc)
    if model:
        agent["model"] = model
    _ignored_settings(agent, doc, files, say)
    if not agent["settings"]:
        agent.pop("settings")
    serving = _serving(bundle, cfg, say)
    if serving:
        agent["serving"] = serving
    else:
        agent.pop("serving", None)
    _sized_for(agent, bundle)
    card = _card(cfg, agent, bundle, say)
    if card:
        agent["card"] = card
    else:
        agent.pop("card", None)
    voice = _voice(cfg, bundle, files, doc, answers, say)
    if voice:
        agent["voice"] = voice
    else:
        agent.pop("voice", None)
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
        if conn.get("kind") == "http":
            uses.extend(_http_tools(conn, tkey, files, tool_names, shapes, say))
            continue
        actions: dict[str, Any] = {}
        orig_tool = (doc.get("tools") or {}).get(tkey) if mapped_tool else None
        schemas = False
        for t in conn.get("tools") or []:
            name = str(t.get("name") or "call")
            akey = str(t.get("pact_action") or (name if _KEY.match(name) else _kebab(name)))
            base = dict(((orig_tool or {}).get("actions") or {}).get(akey) or {})
            base.setdefault("description", t.get("description") or akey)
            if not t.get("pact_action") and akey != name:
                base["calls"] = name
            props, _, _ = _schema_props(t.get("input_schema"), "input")
            if t.get("input_schema"):
                schemas = True
                takes = _lines(t.get("input_schema"), "input", shapes, {n: n for n in props})
                if takes:
                    base.setdefault("takes", takes)
            if t.get("reads_only"):
                base.setdefault("reads-only", True)
            actions[akey] = base
            tool_names[str(t.get("bud_tool_name") or t.get("name"))] = f"{tkey}/{akey}"
        rkey = str((orig_tool or {}).get("connect") or slug)
        tool = {
            **{k: v for k, v in (orig_tool or {}).items() if k not in ("actions",)},
            "description": conn.get("description")
            or (orig_tool or {}).get("description")
            or f"Tools from the {conn.get('name') or slug} server.",
            "connect": rkey,
            "actions": actions,
        }
        if not orig_tool and not schemas:
            tool["schemas-from"] = "the-server"
        files[f"tools/{tkey}.yaml"] = tool
        orig_res = (doc.get("resources") or {}).get(rkey) if orig_tool else None
        res = {**(orig_res or {}), "resource-kind": "mcp-server"}
        description = conn.get("description") or (orig_res or {}).get("description")
        if description:
            res["description"] = description
        res["alias"] = slug
        if not orig_res:
            res["endpoint"] = normalise_url(conn.get("url")) or f"host/{slug}"
        res.pop("auth", None)
        files[f"resources/{rkey}.yaml"] = res
        uses.append(tkey)
    for tool_name, config in (bundle.get("native_tools") or {}).items():
        if tool_name == "atlas_knowledge":
            if not any(u in (doc.get("knowledge") or {}) for u in uses):
                passages = (config or {}).get("max_passages")
                say(
                    "not_carried",
                    "knowledge-tool",
                    f"Knowledge tool (Max Passages {passages})" if passages is not None else "Knowledge tool",
                    "PACT keeps knowledge only as a set with documents, and Bud can't read the Atlas files back.",
                )
            continue
        name = _native(agent_key, str(tool_name), config or {}, files, orig_agent, doc)
        if name:
            uses.append(name)
            tool_names.setdefault(str(tool_name), name)
    for skill in bundle.get("skills") or []:
        skey = str(skill.get("pact_key") or skill.get("name"))
        data, moved = _skill_bytes(skill)
        if "SKILL.md" not in data and skey not in (doc.get("skills") or {}):
            say(
                "left_out",
                "skill-unreadable",
                f"Skill {skill.get('name')}",
                "Bud couldn't read its files.",
                entity=f"skills/{skey}",
            )
            continue
        for rel, b in data.items():
            files[f"skills/{skey}/{rel}"] = b
        if moved:
            say(
                "moved",
                "skill-frontmatter",
                f"Skill {skill.get('name')}: {', '.join(moved)}",
                "Moved under metadata in SKILL.md, because PACT's skill has no such field.",
                entity=f"skills/{skey}",
            )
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
        res = {
            "resource-kind": "a2a-agent",
            "description": ext.get("description") or rk,
        }
        if ext.get("name"):
            res["alias"] = str(ext["name"])
        address = normalise_url(ext.get("url"))
        if address:
            res["endpoint"] = address
        else:
            res["endpoint"] = f"host/{rk}"
            say(
                "left_out",
                "a2a-no-address",
                f"{ext.get('name') or rk}'s address",
                f"Bud has no web address for this remote agent, so the workspace names it host/{rk} "
                "for whoever runs it to supply.",
                entity=f"resources/{rk}.yaml",
            )
        files[f"resources/{rk}.yaml"] = res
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
    _governance(agent_key, bundle, files, agent, say, every, keys, tool_names, existing)
    for port in bundle.get("channels") or []:
        provider = str(port.get("provider") or "slack")
        pk = str(port.get("pact_key") or _port_key(f"{agent_key}-{_kebab(provider)}", files))
        entry = {
            "description": port.get("description")
            or f"Talk to {agent['name']} on {provider}.",
            "kind": "conversation",
            "through": provider,
        }
        if _PROVIDER_CATEGORY.get(provider.lower()):
            entry["category"] = _PROVIDER_CATEGORY[provider.lower()]
        entry["answers"] = agent_key
        if port.get("reached_in"):
            entry["reached-in"] = port["reached_in"]
        files[f"ports/{pk}.yaml"] = entry
    triggers = sorted(
        bundle.get("triggers") or [],
        key=lambda t: (str(t.get("provider") or ""), str(t.get("name") or "")),
    )
    for trig in triggers:
        pk = str(
            trig.get("pact_key")
            or _port_key(f"{agent_key}-{_kebab(trig.get('provider') or 'trigger')}", files)
        )
        files[f"ports/{pk}.yaml"] = _trigger_port(trig, pk, agent_key, say)
    return agent_key, agent, jinja


def entries(
    bundles: list[Mapping[str, Any]],
    original: "Mapping[str, Any] | None" = None,
    *,
    reserved: tuple[str, ...] = (),
    workspace: "Mapping[str, Any] | None" = None,
) -> dict[str, Any]:
    """The PACT entries for a Bud team, as one envelope whose payload is
    `{files: {path: mapping | bytes}, remove: [{kind, key}], workspace: {field: value}, agents,
    not_carried: [{agent, entity, kind, row, what, why[, field, value]}]}`.

    A mapping is written as YAML. `original` is `{document, keys}` from the imported
    source, or `None`; `workspace` gives a fresh tree's `name`, `workspace-id` and
    `description`. `not_carried` holds what the export moved (`moved`), left out (`left_out`)
    or has no PACT word for (`not_carried`), each by the PACT agent key and the tree path of the
    entity it is about; a builder setting adds its `field` and `value`."""
    original = original or {}
    doc = original.get("document") or {}
    files: dict[str, Any] = {}
    shapes: dict[str, Any] = {}
    lines: list[dict[str, Any]] = []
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
            bundle, original, files, shapes, every, key_of, reserved, lines
        )
        files[f"agents/{key}.yaml"] = agent
        agent_keys.append(key)
        jinja_any = jinja_any or jinja
    files = {p: _without_x_bud(c) if isinstance(c, dict) else c for p, c in files.items()}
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
            "not_carried": lines,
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
