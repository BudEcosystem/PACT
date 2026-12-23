"""A dead field name is inert. A dead choice value is *recommended*.

`test_every_field_has_a_reader.py` holds every field an author can write. It says
nothing about the values inside a closed choice, and that is the column that has
been growing fastest: 147 values across 45 lists.

The asymmetry is the whole argument. A field nothing reads is silent — an author
has to have typed it for it to matter. A VALUE nothing reads is *taught*: type a
near-miss and the checker prints the whole legal list back as its `fix:` line, so
a value nothing honours is offered to every author who makes a typo near it. That
is R24's defect — a setting nothing can use — arriving through the one construct
the field-level instrument cannot see.

**Why this is sequenced last.** Measured, it is dark on most of a plan's new
values on the day they land, because the value ships in the schema before the arm
that reads it. Run first it is a blocker with a test's name; run last it is a
guard.

**Values are matched as LITERALS only.** A choice is compared as a string —
`"durable-execution"`, `'p95'` — and never bound to an identifier, so the
identifier half of `reader_exists` would only add false positives. `max` and
`mean` are ordinary English words and `single`, `delete` and `get` are common
method names; matching them as bare identifiers would have reported every one of
them as read, including the two that were genuinely broken.

**A word can be honoured without being spelled.** Serving brought three ways,
and each is a claim this file checks, not one it takes on trust:

* `COMPARED_AS_DATA` — the code takes whatever word was written and compares it
  with another word that was written (`m.statistic == c.statistic`). Every word
  of the field works, one added tomorrow included.
* `BY_ELIMINATION` — the code asks about the other words, and this one is what
  is left (`_ => Outcome::Unroutable`). True only of the words named: a new
  word would fall in the same arm unnoticed, so it is not covered.
* `host_only_register.PASSED_ON` — a host's word that PACT carries to the piece
  that acts on it, held to the row or the code that carries it.
"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

import pytest
import yaml

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))
sys.path.insert(0, str(Path(__file__).resolve().parent))

from host_only_register import PASSED_ON  # noqa: E402
from shipping_code import holds  # noqa: E402
from test_every_field_has_a_reader import corpus, sources  # noqa: E402

from pact_adapters.loader import pact_binary  # noqa: E402

REPO = Path(__file__).resolve().parents[3]
SCHEMA = yaml.safe_load((REPO / "spec/schema.yaml").read_text())["groups"]

#: Fields whose VALUES are honoured somewhere other than this repository, each
#: with the reason — the same register `DELEGATED` is one level up, and read the
#: same way: a line here is a claim that somebody else acts on the word, and it
#: is reviewable precisely because it is written down.
#:
#: Per FIELD and not per value, because the reason is a fact about the field. A
#: list of individually-excused values is a list nobody reads.
SOMEBODY_ELSE_ACTS_ON_THE_WORD: dict[str, str] = {
    # §4 — declared here, kept by the store the host supplies.
    "state.lasts": "the store decides how long a value survives",
    "state.never-from": "the store refuses a write from a source this names",
    "workspace.durability": "what the system running this keeps when a run stops part-way",
    "action.same-request-key-across": "a scope wider than one run is kept outside it",
    # §4 — a carried program (P6). PACT declares which kind of program this is
    # and which kinds a locked room can run; the HOST is what starts one, because
    # nothing in this distribution ever opens a body. The words are held against
    # EACH OTHER at check time (`crates/pact-loader/src/programs.rs`) — a program
    # written for a kind no room here hosts is refused where the author is — and
    # what no check can do is run it.
    "program.engine": "the host runs the program; PACT records which kind it is",
    "program.determinism": "the host decides whether an answer may be replayed",
    "resource.engines": "the locked room is the host's; PACT records what it says it can run",
    # docs/102 §9.3 — the platform's own word for each is data, in the
    # substrate record's `spellings.image-pull`; a render writes that word.
    "cluster.image-pull": "the platform that starts a pod fetches its image; the substrate record spells each word for it",
    # §4 — the host makes the call and schedules the work.
    "tool.method": "the host makes the HTTP call; PACT records which verb it is",
    "port.if-still-running": "the scheduler decides what to do with an overlapping run",
    # 02W §2.8, §2.9: words a runtime acts on when it reaches a person, hears
    # an event or keeps a timer; PACT records them and the loader holds where
    # each may be written.
    "port.if-missed": "the scheduler decides what to do about a time that passed while nothing ran",
    "question.urgency": "the host reaches the answerer through their own way of being reached, this soon",
    "question.counts-events-from": "the runtime's inbox of events decides which arrivals a wait hears",
    "learning.review": "the host schedules the review cycle",
    "learning.needs-a-person-to-approve": "the host routes each kind of change to a person",
    # HALF DELEGATED, and the row said "the host decides" of a field this port
    # branches on: `may_apply_without_a_person` reads
    # `keep-only-if: a-person-approves-it` and refuses to apply anything without
    # one (learning.py). What is the host's is the OTHER value —
    # `scores-higher-on-evals` names a bar that only a run with a live model can
    # clear, so nothing here can decide it either way.
    #
    # The distinction matters because a wrong excuse blinds the guard: registered
    # as wholly delegated, a THIRD choice added to this field would be exempted
    # in silence, while the code really does branch on the word.
    "learning.keep-only-if": (
        "`a-person-approves-it` is read here and refuses every automatic apply; "
        "`scores-higher-on-evals` is the host's, since only a run against a live "
        "model can clear that bar"
    ),
    # 02W — a workflow's words that its runtime, not this port, acts on. The
    # Python side reads each one into `ir.WorkflowSpec`; nothing here runs a
    # workflow, so nothing here branches on the word.
    "workflow.published-as": (
        "the host publishes a flow as a tool, an MCP tool, an A2A agent or an API, built "
        "from its `accepts:` and `answers-with:`; PACT records which ways in were asked for"
    ),
    "moment.counted-in": (
        "the runtime that keeps a workflow's clock counts business days against the "
        "workspace's `calendar:`; PACT records which count the author meant"
    ),
    "ownership.locked": (
        "the release service holds a lock when a version is published (02W §2.14); "
        "a run never reads it"
    ),
    # A7 — PACT does not retrieve, embed, index or chunk.
    "knowledge.split-by": "the retrieval runtime breaks a document up",
    "knowledge.looked-up-by": "the retrieval runtime finds the passages",
    # Read as DATA rather than as a literal, which is the point of B15: the
    # loader compares the author's word against `satisfied-by:` in the schema, so
    # the word appears in `spec/schema.yaml` and in no Rust source.
    "tool.available-when": "compared against `satisfied-by:` in the schema, not against a literal",
    "skill.available-when": "compared against `satisfied-by:` in the schema, not against a literal",
    "resource.available-when": "compared against `satisfied-by:` in the schema, not against a literal",
    # Published to a host that acts on them; PACT records the author's choice.
    "model.tier": "a label a host uses to pick between rows in its own price list",
    "model-can.tool-calling": "what a transport can do, compared against the model's own row",
    "resource.resource-kind": "the host connects to the thing this names",
    "settings.thinking": "the transport turns this into whatever its provider calls it",
    "case.split": "the learning loop's own split, honoured by whoever runs the cycle",
}


@dataclass(frozen=True)
class InCode:
    """Lines of shipping code that honour a word without spelling it."""

    #: Where the word is taken from the document: the line names the field.
    takes: tuple[str, str]
    #: Where it is compared, looked up, or left over.
    acts: tuple[str, str]
    #: For what is left over: the words this is true of, and no others.
    words: tuple[str, ...] = ()


_BUILD = "crates/pact-loader/src/serving/resolved/build.rs"
_EXPOSURE = "crates/pact-loader/src/serving/exposure.rs"
_GATEWAY = "crates/pact-render/src/targets/inference_gateway.rs"

COMPARED_AS_DATA: dict[str, InCode] = {
    # A model row's `serves:` is held to the `api:` of the deployment it names.
    "served-by.serves": InCode(
        (_EXPOSURE, 'let said = words(line.get("serves"));'),
        (_EXPOSURE, "said.iter().filter(|s| **s != api)")),
    # Looked up in the target record's `spellings.apis`; one the record does not
    # spell is said to be unrendered.
    "route.api": InCode(
        (_BUILD, 'api: text(r, "api"),'),
        (_GATEWAY, 'self.spelling("apis", api, "path-type")')),
    # Looked up in `spellings.protocols`; one the record does not spell is refused.
    "engine-port.protocol": InCode(
        (_BUILD, 'protocol: text(p, "protocol")'),
        (_GATEWAY, 'self.spelling("protocols", &protocol, "app-protocol")')),
    # What a kind of work is sized by is held to the quantities the load says.
    "work-kind-token.sized-by": InCode(
        ("crates/pact-loader/src/serving/load.rs", 'words(d.token.node.get("sized-by"))'),
        ("crates/pact-loader/src/serving/load.rs", ".filter(|q| vocabulary.contains(q) && !said.contains(q))")),
    # A work's unit is held to the one its engine's record counts that kind of work in.
    "work.counted-in": InCode(
        ("crates/pact-loader/src/serving/load.rs", '.and_then(|w| w.get("counted-in"));'),
        ("crates/pact-loader/src/serving/load.rs", "if says == counts || !told.insert(&d.work)")),
    "work-kind-token.counted-in": InCode(
        ("crates/pact-loader/src/serving/load.rs", 'd.token.node.get("counted-in").and_then(text_of)'),
        ("crates/pact-loader/src/serving/load.rs", "if says == counts || !told.insert(&d.work)")),
    # A sample is this condition's only when its statistic is the one written.
    "hold-condition.statistic": InCode(
        ("crates/pact-control/src/change/plan.rs", 'statistic: t("statistic").unwrap_or_default(),'),
        ("crates/pact-control/src/change/holds.rs", "m.statistic == c.statistic")),
    "rewrite-condition.statistic": InCode(
        ("crates/pact-ir/src/rewrite/records.rs", 'statistic: t("statistic"),'),
        ("crates/pact-ir/src/rewrite/enumerate.rs", "m.statistic == *statistic")),
}

BY_ELIMINATION: dict[str, InCode] = {
    # Not `abort-safe` and not `completes`: the unit takes no more calls.
    "verb-token.if-pre-empted": InCode(
        ("crates/pact-control/src/agent/call.rs", 'if_pre_empted: word("if-pre-empted"),'),
        ("crates/pact-control/src/agent/call.rs",
         'match call.if_pre_empted.as_str() { "abort-safe" => Outcome::Aborted, '
         '"completes" => Outcome::Completes, _ => Outcome::Unroutable, }'),
        ("poison-unit",)),
    # A mean is only ever measured at the typical load; any other word is refused.
    "serving-promise.measured-at": InCode(
        (_EXPOSURE, 'let measured_at = promises.get("measured-at").and_then(text_of);'),
        (_EXPOSURE, 'if measured_at.as_deref() != Some("typical")'),
        ("worst-case",)),
    # Whatever is not nothing is heard while the work goes on.
    "work-kind-token.streams": InCode(
        (_EXPOSURE, 'token.node.get("streams").and_then(text_of)'),
        (_EXPOSURE, '.filter(|(_, s)| s != "nothing")'),
        ("partial-images",)),
    # A cache answers from what it holds unless its mode is one of the three that never do.
    "kept.mode": InCode(
        ("crates/pact-loader/src/serving/answers.rs", 'let mode = k.get("mode").and_then(text_of);'),
        ("crates/pact-loader/src/serving/answers.rs", 'const NEVER_ANSWERS: [&str; 3] = ["off", "shadow", "writes"];'),
        ("reads-and-writes",)),
    # A bucket is not a file system, so no pod mounts it; it is reached by its address.
    "storage.kind": InCode(
        (_BUILD, 'kind: text(n, "kind"),'),
        ("crates/pact-render/src/kube.rs",
         'match place.kind.as_deref() { Some("volume-claim") => ("volume-claim", Value::String(at.clone())), '
         'Some("shared-filesystem" | "local-disk") => ("volume-host-path", Value::String(at.clone())), '
         "_ => continue, }"),
        ("object-store",)),
    # Fit and rendering ask one thing of a class: whether its memory is the machine's.
    "device-class.kind": InCode(
        ("crates/pact-loader/src/hardware.rs", 'cpu: class.get("kind").and_then(text_of)'),
        ("crates/pact-loader/src/hardware.rs", 'class.get("kind").and_then(text_of).as_deref() == Some("cpu")'),
        ("asic",)),
    # Only an object whose workers restart together widens what an op disturbs.
    "record.rollout-coupling": InCode(
        ("crates/pact-render/src/record.rs", 'rollout_coupling: t(node, "rollout-coupling"),'),
        ("crates/pact-render/src/harness.rs", 'if record.rollout_coupling.as_deref() == Some("all-workers")'),
        ("per-component", "per-role")),
}


def honoured_unspelled(field: str, value: str) -> bool:
    """Whether one of the registers above, or the host-only one, covers this word of this field."""
    return (field in COMPARED_AS_DATA
            or (field in BY_ELIMINATION and value in BY_ELIMINATION[field].words)
            or (field in PASSED_ON and value in PASSED_ON[field].words))


def closed_choices() -> dict[str, list[str]]:
    """Every closed-choice value, by the field that offers it."""
    out: dict[str, list[str]] = {}
    for kind, group in SCHEMA.items():
        for field, spec in (group.get("fields") or {}).items():
            if isinstance(spec, dict) and spec.get("choices"):
                out[f"{kind}.{field}"] = [str(c) for c in spec["choices"]]
    return out


#: Lists of names a port writes out for something else. The price code of the
#: TypeScript port spells every quantity a call is charged by, and `"characters"` there is a price's
#: quantity: it says nothing of a work counted in characters, nor of any other field.
SPELLED_FOR_SOMETHING_ELSE = (
    ("adapters/typescript/src/serving/counted.ts", r"QUANTITIES = \[[^\]]*\]"),
)


def evidence() -> str:
    """Every shipping file, without the lists above."""
    body = sources()
    for file, written in SPELLED_FOR_SOMETHING_ELSE:
        found = re.search(written, (REPO / file).read_text())
        assert found, f"{file} no longer writes `{written}`, so take it out of here"
        body = body.replace(found.group(0), "")
    return body


def read_as_a_literal(value: str, body: str) -> bool:
    return f'"{value}"' in body or f"'{value}'" in body


def test_there_are_closed_choices_to_check() -> None:
    fields = closed_choices()
    assert len(fields) > 30, f"only {len(fields)} closed choices found — the schema did not load"
    assert sum(len(v) for v in fields.values()) > 120


def test_every_value_an_author_may_type_is_read_by_something_that_is_not_a_test() -> None:
    """The whole test.

    **Mutation:** delete the arm in `slo.py` that reads `max`. `max` stays in
    `spec/schema.yaml`, stays in every `fix:` line the checker prints, and this
    turns red — which is what it did not do for as long as `measured-at: max`
    silently reported the 95th percentile under the author's own word.
    """
    body = evidence()
    orphans: list[str] = []
    for field, values in closed_choices().items():
        if field in SOMEBODY_ELSE_ACTS_ON_THE_WORD:
            continue
        for value in values:
            if not read_as_a_literal(value, body) and not honoured_unspelled(field, value):
                orphans.append(f"{field}: {value!r}")
    assert not orphans, (
        f"{len(orphans)} value(s) an author can type are honoured by nothing, and the "
        f"checker offers every one of them in its own `fix:` line:\n  "
        + "\n  ".join(orphans)
        + "\n\nEither wire it, delete it, or add its FIELD to "
        "SOMEBODY_ELSE_ACTS_ON_THE_WORD with the reason somebody else acts on it."
    )


def test_the_delegation_register_is_not_a_dumping_ground() -> None:
    """Every excuse carries a reason and names a field that exists. A register
    that can hold anything records nothing."""
    fields = closed_choices()
    for field, reason in SOMEBODY_ELSE_ACTS_ON_THE_WORD.items():
        assert field in fields, f"`{field}` is excused and offers no closed choice"
        assert len(reason) > 20, f"`{field}` is excused with no real reason: {reason!r}"
    assert len(SOMEBODY_ELSE_ACTS_ON_THE_WORD) < 30, (
        f"{len(SOMEBODY_ELSE_ACTS_ON_THE_WORD)} delegations — this list is becoming the "
        f"exception that swallows the rule"
    )


def _in_quotes(line: str, words: list[str]) -> set[str]:
    return {w for w in words if f'"{w}"' in line}


def test_a_word_compared_as_data_is_taken_and_compared_in_code() -> None:
    """The two lines are in the code (not a comment, not a test), the first names
    the field, and the second compares without spelling any of its words."""
    for name, how in COMPARED_AS_DATA.items():
        words, field = closed_choices()[name], name.split(".")[1]
        assert holds(*how.takes), f"{name}: {how.takes[0]} no longer takes it"
        assert holds(*how.acts), f"{name}: {how.acts[0]} no longer compares it"
        assert f'"{field}"' in how.takes[1], name
        assert re.search(r"[!=]= |\.spelling\(|\.contains\(", how.acts[1]), f"{name}: `{how.acts[1]}` compares nothing"
        assert not _in_quotes(how.acts[1], words), f"{name}: spells a word, so it is not every word"


def test_a_word_left_over_is_left_over_in_code() -> None:
    """The line spells some OTHER word of the field and none of the ones excused,
    and the words are pinned, so a word added to the schema is not covered."""
    for name, how in BY_ELIMINATION.items():
        words = closed_choices()[name]
        assert holds(*how.takes) and holds(*how.acts), f"{name}: the code that decides it has changed"
        assert f'"{name.split(".")[1]}"' in how.takes[1], name
        assert how.words and set(how.words) <= set(words), f"{name}: excuses a word it does not offer"
        assert _in_quotes(how.acts[1], words), f"{name}: asks about no other word"
        assert not _in_quotes(how.acts[1], list(how.words)), f"{name}: spelled after all"
        assert not honoured_unspelled(name, "a-word-added-tomorrow")


def test_a_word_somebody_took_up_leaves_the_registers() -> None:
    """An entry stays only while its words are honoured no other way."""
    body = evidence()
    named = [*((n, h.words) for n, h in BY_ELIMINATION.items()), *((n, h.words) for n, h in PASSED_ON.items() if h.words)]
    stale = [f"{n}: {w}" for n, words in named for w in words if read_as_a_literal(w, body)]
    assert not stale, f"the code spells these now, so take them out: {stale}"
    twice = sorted((set(COMPARED_AS_DATA) & set(BY_ELIMINATION)) | (set(SOMEBODY_ELSE_ACTS_ON_THE_WORD)
                   & (set(COMPARED_AS_DATA) | set(BY_ELIMINATION) | set(PASSED_ON))))
    assert not twice, f"excused twice: {twice}"


#: Where in a deployment each word `pact compile` prints is written.
_WRITTEN_AT: dict[str, tuple[str | int, ...]] = {
    "arrivals.pattern": ("expects", "arrivals", "pattern"),
    "distribution.spread": ("expects", "requests", 0, "in", "text-tokens", "spread"),
}


@pytest.mark.parametrize("name", [n for n, how in PASSED_ON.items() if how.printed])
def test_a_word_said_to_be_printed_is_printed(name: str, tmp_path: Path) -> None:
    """Each word is written in a copy of a shipped deployment and read back from
    the resolved deployment a load generator is given."""
    binary = pact_binary()
    if binary is None:
        pytest.skip("build the CLI first: cargo build -p pact-cli")
    how, where = PASSED_ON[name], _WRITTEN_AT[name]
    shutil.copytree(REPO / "examples/serving", tmp_path / "host")
    file = tmp_path / "host/deployments/chat-a/deployment.yaml"
    for word in how.words:
        written = yaml.safe_load(file.read_text())
        at = written
        for step in where[:-1]:
            at = at[step]
        at[where[-1]] = word
        file.write_text(yaml.safe_dump(written))
        ran = subprocess.run([str(binary), "compile", str(file.parent)], capture_output=True, text=True)
        assert ran.returncode == 0, ran.stderr
        printed = {f["path"]: f["value"] for f in json.loads(ran.stdout)["fields"]}[how.printed]
        assert f'"{word}"' in json.dumps(printed), f"{name}: `{word}` is not in what `pact compile` prints"


def test_a_percentile_word_means_the_number_it_names() -> None:
    """The defect this test was written by finding. `mean` and `max` are two of
    the six values `measured-at:` accepts and neither is a percentile, so both
    fell to a dict default of 0.95 and were printed under the author's own word:
    over samples 1..100, `max` reported `95.00s` when the true maximum is 100.0.

    Somebody who writes `max` wants the worst case. They were shown a number
    that hides it, labelled with the word they chose."""
    from dataclasses import replace

    from pact_adapters.slo import Slo

    slo = Slo.from_mapping({"finishes-within": "200s", "measured-at": "p95"})
    samples = [float(i) for i in range(1, 101)]
    said = {
        at: replace(slo, measured_at=at).assess(samples, "e2e", min_samples=1)
        for at in ("p50", "p95", "p99", "mean", "max")
    }
    assert "max=100.00s" in said["max"], said["max"]
    assert "mean=50.50s" in said["mean"], said["mean"]
    assert "p95=95.00s" in said["p95"], said["p95"]
    assert len({s.split("=")[1] for s in said.values()}) == 5, (
        "five different statistics over one set of samples must not agree", said
    )
