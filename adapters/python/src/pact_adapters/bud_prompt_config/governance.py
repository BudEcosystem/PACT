"""The rule files that cover an agent, each as a Bud `GovernanceConfig` draft written with
PACT tool and action names, and the binding fields from P21 `policy-settings`
(Bud spec 035 FRD §5.12). The host swaps in its own tool names and detector refs."""

from __future__ import annotations

import json
import re
from collections.abc import Mapping
from typing import Any

from ._common import as_list, note, said_yes, seconds
from .tools import HOST_TOOLS, is_native, resources

_GROUP = "Governance"

MOMENT_HOOKS = {
    "step.message.before": "pre_request",
    "step.tool.before": "pre_tool",
    "step.tool.after": "post_tool",
    "step.tool.completed": "post_tool",
    "step.message.after": "post_request",
    "turn.message.after": "after_agent",
}
ALL_VALUE_HOOKS = ["pre_request", "pre_tool", "post_tool", "post_request"]
INVOKER_WORDS = ("the-requester", "whoever-is-running-this")

#: The things a hiding sentence may name, and Bud's PII detector entity for each.
PII_THINGS = (
    (re.compile(r"card\s*number|credit\s*card|\bpan\b", re.I), "card_number"),
    (re.compile(r"bank\s*account|\biban\b", re.I), "bank_account"),
    (re.compile(r"e-?mail", re.I), "email_address"),
    (re.compile(r"phone", re.I), "phone_number"),
    (re.compile(r"social\s*security|\bssn\b", re.I), "social_security_number"),
)

CALLERS = {"end-users": "end_user", "agents": "a2a", "events": "trigger"}
MODES = {"enforce": "enforce", "observe": "observe", "off": "off"}


def _things(sentences: Any) -> list[str]:
    found: list[str] = []
    for sentence in as_list(sentences):
        for pattern, thing in PII_THINGS:
            if pattern.search(str(sentence)) and thing not in found:
                found.append(thing)
    return found


def _detector_checks(things: list[str]) -> list[dict[str, Any]]:
    """A detector check per thing. `ref` is the host's: the draft names the entity."""
    return [{"kind": "detector", "ref": None, "pii_entity": t} for t in things]


def _recipients(asked_of: Any, document: Mapping[str, Any]) -> dict[str, Any]:
    teams = (
        set((document.get("teams") or {}).keys())
        if isinstance(document.get("teams"), Mapping)
        else set()
    )
    out: dict[str, Any] = {
        "invoker": False,
        "names": [],
        "teams": [],
        "channels": [],
        "bindings": [],
    }
    for who in as_list(asked_of):
        w = str(who).strip()
        if w in INVOKER_WORDS:
            out["invoker"] = True
        elif w.startswith("#"):
            out["channels"].append(w)
        elif w in teams:
            out["teams"].append(w)
        elif "." in w and "@" not in w:
            out["bindings"].append(w)
        else:
            out["names"].append(w)
    return out


def _merge_questions(
    names: list[str],
    document: Mapping[str, Any],
    file: str,
    agent: str,
    notes: list[dict[str, Any]],
) -> dict[str, Any]:
    questions = document.get("questions") or {}
    recipients = {
        "invoker": False,
        "names": [],
        "teams": [],
        "channels": [],
        "bindings": [],
    }
    within: "int | None" = None
    no_answer: list[str] = []
    quorum = {"mode": "anyone", "n": 1}
    rank = {"anyone": 0, "enough-of-them": 1, "everyone": 2}
    for qname in names:
        q = questions.get(qname)
        if not isinstance(q, Mapping):
            continue
        r = _recipients(q.get("asked-of"), document)
        recipients["invoker"] = recipients["invoker"] or r["invoker"]
        for k in ("names", "teams", "channels", "bindings"):
            recipients[k] += [x for x in r[k] if x not in recipients[k]]
        w = seconds(q.get("answer-within"))
        if w is not None:
            within = w if within is None else min(within, w)
        if q.get("if-nobody-answers"):
            no_answer.append(str(q["if-nobody-answers"]))
        mode = str(q.get("answered-by") or "anyone")
        n = 1
        if mode == "enough-of-them":
            try:
                n = int(q.get("enough-is") or 1)
            except (TypeError, ValueError):
                n = 1
        elif mode == "everyone":
            n = 0  # the host counts the approvers
        cand = {"mode": mode if mode in rank else "anyone", "n": n}
        if rank[cand["mode"]] > rank[quorum["mode"]] or (
            cand["mode"] == quorum["mode"] and cand["n"] > quorum["n"]
        ):
            quorum = cand
    if "stop-and-say-so" in no_answer:
        notes.append(
            note(
                "stop-and-say-so",
                _GROUP,
                "When nobody answers, the call is denied; the run isn't stopped.",
                agent=agent,
                file=file,
            )
        )
    return {
        "recipients": recipients,
        "answer_within": within,
        "if_nobody_answers": "deny" if no_answer else None,
        "if_nobody_answers_written": no_answer,
        "quorum": quorum,
    }


def _approval_rule(
    name: str, actions: list[str], merged: Mapping[str, Any]
) -> dict[str, Any]:
    rule: dict[str, Any] = {
        "name": name,
        "enabled": True,
        "verdict": "require_approval",
        "guard_types": ["pre_tool"],
        "checks": [{"kind": "action", "patterns": [a]} for a in actions],
        "priority": 0,
        "min_approvals": max(1, int(merged["quorum"]["n"] or 1)),
    }
    policy: dict[str, Any] = {"on_expiry": "deny"}
    within = merged.get("answer_within")
    if within is not None and 60 <= within <= 30 * 86400:
        policy["ttl_secs"] = within
    rule["approval_policy"] = policy
    return rule


def _config(rules: list[dict[str, Any]]) -> dict[str, Any]:
    return {
        "conflict_strategy": "deny_overrides",
        "policy": {"version": "1.0", "rules": rules},
    }


def _conditions(applies_when: Any) -> list[dict[str, Any]]:
    """P24 `applies-when:` as a Bud rule's `conditions`, each fact `bud.`-prefixed."""
    out = []
    for w in as_list(applies_when):
        if not isinstance(w, Mapping) or not w.get("fact"):
            continue
        fact = str(w["fact"])
        clause: dict[str, Any] = {"key": fact if fact.startswith("bud.") else f"bud.{fact}", "op": w.get("op")}
        if "value" in w:
            clause["value"] = w["value"]
        out.append(clause)
    return out


#: A policy's rule lists, and the Bud verdict each holds (P24 adds `refuse` and `tell-a-person`).
_RULE_LISTS = (("ask-a-person", "require_approval", "ask"), ("refuse", "deny", "refuse"), ("tell-a-person", "notify", "tell"))


def _slug(text: str) -> str:
    return re.sub(r"[^0-9a-z]+", "-", text.lower()).strip("-")


def _bud_tool(tool: str, document: Mapping[str, Any]) -> str:
    """A rule's tool as Bud guards it: a whole host tool by its native name (`web` → `web_search`, P24),
    any other tool as written."""
    entry = (document.get("tools") or {}).get(tool)
    if "/" in tool or not isinstance(entry, Mapping) or not is_native(document, entry):
        return tool
    cap = str((resources(document).get(str(entry.get("connect"))) or {}).get("capability") or "")
    return HOST_TOOLS.get(cap, tool)


def _policy_source(
    name: str,
    policy: Mapping[str, Any],
    document: Mapping[str, Any],
    agent: str,
    notes: list[dict[str, Any]],
) -> "dict[str, Any] | None":
    if policy.get("provided-by") == "the-runtime":
        # Kept by the runtime under its alias: no rules here; the host finds it by name (P24).
        merged = _merge_questions([str(policy["asks"])] if policy.get("asks") else [], document, name, agent, notes)
        return {
            "file": f"policies/{name}",
            "key": name,
            "kind": "policy",
            "rules": [],
            "config": _config([]),
            "every_agent": policy.get("applies-to") == "every-agent",
            "alias": policy.get("alias"),
            "provided_by": "the-runtime",
            "description": policy.get("description"),
            **merged,
        }
    groups: dict[tuple[str, str, str, str, str], dict[str, Any]] = {}
    for field, verdict, word in _RULE_LISTS:
        for rule in as_list(policy.get(field)):
            if not isinstance(rule, Mapping):
                continue
            about = str(rule.get("about") or "the-call")
            conds = _conditions(rule.get("applies-when"))
            for when in as_list(rule.get("when")):
                tool = when.get("tool") if isinstance(when, Mapping) else None
                if not tool:
                    continue
                tool = _bud_tool(str(tool), document)
                g = groups.setdefault(
                    (word, verdict, str(tool), about, json.dumps(conds, sort_keys=True)),
                    {"questions": [], "because": rule.get("because"), "conditions": conds},
                )
                if rule.get("question") and rule["question"] not in g["questions"]:
                    g["questions"].append(str(rule["question"]))
    if not groups:
        return None
    questions = sorted({q for (_, verdict, _, _, _), g in groups.items() if verdict == "require_approval"
                        for q in g["questions"]})
    merged = _merge_questions(questions, document, name, agent, notes)
    rules = []
    seen: dict[str, int] = {}
    for (word, verdict, tool, about, _), g in groups.items():
        rname = f"{word}-{_slug(tool)}" + ("-answer" if about == "what-it-answered" else "")
        seen[rname] = seen.get(rname, 0) + 1
        if seen[rname] > 1:
            rname = f"{rname}-{seen[rname]}"
        if verdict == "require_approval":
            rule = _approval_rule(rname, [tool], merged)
        else:
            rule = {
                "name": rname,
                "enabled": True,
                "verdict": verdict,
                "guard_types": ["pre_tool"],
                "checks": [{"kind": "action", "patterns": [tool]}],
                "priority": 0,
            }
        if g.get("because"):
            rule["guidance"] = str(g["because"])
        if about == "what-it-answered":
            rule["guard_types"] = ["post_tool"]
        if g["conditions"]:
            rule["conditions"] = g["conditions"]
        rules.append(rule)
    return {
        "file": f"policies/{name}",
        "key": name,
        "kind": "policy",
        "rules": rules,
        "config": _config(rules),
        "every_agent": policy.get("applies-to") == "every-agent",
        "alias": policy.get("alias"),
        "description": policy.get("description"),
        **merged,
    }


#: A rule that counts calls or turns, PACT's "more than 1 time in one run": Bud has no counter to hold it.
COUNTING = re.compile(r"\b(?:more than|at most|over)\s+\d+\s+times?\b|\b\d+\s+times?\b", re.I)


def _interceptor_loss(name: str, icp: Mapping[str, Any]) -> dict[str, Any]:
    """An interceptor Bud can't hold (anything but hiding values), as its FRD §8.1 Can't convert line."""
    rules = " ".join(str(r) for r in as_list(icp.get("rules")))
    if COUNTING.search(rules):
        return note("Count-based stop", "Governance", "Count-based stop", kind="cant_convert", field="interceptor.rules",
                    interceptor=name)
    return note("Other interceptor actions", "Governance", "Other interceptor actions", kind="cant_convert",
                field="interceptor.may", interceptor=name)


#: P24's content sentences: the thing, then what the rule does about it.
_CONTENT = (
    (re.compile(r'^if anything looks like (?P<thing>.+?), stop and say "(?P<why>.*)"$'), "deny"),
    (re.compile(r'^if anything looks like (?P<thing>.+?), refuse the call and tell the model "(?P<why>.*)"$'), "deny"),
    (re.compile(r"^if anything looks like (?P<thing>.+?), put (?P<q>\S+) to a person and wait$"), "require_approval"),
    (re.compile(r"^if anything looks like (?P<thing>.+?), put (?P<q>\S+) to a person and carry on$"), "notify"),
)


def _content_check(thing: str, document: Mapping[str, Any]) -> "dict[str, Any] | None":
    """A sentence's thing as a Bud detector check: a PII entity, or a detector the runtime keeps
    named by its alias (P24). A detector written out as patterns has no Bud form."""
    found = _things([thing])
    if found:
        return {"kind": "detector", "ref": None, "pii_entity": found[0]}
    det = (document.get("detectors") or {}).get(thing.strip())
    if isinstance(det, Mapping) and det.get("provided-by") == "the-runtime" and det.get("alias"):
        return {"kind": "detector", "ref": None, "detector_alias": str(det["alias"])}
    return None


def _interceptor_source(
    name: str, icp: Mapping[str, Any], document: "Mapping[str, Any] | None" = None, agent: str = "",
    notes: "list[dict[str, Any]] | None" = None,
) -> "dict[str, Any] | None":
    document = document or {}
    may = [str(m) for m in as_list(icp.get("may"))]
    hooks = []
    for moment in as_list(icp.get("when")):
        hook = MOMENT_HOOKS.get(str(moment))
        if hook and hook not in hooks:
            hooks.append(hook)
    if not hooks:
        return None
    conds = _conditions(icp.get("applies-when"))
    rules: list[dict[str, Any]] = []
    things = _things(icp.get("rules")) if "hide-values" in may else []
    if things:
        rules.append({"name": f"hide-{name}", "enabled": True, "verdict": "transform", "guard_types": hooks,
                      "checks": _detector_checks(things), "priority": 0})
    questions: list[str] = []
    for sentence in as_list(icp.get("rules")):
        for pattern, verdict in _CONTENT:
            m = pattern.match(str(sentence).strip())
            if not m:
                continue
            check = _content_check(m.group("thing"), document)
            if check is None:
                break
            rule: dict[str, Any] = {"name": f"{verdict.replace('_', '-')}-{name}-{len(rules) + 1}", "enabled": True,
                                    "verdict": verdict, "guard_types": hooks, "checks": [check], "priority": 0}
            if "why" in m.groupdict() and m.group("why"):
                rule["guidance"] = m.group("why")
            if verdict == "require_approval":
                questions.append(m.group("q"))
                rule["approval_policy"] = {"on_expiry": "deny"}
            rules.append(rule)
            break
    if not rules:
        return None
    for rule in rules:
        if conds:
            rule["conditions"] = conds
    merged = (_merge_questions(sorted(set(questions)), document, name, agent, notes if notes is not None else [])
              if questions else {"recipients": None, "answer_within": None, "if_nobody_answers": None, "quorum": None})
    return {
        "file": f"interceptors/{name}",
        "key": name,
        "kind": "interceptor",
        "rules": rules,
        "config": _config(rules),
        "every_agent": icp.get("applies-to") == "every-agent",
        "alias": icp.get("alias"),
        "description": icp.get("description"),
        **merged,
    }


def _redaction_source(red: Mapping[str, Any]) -> "dict[str, Any] | None":
    things = _things(red.get("hide"))
    if not things:
        return None
    rules = [
        {
            "name": "redaction",
            "enabled": True,
            "verdict": "transform",
            "guard_types": list(ALL_VALUE_HOOKS),
            "checks": _detector_checks(things),
            "priority": 0,
        }
    ]
    return {
        "file": "redaction.yaml",
        "key": "redaction",
        "kind": "redaction",
        "rules": rules,
        "config": _config(rules),
        "every_agent": True,
        "alias": red.get("alias"),
        "recipients": None,
        "answer_within": None,
        "if_nobody_answers": None,
        "quorum": None,
    }


def _actions_source(
    key: str,
    agent: Mapping[str, Any],
    document: Mapping[str, Any],
    notes: list[dict[str, Any]],
) -> "dict[str, Any] | None":
    tools = document.get("tools") or {}
    actions = []
    for used in as_list(agent.get("uses")):
        tool = tools.get(str(used))
        if not isinstance(tool, Mapping):
            continue
        for akey, action in (tool.get("actions") or {}).items():
            if isinstance(action, Mapping) and said_yes(action.get("needs-a-person")):
                actions.append(f"{used}/{akey}")
    if not actions:
        return None
    merged = _merge_questions(
        ["is-this-ok"] if "is-this-ok" in (document.get("questions") or {}) else [],
        document,
        f"{key}-needs-a-person",
        key,
        notes,
    )
    if not merged["recipients"]["names"] and not merged["recipients"]["teams"]:
        merged["recipients"]["invoker"] = True
    rules = [
        _approval_rule(
            f"ask-{re.sub(r'[^0-9a-z]+', '-', a.lower()).strip('-')}", [a], merged
        )
        for a in actions
    ]
    return {
        "file": f"agents/{key}#needs-a-person",
        "key": f"{key}-needs-a-person",
        "kind": "actions",
        "rules": rules,
        "config": _config(rules),
        "every_agent": False,
        "alias": None,
        **merged,
    }


def binding_fields(entry: "Mapping[str, Any] | None") -> dict[str, Any]:
    """A P21 `policy-settings` entry as the binding's fields. Facts and operators are the
    host's to check: every `when` clause is passed, and the host drops what it refuses."""
    if not isinstance(entry, Mapping):
        return {}
    out: dict[str, Any] = {}
    mode = MODES.get(str(entry.get("mode") or "").lower())
    if mode:
        out["mode"] = mode
    callers = [
        CALLERS[c]
        for c in (str(x) for x in as_list(entry.get("callers")))
        if c in CALLERS
    ]
    if callers:
        out["applies_to"] = callers
    clauses = []
    for w in as_list(entry.get("when")):
        if not isinstance(w, Mapping) or not w.get("fact"):
            continue
        fact = str(w["fact"])
        clause: dict[str, Any] = {
            "key": fact if fact.startswith("bud.") else f"bud.{fact}",
            "op": w.get("op"),
        }
        if "value" in w:
            clause["value"] = w["value"]
        if "presence" in w:
            clause["presence"] = w["presence"]
        clauses.append(clause)
    if clauses:
        out["applies_when"] = clauses
    if "remember-approval" in entry:
        out["sticky_approval"] = said_yes(entry.get("remember-approval"))
    return out


def governance_sources(
    document: Mapping[str, Any],
    key: str,
    agent: Mapping[str, Any],
    notes: list[dict[str, Any]],
) -> list[dict[str, Any]]:
    """Every rule file covering the agent, with its rules, recipients and binding settings."""
    out: list[dict[str, Any]] = []
    policies = document.get("policies") or {}
    names = [str(p) for p in as_list(agent.get("policy"))]
    names += [
        n
        for n, p in policies.items()
        if isinstance(p, Mapping)
        and p.get("applies-to") == "every-agent"
        and n not in names
    ]
    for name in names:
        src = _policy_source(name, policies.get(name) or {}, document, key, notes)
        if src:
            out.append(src)
    interceptors = document.get("interceptors") or {}
    inames = [str(n) for n in as_list(agent.get("interceptors"))]
    inames += [
        n
        for n, i in interceptors.items()
        if isinstance(i, Mapping)
        and i.get("applies-to") == "every-agent"
        and n not in inames
    ]
    for name in inames:
        icp = interceptors.get(name) or {}
        src = _interceptor_source(name, icp, document, key, notes)
        if src:
            out.append(src)
        elif isinstance(icp, Mapping):
            notes.append(_interceptor_loss(name, icp))
    if isinstance(document.get("redaction"), Mapping):
        src = _redaction_source(document["redaction"])
        if src:
            out.append(src)
    src = _actions_source(key, agent, document, notes)
    if src:
        out.append(src)
    settings = agent.get("policy-settings") or {}
    for src in out:
        entry = settings.get(src["key"]) if isinstance(settings, Mapping) else None
        src["settings"] = dict(entry) if isinstance(entry, Mapping) else None
        src["binding"] = binding_fields(entry)
    return out
