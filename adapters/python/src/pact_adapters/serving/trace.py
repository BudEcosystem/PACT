"""What each step of a run asked of its model, and the eval trace made of it.

`harness.run` calls `record` after every model call of the agent's own loop, the
closing request after a ceiling included. A judge's, a summariser's and a
teammate's calls are not steps of this run and are not recorded.

`run_of` turns that into one run of the trace `pact demand --traces` reads
(`crates/pact-control/src/demand/trace.rs`, `trace-version: 1`). A step nobody
could count is recorded with `counted: None` and never written as zeros: a run
holding one has no trace.
"""

from __future__ import annotations

import math
from collections.abc import Mapping
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any

from .counted import Counted

if TYPE_CHECKING:
    from ..harness import RunResult


@dataclass(frozen=True)
class StepCounts:
    """One model call. Times are milliseconds since this run's first call began."""

    #: From 1, in the order the calls were made.
    step: int
    #: `None` when the transport could not count the call.
    counted: "Counted | None"
    started_ms: int
    ended_ms: int


def _ms(seconds: float) -> int:
    # Half rounds up, in every port: `round` would send it to the even one here
    # and up in TypeScript.
    return math.floor(seconds * 1000.0 + 0.5)


def record(result: "RunResult", transport: Any, started: float, ended: float) -> None:
    """Add the call `transport` has just answered to `result.asked_of_the_model`.

    `started` and `ended` are readings of the run's own clock: seconds spent
    working, which leave out the time a run was parked and go on from where they
    were when it is resumed (`limits.Meter.seconds`). A clock that went backwards
    is held at the end of the step before, since a step cannot start before it.
    """
    report = getattr(transport, "counted", None)
    asked = result.asked_of_the_model
    if result.first_asked_at is None:
        result.first_asked_at = started
    begun = max(_ms(started - result.first_asked_at), asked[-1].ended_ms if asked else 0)
    asked.append(
        StepCounts(
            step=len(asked) + 1,
            counted=report() if callable(report) else None,
            started_ms=begun,
            ended_ms=max(_ms(ended - result.first_asked_at), begun),
        )
    )


def to_pause(result: "RunResult") -> dict[str, Any]:
    """What a pause carries so the steps before it are still this run's; `{}` when none."""
    if not result.asked_of_the_model:
        return {}
    return {
        "first-asked-at": result.first_asked_at,
        "steps": [
            {
                "step": s.step,
                "counted": None if s.counted is None else s.counted.as_json(),
                "started-ms": s.started_ms,
                "ended-ms": s.ended_ms,
            }
            for s in result.asked_of_the_model
        ],
    }


def from_pause(result: "RunResult", kept: Mapping[str, Any]) -> None:
    """Put back what `to_pause` kept. A pause written before it did keeps nothing."""
    if not kept:
        return
    result.first_asked_at = kept["first-asked-at"]
    result.asked_of_the_model = [
        StepCounts(
            step=int(s["step"]),
            counted=None if s["counted"] is None else Counted.from_json(s["counted"]),
            started_ms=int(s["started-ms"]),
            ended_ms=int(s["ended-ms"]),
        )
        for s in kept["steps"]
    ]


def why_no_trace(result: "RunResult") -> str:
    """Why `result` cannot be one run of a trace, in words; `""` when it can.

    The format has a count for every step and no word for "nobody knows", so a run
    with a step nobody counted is left out whole: its other steps alone would be a
    shorter run than the one that happened. A picture is whole in the format, so a
    step said to carry part of one was not counted either.
    """
    asked = result.asked_of_the_model
    of = len(asked)
    if unsaid := [s.step for s in asked if s.counted is None]:
        which = ", ".join(map(str, unsaid))
        return f"nothing counted the tokens of step{'s' if len(unsaid) > 1 else ''} {which} of {of}"
    if part := [s.step for s in asked if not _whole(s.counted.quantities.get("images", 0))]:
        which = ", ".join(map(str, part))
        return f"the pictures of step{'s' if len(part) > 1 else ''} {which} of {of} are no whole number"
    return ""


def _whole(many: float) -> bool:
    return math.isfinite(many) and many >= 0 and many == int(many)


def _step(asked: StepCounts, counted: Counted) -> dict[str, Any]:
    written: dict[str, Any] = {
        "step": asked.step,
        "prompt-tokens": counted.prompt,
        "completion-tokens": counted.completion,
    }
    if counted.cache_read is not None:
        # A prefix is part of the prompt. A provider that says it read more from
        # its cache than it was sent read the whole prompt from it.
        written["prefix-tokens"] = min(counted.cache_read, counted.prompt)
    # A quantity the transport counts and this call had none of is a real zero;
    # one it does not count has no line at all.
    for name in ("images", "audio-seconds"):
        if name in counted.counts or name in counted.quantities:
            many = counted.quantities.get(name, 0)
            # `2.0` is no whole number to the format's reader.
            written[name] = int(many) if _whole(many) else many
    return {**written, "started-at-ms": asked.started_ms, "ended-at-ms": asked.ended_ms}


def run_of(case: str, agent: str, result: "RunResult") -> "dict[str, Any] | None":
    """`result` as one run of an eval trace: `{case, agent, steps}`.

    `None` when a step was not counted, or not in whole pictures (`why_no_trace`). `prefix-tokens` is written
    only when the provider reported cache reads, `images` and `audio-seconds` only
    when the transport counts them.
    """
    if why_no_trace(result):
        return None
    return {
        "case": case,
        "agent": agent,
        "steps": [_step(s, s.counted) for s in result.asked_of_the_model if s.counted is not None],
    }


def trace_of(workspace: str, runs: "list[dict[str, Any]]") -> dict[str, Any]:
    """The whole trace `pact demand --traces` reads: runs of one workspace's suite.

    `1` is `TRACE_VERSION` in `trace.rs`, whose reader refuses any other.
    """
    return {"trace-version": 1, "workspace": workspace, "runs": runs}
