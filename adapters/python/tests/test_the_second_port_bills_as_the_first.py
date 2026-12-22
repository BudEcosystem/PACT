"""The TypeScript port bills a call on a row's `cost:` block as the reference port does.

The rules are replayed from `tests/conformance/prices.json`. Then the same agent, the
same script and the same price list are run in both ports, through the doors a host
uses, and both stop at the same step, for the same reason, at the same money.
"""

from __future__ import annotations

import asyncio
import json
import subprocess
import sys
from pathlib import Path
from typing import Any

import pytest
import yaml

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

import serving_kit as kit  # noqa: E402
from pact_adapters.harness import RunResult, ToolCall, run  # noqa: E402
from pact_adapters.ir import AgentSpec, ToolSpec  # noqa: E402
from pact_adapters.limits import Limits  # noqa: E402
from pact_adapters.script import Script, Turn  # noqa: E402
from pact_adapters.serving import quantity_order  # noqa: E402
from pact_adapters.transports.langgraph_transport import LangGraphTransport  # noqa: E402

BY_TOKEN = {"input-per-mtok": "400 USD", "output-per-mtok": "1200 USD"}
LOOKS = {"text": "Looking 🔎 déjà.", "toolCalls": [{"name": "zendesk", "args": {"ticket": "T-1", "deep": True, "of": ["a", 2]}}]}


def six_steps(limits: dict[str, Any]) -> dict[str, Any]:
    return {"steps-at-most": 6, **limits}


def node(*argv: str) -> "subprocess.CompletedProcess[str]":
    return subprocess.run(
        ["node", "--experimental-strip-types", "--no-warnings", *argv],
        cwd=kit.PORT, capture_output=True, text=True, timeout=120,
    )


def in_the_second_port(
    cost: "dict[str, Any] | None", turns: list[dict[str, Any]], limits: dict[str, Any], **more: Any
) -> dict[str, Any]:
    if kit.shutil.which("node") is None:
        pytest.skip("node is not on PATH, so the second port cannot be asked")
    spec = {
        "name": "desk", "instructions": "Decide what to do.",
        "tools": [{"name": "zendesk", "description": "read the ticket"}], "limits": six_steps(limits),
        **({} if cost is None else {"cost": cost}), **more,
    }
    done = node("src/run-trace.ts", json.dumps(spec), json.dumps({"turns": turns}), "my lamp broke",
                json.dumps({"zendesk": "lamp, broken"}))
    assert done.returncode == 0, done.stderr
    return json.loads(done.stdout)


def in_the_first_port(
    where: Path, cost: "dict[str, Any] | None", turns: list[dict[str, Any]], limits: dict[str, Any]
) -> RunResult:
    row = {"kind": "language", **({} if cost is None else {"cost": cost})}
    (where / "models").mkdir(exist_ok=True)
    (where / "models" / "catalog.yaml").write_text(yaml.safe_dump({"models": {"row-a": row}}))
    script = Script([
        Turn(t["text"], tuple(ToolCall(c["name"], c["args"]) for c in t.get("toolCalls", ())), t.get("uses", {}))
        for t in turns
    ])
    spec = AgentSpec(
        name="desk", description="", instructions="Decide what to do.", max_steps=6, steps_written=True,
        tools=(ToolSpec("zendesk", "read the ticket"),), limits=Limits.from_mapping(six_steps(limits)),
    )
    return asyncio.run(
        run(spec, LangGraphTransport(script, model="row-a", workspace=str(where)), "my lamp broke",
            {"zendesk": lambda a: "lamp, broken"})
    )


# ─────────────────────────────────────────────────────────────── the shared cases


@pytest.mark.parametrize("decider", ["bill", "can-price"])
def test_every_shared_case_is_answered_the_same(decider: str) -> None:
    """Mutations, measured: billing the text alone, and reading a quantity nobody counts
    as none of it, each fail this."""
    held = kit.cases("prices", decider)
    assert held, f"tests/conformance/prices.json has no `{decider}` case left"
    answers = kit.typescript(decider, [c["case"] for c in held])
    for case, answer in zip(held, answers, strict=True):
        expect = dict(case["expect"])
        if "money" in expect:
            assert answer.pop("money", None) == pytest.approx(expect.pop("money"), rel=1e-9, abs=0), case["name"]
        assert answer == expect, case["name"]


def test_the_quantities_are_the_schemas_in_its_order() -> None:
    """Written out in `counted.ts`, since that port reads no YAML."""
    done = node("--input-type=module", "-e",
                'import {QUANTITIES} from "./src/serving/counted.ts"; console.log(JSON.stringify(QUANTITIES))')
    assert done.returncode == 0, done.stderr
    assert tuple(json.loads(done.stdout)) == quantity_order()


@pytest.mark.parametrize("written, amount", [
    ("0.003 USD", 0.003), ("0.003", 0.003), (0.003, 0.003), (" 3e-3 usd ", 0.003), ("0 USD", 0.0),
    *((bad, None) for bad in (
        "0.003 USD each", "0.003 dollars", "0.003USD", "free", "", "NaN USD", "inf USD", "Infinity",
        "-1 USD", "0x5 USD", "1_000 USD", None, True, [],
    )),
])
def test_a_price_is_the_whole_line_or_no_price(written: Any, amount: "float | None") -> None:
    """A price read off the front of a longer line is a price nobody wrote.

    Mutation, measured: reading the amount with `parseFloat` fails this.
    """
    counted = {"prompt": 0, "completion": 0, "quantities": {"images": 1}, "counts": ["images", "text-tokens"]}
    cost = {"per": {"images": written}}
    [answer] = kit.typescript("bill", [{"cost": cost, "counted": counted}])
    [can] = kit.typescript("can-price", [{"cost": cost, "counts": ["images"]}])
    if amount is None:
        assert "money" not in answer and answer["unpriced"], answer
    else:
        assert answer == {"money": pytest.approx(amount), "currency": "USD"}
    assert can["prices"] is (amount is not None)


# ──────────────────────────────────────────────────────── one run, in both ports


CAPPED = {"cost-per-request-under": "0.01 USD"}

RUNS: dict[str, tuple[dict[str, Any], list[dict[str, Any]], dict[str, Any], str]] = {
    "pictures reach the cap": (
        {"per": {"images": "0.003 USD"}}, [{**LOOKS, "uses": {"images": 2}}], CAPPED, "cost-limit"),
    "text by the million reaches it": (BY_TOKEN, [LOOKS], CAPPED, "cost-limit"),
    "text and pictures together reach it": (
        {**BY_TOKEN, "per": {"images": "0.003 USD"}}, [{**LOOKS, "uses": {"images": 1}}],
        {"cost-per-request-under": "0.02 USD"}, "cost-limit"),
    "sound, characters and questions are each their own price": (
        {"per": {"audio-seconds": "0.0001 USD", "characters": "0.00001 USD", "questions": "0.002 USD"}},
        [{**LOOKS, "uses": {"audio-seconds": 12.5, "characters": 80, "questions": 1}}], CAPPED, "cost-limit"),
    "a run that ends under its cap": (
        {"per": {"images": "0.003 USD"}}, [{**LOOKS, "uses": {"images": 1}}, {"text": "Refunded."}], CAPPED, "final"),
    "pictures nobody counts leave the cap unmetered": (
        {"per": {"images": "0.003 USD"}}, [LOOKS], CAPPED, "step-limit"),
    "an unknown price leaves the cap unmetered": (
        {"per": {"images": "unknown"}}, [{**LOOKS, "uses": {"images": 2}}], CAPPED, "step-limit"),
    "something carried that nothing prices leaves the cap unmetered": (
        {"per": {"images": "0.003 USD"}}, [{**LOOKS, "uses": {"images": 2, "questions": 1}}], CAPPED, "step-limit"),
    "an unknown cache price leaves the cap unmetered": (
        {**BY_TOKEN, "cache-read-per-mtok": "unknown"}, [LOOKS], CAPPED, "cost-limit"),
    "a row with no price leaves it unmetered": (
        None, [{**LOOKS, "uses": {"images": 2}}], CAPPED, "step-limit"),
    "the token cap still holds where the money one cannot": (
        None, [LOOKS], {**CAPPED, "tokens-at-most": 40}, "token-limit"),
    "a price with a dollar sign reaches it": (
        {"input-per-mtok": "$400", "output-per-mtok": "$1200"}, [LOOKS], CAPPED, "cost-limit"),
    "a currency written before its figure reaches it": (
        {"input-per-mtok": "USD 400", "output-per-mtok": "USD 1200"}, [LOOKS], CAPPED, "cost-limit"),
    "a long prompt's length written as text reaches it": (
        {**BY_TOKEN, "long-prompt": {"above-tokens": "5", "input-per-mtok": "8000 USD",
                                     "output-per-mtok": "1 USD"}}, [LOOKS], CAPPED, "cost-limit"),
    "text priced in two currencies leaves the cap unmetered": (
        {"input-per-mtok": "400 USD", "output-per-mtok": "1200 EUR"}, [LOOKS], CAPPED, "step-limit"),
    "a price in words of its own leaves the cap unmetered": (
        {**BY_TOKEN, "input-per-mtok": "400 USD per million"}, [LOOKS], CAPPED, "step-limit"),
    "a price below nothing leaves the cap unmetered": (
        {**BY_TOKEN, "input-per-mtok": "-1 USD"}, [LOOKS], CAPPED, "step-limit"),
    "the closing request comes after the cap": (
        {"per": {"images": "0.003 USD"}}, [{**LOOKS, "uses": {"images": 2}}],
        {**CAPPED, "when-it-runs-out": "answer-with-what-it-has"}, "cost-limit"),
}


@pytest.mark.parametrize("named", RUNS)
def test_one_run_on_one_price_list_ends_the_same_in_both_ports(named: str, tmp_path: Path) -> None:
    """Mutations, measured: `Watching` dropping any optional member, a row
    billed for its text alone, a quantity nobody counts read as none, and tokens counted
    another way than the first port counts them, each fail this."""
    cost, turns, limits, halted = RUNS[named]
    first = in_the_first_port(tmp_path, cost, turns, limits)
    second = in_the_second_port(cost, turns, limits)
    assert (first.halted, second["halted"]) == (halted, halted)
    assert second["trace"] == first.trace()
    assert second["output"] == first.output
    assert [m for m in first.unmetered if m in limits] == second["unmetered"]
    # A cap can be named and still be the one that ended the run: the calls that were
    # priced count towards it, and what is not promised is that all of them were.
    assert ("cost-per-request-under" in second["unmetered"]) is ("unmetered" in named or cost is None)
    mine = [s.counted.as_json() for s in first.asked_of_the_model]
    theirs = [s["counted"] for s in second["askedOfTheModel"]]
    assert len(theirs) == len(mine)
    assert second["counts"] == mine[0]["counts"]
    if limits.get("when-it-runs-out"):
        # The closing request: that port sends the bare instructions with it, so its
        # prompt is shorter. Everything else about the step is the same.
        assert theirs[-1].pop("prompt") < mine[-1].pop("prompt")
    assert theirs == mine
    assert sum(money or 0 for money in second["billed"]) == pytest.approx(first.used.money, rel=1e-9)
    if first.stopped_by is None:
        assert second["stoppedBy"] is None
        return
    assert second["stoppedBy"]["limit"] == first.stopped_by.ceiling.field
    assert second["stoppedBy"]["at"] == pytest.approx(first.stopped_by.at, rel=1e-9)
    assert second["stoppedBy"]["sentence"] == first.stopped_by.sentence()


def test_a_transport_with_no_price_list_prices_nothing() -> None:
    """Handed no `cost:` it stays what it was: tokens counted, money unmetered."""
    out = in_the_second_port(None, [LOOKS], CAPPED)
    assert out["unmetered"] == ["cost-per-request-under"]
    assert set(out["billed"]) == {None}, "a price nobody knows is not a price of zero"


class OneCallHasNoPrice:
    """Prices its calls, and turns out not to have a price for the second."""

    name, prices_money = "patchy", True

    def __init__(self) -> None:
        self.asked = 0

    def lattice(self) -> dict[str, str]:
        return {}

    async def model_call(self, system: str, history: Any, tools: Any) -> "tuple[str, list[ToolCall]]":
        self.asked += 1
        return ("Looking.", [ToolCall("zendesk", {})]) if self.asked < 3 else ("Done.", [])

    def usage(self) -> "tuple[int, float | None]":
        return 10, None if self.asked == 2 else 0.001


def test_a_call_that_turns_out_to_have_no_price_names_the_cap() -> None:
    """The cap is promised before the run and broken in silence during it, unless the call
    that could not be billed says so. Mutation, measured: skipping an unpriced call without
    a word fails this in each port."""
    spec = AgentSpec(
        name="desk", description="", instructions="x", max_steps=6,
        tools=(ToolSpec("zendesk", "read the ticket"),),
        limits=Limits.from_mapping({**CAPPED, "tokens-at-most": 1000}),
    )
    first = asyncio.run(run(spec, OneCallHasNoPrice(), "hi", {"zendesk": lambda **_: "lamp"}))
    done = node("--input-type=module", "-e", """
        import { run } from "./src/harness.ts";
        let asked = 0;
        const transport = {
          name: "patchy", pricesMoney: true, lattice: () => ({}),
          modelCall: async () => (++asked < 3 ? ["Looking.", [{ name: "zendesk", args: {} }]] : ["Done.", []]),
          usage: () => [10, asked === 2 ? null : 0.001],
        };
        const spec = { name: "desk", instructions: "x", tools: [{ name: "zendesk", description: "" }],
          limits: { "cost-per-request-under": "0.01 USD", "tokens-at-most": 1000 } };
        const out = await run(spec, transport, "hi", { zendesk: () => "lamp" });
        console.log(JSON.stringify([out.halted, out.unmetered]));
    """)
    assert done.returncode == 0, done.stderr
    assert (first.halted, first.unmetered) == ("final", ("cost-per-request-under",))
    assert json.loads(done.stdout) == ["final", ["cost-per-request-under"]]
    assert first.used.money == pytest.approx(0.002) and first.used.tokens == 30


def test_the_price_list_is_the_drivers_and_not_the_agents() -> None:
    """`run` still refuses a `cost` in the agent it is handed."""
    done = node("--input-type=module", "-e", """
        import { run } from "./src/harness.ts";
        import { VercelAITransport } from "./src/vercel-transport.ts";
        const transport = new VercelAITransport({ turns: [{ text: "x" }] });
        await run({ name: "a", instructions: "x", tools: [], cost: {} }, transport, "hi", {});
    """)
    assert done.returncode != 0 and "does not know the field(s) cost" in done.stderr


@pytest.mark.parametrize("usage, expect", [
    ({"inputTokens": 12, "outputTokens": 8}, (12, 8, None)),
    ({"inputTokens": 12, "outputTokens": 8, "cachedInputTokens": 0}, (12, 8, 0)),
    ({"inputTokens": 12, "outputTokens": 8, "cachedInputTokens": 5}, (12, 8, 5)),
    ({"inputTokens": 12}, None),
    ({}, None),
])
def test_the_sdks_usage_is_heard_only_as_far_as_it_says(usage: dict, expect: "tuple | None") -> None:
    """Mutation, measured: `cachedInputTokens ?? 0` fails the first row."""
    done = node("--input-type=module", "-e",
                'import {countedOf} from "./src/serving/counted.ts";'
                f'console.log(JSON.stringify(countedOf({json.dumps(usage)}, {{}}, ["text-tokens"])))')
    assert done.returncode == 0, done.stderr
    said = json.loads(done.stdout)
    assert (said and (said["prompt"], said["completion"], said["cacheRead"])) == expect
