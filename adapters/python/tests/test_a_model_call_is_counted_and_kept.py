"""What one model call carried, and the record a run keeps of every one it made.

`usage()` answers a total and a price. A trace, and a price per picture, need the call
told apart: what went in, what a cache served, what else was carried, and what this
transport cannot count at all. A figure nobody has is `None` here, and never 0.
"""

from __future__ import annotations

import asyncio
import json
import subprocess
import sys
from pathlib import Path
from types import SimpleNamespace

import httpx
import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from fitting import fits  # noqa: E402
from pact_adapters import resolve  # noqa: E402
from pact_adapters.harness import RunResult, ToolCall, run  # noqa: E402
from pact_adapters.ir import AgentSpec, ToolSpec  # noqa: E402
from pact_adapters.limits import Limits  # noqa: E402
from pact_adapters.resolve import load_catalogue, needs_of  # noqa: E402
from pact_adapters.script import Script, Turn  # noqa: E402
from pact_adapters.serving import prices, statistic  # noqa: E402
from pact_adapters.serving.counted import Counted  # noqa: E402
from pact_adapters.serving.prices import Bill, CanPrice  # noqa: E402
from pact_adapters.serving.trace import record  # noqa: E402
from pact_adapters.suspension import NEEDS_APPROVAL, Resumption, Suspension  # noqa: E402
from pact_adapters.transports import _metering  # noqa: E402
from pact_adapters.transports.anthropic_transport import AnthropicTransport  # noqa: E402
from pact_adapters.transports.autogen_transport import AutoGenTransport  # noqa: E402
from pact_adapters.transports.langchain_transport import LangChainTransport  # noqa: E402
from pact_adapters.transports.langgraph_transport import LangGraphTransport  # noqa: E402
from pact_adapters.transports.mock import ReferenceTransport  # noqa: E402
from pact_adapters.transports.ollama_transport import OllamaTransport  # noqa: E402
from pact_adapters.transports.openai_agents_transport import OpenAIAgentsTransport  # noqa: E402
from pact_adapters.transports.pydantic_ai_transport import PydanticAITransport  # noqa: E402

PORT = Path(__file__).resolve().parents[2] / "typescript"

COUNTING = {
    "anthropic": AnthropicTransport,
    "autogen": AutoGenTransport,
    "langchain": LangChainTransport,
    "langgraph": LangGraphTransport,
    "openai-agents": OpenAIAgentsTransport,
    "pydantic-ai": PydanticAITransport,
}

TOOLS = {"zendesk": lambda a: "lamp, broken", "payments": lambda a: "refunded 40 USD"}


class Tenths:
    """A clock that moves a tenth of a second each time it is read."""

    def __init__(self, at: float = 100.0) -> None:
        self.at = at

    def __call__(self) -> float:
        self.at += 0.1
        return self.at


def desk(**kw: object) -> AgentSpec:
    return AgentSpec(
        name="desk", description="Decides refunds", instructions="Decide.",
        tools=(ToolSpec("zendesk", "read the ticket"), ToolSpec("payments", "issue a refund")), **kw,
    )


def two_steps() -> Script:
    return Script([
        Turn("Reading.", (ToolCall("zendesk", {"ticket": 1}),), uses={"images": 2}),
        Turn(fits("Approved.")),
    ])


def test_counted_crosses_a_process_and_comes_back_the_same() -> None:
    said = Counted(10, 4, cache_read=0, quantities={"images": 2}, counts=frozenset({"images", "text-tokens"}))
    there = json.loads(json.dumps(said.as_json()))
    assert Counted.from_json(there) == said
    assert there["cache-read"] == 0 and there["cache-write"] is None, "nothing, and not said"


@pytest.mark.parametrize("target", sorted(COUNTING))
def test_a_transport_tells_its_last_call_apart(target: str) -> None:
    """The four figures agree with the total `usage()` answers, the pictures the script
    says it made are counted, and a cache the provider never mentioned is `None`.

    Mutation, measured: answering 0 for an unsaid cache read fails every target.
    """
    transport = COUNTING[target](two_steps())
    assert transport.counts >= {"text-tokens", "images"}

    async def ask() -> None:
        await transport.model_call("Decide.", [{"role": "user", "content": "my lamp broke"}], [])

    asyncio.run(ask())
    said = transport.counted()
    assert said.prompt > 0 and said.completion > 0
    assert said.prompt + said.completion == transport.usage()[0]
    assert (said.cache_read, said.cache_write) == (None, None)
    assert said.quantities == {"images": 2}
    assert said.counts == transport.counts


def test_a_provider_that_reports_a_cache_is_heard() -> None:
    """Anthropic counts cache reads and writes beside its input; the prompt is all three."""
    from anthropic.types import Usage

    transport = AnthropicTransport(two_steps())
    transport._counted = Usage(
        input_tokens=100, output_tokens=7, cache_read_input_tokens=900, cache_creation_input_tokens=0
    )
    said = transport.counted()
    assert (said.prompt, said.completion, said.cache_read, said.cache_write) == (1000, 7, 900, 0)


@pytest.mark.parametrize("usage, expected", [
    (None, None),
    ({"prompt_tokens": 12, "completion_tokens": 8}, (12, 8, None)),
    ({"prompt_tokens": 12, "completion_tokens": 8, "prompt_tokens_details": None}, (12, 8, None)),
    ({"prompt_tokens": 12, "completion_tokens": 8, "prompt_tokens_details": {"cached_tokens": 0}}, (12, 8, 0)),
])
def test_a_served_model_is_heard_only_as_far_as_it_says(
    monkeypatch: pytest.MonkeyPatch, usage: "dict | None", expected: "tuple | None"
) -> None:
    """A server that sends no `usage` counted nothing, which is not a call of nothing."""
    body = {"choices": [{"message": {"content": "hi"}}], **({"usage": usage} if usage else {})}

    class Client:
        def __init__(self, **kw: object) -> None: ...
        async def __aenter__(self) -> "Client": return self
        async def __aexit__(self, *a: object) -> None: ...
        async def post(self, url: str, **kw: object) -> httpx.Response:
            return httpx.Response(200, json=body, request=httpx.Request("POST", url))

    monkeypatch.setattr(httpx, "AsyncClient", Client)
    transport = OllamaTransport(model="any")
    asyncio.run(transport.model_call("s", [{"role": "user", "content": "x"}], []))
    said = transport.counted()
    assert (said and (said.prompt, said.completion, said.cache_read)) == expected


def test_a_script_that_never_mentions_pictures_does_not_count_them() -> None:
    assert AnthropicTransport(Script([Turn("done")])).counts == {"text-tokens", "cached-text-tokens"}
    none = LangGraphTransport(Script([Turn("done", uses={"images": 0})]))
    assert "images" in none.counts, "none, and counted"


def test_every_step_is_kept_with_when_it_ran() -> None:
    out = asyncio.run(run(desk(), LangGraphTransport(two_steps()), "my lamp broke", TOOLS, clock=Tenths()))
    assert [s.step for s in out.asked_of_the_model] == [1, 2]
    assert [dict(s.counted.quantities) for s in out.asked_of_the_model] == [{"images": 2}, {}]
    first, second = out.asked_of_the_model
    assert first.started_ms == 0 and first.ended_ms > 0
    assert first.ended_ms <= second.started_ms < second.ended_ms


def test_a_call_nobody_counted_is_kept_as_that() -> None:
    """The reference transport counts nothing: a step of zeros would be a made-up figure."""
    out = asyncio.run(run(desk(), ReferenceTransport(two_steps()), "hello", TOOLS))
    assert [s.counted for s in out.asked_of_the_model] == [None, None]


def test_the_closing_request_is_a_step() -> None:
    """Mutation, measured: not recording it leaves one step and fails this."""
    going = Script([Turn("still reading", (ToolCall("zendesk", {"ticket": 1}),))])
    limits = Limits.from_mapping({"when-it-runs-out": "answer-with-what-it-has"})
    out = asyncio.run(
        run(desk(max_steps=1, limits=limits), LangGraphTransport(going), "hello", TOOLS)
    )
    assert out.halted == "step-limit"
    assert len(out.asked_of_the_model) == 2


def test_a_stage_that_writes_code_is_a_step() -> None:
    document = {
        "loops": {"works-it-out": {"starts-at": "work", "steps": {
            "work": {"does": "run-code", "then": {"answered": "reply"}},
            "reply": {"does": "answer", "then": {"answered": "done"}},
        }}},
        "agents": {"desk": {"description": "d", "instructions": "Work it out.", "loop": "works-it-out"}},
    }
    out = asyncio.run(
        run(AgentSpec.from_document(document, "desk"), LangGraphTransport(Script([Turn("print(45)"), Turn("45 USD")])),
            "how much?", {}, run_program=lambda name, args: "45")
    )
    assert out.halted == "final"
    assert [s.step for s in out.asked_of_the_model] == [1, 2]


def test_a_run_picked_up_again_keeps_the_steps_before_the_wait() -> None:
    """The park crosses as JSON, the clock is another process's, and the times go on.

    Mutation, measured: dropping `asked-of-the-model` from the record starts the
    resumed run at step 1 and fails this.
    """
    script = [Turn("Paying.", (ToolCall("payments", {"amount": 40}),)), Turn(fits("Refunded."))]
    waiting = frozenset({"payments"})
    first = asyncio.run(
        run(desk(), LangGraphTransport(Script(script)), "refund me", TOOLS, needs_approval=waiting, clock=Tenths())
    )
    assert first.suspension is not None and first.suspension.reason == NEEDS_APPROVAL
    kept = Suspension.from_json(first.suspension.to_json())
    assert kept.asked_of_the_model == first.suspension.asked_of_the_model != {}
    out = asyncio.run(
        run(
            desk(), LangGraphTransport(Script(script)), "refund me", TOOLS, needs_approval=waiting,
            resume=kept, answer=kept.answer(payments="yes"), clock=Tenths(5.0),
        )
    )
    assert out.halted == "final"
    before, after = out.asked_of_the_model
    assert before == first.asked_of_the_model[0]
    assert after.step == 2 and after.started_ms >= before.ended_ms


def test_a_record_written_before_this_still_opens() -> None:
    out = asyncio.run(
        run(desk(), LangGraphTransport(Script([Turn("Paying.", (ToolCall("payments", {}),))])), "x", TOOLS,
            needs_approval=frozenset({"payments"}))
    )
    old = json.loads(out.suspension.to_json())
    del old["asked-of-the-model"]
    assert Suspension.from_json(json.dumps(old)).asked_of_the_model == {}


def test_a_clock_that_goes_backwards_never_starts_a_step_before_the_last() -> None:
    ran = RunResult(output="")
    for started, ended in ((10.0, 12.0), (11.0, 10.5)):
        record(ran, SimpleNamespace(), started, ended)
    assert [(s.started_ms, s.ended_ms) for s in ran.asked_of_the_model] == [(0, 2000), (2000, 2000)]


def test_the_second_port_keeps_the_same_steps() -> None:
    """Through `run-trace.ts`, the closing request with them, and nothing counted there yet
    is `null` or a whole `Counted`, never zeros."""
    spec = {
        "name": "desk", "instructions": "Decide.", "maxSteps": 1,
        "tools": [{"name": "zendesk", "description": "read the ticket"}],
        "limits": {"when-it-runs-out": "answer-with-what-it-has"},
    }
    turns = {"turns": [{"text": "still reading", "toolCalls": [{"name": "zendesk", "args": {}}]}]}
    done = subprocess.run(
        ["node", "--experimental-strip-types", "--no-warnings", "src/run-trace.ts",
         json.dumps(spec), json.dumps(turns), "hello"],
        cwd=PORT, capture_output=True, text=True,
    )
    assert done.returncode == 0, done.stderr
    asked = json.loads(done.stdout)["askedOfTheModel"]
    assert [s["step"] for s in asked] == [1, 2]
    assert asked[0]["started-ms"] == 0
    assert all(s["started-ms"] <= s["ended-ms"] for s in asked)
    assert asked[0]["ended-ms"] <= asked[1]["started-ms"]
    assert all(s["counted"] is None or s["counted"]["prompt"] > 0 for s in asked)


def test_a_row_keeps_what_the_figures_above_it_cannot_say() -> None:
    rows = load_catalogue(document={"models": {"models": {"listen-a": {
        "kind": "speech",
        "served-by": [{"runtime": "r", "deployment": "listen-a-one"}, {"runtime": "r"}],
        "speed": {"first-words-within": "400ms", "statistic": "p95"},
        "cost": {"per": {"audio-seconds": "0.0001 USD"}},
    }}}})
    row = rows.get("listen-a")
    assert row.first_words_statistic == "p95"
    assert row.cost_written["per"] == {"audio-seconds": "0.0001 USD"}
    assert row.deployments == ("listen-a-one",)


@pytest.mark.parametrize("limits, held_at", [({}, "p95"), ({"measured-at": "p99"}, "p99")])
def test_an_agents_needs_say_what_a_speed_is_held_at(limits: dict, held_at: str) -> None:
    document = {"agents": {"a": {"instructions": "x", "limits": limits}}}
    assert needs_of(document, "a")["measured-at"] == held_at


# ───────────────────────────────────── what a run asks of the serving modules


def rows_priced(cost: dict) -> "dict":
    return {"models": {"models": {"row-a": {
        "kind": "language", "cost": cost,
        "speed": {"first-words-within": "400ms", "statistic": "p50"},
    }}}}


def test_every_row_is_billed_on_the_whole_call(monkeypatch: pytest.MonkeyPatch) -> None:
    """A row that writes `per:` and one that does not both go to `serving.prices.bill`.
    The second kept an arithmetic of its own, which read `$400` as no price and
    `400 USD per million` as one (`test_a_token_price_has_one_reader.py`)."""
    asked: list[tuple] = []
    monkeypatch.setattr(prices, "bill", lambda cost, counted: asked.append((cost, counted)) or Bill(7.0, "USD"))
    call = Counted(1000, 0, quantities={"images": 2}, counts=frozenset({"images"}))
    by_unit = load_catalogue(document=rows_priced({"per": {"images": "0.003 USD"}}))
    assert by_unit.price_of("row-a", 1000, 0, counted=call) == 7.0
    assert asked == [({"per": {"images": "0.003 USD"}}, call)]
    monkeypatch.setattr(resolve, "load_catalogue", lambda path=None, workspace=None: by_unit)
    assert resolve.price_of("row-a", 1000, 0, counted=call) == 7.0
    asked.pop()
    cost = {"input-per-mtok": "1 USD", "output-per-mtok": "1 USD"}
    by_token = load_catalogue(document=rows_priced(cost))
    assert by_token.price_of("row-a", 1000, 0, counted=call) == 7.0
    assert asked[1:] == [(cost, call)]


def test_a_transport_asks_whether_everything_it_counts_is_priced(monkeypatch: pytest.MonkeyPatch) -> None:
    rows = load_catalogue(document=rows_priced({"per": {"images": "0.003 USD"}}))
    monkeypatch.setattr(_metering, "load_catalogue", lambda workspace=None: rows)
    asked: list[object] = []
    monkeypatch.setattr(prices, "can_price", lambda cost, counts: asked.append(counts) or CanPrice(True))
    assert AnthropicTransport(two_steps(), model="row-a").prices_money is True
    assert asked == [frozenset({"text-tokens", "cached-text-tokens", "images"})]


def test_a_transports_bill_is_of_the_call_it_counted(monkeypatch: pytest.MonkeyPatch) -> None:
    asked: list[object] = []
    monkeypatch.setattr(
        _metering, "price_of", lambda *a, counted=None, **kw: asked.append(counted) or 1.0
    )
    for target in COUNTING.values():
        transport = target(two_steps())
        asked.clear()
        transport.usage()
        assert asked == [transport.counted()], transport.name


def test_a_speed_inside_the_line_is_asked_what_it_was_measured_at(monkeypatch: pytest.MonkeyPatch) -> None:
    """After the figure, and with the agent's own statistic; one outside the line is not asked."""
    asked: list[tuple] = []
    monkeypatch.setattr(statistic, "speed", lambda *a: asked.append(a) or (False, "not that share"))
    row = load_catalogue(document=rows_priced({})).get("row-a")
    document = {"agents": {"a": {
        "instructions": "x", "limits": {"measured-at": "p99"},
        "needs": {"accept-when": ["first-words-within < 500ms"], "allow-egress": True},
    }}}
    needs = needs_of(document, "a")
    ok, why = row.satisfies(needs)
    assert (ok, asked) == (False, [("first-words-within < 500ms", "p50", "p99")]), why
    document["agents"]["a"]["needs"]["accept-when"] = ["first-words-within < 300ms"]
    assert row.satisfies(needs_of(document, "a"))[0] is False
    assert len(asked) == 1


def test_the_fastest_row_is_ranked_by_the_statistic_module(monkeypatch: pytest.MonkeyPatch) -> None:
    asked: list[tuple] = []
    monkeypatch.setattr(statistic, "rank", lambda *a: asked.append(a) or (0, 0.0))
    row = load_catalogue(document=rows_priced({})).get("row-a")
    row.ranks_after({"prefer": "fastest", "measured-at": "p99"})
    assert asked == [(400.0, "p50", "p99")]
