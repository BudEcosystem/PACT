"""How an agent runs, as the builder's Settings fields (Bud spec 035 FRD §5.11, P24).

The values come out under the builder's own field names (`llm_retry_limit`, `reasoning`,
`compact_at`, …). Clamping to the builder's ranges and filling its defaults is the host's:
those ranges are the builder's code, and the host pins its own copy of them.
"""

from __future__ import annotations

import re
from collections.abc import Mapping
from typing import Any

from .. import yes_no
from ..resolve import _tokens
from ._common import as_list, duration_seconds, note, said_yes, x_bud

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

#: P24's `thinking:` words as the builder's reasoning effort; `none` is Reasoning off.
_THINKING = {
    "minimal": "minimal",
    "low": "low",
    "medium": "medium",
    "high": "high",
    "very-high": "xhigh",
    "the-model-picks": "auto",
}
#: A context policy's fold step as the builder's summary style.
_FOLD_STYLE = {"quote-older": "extractive"}
_FOLDING = ("summarise-older", "quote-older")


def _percent(value: Any) -> "float | None":
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return float(value) * 100 if 0 < float(value) <= 1 else float(value)
    m = re.match(r"^\s*(\d+(?:\.\d+)?)\s*%?\s*$", str(value or ""))
    return float(m.group(1)) if m else None


def _fold_style(steps: Any) -> "str | None":
    for step in as_list(steps):
        what = step.get("what") if isinstance(step, Mapping) else None
        if what == "summarise-older":
            return "gist" if step.get("folds-into") == "a-summary-each-time" else "briefing"
        if what in _FOLD_STYLE:
            return _FOLD_STYLE[what]
    return None


def settings_draft(
    document: Mapping[str, Any], key: str, agent: Mapping[str, Any]
) -> dict[str, Any]:
    """`{values, from_workspace, tool_choice, notes}` for one agent.

    `values` holds only what the workspace decides, plus `compaction`, which is always
    written: with no context policy Bud must say `off`, because leaving it out compacts.

    Two layers: the PACT fields (P24's among them), then an earlier export's `x-bud.settings`,
    which fills only what they didn't set. A Compact at read from `when-full:` and the default
    summary style count as unset there: that export wrote both beside its own value."""
    notes: list[dict[str, Any]] = []
    values: dict[str, Any] = {}
    soft: set[str] = set()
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
        soft |= {"reasoning", "reasoning_effort"}
        notes.append(
            note(
                "reasoning-from-needs",
                _GROUP,
                f"The workspace asks for {reasoning_level} reasoning, so Reasoning is on, effort Auto.",
                agent=key,
                level=str(reasoning_level),
            )
        )
    budget = _tokens(settings.get("thinking-at-most"))
    if budget is not None:
        values["reasoning_budget_tokens"] = budget
    timeout = duration_seconds(settings.get("call-times-out-after"))
    if timeout is not None:
        values["timeout"] = timeout
    if "logprobs" in settings:
        values["logprobs"] = said_yes(settings.get("logprobs"))
    if "parallel-tool-calls" in settings:
        values["parallel_tool_calls"] = yes_no.said_yes(
            settings.get("parallel-tool-calls")
        )
    for word, field in (
        ("checks-at-most", "llm_retry_limit"),
        ("tool-tries-at-most", "tool_retry_limit"),
    ):
        if word not in agent:
            continue
        try:
            tries = int(agent[word])
        except (TypeError, ValueError):
            continue
        values[field] = tries - 1
        notes.append(
            note(
                "tries-to-retries",
                _GROUP,
                f"{word} {tries} counts every try, the first one included. Bud counts only the "
                f"retries after the first, so that's {tries - 1} "
                f"{'retry' if tries - 1 == 1 else 'retries'}.",
                agent=key,
                field=field,
            )
        )
    limits = agent.get("limits") if isinstance(agent.get("limits"), Mapping) else {}
    if "steps-at-most" in limits:
        if str(limits["steps-at-most"]).strip() == "1":
            values["allow_multiple_calls"] = False
        else:
            notes.append(
                note(
                    "steps-at-most",
                    _GROUP,
                    f"steps-at-most {limits['steps-at-most']} isn't kept: Bud allows one call, or as many as the "
                    "model makes.",
                    kind="cant_convert",
                    agent=key,
                    value=limits["steps-at-most"],
                )
            )
    if limits.get("when-it-runs-out") not in (None, "answer-with-what-it-has"):
        notes.append(
            note(
                "when-it-runs-out",
                _GROUP,
                f"when-it-runs-out {limits['when-it-runs-out']} isn't kept: Bud answers with what it has.",
                kind="cant_convert",
                agent=key,
                value=limits["when-it-runs-out"],
            )
        )
    serving = agent.get("serving") if isinstance(agent.get("serving"), Mapping) else {}
    if "streams-the-answer" in serving:
        values["stream"] = said_yes(serving.get("streams-the-answer"))
    policy_name = agent.get("context-policy")
    policy = (
        (document.get("context-policies") or {}).get(policy_name)
        if policy_name
        else None
    )
    policy = policy if isinstance(policy, Mapping) else {}
    if policy_name:
        values["compaction"] = True
        longer = _tokens(policy.get("when-longer-than"))
        if longer is not None:
            values["compact_at"] = {"unit": "tokens", "value": longer}
        else:
            pct = _percent(policy.get("when-full"))
            values["compact_at"] = {
                "unit": "percent",
                "value": pct if pct is not None else 80,
            }
            soft.add("compact_at")
        style = _fold_style(policy.get("then"))
        values["fold_style"] = style or "briefing"
        if style is None:
            soft.add("fold_style")
        others = sorted(
            {
                str(s.get("what"))
                for s in as_list(policy.get("then"))
                if isinstance(s, Mapping) and s.get("what") and s.get("what") not in _FOLDING
            }
        )
        if others:
            notes.append(
                note(
                    "tidy-steps",
                    _GROUP,
                    f"The context policy's {', '.join(others)} steps aren't kept: Bud compacts by summarising.",
                    kind="cant_convert",
                    agent=key,
                    steps=others,
                )
            )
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
    earlier_settings = x_bud(agent).get("settings") or {}
    for field, value in earlier_settings.items():
        if field in SECTION_OF and (field not in values or field in soft):
            values[field] = value
    completion = earlier_settings.get("max_completion_tokens")
    if (
        isinstance(completion, int)
        and not isinstance(completion, bool)
        and completion > 0
    ):
        most = values.get("max_tokens")
        values["max_tokens"] = (
            min(most, completion) if isinstance(most, int) and most > 0 else completion
        )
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


def serving_draft(agent: Mapping[str, Any]) -> dict[str, Any]:
    """`serving:` as the agent's `{concurrency: [min, max], auto_scale, rate_limit_value}`, each only when
    written; concurrency only with `runs-at-once-at-most:`. Else an earlier export's `x-bud`."""
    serving = agent.get("serving")
    if not isinstance(serving, Mapping):
        earlier = x_bud(agent)
        serving = {
            k: v
            for k, v in (
                ("runs-at-once-at-most", (as_list(earlier.get("concurrency")) + [None, None])[1]),
                ("kept-ready-for", (as_list(earlier.get("concurrency")) + [None])[0]),
                ("grows-with-demand", earlier.get("auto-scale")),
                ("runs-per-minute-at-most", earlier.get("rate-limit")),
            )
            if v is not None
        }
    out: dict[str, Any] = {}
    try:
        if serving.get("runs-at-once-at-most") is not None:
            out["concurrency"] = [int(serving.get("kept-ready-for") or 1), int(serving["runs-at-once-at-most"])]
        if serving.get("grows-with-demand") is not None:
            out["auto_scale"] = said_yes(serving["grows-with-demand"])
        if serving.get("runs-per-minute-at-most") is not None:
            out["rate_limit_value"] = int(serving["runs-per-minute-at-most"])
    except (TypeError, ValueError):
        pass
    return out


#: Bud's voice block, group by group: the keys `voice.settings` may hand back. A group of `None` is a
#: value of its own. Anything else in `voice.settings` is another runtime's word, and a note.
_VOICE_KEYS: dict[str, "frozenset[str] | None"] = {
    "interaction": None,
    "stt": frozenset({"language", "keyterms", "settings"}),
    "tts": frozenset({"voice", "speed", "language", "settings"}),
    "instructions": None,
    "turn_detection": frozenset({"type", "eagerness", "silence_ms", "max_endpointing_ms"}),
    "interruption": frozenset(
        {"enabled", "min_words", "min_speech_ms", "ignore_phrases", "false_interruption_timeout_ms"}
    ),
    "greeting": frozenset({"mode", "text", "interruptible"}),
    "fillers": frozenset(
        {
            "tool_call_after_ms",
            "slow_response_after_ms",
            "follow_up_after_ms",
            "messages",
            "use_tool_status_messages",
            "tool_call_sound",
        }
    ),
    "text_transforms": frozenset({"strip_markdown", "strip_emoji", "code_blocks", "urls"}),
    "structured_output": frozenset({"speak_field"}),
    "idle": frozenset({"end_after_silence_ms"}),
    "limits": frozenset({"max_session_seconds"}),
    "session_overrides": None,
    "degradation_message": None,
    "approval_message": None,
    "tool_confirmations": None,
}


def _alias(pin: Any) -> "str | None":
    return str(pin["alias"]) if isinstance(pin, Mapping) and pin.get("alias") else None


def _ms(value: Any) -> "int | None":
    secs = duration_seconds(value)
    return round(secs * 1000) if secs is not None else None


def voice_draft(agent: Mapping[str, Any], key: str, notes: list[dict[str, Any]]) -> "dict[str, Any] | None":
    """`voice:` as Bud's voice block (`enabled: true`), each speech leg `{deployment: <the pin's alias>, …}`
    for the host to find by name. `None` without a voice, or when a pin names no deployment."""
    voice = agent.get("voice")
    if not isinstance(voice, Mapping):
        return None
    hears, speaks = _alias(voice.get("hears-with")), _alias(voice.get("speaks-with"))
    if not hears or not speaks:
        notes.append(
            note(
                "voice-without-deployments",
                _GROUP,
                "Voice isn't set up: hears-with and speaks-with must each name a deployment (alias).",
                kind="cant_convert",
                agent=key,
            )
        )
        return None
    out: dict[str, Any] = {}
    settings = voice.get("settings") if isinstance(voice.get("settings"), Mapping) else {}
    for group, value in settings.items():
        known = _VOICE_KEYS.get(str(group), False)
        if known is False:
            notes.append(
                note(
                    "voice-setting",
                    _GROUP,
                    f"Voice: {group} isn't a setting Bud has, so it's left out.",
                    agent=key,
                    setting=str(group),
                )
            )
        elif known is None:
            out[str(group)] = value
        elif isinstance(value, Mapping):
            out[str(group)] = {k: v for k, v in value.items() if k in known}
            for k in value:
                if k not in known:
                    notes.append(
                        note(
                            "voice-setting",
                            _GROUP,
                            f"Voice: {group}.{k} isn't a setting Bud has, so it's left out.",
                            agent=key,
                            setting=f"{group}.{k}",
                        )
                    )

    def put(group: str, field: str, value: Any) -> None:
        if value is not None:
            out.setdefault(group, {})[field] = value

    out["enabled"] = True
    out["stt"] = {**(out.get("stt") or {}), "deployment": hears}
    out["tts"] = {**(out.get("tts") or {}), "deployment": speaks}
    languages = [str(x) for x in as_list(voice.get("languages"))]
    if languages:
        out["stt"].setdefault("language", languages[0])
        out["tts"].setdefault("language", languages[0])
        if len(languages) > 1:
            notes.append(
                note(
                    "voice-languages",
                    _GROUP,
                    f"Voice: Bud listens and speaks in one language, so {languages[0]} is used.",
                    agent=key,
                    languages=languages,
                )
            )
    put("tts", "voice", voice.get("speaks-as"))
    if voice.get("speaks-at") is not None:
        put("tts", "speed", float(voice["speaks-at"]))
    if voice.get("speaking-style") is not None:
        out["instructions"] = str(voice["speaking-style"])
    if voice.get("opens-with"):
        put("greeting", "mode", "static")
        put("greeting", "text", str(voice["opens-with"]))
    if voice.get("speaks-field"):
        put("structured_output", "speak_field", re.sub(r"[^0-9A-Za-z_]", "_", str(voice["speaks-field"])))
    put("turn_detection", "silence_ms", _ms(voice.get("turn-ends-after")))
    if voice.get("may-be-interrupted") is not None:
        put("interruption", "enabled", said_yes(voice.get("may-be-interrupted")))
    put("idle", "end_after_silence_ms", _ms(voice.get("hangs-up-after")))
    longest = duration_seconds(voice.get("calls-last-at-most"))
    put("limits", "max_session_seconds", round(longest) if longest is not None else None)
    return out
