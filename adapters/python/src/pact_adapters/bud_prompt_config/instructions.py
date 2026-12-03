"""An agent's words and shapes as the builder's Instructions: the system prompt, the prompt
messages, and the Input and Output variables (Bud spec 035 FRD §5.10).

The rewrite rules, one way and back:

* `{{run-inputs.<name>}}` becomes `{{ <bud name> }}`: `-` becomes `_`, because a Jinja name
  can't hold a hyphen, and a name the host reserves takes the suffix `_input`;
* `{{remembers.<name>}}` is kept as text, escaped, so it renders as written;
* `\\{{` (the author's own braces) becomes `{{ '{{' }}`, which Jinja renders as `{{`.

A judged rule `about:` one line (P24) is that variable's validation prompt: `checked-by:` on the
Output side, `checks-what-it-is-sent:` on the Input side. Any other rule doesn't come across.

Shapes are read with PACT's own `Shape.parse`, and written in Bud's form: a one-of is a
string with a `pattern`, and a named shape an object under `$defs`.
"""

from __future__ import annotations

import re
from collections.abc import Iterable, Mapping
from typing import Any

from ..holes import REMEMBERS, RUN_INPUTS, _scan
from ..questions import Rejected, Shape
from ._common import agents_of, jinja_name, note

#: What `{{ '{{' }}` renders as: two literal open braces.
LITERAL_OPEN = "{{ '{{' }}"

#: The media shapes, and what Bud's `media_inputs` key each fills.
_MEDIA = {"images": "image", "file": "file", "documents": "file"}
_NO_MEDIA = ("audio", "video")

_GROUP = "Instructions"


def bud_input_name(name: str, reserved: Iterable[str] = ()) -> str:
    """The Bud name of a PACT input: Jinja-safe, with `_input` after a reserved name."""
    jname = jinja_name(name)
    if jname.lower() in {r.lower() for r in reserved}:
        jname += "_input"
    return jname


def rewrite_holes(text: str, names: Mapping[str, str], *, jinja: bool = False) -> str:
    """`text` with PACT's holes written as Jinja. `names` maps each PACT input name to its
    Bud name. In a `template-language: jinja` workspace the text is Jinja already, and only
    `run_inputs.<name>` is renamed."""
    if not text:
        return text or ""
    if jinja:
        return re.sub(
            r"\brun_inputs\.([A-Za-z0-9_-]+)",
            lambda m: names.get(
                m.group(1),
                names.get(m.group(1).replace("_", "-"), jinja_name(m.group(1))),
            ),
            text,
        )
    parts: list[str] = []
    at = 0
    for start, end, name in _scan(text):
        if name is None:
            # `\{{`: the author's own braces.
            parts.append(text[at:start] + LITERAL_OPEN)
            at = end
            continue
        if not name:
            continue
        namespace, _, rest = name.partition(".")
        if namespace == RUN_INPUTS:
            parts.append(
                text[at:start] + "{{ " + names.get(rest, jinja_name(rest)) + " }}"
            )
            at = end
        elif namespace == REMEMBERS:
            parts.append(text[at:start] + LITERAL_OPEN + text[start + 2 : end])
            at = end
    parts.append(text[at:])
    return "".join(parts)


def unrewrite_holes(
    text: str, names: Mapping[str, str], remembers: Iterable[str] = ()
) -> str:
    """The reverse of `rewrite_holes`, for export. `names` maps each Bud name back to its
    PACT input name; `remembers` are the names the original had as `{{remembers.x}}` holes,
    which come back as holes. Any other `{{ '{{' }}` is the author's escape again."""
    if not text:
        return text or ""
    remembered = set(remembers)

    def back(m: re.Match[str]) -> str:
        var = m.group(1)
        pact = names.get(var)
        return "{{run-inputs." + pact + "}}" if pact is not None else m.group(0)

    out = re.sub(r"\{\{\s*([A-Za-z_][A-Za-z0-9_]*)\s*\}\}", back, text)

    def literal(m: re.Match[str]) -> str:
        rest = out[m.end() :]
        hit = re.match(r"remembers\.([A-Za-z0-9_.-]+)\}\}", rest)
        return "{{" if hit and hit.group(1) in remembered else "\\{{"

    return re.sub(re.escape(LITERAL_OPEN), literal, out)


def _defs_name(name: str, taken: set[str]) -> str:
    base = (
        "".join(p[:1].upper() + p[1:] for p in re.split(r"[^0-9A-Za-z]+", name) if p)
        or "Shape"
    )
    if base in ("Input", "Output"):
        base += "Shape"
    out, n = base, 2
    while out in taken:
        out, n = f"{base}{n}", n + 1
    return out


def shape_schema(
    shape: Shape, defs: dict[str, Any], named: dict[str, str]
) -> dict[str, Any]:
    """One PACT shape as Bud's JSON Schema. Named shapes are added to `defs` once and
    referenced; `named` maps each PACT shape name to its `$defs` key."""
    k = shape.kind
    if k == "one-of":
        return {
            "type": "string",
            "pattern": "^(" + "|".join(re.escape(c) for c in shape.choices) + ")$",
        }
    if k == "list":
        return {
            "type": "array",
            "items": shape_schema(shape.of or Shape("text"), defs, named),
        }
    if k == "named":
        key = named.get(shape.name)
        if key is None:
            key = _defs_name(shape.name, set(defs))
            named[shape.name] = key
            defs[key] = {}
            props = {str(p): shape_schema(s, defs, named) for p, s in shape.parts}
            defs[key] = {
                "type": "object",
                "title": key,
                "properties": props,
                "required": [str(p) for p, s in shape.parts if not s.optional],
            }
        return {"$ref": f"#/$defs/{key}"}
    if k == "yes-or-no":
        return {"type": "boolean"}
    if k == "number":
        return {"type": "number"}
    if k == "whole-number":
        return {"type": "integer"}
    if k == "date":
        return {"type": "string", "format": "date"}
    if k == "time":
        return {"type": "string", "format": "time"}
    if k == "date-and-time":
        return {"type": "string", "format": "date-time"}
    if k in ("images", "file", "documents", "audio", "video"):
        return {"type": "array", "items": {"type": "string"}}
    return {"type": "string"}


def _field_schema(
    shape: Shape, workspace_defs: dict[str, Any], named: dict[str, str]
) -> dict[str, Any]:
    """A field's own schema, self-contained: the `$defs` it uses travel with it, so a
    variable can be edited, dropped or reordered on its own. `schema_payload` hoists them."""
    local: dict[str, Any] = {}
    local_named: dict[str, str] = {}
    schema = shape_schema(shape, local, local_named)
    if local:
        schema = {**schema, "$defs": local}
    for k, v in local_named.items():
        named.setdefault(k, v)
    workspace_defs.update(local)
    return schema


def _parse(line: Any, shapes: Mapping[str, Any], zone: "str | None") -> "Shape | None":
    try:
        return Shape.parse(line, shapes, zone)
    except Rejected:
        return None


def _variables(
    lines: Mapping[str, Any],
    names: Mapping[str, str],
    shapes: Mapping[str, Any],
    zone: "str | None",
    agent: str,
    side: str,
    notes: list[dict[str, Any]],
    *,
    media: "dict[str, Any] | None",
    from_run_inputs: Iterable[str] = (),
    validations: "dict[str, str] | None" = None,
    validated: "set[str] | None" = None,
) -> list[dict[str, Any]]:
    out: list[dict[str, Any]] = []
    defs: dict[str, Any] = {}
    named: dict[str, str] = {}
    run_inputs = set(from_run_inputs)
    for field, line in lines.items():
        field = str(field)
        if side == "input" and field == "message":
            continue
        shape = _parse(line, shapes, zone)
        if shape is None:
            notes.append(
                note(
                    "one-way-shape",
                    _GROUP,
                    f"{field}: {line!r} isn't a shape Bud can hold, so it's text.",
                    agent=agent,
                    field=field,
                )
            )
            shape = Shape("text")
        inner = shape.of if shape.kind == "list" and shape.of is not None else shape
        if media is not None and inner.kind in _MEDIA:
            key = _MEDIA[inner.kind]
            media[key] = {
                "required": not shape.optional
                or bool(media.get(key, {}).get("required"))
            }
            continue
        if media is not None and inner.kind in _NO_MEDIA:
            notes.append(
                note(
                    "audio-video-inputs",
                    _GROUP,
                    f"{field} is {inner.kind}, which Bud can't take as input.",
                    kind="cant_convert",
                    agent=agent,
                    field=field,
                )
            )
            continue
        bud = names.get(field, jinja_name(field))
        if bud != field:
            notes.append(
                note(
                    "inputs-renamed",
                    _GROUP,
                    f"Inputs renamed: {field} → {bud}. Callers send the new name.",
                    agent=agent,
                    field=field,
                    new=bud,
                )
            )
        if field in run_inputs:
            notes.append(
                note(
                    "run-inputs",
                    _GROUP,
                    f"Your system sends {field} with every request in PACT; in Bud the caller sends it "
                    "and the model sees it.",
                    agent=agent,
                    field=field,
                )
            )
        if inner.kind == "money":
            notes.append(
                note(
                    "money-fields",
                    _GROUP,
                    f"{bud} is a string such as 120.00 USD.",
                    agent=agent,
                    field=bud,
                )
            )
        if inner.kind == "agent":
            notes.append(
                note(
                    "agent-fields",
                    _GROUP,
                    f"{bud} is the name of an agent; Bud doesn't check that it names one.",
                    agent=agent,
                    field=bud,
                )
            )
        if shape.optional:
            notes.append(
                note(
                    "optional-fields",
                    _GROUP,
                    f"{bud} is optional in PACT; the builder makes it required the next time "
                    f"{side.capitalize()} is saved, unless it has a default.",
                    agent=agent,
                    field=bud,
                )
            )
        prompt = (validations or {}).get(field)
        if prompt is not None and validated is not None:
            validated.add(field)
        out.append(
            {
                "name": bud,
                "description": "",
                "required": not shape.optional,
                "validation": prompt,
                "schema": _field_schema(shape, defs, named),
            }
        )
    return out


def _judged_by_line(rules: Any) -> dict[str, str]:
    """A rule list's judged rules about one line (P24 `about:`), as that line's validation prompt; two
    about the same line are joined."""
    out: dict[str, str] = {}
    for rule in rules if isinstance(rules, list) else []:
        if not isinstance(rule, Mapping) or not rule.get("judged") or not rule.get("about"):
            continue
        line = str(rule["about"]).strip()
        if "." in line:
            continue
        out[line] = f"{out[line]}\n{rule['judged']}" if line in out else str(rule["judged"])
    return out


def _checks_note(agent: Mapping[str, Any], field: str, validated: set[str], key: str) -> "dict[str, Any] | None":
    """The rules of `checked-by:` or `checks-what-it-is-sent:` that aren't a field's validation."""
    rules = agent.get(field)
    left = [
        r
        for r in (rules if isinstance(rules, list) else [])
        if not (
            isinstance(r, Mapping)
            and r.get("judged")
            and str(r.get("about") or "").strip() in validated
        )
    ]
    if not left:
        return None
    return note(
        "checks-not-kept",
        _GROUP,
        f"{field}: {len(left)} rule(s) don't come across. Bud checks one field at a time, by a prompt.",
        kind="cant_convert",
        agent=key,
        field=field,
        count=len(left),
    )


def schema_payload(
    variables: list[Mapping[str, Any]], side: str
) -> "dict[str, Any] | None":
    """The variables as the schema workflow's `{schema, validations}`, in the form the
    builder saves: the fields under `$defs.Input` (or `Output`), wrapped in `content`. Each
    field's own `$defs` are hoisted beside it. `None` when there are no variables."""
    if not variables:
        return None
    key = "Input" if side == "input" else "Output"
    title = f"{key}Schema"
    defs: dict[str, Any] = {}
    props: dict[str, Any] = {}
    required: list[str] = []
    validations: dict[str, str] = {}
    for var in variables:
        name = str(var["name"])
        schema = dict(var.get("schema") or {"type": "string"})
        for dk, dv in (schema.pop("$defs", None) or {}).items():
            defs.setdefault(dk, dv)
        schema.setdefault("title", name)
        if var.get("description"):
            schema["description"] = var["description"]
        props[name] = schema
        if var.get("required", True):
            required.append(name)
        if var.get("validation"):
            validations[name] = str(var["validation"])
    defs[key] = {
        "type": "object",
        "title": title,
        "required": required,
        "properties": props,
    }
    return {
        "schema": {
            "$defs": defs,
            "properties": {"content": {"$ref": f"#/$defs/{key}"}},
            "required": ["content"],
            "title": title,
            "type": "object",
        },
        "validations": {key: validations} if validations else None,
    }


def _messages(
    turns: Any,
    names: Mapping[str, str],
    jinja: bool,
    agent: str,
    notes: list[dict[str, Any]],
) -> tuple[list[dict[str, str]], list[str]]:
    """Turns as the builder's messages, and the system and developer turns that go to the
    end of the system prompt."""
    messages: list[dict[str, str]] = []
    to_system: list[str] = []
    counts: dict[str, int] = {}
    joined: set[str] = set()
    dropped = False
    for turn in turns or []:
        if not isinstance(turn, Mapping):
            continue
        who = str(turn.get("from") or "user")
        if any(k in turn for k in ("attaches", "calls", "with", "answer")):
            dropped = True
        says = rewrite_holes(str(turn.get("says") or ""), names, jinja=jinja)
        if who in ("system", "developer"):
            counts[who] = counts.get(who, 0) + 1
            if says:
                to_system.append(says)
            continue
        if who == "tool":
            dropped = True
            continue
        role = "assistant" if who == "agent" else "user"
        if not says:
            continue
        if messages and messages[-1]["role"] == role:
            messages[-1]["content"] += "\n\n" + says
            joined.add(role)
        else:
            messages.append({"role": role, "content": says})
    for role, n in counts.items():
        notes.append(
            note(
                "system-turns",
                _GROUP,
                f"{n} {role} turns are added to the end of the system prompt. The builder's messages "
                "alternate user and assistant.",
                agent=agent,
                role=role,
                count=n,
            )
        )
    for role in sorted(joined):
        notes.append(
            note(
                "joined-turns",
                _GROUP,
                f"Consecutive {role} turns are joined into one message.",
                agent=agent,
                role=role,
            )
        )
    if dropped:
        notes.append(
            note(
                "few-shot-turns",
                _GROUP,
                "Tool turns and a turn's attaches, calls, with and answer "
                "don't come across.",
                kind="cant_convert",
                agent=agent,
            )
        )
    return messages, to_system


def input_names(
    agent: Mapping[str, Any], reserved: Iterable[str] = ()
) -> dict[str, str]:
    """Every input of the agent (`accepts` other than `message`, and `run-inputs`) by its
    PACT name, with its Bud name."""
    out: dict[str, str] = {}
    for side in ("accepts", "run-inputs"):
        for name in agent.get(side) or {}:
            if side == "accepts" and name == "message":
                continue
            out[str(name)] = bud_input_name(str(name), reserved)
    return out


def instructions_draft(
    document: Mapping[str, Any],
    key: str,
    agent: Mapping[str, Any],
    reserved: Iterable[str] = (),
) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    """`yours.instructions` for one agent, and its notes."""
    notes: list[dict[str, Any]] = []
    shapes = document.get("shapes") or {}
    zone = document.get("time-zone")
    jinja = document.get("template-language") == "jinja"
    names = input_names(agent, reserved)
    system = rewrite_holes(str(agent.get("instructions") or ""), names, jinja=jinja)
    messages, to_system = _messages(agent.get("turns"), names, jinja, key, notes)
    if to_system:
        system = "\n\n".join([s for s in [system] if s] + to_system)
    media: dict[str, Any] = {}
    sent = _judged_by_line(agent.get("checks-what-it-is-sent"))
    checked = _judged_by_line(agent.get("checked-by"))
    sent_used: set[str] = set()
    checked_used: set[str] = set()
    inputs = _variables(
        agent.get("accepts") or {},
        names,
        shapes,
        zone,
        key,
        "input",
        notes,
        media=media,
        validations=sent,
        validated=sent_used,
    )
    inputs += _variables(
        agent.get("run-inputs") or {},
        names,
        shapes,
        zone,
        key,
        "input",
        notes,
        media=media,
        from_run_inputs=(agent.get("run-inputs") or {}).keys(),
        validations=sent,
        validated=sent_used,
    )
    outputs = _variables(
        agent.get("answers-with") or {},
        names,
        shapes,
        zone,
        key,
        "output",
        notes,
        media=None,
        validations=checked,
        validated=checked_used,
    )
    for field, used in (("checked-by", checked_used), ("checks-what-it-is-sent", sent_used)):
        lost = _checks_note(agent, field, used, key)
        if lost:
            notes.append(lost)
    draft = {
        "system_prompt": system,
        "messages": messages,
        "input": {"enabled": bool(inputs), "variables": inputs},
        "output": {"enabled": bool(outputs), "variables": outputs},
        "media_inputs": media or None,
    }
    return draft, notes


def a2a_description(
    document: Mapping[str, Any], agent: Mapping[str, Any], reserved: Iterable[str] = ()
) -> str:
    """The agent's `description` with its holes rewritten, for the A2A card."""
    jinja = document.get("template-language") == "jinja"
    return rewrite_holes(
        str(agent.get("description") or ""), input_names(agent, reserved), jinja=jinja
    )


def card_draft(
    document: Mapping[str, Any], agent: Mapping[str, Any], reserved: Iterable[str] = ()
) -> dict[str, Any]:
    """The A2A card as Bud's `A2ACardConfigData`: the agent's description, and `card:`'s skills (each
    `{id, name, description, tags, examples, input_modes, output_modes}`), provider, documentation and
    icon. With no `card:`, an earlier export's `x-bud.a2a-card` gives them."""
    out: dict[str, Any] = {"description": a2a_description(document, agent, reserved)}
    card = agent.get("card")
    if not isinstance(card, Mapping):
        earlier = agent.get("x-bud") if isinstance(agent.get("x-bud"), Mapping) else {}
        old = earlier.get("a2a-card") if isinstance(earlier.get("a2a-card"), Mapping) else {}
        out.update({k: old[k] for k in ("skills", "provider", "documentation_url", "icon_url") if old.get(k)})
        return out
    skills = []
    for sid, skill in (card.get("skills") or {}).items():
        skill = skill if isinstance(skill, Mapping) else {}
        skills.append(
            {
                "id": str(sid),
                "name": str(skill.get("name") or sid),
                "description": skill.get("description"),
                "tags": [str(x) for x in skill.get("tags") or []],
                "examples": [str(x) for x in skill.get("examples") or []],
                "input_modes": [str(x) for x in skill.get("takes") or []],
                "output_modes": [str(x) for x in skill.get("gives") or []],
            }
        )
    if skills:
        out["skills"] = skills
    made = card.get("made-by")
    if isinstance(made, Mapping) and made.get("organisation"):
        out["provider"] = {"organization": str(made["organisation"])}
        if made.get("website"):
            out["provider"]["url"] = str(made["website"])
    if card.get("documentation"):
        out["documentation_url"] = str(card["documentation"])
    if card.get("icon"):
        out["icon_url"] = str(card["icon"])
    return out


def all_inputs(
    document: Mapping[str, Any], reserved: Iterable[str] = ()
) -> dict[str, dict[str, str]]:
    return {k: input_names(a, reserved) for k, a in agents_of(document).items()}
