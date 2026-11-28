"""How an agent runs, as the builder's Settings fields (Bud spec 035 FRD §5.11).

The values come out under the builder's own field names (`llm_retry_limit`, `reasoning`,
`compact_at`, …). Clamping to the builder's ranges and filling its defaults is the host's:
those ranges are the builder's code, and the host pins its own copy of them.
"""

from __future__ import annotations

import re
from collections.abc import Mapping
from typing import Any

from ._common import note, x_bud

_GROUP = "Settings"

#: `settings.<pact key>` → the builder field, for values that pass as they are.
_DIRECT = {
    "max-tokens": "max_tokens",
    "temperature": "temperature",
    "top-p": "top_p",
    "seed": "seed",
    "presence-penalty": "presence_penalty",
    "frequency-penalty": "frequency_penalty",
    "stop-sequences": "stop_sequences",
    "parallel-tool-calls": "parallel_tool_calls",
}

#: Which builder section each field is in, so Settings opens on the first one the workspace sets.
SECTION_OF = {
    "llm_retry_limit": "retries",
    "tool_retry_limit": "retries",
    "allow_multiple_calls": "tools",
    "parallel_tool_calls": "tools",
    "compaction": "compaction",
    "compact_at": "compaction",
    "fold_style": "compaction",
    "stream": "response",
    "max_tokens": "response",
    "reasoning": "response",
    "reasoning_effort": "response",
    "reasoning_budget_tokens": "response",
    "temperature": "sampling",
    "top_p": "sampling",
    "seed": "sampling",
    "frequency_penalty": "penalties",
    "presence_penalty": "penalties",
    "stop_sequences": "advanced",
    "timeout": "advanced",
    "max_completion_tokens": "advanced",
    "logprobs": "advanced",
}
SECTION_ORDER = (
    "retries",
    "tools",
    "compaction",
    "response",
    "sampling",
    "penalties",
    "advanced",
)

_THINKING = {"low": "low", "medium": "medium", "high": "high"}


def _percent(value: Any) -> "float | None":
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return float(value) * 100 if 0 < float(value) <= 1 else float(value)
    m = re.match(r"^\s*(\d+(?:\.\d+)?)\s*%?\s*$", str(value or ""))
    return float(m.group(1)) if m else None


def settings_draft(
    document: Mapping[str, Any], key: str, agent: Mapping[str, Any]
) -> dict[str, Any]:
    """`{values, from_workspace, tool_choice, notes}` for one agent.

    `values` holds only what the workspace decides, plus `compaction`, which is always
    written: with no context policy Bud must say `off`, because leaving it out compacts."""
    notes: list[dict[str, Any]] = []
    values: dict[str, Any] = {}
    settings = agent.get("settings") or {}
    for pact, field in _DIRECT.items():
        if pact in settings:
            values[field] = settings[pact]
    if "seed" in settings and settings.get("seed") == 0:
        notes.append(
            note("seed-zero", _GROUP, "Bud reads seed 0 as random.", agent=key)
        )
    thinking = settings.get("thinking")
    reasoning_level = (agent.get("needs") or {}).get("reasoning")
    if thinking is not None:
        t = str(thinking).strip().lower()
        if t == "none":
            values["reasoning"] = False
        elif t in _THINKING:
            values["reasoning"] = True
            values["reasoning_effort"] = _THINKING[t]
    elif str(reasoning_level or "").lower() in ("careful", "deep"):
        values["reasoning"] = True
        values["reasoning_effort"] = "auto"
        notes.append(
            note(
                "reasoning-from-needs",
                _GROUP,
                f"The workspace asks for {reasoning_level} reasoning, so Reasoning is on, effort Auto.",
                agent=key,
                level=str(reasoning_level),
            )
        )
    if "checks-at-most" in agent:
        try:
            values["llm_retry_limit"] = int(agent["checks-at-most"]) - 1
        except (TypeError, ValueError):
            pass
    policy_name = agent.get("context-policy")
    policy = (
        (document.get("context-policies") or {}).get(policy_name)
        if policy_name
        else None
    )
    if policy_name:
        values["compaction"] = True
        pct = (
            _percent((policy or {}).get("when-full"))
            if isinstance(policy, Mapping)
            else None
        )
        values["compact_at"] = {
            "unit": "percent",
            "value": pct if pct is not None else 80,
        }
        values["fold_style"] = "briefing"
    else:
        values["compaction"] = False
    tool_choice = settings.get("tool-choice")
    if tool_choice is not None:
        notes.append(
            note(
                "tool-choice",
                _GROUP,
                f"tool-choice {tool_choice} is kept in the config; the builder doesn't show it.",
                agent=key,
                value=tool_choice,
            )
        )
    for field, value in (x_bud(agent).get("settings") or {}).items():
        if field in SECTION_OF:
            values[field] = value
    from_workspace = [
        s
        for s in SECTION_ORDER
        if any(
            SECTION_OF.get(f) == s
            for f in values
            if not (f == "compaction" and not policy_name)
        )
    ]
    return {
        "values": values,
        "from_workspace": from_workspace,
        "tool_choice": tool_choice,
        "notes": notes,
    }
