"""An agent called from a cell or a workflow that answers on running out is read as having run out, with its answer.

`when-it-runs-out: answer-with-what-it-has` makes one more request with no tools and hands its reply back as the
run's answer. A host that runs agents for a workflow (`cells.callers_of`) wraps that answer in `RanOut`, so the
stage says `ended: ran-out` and goes on with it. It did so only when the answer had fields: an agent that declares
no `answers-with:` answers in `RunResult.output` alone, its `answer` is empty, and the host read "ran out and
answered" as "did not answer" and failed the call. The run could not say which it was, since an empty `answer` is
also what a closing reply its checks refused leaves (`Reached.unanswered`). `RunResult.answered_on_running_out`
says it: set only when the closing reply was handed back.
"""

from __future__ import annotations

import asyncio
import sys
from pathlib import Path
from typing import Any

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))
sys.path.insert(0, str(Path(__file__).resolve().parent))

from pact_adapters.cells import callers_of  # noqa: E402
from pact_adapters.harness import ToolCall, run  # noqa: E402
from pact_adapters.ir import AgentSpec  # noqa: E402
from pact_adapters.script import Script, Turn  # noqa: E402
from pact_adapters.transports.mock import ReferenceTransport  # noqa: E402
from pact_adapters.workflow_runtime import RanOut  # noqa: E402
from trees import shown  # noqa: E402

WORKSPACE = """\
workspace "Lookups"
  description: Clerks with a ceiling on lookups.

resource office
  resource-kind: mcp-server
  endpoint: host/office
  description: Where the ledger is reached.

tool ledger
  description: The office ledger.
  connect: office
  actions:
    look:
      description: Read one entry.
      reads-only: yes
      takes:
        entry: text

agent plain
  description: Looks entries up, and answers in words with what it has when its lookups run out.
  uses ledger
  at most 2 tool calls
  when it runs out: answer with what it has
  instructions: Look up what you are asked about in the ledger.

agent shaped
  description: Looks entries up, and answers with the entries it found when its lookups run out.
  uses ledger
  gives found: list of text
  at most 2 tool calls
  when it runs out: answer with what it has
  instructions: Look up what you are asked about in the ledger.

agent stops
  description: Looks entries up, and stops and says so when its lookups run out.
  uses ledger
  at most 2 tool calls
  when it runs out: stop and say so
  instructions: Look up what you are asked about in the ledger.
"""


def look(entry: str) -> Turn:
    return Turn("", (ToolCall("ledger", {"action": "look", "entry": entry}),))


def ledger(args: dict[str, Any]) -> str:
    return f"{args.get('entry')} is there"


def document(tmp_path: Path) -> dict[str, Any]:
    (tmp_path / "lookups.pact").write_text(WORKSPACE, encoding="utf-8")
    return shown(tmp_path)


def call(tmp_path: Path, agent: str, turns: list[Turn]) -> Any:
    doc = document(tmp_path)
    callers = callers_of(lambda: doc, {"ledger": ledger}, lambda spec: ReferenceTransport(Script(turns)))
    assert callers.agent is not None
    return asyncio.run(callers.agent(agent, {"entries": "a, b, c"}))


def ran(tmp_path: Path, agent: str, turns: list[Turn]):
    spec = AgentSpec.from_document(document(tmp_path), agent)
    return asyncio.run(run(spec, ReferenceTransport(Script(turns)), "Look up a, b and c.", {"ledger": ledger}))


def test_a_reply_in_words_on_running_out_is_an_answer_given_on_running_out(tmp_path: Path) -> None:
    said = call(tmp_path, "plain", [look("a"), look("b"), Turn("a and b are there; c was not looked up.")])
    assert said == RanOut({"answer": "a and b are there; c was not looked up."})


def test_an_answer_with_fields_on_running_out_is_still_one(tmp_path: Path) -> None:
    said = call(tmp_path, "shaped", [look("a"), look("b"), Turn('a and b are there.\n- found: ["a", "b"]')])
    assert said == RanOut({"found": ["a", "b"]})


def test_a_closing_reply_that_never_fits_is_no_answer(tmp_path: Path) -> None:
    # Asked again once, and the second reply does not fit either.
    turns = [look("a"), look("b"), Turn("a and b, I think."), Turn("Still a and b.")]
    with pytest.raises(RuntimeError, match="shaped did not answer"):
        call(tmp_path, "shaped", turns)


def test_an_agent_that_stops_and_says_so_did_not_answer(tmp_path: Path) -> None:
    with pytest.raises(RuntimeError, match="stops did not answer"):
        call(tmp_path, "stops", [look("a"), look("b"), look("c")])


def test_the_run_says_it_answered_on_running_out_only_when_it_handed_the_closing_reply_back(tmp_path: Path) -> None:
    answered = ran(tmp_path, "plain", [look("a"), look("b"), Turn("a and b are there.")])
    assert answered.stopped_by is not None and answered.answered_on_running_out
    assert answered.output == "a and b are there." and answered.answer == {}
    refused = ran(tmp_path, "shaped", [look("a"), look("b"), Turn("a and b, I think."), Turn("Still a and b.")])
    assert refused.stopped_by is not None and not refused.answered_on_running_out and refused.answer == {}
    finished = ran(tmp_path, "plain", [look("a"), Turn("a is there.")])
    assert finished.stopped_by is None and not finished.answered_on_running_out
    stopped = ran(tmp_path, "stops", [look("a"), look("b"), look("c")])
    assert stopped.stopped_by is not None and not stopped.answered_on_running_out
