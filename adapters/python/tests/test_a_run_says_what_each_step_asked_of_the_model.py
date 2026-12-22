"""A run says, step by step, what it asked of its model, in the words `pact demand` reads.

A step is a call of the agent's own loop. A judge's, a summariser's and a teammate's
calls are somebody else's, and a call nobody counted leaves the run with no trace: the
format has no word for "unknown", and a zero would be a figure nobody measured.
"""

from __future__ import annotations

import asyncio
import json
import sys
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import httpx
import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

import serving_kit as kit  # noqa: E402
from fitting import fits  # noqa: E402
from pact_adapters.harness import RunResult, ToolCall, delegate_by_running, run  # noqa: E402
from pact_adapters.ir import AgentSpec, ToolSpec  # noqa: E402
from pact_adapters.limits import Limits  # noqa: E402
from pact_adapters.script import Script, Turn  # noqa: E402
from pact_adapters.serving.counted import Counted  # noqa: E402
from pact_adapters.serving.trace import record, trace_of, why_no_trace  # noqa: E402
from pact_adapters.suspension import Suspension  # noqa: E402
from pact_adapters.transports.a2a_transport import A2ATransport  # noqa: E402
from pact_adapters.transports.autogen_transport import AutoGenTransport  # noqa: E402
from pact_adapters.transports.langchain_transport import LangChainTransport  # noqa: E402
from pact_adapters.transports.langgraph_transport import LangGraphTransport  # noqa: E402
from pact_adapters.transports.mock import ReferenceTransport  # noqa: E402
from pact_adapters.transports.ollama_transport import OllamaTransport  # noqa: E402
from pact_adapters.transports.openai_agents_transport import OpenAIAgentsTransport  # noqa: E402
from pact_adapters.transports.pydantic_ai_transport import PydanticAITransport  # noqa: E402

TOOLS = {"zendesk": lambda a: "lamp, broken", "payments": lambda a: "refunded 40 USD"}


class Counting(ReferenceTransport):
    """A scripted model whose provider says exactly these figures, one per call."""

    name = "counting"
    counts = frozenset({"text-tokens"})
    prices_money = True

    def __init__(self, turns: list[Turn], *said: "Counted | None", costs: float = 0.0) -> None:
        super().__init__(Script(turns))
        self._said, self._asked, self._costs = said, 0, costs

    async def model_call(self, system: str, history: Any, tools: Any) -> Any:
        self._asked += 1
        return await super().model_call(system, history, tools)

    def counted(self) -> "Counted | None":
        return self._said[min(self._asked, len(self._said)) - 1]

    def usage(self) -> tuple[int, float]:
        said = self.counted()
        return (said.prompt + said.completion if said else 0), self._costs


def desk(**kw: Any) -> AgentSpec:
    return AgentSpec(
        name="desk", description="Decides refunds", instructions="Decide.",
        tools=(ToolSpec("zendesk", "read the ticket"), ToolSpec("payments", "issue a refund")), **kw,
    )


READS = Turn("Reading.", (ToolCall("zendesk", {"ticket": 1}),))
DONE = Turn(fits("Approved."))


@pytest.mark.parametrize("case", kit.cases("traces"), ids=lambda c: c["name"])
def test_a_run_is_traced_as_the_shared_cases_say(case: dict) -> None:
    """Mutation, measured: writing 0 for an uncounted step fails the two cases whose
    answer is null; not holding a cache read at the prompt fails the case that says so;
    writing 0 for a cache nobody spoke of fails nine."""
    assert kit.decide("trace", case["case"]) == case["expect"]


def test_every_figure_of_a_run_is_its_providers_own() -> None:
    """The first call reports a cache and the second says nothing of one."""
    ran = asyncio.run(run(
        desk(), Counting([READS, DONE], Counted(900, 12, cache_read=700), Counted(1100, 30)),
        "my lamp broke", TOOLS,
    ))
    steps = ran.as_traced("a-lamp", "desk")["steps"]
    assert [(s["prompt-tokens"], s["completion-tokens"], s.get("prefix-tokens")) for s in steps] == [
        (900, 12, 700), (1100, 30, None),
    ]
    assert "prefix-tokens" not in steps[1] and "images" not in steps[0]
    assert trace_of("shop", [ran.as_traced("a-lamp", "desk")])["trace-version"] == 1


def test_the_closing_request_is_a_step_with_its_own_figures() -> None:
    limits = Limits.from_mapping({"when-it-runs-out": "answer-with-what-it-has"})
    ran = asyncio.run(run(
        desk(max_steps=1, limits=limits), Counting([READS], Counted(900, 12), Counted(950, 40)), "hello", TOOLS,
    ))
    assert ran.halted == "step-limit"
    assert [s["prompt-tokens"] for s in ran.as_traced("c", "desk")["steps"]] == [900, 950]


def judged_document() -> dict[str, Any]:
    return {
        "name": "T",
        "topics": {"legal": {"description": "A request for legal advice.", "noticed-by": ["a-judge"]}},
        "reactions": {"no-advice": {
            "description": "Legal questions get the standard line.", "topic": "legal",
            "applies-to": "every-agent", "then": [{"remind": "Do not give legal advice."}],
        }},
        "agents": {"desk": {"description": "Answers.", "instructions": "Answer."}},
    }


def test_a_judges_call_is_not_a_step() -> None:
    """The working model judges here too, on the same transport: two calls, one step.

    Mutation, measured: recording in `_judge` makes two steps and fails this.
    """
    model = Counting([Turn("yes")], Counted(50, 1), Counted(400, 9))
    ran = asyncio.run(run(AgentSpec.from_document(judged_document(), "desk"), model, "can I sue them?", {}))
    assert ran.reactor.judged == 1 and model._asked == 2
    assert [s.counted.prompt for s in ran.asked_of_the_model] == [400]


def test_a_summarisers_call_is_not_a_step(monkeypatch: pytest.MonkeyPatch) -> None:
    document = {
        "name": "T",
        "context-policies": {"short": {
            "when-full": "10%", "summarised-by": "qwen2.5-14b-instruct",
            "then": [{"what": "summarise-older"}],
        }},
        "agents": {"desk": {
            "description": "d", "instructions": "Answer.", "context-policy": "short", "uses": ["zendesk"],
        }},
        "tools": {"zendesk": {"description": "read", "actions": {}}},
    }
    folded: list[str] = []
    real = LangGraphTransport.write_summary
    monkeypatch.setattr(
        LangGraphTransport, "write_summary", lambda self, text, model: folded.append(model) or real(self, text, model)
    )
    monkeypatch.setattr(LangGraphTransport, "context_window", lambda self: 4000)
    script = Script([READS, READS, READS, READS, Turn("Done.")])
    model = LangGraphTransport(script)
    ran = asyncio.run(run(
        AgentSpec.from_document(document, "desk"), model, "x " * 400,
        {"zendesk": lambda a: "a long record " * 60},
    ))
    assert folded, "nothing was summarised, so this shows nothing"
    # The summariser is the same script on a second transport, so every call of either
    # is counted there, and those that are not summaries are the steps.
    assert len(ran.asked_of_the_model) == script.calls - len(folded)


def test_a_teammates_calls_are_its_own_runs() -> None:
    """Mutation, measured: one record shared by every run fails this."""
    document = {
        "name": "T",
        "agents": {
            "boss": {"description": "Asks.", "instructions": "Ask.", "team": {"helper": "helps"}},
            "helper": {"description": "Helps.", "instructions": "Help."},
        },
    }
    members: list[Counting] = []

    def member(_spec: AgentSpec) -> Counting:
        members.append(Counting([Turn("helped")], Counted(7, 7)))
        return members[-1]

    ran = asyncio.run(run(
        AgentSpec.from_document(document, "boss"),
        Counting([Turn("asking", (ToolCall("helper", {"ask": "please"}),)), Turn("done")],
                 Counted(100, 5), Counted(200, 6)),
        "go", {}, ask_member=delegate_by_running(document, member),
    ))
    assert len(members) == 1 and members[0]._asked == 1
    assert [s.counted.prompt for s in ran.asked_of_the_model] == [100, 200]


def test_a_checking_stage_is_a_step_of_the_model_that_checked_and_is_paid_for_once() -> None:
    """The step's figures and the meter's are of the one transport that was asked.

    Mutation, measured: metering the working transport after a checking stage charges
    its last call twice and never charges the checker's, and fails this.
    """
    document = {
        "loops": {"twice": {"starts-at": "work", "steps": {
            "work": {"does": "think", "then": {"answered": "check"}},
            "check": {"does": "check-its-work", "then": {"answered": "done"}},
        }}},
        "agents": {"desk": {
            "description": "d", "instructions": "Work.", "loop": "twice", "model-for-checking": "a-better-model",
        }},
    }
    ran = asyncio.run(run(
        AgentSpec.from_document(document, "desk"), Counting([Turn("a"), Turn("b")], Counted(100, 5), costs=1.0),
        "go", {}, checking_transport=Counting([Turn("looks right")], Counted(300, 9), costs=10.0),
    ))
    asked = [s.counted.prompt + s.counted.completion for s in ran.asked_of_the_model]
    assert asked[:2] == [105, 309]
    assert ran.used.tokens == sum(asked)
    assert ran.used.money == 11.0


def test_a_cap_over_a_checking_model_nobody_prices_is_said_not_to_hold() -> None:
    """Its calls go on this run's meter, so a cap that cannot see them is not kept."""
    spec = desk(limits=Limits.from_mapping({"cost-per-request-under": "5 USD"}))

    def unmetered(checker: Any) -> tuple[str, ...]:
        working = Counting([DONE], Counted(100, 5), costs=1.0)
        return asyncio.run(run(spec, working, "x", TOOLS, checking_transport=checker)).unmetered

    assert "cost-per-request-under" not in unmetered(Counting([DONE], Counted(1, 1), costs=1.0))
    assert "cost-per-request-under" in unmetered(ReferenceTransport(Script([DONE])))


def test_a_resumed_run_is_one_trace_whose_times_never_go_back() -> None:
    """Parked, written out, and picked up in a process whose clock reads far less.

    Mutation, measured: not putting back when the first call began starts the third
    step at the end of the second, and fails this.
    """
    clock = iter(float(n) for n in range(1000, 1200))
    waiting = frozenset({"payments"})
    script = [READS, Turn("Paying.", (ToolCall("payments", {"amount": 40}),)), DONE]
    figures = [Counted(100, 5), Counted(200, 6), Counted(300, 7)]
    first = asyncio.run(run(
        desk(), Counting(script, *figures[:2]), "refund me", TOOLS, needs_approval=waiting,
        clock=lambda: next(clock),
    ))
    kept = Suspension.from_json(first.suspension.to_json())
    later = iter(n / 10 for n in range(0, 200))
    ran = asyncio.run(run(
        desk(), Counting(script, figures[2]), "refund me", TOOLS, needs_approval=waiting,
        resume=kept, answer=kept.answer(payments="yes"), clock=lambda: next(later),
    ))
    assert ran.halted == "final"
    steps = ran.as_traced("c", "desk")["steps"]
    assert [(s["step"], s["prompt-tokens"]) for s in steps] == [(1, 100), (2, 200), (3, 300)]
    times = [t for s in steps for t in (s["started-at-ms"], s["ended-at-ms"])]
    assert times == sorted(times) and times[0] == 0
    # The run went on working after its second call, up to the park, and that gap is kept.
    assert steps[2]["started-at-ms"] > steps[1]["ended-at-ms"]
    assert steps[:2] == first.as_traced("c", "desk")["steps"]


def test_a_clock_that_does_not_move_is_a_trace_of_no_time() -> None:
    ran = asyncio.run(run(
        desk(), Counting([READS, DONE], Counted(100, 5)), "x", TOOLS, clock=lambda: 5.0,
    ))
    steps = ran.as_traced("c", "desk")["steps"]
    assert [(s["started-at-ms"], s["ended-at-ms"]) for s in steps] == [(0, 0), (0, 0)]


# ─────────────────────────────────────────────── what nobody can count


def test_a_run_with_a_step_nobody_counted_has_no_trace_and_says_which() -> None:
    ran = asyncio.run(run(desk(), Counting([READS, DONE], Counted(100, 5), None), "x", TOOLS))
    assert ran.as_traced("c", "desk") is None
    assert why_no_trace(ran) == "nothing counted the tokens of step 2 of 2"
    stand_in = asyncio.run(run(desk(), ReferenceTransport(Script([READS, DONE])), "x", TOOLS))
    assert why_no_trace(stand_in) == "nothing counted the tokens of steps 1, 2 of 2"


def replying(monkeypatch: pytest.MonkeyPatch, body: dict[str, Any]) -> None:
    class Client:
        def __init__(self, **kw: object) -> None: ...
        async def __aenter__(self) -> "Client": return self
        async def __aexit__(self, *a: object) -> None: ...
        async def post(self, url: str, **kw: object) -> httpx.Response:
            return httpx.Response(200, json=body, request=httpx.Request("POST", url))

    monkeypatch.setattr(httpx, "AsyncClient", Client)


def test_a_remote_agents_run_has_no_trace_even_when_it_says_a_total(monkeypatch: pytest.MonkeyPatch) -> None:
    """One total is what `usage()` passes on. It is not what went in and what came out."""
    replying(monkeypatch, {"result": {
        "parts": [{"kind": "text", "text": "Done."}], "usage": {"totalTokens": 500, "cost": 0.01},
    }})
    ran = asyncio.run(run(AgentSpec(name="far", description="d", instructions="i"),
                          A2ATransport("http://far.test/"), "hello"))
    assert ran.used.tokens == 500, "the total was passed on, or this shows nothing"
    assert len(ran.asked_of_the_model) == 1
    assert ran.as_traced("c", "far") is None


# ─────────────────────────────── what each provider's own object holds


@pytest.mark.parametrize("usage, expected", [
    ({"total_tokens": 20}, None),
    ({"prompt_tokens": 12}, None),
    ({"prompt_tokens": 12, "completion_tokens": None}, None),
    ({"prompt_tokens": 12, "completion_tokens": 0}, (12, 0, None)),
    ({"prompt_tokens": 12, "completion_tokens": 8, "prompt_tokens_details": {"cached_tokens": 9}}, (12, 8, 9)),
])
def test_a_server_that_says_half_of_it_counted_nothing(
    monkeypatch: pytest.MonkeyPatch, usage: dict, expected: "tuple | None"
) -> None:
    """Mutation, measured: taking any `usage` block as a count answers 0 for the half
    the server left out, and fails the first three."""
    replying(monkeypatch, {"choices": [{"message": {"content": "hi"}}], "usage": usage})
    transport = OllamaTransport(model="any")
    asyncio.run(transport.model_call("s", [{"role": "user", "content": "x"}], []))
    said = transport.counted()
    assert (said and (said.prompt, said.completion, said.cache_read)) == expected


@pytest.mark.parametrize("told, expected", [
    ({"input_tokens": 100, "output_tokens": 5, "total_tokens": 105,
      "input_token_details": {"cache_read": 60, "cache_creation": 20}}, (100, 5, 60, 20)),
    ({"input_tokens": 100, "output_tokens": 5, "total_tokens": 105,
      "input_token_details": {"cache_read": 0}}, (100, 5, 0, None)),
    ({"input_tokens": 100, "output_tokens": 5, "total_tokens": 105}, (100, 5, None, None)),
    (None, None),
])
def test_langchain_is_heard_as_far_as_its_message_says(told: "dict | None", expected: "tuple | None") -> None:
    """LangChain's `input_tokens` is the sum of every kind of input, caches among it."""
    from langchain_core.messages import AIMessage

    async def answered(_messages: Any) -> AIMessage:
        return AIMessage(content="hi", usage_metadata=told)

    transport = LangChainTransport(Script([DONE]))
    transport.bound_for_request = lambda tools: SimpleNamespace(ainvoke=answered)  # type: ignore[method-assign]
    asyncio.run(transport.model_call("s", [{"role": "user", "content": "x"}], []))
    said = transport.counted()
    assert (said and (said.prompt, said.completion, said.cache_read, said.cache_write)) == expected


def test_the_agents_sdk_counts_caches_inside_its_input_and_silence_as_no_request() -> None:
    from agents.usage import Usage
    from openai.types.responses.response_usage import InputTokensDetails

    transport = OpenAIAgentsTransport(Script([DONE]))
    fields = {"cached_tokens": 60, "cache_write_tokens": 0}
    transport._model.usage = Usage(
        requests=1, input_tokens=100, output_tokens=5,
        input_tokens_details=InputTokensDetails(**{k: v for k, v in fields.items()
                                                   if k in InputTokensDetails.model_fields}),
    )
    said = transport.counted()
    assert (said.prompt, said.cache_read, said.cache_write) == (100, 60, None)
    transport._model.usage = Usage()
    assert transport.counted() is None


def test_pydantic_ai_is_heard_off_the_response_it_hands_back(monkeypatch: pytest.MonkeyPatch) -> None:
    """Mutation, measured: keeping only the two totals answers `None` for the cache."""
    from pydantic_ai import direct
    from pydantic_ai.messages import ModelResponse, TextPart
    from pydantic_ai.usage import RequestUsage

    async def answered(*a: Any, **kw: Any) -> ModelResponse:
        return ModelResponse(parts=[TextPart(content="hi")], usage=RequestUsage(
            input_tokens=100, output_tokens=5, cache_read_tokens=60))

    monkeypatch.setattr(direct, "model_request", answered)
    transport = PydanticAITransport(Script([DONE]))
    asyncio.run(transport.model_call("s", [{"role": "user", "content": "x"}], []))
    said = transport.counted()
    assert (said.prompt, said.completion, said.cache_read, said.cache_write) == (100, 5, 60, None)


def test_an_autogen_client_that_reports_nothing_counted_nothing() -> None:
    """Its clients write 0 and 0 for a response with no usage; no real call is that."""
    from autogen_core.models import RequestUsage

    transport = AutoGenTransport(Script([DONE]))
    transport._client._usage = RequestUsage(prompt_tokens=100, completion_tokens=0)
    assert (transport.counted().prompt, transport.counted().completion) == (100, 0)
    transport._client._usage = RequestUsage(prompt_tokens=0, completion_tokens=0)
    assert transport.counted() is None


def test_a_cache_read_is_part_of_the_prompt_that_reaches_the_trace() -> None:
    """Anthropic counts it beside its input, and the trace's prompt is everything sent.

    Mutation, measured: leaving cache reads out of the prompt fails this.
    """
    from anthropic.types import Usage
    from pact_adapters.transports.anthropic_transport import AnthropicTransport

    transport = AnthropicTransport(Script([DONE]))
    transport._counted = Usage(
        input_tokens=100, output_tokens=7, cache_read_input_tokens=900, cache_creation_input_tokens=50
    )
    ran = RunResult(output="")
    record(ran, transport, 0.0, 1.0)
    step = ran.as_traced("c", "desk")["steps"][0]
    assert (step["prompt-tokens"], step["prefix-tokens"]) == (1050, 900)
    json.dumps(step)
