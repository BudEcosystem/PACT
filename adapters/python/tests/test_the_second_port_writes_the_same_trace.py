"""The TypeScript port writes the eval trace the reference port writes.

One run of the format `pact demand --traces` reads. A step nobody could count is named
and the run has no trace: zeros there would be a demand nobody measured.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path
from types import SimpleNamespace

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

import serving_kit as kit  # noqa: E402
from pact_adapters.serving.trace import StepCounts, run_of, why_no_trace  # noqa: E402
from test_the_second_port_bills_as_the_first import LOOKS, in_the_first_port, in_the_second_port, node  # noqa: E402

SCRIPT = [
    {**LOOKS, "uses": {"images": 2, "audio-seconds": 1.5}}, LOOKS, {"text": "Refunded.", "uses": {"questions": 1}},
]


def without_times(run: dict) -> dict:
    return {**run, "steps": [{k: v for k, v in s.items() if not k.endswith("-at-ms")} for s in run["steps"]]}


def in_order(steps: list[dict]) -> bool:
    times = [t for s in steps for t in (s["started-at-ms"], s["ended-at-ms"])]
    return times == sorted(times) and times[0] == 0 and all(isinstance(t, int) for t in times)


def test_every_shared_case_is_answered_the_same() -> None:
    """Mutations, measured: writing a prefix of 0 for a cache nobody mentioned, and a run
    of zeros for a call nobody counted, each fail this."""
    held = kit.cases("traces")
    assert held, "tests/conformance/traces.json has no case left"
    answers = kit.typescript("trace", [c["case"] for c in held])
    for case, answer in zip(held, answers, strict=True):
        assert answer == case["expect"], case["name"]


@pytest.mark.parametrize("limits, steps", [
    ({}, 3),
    ({"tool-calls-at-most": 1, "when-it-runs-out": "answer-with-what-it-has"}, 2),
])
def test_one_script_leaves_one_trace(limits: dict, steps: int, tmp_path: Path) -> None:
    """Two clocks, so the times are compared for order alone. The second run is cut short,
    and the closing request is a step of it."""
    first = run_of("01-lamp", "desk", in_the_first_port(tmp_path, None, SCRIPT, limits))
    said = in_the_second_port(None, SCRIPT, limits, case="01-lamp")["evalTrace"]
    assert set(said) == {"run"}
    assert len(said["run"]["steps"]) == steps
    assert in_order(said["run"]["steps"]) and in_order(first["steps"])
    if limits:
        # That port sends the bare instructions with its closing request, so only
        # the size of that one prompt differs.
        assert said["run"]["steps"][-1].pop("prompt-tokens") < first["steps"][-1].pop("prompt-tokens")
    assert without_times(said["run"]) == without_times(first)


def test_a_run_nobody_could_count_names_the_steps() -> None:
    """Mutation, measured: recording an uncounted call as zeros fails this."""
    done = node("--input-type=module", "-e", """
        import { run } from "./src/harness.ts";
        import { runOf } from "./src/serving/trace.ts";
        import { VercelAITransport } from "./src/vercel-transport.ts";
        const inner = new VercelAITransport({ turns: [
          { text: "Looking.", toolCalls: [{ name: "zendesk", args: {} }] }, { text: "Done." }] });
        let asked = 0;
        const transport = {
          name: "half-deaf", lattice: () => inner.lattice(), modelCall: inner.modelCall.bind(inner),
          counted: () => (++asked === 2 ? null : inner.counted()),
        };
        const spec = { name: "desk", instructions: "x", tools: [{ name: "zendesk", description: "" }] };
        const out = await run(spec, transport, "hi", { zendesk: () => "lamp" });
        console.log(JSON.stringify(runOf("c", "desk", out.askedOfTheModel)));
    """)
    assert done.returncode == 0, done.stderr
    deaf = SimpleNamespace(asked_of_the_model=[StepCounts(1, object(), 0, 1), StepCounts(2, None, 1, 2)])
    assert json.loads(done.stdout) == {"noTrace": why_no_trace(deaf)}
