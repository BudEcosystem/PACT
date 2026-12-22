"""Every public function in `src/` is named by something in `src/`.

The cheap half of the reachability question, and the half that actually caught
things. `test_a_reader_is_reachable_from_a_run.py` answers the hard question —
*is this reachable from an entry point* — by walking a call graph, and that walk
is **imprecise in the safe direction**: it cannot see through a module alias
(`_egress.grants`), a default argument (`measure: Measure = estimate`), a dict
of handlers (`READERS[kind](artifact)`) or duck-typed dispatch. Twenty-two live
functions currently read as dead there, and a list of twenty-two declared
exceptions saying *"the tool is imprecise here"* would rot on contact.

This asks a question the source answers exactly: **does any file in `src/` so
much as mention this name?** No graph, no types, no inference — a name that
appears nowhere but its own `def` is called by nothing, and no amount of
imprecision changes that.

It is worth its own file because it found three:

* `harness.delegate_by_running` — scoring ran every eval case with no
  `ask_member`, so a team agent's delegations parked and each case scored as
  "did not answer".
* `optimising.measured` — AC-3.5's *"by a declared margin"*, computed and shown
  to nobody.
* `providers.coverage` — AC-4.1's *published* matrix, published nowhere.

Each had a full test file of its own and passed every assertion in it. Being
tested is not being reached, and that is the defect this repository is written
against.
"""

from __future__ import annotations

import ast
from pathlib import Path

import pytest

SRC = Path(__file__).resolve().parents[1] / "src" / "pact_adapters"

#: Public functions deliberately called by nothing here, each with the reason.
#:
#: A name in this map is a DECISION. It may only be added with a sentence saying
#: why the source is right not to call it, and `test_no_declared_exception_has
#: _gained_a_caller` deletes it again when one appears — a list of what must stay
#: uncalled cannot notice a fix.
HOST_API: dict[str, str] = {
    # PACT Core (docs/100): the three doors a host opens. Nothing in `src/`
    # calls them because nothing in `src/` is a host: a session is opened, a
    # plan sealed and a cell asked for by whoever runs the workspace.
    "session.compile_plan": (
        "checks a workspace once and seals it into a plan (the pre-compiled way to run, "
        "docs/100 §6.4), for a host that deploys what was reviewed"
    ),
    "cells.act_by_a_cell": (
        "has an agent answer by writing a cell of PACT Core, checked at the session's door "
        "before it is carried out (docs/100 §4.5), for a host that runs agents"
    ),
    "cells.callers_of": (
        "what a cell's calls reach on PACT's own harness: a tool by the host's function, an "
        "agent by `harness.run`. The host hands it to `act_by_a_cell`"
    ),
    # docs/96 §D: `turns:` lowered to Pydantic AI's own messages. The reference
    # harness keeps a conversation in its own dialect and has no Pydantic AI
    # history to put them in (pact_agent refuses `message_history=`); a host on
    # Pydantic AI (budflow-core's `authored_turns`) sends them as `message_history`.
    "pydantic_ai_turns.messages_of": (
        "an agent's, a variant's or a case's turns as Pydantic AI messages, for a host on "
        "Pydantic AI to send as `message_history`"
    ),
    # 02W §2.13: a sampled frame is drawn from finished LIVE runs. The reference
    # harness keeps no runs, so nothing in `src/` samples; a runtime that keeps
    # them (budflow-core's `budflow test --population sampled-frame`) asks this
    # of each run's id, so every runtime puts the same runs to review.
    "populations.in_sample": (
        "whether a finished live run is in a `sample:` share, by its own id, for a "
        "runtime that keeps runs; the harness keeps none"
    ),
    # D24: PACT declares a port and the runtime connects it. The reference
    # harness serves no port, so nothing in `src/` lists them; a runtime that
    # does (budflow-core's `budflow serve`) reads every port through this one.
    "ir.ports_of": (
        "every port the workspace declares, for a runtime that serves them; the "
        "harness serves none"
    ),
    # `learning.models:` names the model that writes proposals (`reflector`).
    # PACT's own `pact-improve` asks the model it scores with, so nothing in
    # `src/` looks a role up; a runtime that binds the author's reflector
    # (budflow-core's `budflow learn`) reads it here.
    "learning.model_for": (
        "the `learning.models:` row for a role, for a runtime that binds the "
        "author's reflector; `pact-improve` proposes with the model it scores on"
    ),
    # 02P §8.1, 02W §2.16: governed run-time composition. The reference harness
    # has no tool that brings an agent in while a run works, so nothing in
    # `src/` starts one; a runtime that offers `may-start:` (budflow-core) asks
    # these two before each start, so the bounds are read the same way wherever
    # an agent is brought in.
    "delegation.refused_start": (
        "why a `may-start:` start is refused (`starts-at-most:`, `nests-at-most:`), "
        "for a runtime that brings agents in; the harness starts none"
    ),
    # Law 8 at instantiation: the documents a run's own definitions are
    # checked as. The reference harness instantiates none (it starts no
    # helper, loads no skill a run wrote and runs a snippet in a room without
    # a check); a runtime that does (Bud Meta Harness) builds these documents
    # and holds them to `check_document`, so both check the same document.
    "checking.with_helper": (
        "the document a `narrowed-new` helper is checked as, for a runtime that starts one; the harness starts none"
    ),
    "checking.with_skill": (
        "the document a skill a run wrote is checked as, for a runtime that loads one; the harness loads none"
    ),
    "checking.with_program": (
        "the document a `run-code` snippet is checked as, for a runtime that checks one; the harness checks none"
    ),
    # The question a run-level wait puts, by its reason. The reference harness
    # asks through its own `Gate` (`asking.for_call`) and never needs the name;
    # a runtime that builds the ask itself (budflow-core parks a conversation too
    # long to send on `context-policies.<p>.asks`) reads it here, the same reading
    # `PauseRule.from_document` makes.
    "suspension.question_for": (
        "the question a wait that is not about one call puts, by reason, for a "
        "runtime that builds that ask itself; the harness asks through its Gate"
    ),
    # 02P A4. A return type is per ACTION, and the only things in this port that
    # build Pydantic AI tools (`build_agent`, the transport) offer one tool per
    # PACT tool, with the action as an argument — so there is no tool definition
    # here an action's schema could sit on. A host that offers each action as its
    # own tool (an MCP server's tools, filtered to the declared actions) is the
    # caller, and it is outside `src/` by construction.
    "pydantic_ai_interop.return_schema_for": (
        "what one action hands back, as a `ToolDefinition.return_schema`, for a "
        "host that offers each action as its own tool; nothing in `src/` does"
    ),
    # The wall between this port and another one. Nothing in `src/` calls it
    # because nothing in `src/` DRIVES a second implementation — that is what a
    # conformance suite does, and what any host comparing two runtimes does.
    #
    # It is here rather than written out at each caller because it was written
    # out at each caller: five copies of one line across five test files, and
    # four of `ToolSpec`'s six fields fell off the wall between them. A model on
    # the second port was told a tool exists and never what it takes, and a
    # `bind:` line — whose whole promise is that the model cannot see or change
    # the argument — arrived as nothing at all and was reported as nothing at
    # all. Same standing as `SUPPLIED_BY_THE_HOST` one level out: a boundary
    # stated once, so the next field to cross it does so by existing.
    "ports.tool_payload": (
        "what a tool looks like to another port; called by whoever drives one, "
        "never from a run"
    ),
    # The two halves of AD-85's review, and the same shape `interceptors.guard`
    # has one entry down: nothing in `src/` calls them because nothing in `src/`
    # is a host, and both are things a host puts in front of a PERSON.
    #
    # `review_needed` decides who must sign and what the approval surface must
    # say. AD-89 makes a human-authored commit the approval record and leaves
    # `pact approve` unbuilt, so the surface itself is the host's — this port
    # holds the RULES, which is the §4 declared-and-delegated split every other
    # governance line in the format already makes.
    #
    # `may_bind` is the resolver's, for the same reason: §8.5 requires removal to
    # be as expressible as addition, and the thing that must refuse a revoked
    # digest is whatever writes the lockfile.
    #
    # The residual is written down in `docs/41` §0.1 rather than hidden here:
    # `Learner` has no tool-proposal shape yet, so nothing in this port yet
    # ROUTES a self-authored tool to this review.
    "authoring.review_needed": (
        "who must sign for a tool an agent wrote for itself, and the sentence the "
        "approval surface must carry. The surface is the host's (AD-89), so "
        "nothing in `src/` calls this — what `src/` holds is the rule"
    ),
    "authoring.may_bind": (
        "whether a resolver may bind a self-authored tool at all. A revoked "
        "digest is refused by whatever writes the lockfile, which is not this "
        "port"
    ),
    "interceptors.guard": (
        "the typed escape hatch §5.5 requires every mechanism to have. A host "
        "embedding the harness expresses a condition the sentence vocabulary "
        "does not yet carry, in its own process — and its own docstring says "
        "**not an authoring path**. Nothing in `src/` calls it because nothing "
        "in `src/` is a host; `Chain.from_document` is what an author reaches, "
        "and it takes no code. A public function with no internal caller is "
        "normally dead, and this is the one shape where it is the point"
    ),
    # The five parts of the Pydantic AI crossing that need something `src/`
    # does not have: a live SDK object, or somewhere to put a file. Each is
    # exercised by `test_both_directions_of_the_one_framework_that_writes_agents
    # _down.py`, so "no internal caller" here is not "no caller".
    "pydantic_ai_live.from_pydantic_ai_agent": (
        "takes a live `pydantic_ai.Agent`. Nothing in `src/` can call it because "
        "nothing in `src/` HAS one — the caller built it by importing their own "
        "module in their own process, which is the whole reason this door exists "
        "beside `from_pydantic_ai_spec`: D17 and D23 forbid PACT executing an "
        "author's code to find out what their agent is, and reading an object it "
        "was handed is not that"
    ),
    "pydantic_ai_interop.build_agent": (
        "returns a live `pydantic_ai.Agent`. A run inside PACT goes through "
        "`transports/pydantic_ai_transport.py`, where PACT owns the loop "
        "(decision 5) — so nothing on the run path wants this, and wiring it "
        "there would be the harness handing its loop to a framework. It is for "
        "the host that wants the agent in THEIR stack"
    ),
    "pydantic_ai_interop.usage_limits_for": (
        "builds the `UsageLimits` for a run that PACT's harness is not driving. "
        "`UsageLimits` is an argument to `Agent.run()`, not part of an agent, so "
        "there is nothing in `src/` to pass it to — the host that called "
        "`build_agent` is what calls `run`. PACT's own runs enforce these "
        "ceilings in `limits.py`, which is why this is not a second enforcer"
    ),
    "pydantic_ai_live.tool_files_for": (
        "returns the BODY of one `tools/<name>.yaml` per tool a live agent "
        "holds (`pydantic_ai_trees.imported_agent` reads them once with the agent, "
        "through `pydantic_ai_live.imported`). It is not called here because writing an author's files is not "
        "something an adapter may do — P-1 says an adapter is handed a document, "
        "and `exploding` is the one module whose job is to create author files. "
        "The host writes what this returns, or a person reads it"
    ),
    "pydantic_ai_live.resource_file_for": (
        "returns the BODY of the one `resources/<name>.yaml` those tool files "
        "connect to, and its endpoint is a name only the HOST knows — the "
        "platform team publishes it and nothing in a Pydantic AI agent carries "
        "it, so there is no caller in `src/` that could supply the argument. "
        "Same reason as `tool_files_for` for why it does not write the file"
    ),
    # The MCP bridge, for the same reason as the four above and one more: PACT's
    # own run never opens a connection. It PARKS on one — the consent is a `Rule`
    # in the gate and `harness.run` stops there — so a caller in `src/` would be
    # the harness reaching past its own gate to the thing the gate guards.
    "mcp_bridge.mcp_toolset_for": (
        "returns a live `pydantic_ai.mcp.MCPToolset` per server, built from an "
        "address and a credential only the HOST can resolve — `endpoint:` and "
        "`auth.by-reference:` are references a platform team publishes and a "
        "spec file may hold neither value, so nothing in `src/` could supply the "
        "two callables this takes. PACT's own harness parks on the connection "
        "consent rather than opening the connection"
    ),
    # AD-71's host half. Each of these needs the one thing `src/` structurally
    # cannot have: text or a tool list that arrived over a live MCP connection,
    # on the host's machine, AFTER `pact check` finished. That is the whole
    # reason AD-71 exists — the words were not in the tree a reviewer read.
    "calling.tool_impls_for": (
        "turns the agent's `connect:` tools into implementations `harness.run` "
        "can call, keyed by an open client per server. Nothing in `src/` holds a "
        "client: PACT's own run PARKS on the connection consent rather than "
        "opening the connection, so the harness reaching past its own gate to "
        "build one would be the gate guarding nothing"
    ),
    "mcp_bridge.check_snapshot": (
        "holds what a server published against the author's `tool-snapshot-*` "
        "lines. The published half arrives over a live session after the loader "
        "has finished, so nothing in `src/` has it to check — which is exactly "
        "why AD-71 puts the pin in the tree and the comparison in the host's "
        "hands rather than in the loader"
    ),
    "a2a_bridge.check_card": (
        "holds a remote agent's card against the tree: the skills its tools ask "
        "for and the `tool-snapshot-*` pin. The card arrives over a live "
        "connection to an agent somewhere else, on the host's machine, after "
        "`pact check` has finished, and PACT's own run parks on the consent "
        "rather than connecting, so nothing in `src/` has a card to check"
    ),
    "mcp_bridge.assemble_instructions": (
        "puts authored instructions first and external regions after, so the "
        "AD-71 order cannot be got wrong by a caller who forgets. The harness "
        "does not call it because it places external text one position later — "
        "after the written procedures, since AD-78 makes a `SKILL.md` body the "
        "policy itself. Both now share the one fence, `fenced_regions`, so what "
        "differs between them is the placing and nothing else; this is the same "
        "guarantee for a host assembling a prompt outside `_system_for`"
    ),
    # 96 §E. What a run does when a server changed: the live listing arrives at
    # connect time on the host's machine, exactly as for `check_snapshot`.
    "mcp_bridge.when_it_changed": (
        "decides what a run does when what a server publishes at connect time "
        "differs from the `published:` block `pact-sync` recorded — with every "
        "change an approval rests on stopping the run whatever `if-it-changes:` "
        "says. The live listing arrives over a session the host holds, after "
        "`pact check` has finished, so nothing in `src/` has it to compare"
    ),
    # 96 §B4. Measuring a DeepEval benchmark asks a SERVED model hundreds of
    # questions and downloads the benchmark's own dataset; PACT serves no model,
    # so the runtime that does (Bud Agent Flow's `budflow benchmark run`) calls it.
    "benchmarks.run_deepeval": (
        "runs one of DeepEval's own benchmarks against a model a runtime serves and "
        "answers the figure on the benchmark's scale. PACT serves no model and fetches "
        "no dataset, so nothing in `src/` has a model to measure"
    ),
    # 96 §A6. PACT's harness carries no audio stream; the host's voice
    # transport does, and this is what it is handed.
    "voice.plan_for": (
        "turns an agent's `voice:` lines and the catalogue into the plan a host's "
        "voice transport carries out — which models listen, think and speak, "
        "whether the caller may talk over it, and whether the sound is kept. "
        "Nothing in `src/` opens an audio stream for it to steer"
    ),
    "mcp_bridge.check_against_authored": (
        "compares the tool list a server publishes AT CONNECT TIME against what "
        "the author wrote. Nothing in `src/` has the first half: it arrives over "
        "a live MCP session, on the host's machine, after `pact check` has "
        "finished — which is exactly why the check cannot live in the loader and "
        "has to be offered to whoever holds the connection"
    ),
    # WP-39, 02P G1. A built pydantic-graph `Graph` is a live Python object, as an
    # `Agent` is: only a process that runs the author's module holds one, and PACT's
    # commands run no author's module. budflow-core's `budflow import --as graph` runs
    # it and hands the graph here, as it hands a live agent to `imported_agent`.
    "pydantic_graph_reading.workflow_of": (
        "a built graph read as a workflow, for a host that ran the module that built it; "
        "PACT's commands run no author's module"
    ),
    # The 03 §B.2 lowering is the export G1's test reads back (export then import is
    # the identity). A runtime that hands a workflow to pydantic-graph as a whole
    # graph lowers it here; budflow-core's compiler lowers each block for a run
    # instead (each `each`, `repeat` and `together` a graph of its own in one step).
    "pydantic_graph_lowering.graph_of": (
        "a workflow as the structure of one built graph, for a runtime that hands it to "
        "pydantic-graph whole; the reference harness runs no workflow"
    ),
    # docs/101 §11, docs/102 §15: the serving tables decided in this port. A
    # deployment is the host's: the harness calls a served model and never
    # builds, checks or changes what serves it, so no run reaches these.
    # `tests/serving_kit.py` replays every row of the tables through them.
    **{
        name: (
            f"{what}, for a host in Python that writes, reviews or runs deployments; PACT's "
            "harness calls a served model and never decides how one is served"
        )
        for name, what in {
            "amounts.decide_quantity": "how one figure of a request's size reads",
            "amounts.decide_rate": "how a promised rate reads",
            "amounts.decide_admission": "whether admission needs a memory line and what one may be",
            "amounts.decide_pace": "how a promised pace reads",
            "cadences.decide_cadence": "whether a hand-off may cross two pools",
            "layouts.decide_layout": "whether a parallel layout fills a unit's devices",
            "shares.decide_share": "whether pools that share a device fit on it",
            "replicas.decide_replicas": "whether replica bounds and ratios can all hold",
            "devices.decide_device": "which device classes have what a pool asks for",
            "budget.decide_weights": "how many bytes a model's weights take",
            "budget.decide_unit": "whether a unit's devices hold its weights and engine",
            "budget.decide_hardware": "whether a machine can run a model served on it",
            "planner.decide_change_class": "the class of a changed field of a deployment",
            "planner.decide_topology": "whether a changed field changes the topology",
            "planner.decide_platform_input": "whether a changed lock input is the platform's",
            "planner.decide_lock_input": "what a changed lock input does, and to which pools",
            "planner.decide_starts_nothing": "whether a field bound at start starts no unit",
            "planner.decide_diffed": "whether two revisions are compared on a field",
            "planner.decide_drift_family": "how an out-of-band write is reported and met",
            "planner.decide_writer": "the one writer of a field while it serves",
            "planner.decide_gate_need": "the eval gate a change of a deployment has to pass",
            "planner.decide_ir_row": "what a deployment's path becomes in the optimiser's IR",
            "planner.decide_backoff": "how long before a refused proposal is made again",
            "planner.decide_ceiling": "the measured quantity an agent's ceiling is held on",
            "planner.decide_minimum_cases": "the fewest eval cases a suite needs to vouch for a change",
            "planner.decide_worth_it_over": "the least a proposal has to improve by to be put to its owner",
            "planner.decide_proposal_target": "who merges a proposal and whether it may land without them",
        }.items()
    },
    "resolve.bind_measured": (
        "whether a demand binds to a row on its measured figures: a run binds before anything "
        "is measured, and only a host holds the catalogue `pact show` prints and the reuse a "
        "resolved deployment gives"
    ),
}


def _names_in(tree: ast.Module) -> set[str]:
    """Every identifier this file mentions in a way that could reach a function.

    Deliberately over-broad. A bare `ast.Name` counts, because a function handed
    somewhere without being called — a default argument, a dict of handlers, a
    callback — is used. So does an aliased import: `from .providers import
    coverage as metric_coverage` is what wires the metric matrix into the
    conformance report, and a checker that missed it would have reported a
    freshly-wired mechanism as dead. It did, on its first run.
    """
    found: set[str] = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Name):
            found.add(node.id)
        elif isinstance(node, ast.Attribute):
            found.add(node.attr)
        elif isinstance(node, ast.ImportFrom):
            for alias in node.names:
                found.add(alias.name)
    return found


def _public_functions() -> dict[str, str]:
    """`{bare name: qualified}` for every module-level public `def` in `src/`.

    Module-level only. A method's name is shared across classes and reached
    through a receiver this cannot type, so asking the same question of methods
    would answer it wrongly — which is the failure this file exists to avoid
    repeating.
    """
    found: dict[str, str] = {}
    for path in sorted(SRC.rglob("*.py")):
        for node in ast.parse(path.read_text()).body:
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                if not node.name.startswith("_"):
                    found[node.name] = f"{path.stem}.{node.name}"
    return found


def _mentioned() -> set[str]:
    seen: set[str] = set()
    for path in sorted(SRC.rglob("*.py")):
        seen |= _names_in(ast.parse(path.read_text()))
    return seen


def test_no_public_function_is_named_by_nothing() -> None:
    """The check itself.

    A function nothing names is either dead — delete it — or a mechanism that
    shipped inert, which is worse, because it looks finished and its tests pass.
    """
    functions = _public_functions()
    named = _mentioned()
    orphans = sorted(
        q for name, q in functions.items()
        if name not in named and q not in HOST_API
    )
    assert not orphans, (
        "public function(s) nothing in `src/` names:\n  "
        + "\n  ".join(orphans)
        + "\n\nEach is either dead — delete it — or a mechanism that shipped "
        "inert. Wire it to something an author can type, or add it to HOST_API "
        "with the reason the source is right not to call it."
    )


def test_the_check_is_looking_at_something() -> None:
    """A walk over an empty tree passes everything above.

    The first version of this file resolved `SRC` one directory too high and
    found no functions at all, which is a green suite asserting nothing — the
    exact failure mode it was written to catch, one level up.
    """
    functions = _public_functions()
    assert len(functions) > 80, f"only found {len(functions)} public functions"
    assert "run_pipeline" in functions, sorted(functions)[:20]
    assert len(_mentioned()) > 400, len(_mentioned())


@pytest.mark.parametrize("name", sorted(HOST_API))
def test_no_declared_exception_has_gained_a_caller(name: str) -> None:
    """The other direction, without which HOST_API only ever grows.

    A list of what must stay uncalled cannot notice a fix. If something starts
    calling `guard`, the row is now describing a state that ended, and a register
    that can be wrong about its own subject is what this repository has most of.
    """
    bare = name.split(".")[-1]
    assert bare in {n for n in _public_functions()}, (
        f"HOST_API names `{name}`, which is not a public function in `src/` — "
        f"delete the row"
    )
    assert bare not in _mentioned(), (
        f"`{name}` is excused as a host-only entry point and something in "
        f"`src/` now names it. Delete the HOST_API row: it is reached."
    )


def test_every_declared_exception_says_why() -> None:
    """A row whose reason is a shrug is a row nobody can check."""
    thin = sorted(k for k, why in HOST_API.items() if len(why.split()) < 15)
    assert not thin, f"{thin} are excused without a reason anybody can weigh"
