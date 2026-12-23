"""`needs.accept-when:` — one table, read by both ports (96 §B4).

`spec/accept-when.yaml` is read here by `selection.parse` and in Rust by
`accept::read` (`every_line_in_the_shared_table_is_read_as_it_says`); a row
either reader disagrees with fails in that reader's own suite. Its `speeds:` are
decided by a third port as well (`adapters/typescript/src/serving/statistic.ts`).
"""

from __future__ import annotations

import datetime as dt
import enum
import sys
from pathlib import Path
from typing import List, Optional

import pytest
import yaml

sys.path.insert(0, str(Path(__file__).resolve().parent))

import serving_kit as kit  # noqa: E402
from pact_adapters import benchmarks, resolve, selection  # noqa: E402
from pact_adapters.evals import Case, CaseOutcome, Verdict  # noqa: E402
from trees import REPO, shown  # noqa: E402

TABLE = yaml.safe_load((REPO / "spec/accept-when.yaml").read_text(encoding="utf-8"))
BENCH = {name: (name, scale) for name, scale in TABLE["benchmarks"].items()}
METRICS = set(TABLE["metrics"])
TREE = REPO / "tests/trees/a-desk-that-listens-reads-and-chooses"

_RULE_IS = {
    "loader/not-a-comparison": ("is not a comparison",),
    "loader/no-such-measure": ("nothing is called",),
    "loader/a-part-a-measure-does-not-have": ("so not `.", "has no `."),
}


@pytest.mark.parametrize("row", TABLE["lines"], ids=lambda r: r["written"])
def test_every_line_is_read_as_the_table_says(row: dict) -> None:
    line = selection.parse(row["written"], benchmarks=BENCH, metrics=METRICS)
    assert (line.measure, line.kind, line.part, line.op, line.unit) == (
        row["measure"], row["kind"], row["part"], row["op"], row["unit"],
    )
    assert line.value == pytest.approx(float(row["value"]))


@pytest.mark.parametrize("row", TABLE["not-lines"], ids=lambda r: r["written"])
def test_every_line_the_checker_refuses_is_refused_here_too(row: dict) -> None:
    with pytest.raises(selection.Unreadable) as why:
        selection.parse(row["written"], benchmarks=BENCH, metrics=METRICS)
    said = _RULE_IS.get(row["rule"], ())
    assert not said or any(s in str(why.value) for s in said), str(why.value)


_MEASURED = ("sample-size", "population", "interval")


def _measured_row(tmp_path: Path, row: dict) -> resolve.ModelEntry:
    """The table's world as a workspace catalogue whose one row records the vector's figure."""
    provenance = {"source": "measured here", **{k: row[k] for k in _MEASURED if k in row}}
    catalogue = {
        "version": 1,
        "benchmarks": {name: {"scale": scale} for name, scale in TABLE["benchmarks"].items()},
        "models": {"m": {"benchmarks": {row.get("benchmark", "mmlu"): {"value": row["value"], "provenance": provenance}}}},
    }
    (tmp_path / "models").mkdir()
    (tmp_path / "models/catalog.yaml").write_text(yaml.safe_dump(catalogue, sort_keys=False))
    entry = resolve.load_catalogue(workspace=tmp_path).get("m")
    assert entry is not None
    return entry


def _bar(row: dict) -> dict:
    """The vector's bar as the `needs` `satisfies` reads: an `accept-when:` line or `needs.scores:`."""
    if "scores" in row:
        return {"scores": row["scores"]}
    return {"accept-when": (_line(row["written"]),)}


@pytest.mark.parametrize("row", TABLE["figures"], ids=lambda r: f"{r.get('written') or r.get('scores')}: {r['because']}")
def test_a_measured_figure_is_held_to_its_interval_as_the_table_says(tmp_path: Path, row: dict) -> None:
    ok, why = _measured_row(tmp_path, row).satisfies(_bar(row))
    assert ok == (row["holds"] is True), why
    if "says" in row:
        assert why == row["says"]


@pytest.mark.parametrize(
    "row", [r for r in TABLE["not-measurements"] if "field" not in r], ids=lambda r: r["rule"] + ": " + r["because"],
)
def test_a_measurement_that_cannot_be_one_drops_its_figure(tmp_path: Path, row: dict) -> None:
    benchmark = row.get("benchmark", "mmlu")
    entry = _measured_row(tmp_path, row)
    assert benchmark not in entry.scores and benchmark not in entry.measurements
    ok, why = entry.satisfies({"accept-when": (_line(f"{benchmark} >= 0"),)})
    assert not ok and f"no recorded {benchmark} score" in why


def _speed_case(row: dict) -> dict:
    """A row of `speeds:` as a `speed-line` case; a figure or a statistic left out is `None`."""
    return {"value": None, "statistic": None, **{k: row[k] for k in ("written", "value", "statistic", "measured-at") if k in row}}


def _speed_id(row: dict) -> str:
    return (
        f"{row['written']}, {row.get('value', 'unrecorded')} at {row.get('statistic', 'unstated')} "
        f"for {row['measured-at']}"
    )


@pytest.mark.parametrize("row", TABLE["speeds"], ids=_speed_id)
def test_a_recorded_speed_is_held_to_the_share_promised_as_the_table_says(tmp_path: Path, row: dict) -> None:
    """Through a catalogue file on disk and `satisfies`, so the row's own words are read.

    Mutations, measured: `held_before` that never asks `statistic.speed` fails the rows a
    figure inside the line does not carry; one that asks before it judges the figure fails
    `the figure is judged before its statistic`; dropping `_counted` fails
    `first-words-within <= 0.7s`.
    """
    speed = {k: row[at] for k, at in (("first-words-within", "value"), ("statistic", "statistic")) if at in row}
    (tmp_path / "models").mkdir()
    (tmp_path / "models/catalog.yaml").write_text(yaml.safe_dump({"version": 1, "models": {"m": {"speed": speed}}}))
    entry = resolve.load_catalogue(workspace=tmp_path).get("m")
    needs = {"accept-when": (_line(row["written"]),), "measured-at": row["measured-at"]}
    assert entry.satisfies(needs) == (row["holds"] is True, row["says"])


def test_the_second_port_holds_a_recorded_speed_to_the_same_rows() -> None:
    answers = kit.typescript("speed-line", [_speed_case(r) for r in TABLE["speeds"]])
    for row, answer in zip(TABLE["speeds"], answers):
        assert answer == {"holds": row["holds"] is True, "says": row["says"]}, _speed_id(row)


@pytest.mark.parametrize("held", kit.cases("statistics"), ids=lambda c: c["name"])
def test_a_shared_case_of_a_statistic_is_decided_as_it_says(held: dict) -> None:
    assert kit.decide(held["decider"], held["case"]) == held["expect"]


@pytest.mark.parametrize("decider", sorted(kit.FILES["statistics"]))
def test_the_second_port_decides_the_shared_cases_of_a_statistic_as_they_say(decider: str) -> None:
    held = kit.cases("statistics", decider)
    assert held
    for case, answer in zip(held, kit.typescript(decider, [c["case"] for c in held])):
        assert answer == case["expect"], case["name"]


AUTHORED_CATALOGUE = """\
version: 1
models:
  measured-here:
    description: A model this machine serves, with an MMLU figure taken on a subset.
    served-by:
      - { runtime: ollama, endpoint: local }
    benchmarks:
      mmlu:
        value: "78"
        provenance:
          source: measured on this machine
          sample-size: 200
          population: 14042
          interval: { low: 71.6, high: 83.1, level: 0.95 }
"""


@pytest.mark.parametrize(
    "needs, written",
    [
        ("because: it answers exam questions\naccept-when:\n  - mmlu.score > 75\n", "mmlu.score > 75"),
        ("because: it answers exam questions\nscores:\n  mmlu: \"> 75\"\n", "scores.mmlu: > 75"),
    ],
    ids=["accept-when", "needs.scores"],
)
def test_an_authored_figure_that_clears_a_bar_only_within_noise_binds_no_model(
    tmp_path: Path, needs: str, written: str,
) -> None:
    """The authored path: `models/catalog.yaml` and `needs.yaml` written, checked by `pact check`,
    shown by `pact show`, and bound the way the suite binds the model it scores on."""
    from pact_adapters.ir import AgentSpec
    from pact_adapters.scoring import _bind
    from trees import pact

    root = tmp_path / "w"
    (root / "agents/desk").mkdir(parents=True)
    (root / "models").mkdir()
    (root / "workspace.yaml").write_text("name: measured\nallow-egress: []\n")
    (root / "agents/desk/agent.yaml").write_text("description: answers\ninstructions: Answer.\nmodel: measured-here\n")
    (root / "agents/desk/needs.yaml").write_text(needs)
    (root / "models/catalog.yaml").write_text(AUTHORED_CATALOGUE)
    checked = pact("check", str(root))
    assert checked.returncode == 0, checked.stdout + checked.stderr
    doc = shown(root)
    entry, said, problem = _bind(doc, AgentSpec.from_document(doc, "desk", source=root), "desk", "", "", root)
    assert entry is None and problem is None
    assert (
        "has mmlu 78, on a subset of 200 of 14042 cases, 95% interval 71.6 to 83.1, which reaches past "
        f"the bar, so `{written}` holds only within noise"
    ) in said, said


def _entry(**kw) -> resolve.ModelEntry:
    return resolve.ModelEntry(**{"name": "m", "tier": "mid", "cost": 0.001, "scores": {}, **kw})


def _line(text: str) -> selection.Line:
    return selection.parse(text, benchmarks=BENCH, metrics=METRICS)


def test_a_catalogue_line_is_held_before_anything_runs() -> None:
    needs = {"accept-when": (_line("mmlu.score > 50"), _line("input-price <= 3 USD"))}
    assert _entry(scores={"mmlu": 81.0}).satisfies(needs) == (True, "")
    ok, why = _entry(scores={"mmlu": 41.0}).satisfies(needs)
    assert not ok and "does not hold" in why
    ok, why = _entry().satisfies(needs)
    assert not ok and "no recorded mmlu score" in why
    ok, why = _entry(scores={"mmlu": 81.0}, cost=None).satisfies(needs)
    assert not ok and "no published input price" in why


def test_a_line_nobody_can_read_accepts_no_model() -> None:
    ok, why = _entry().satisfies({"accept-when-unread": ("`accept-when: cost > 0.05` — no currency",)})
    assert not ok and "no currency" in why


def test_what_a_model_scored_and_spent_on_the_suite_is_held_after_it_passes() -> None:
    outcomes = [
        CaseOutcome("a", True, "", (), {"refund-tone": 0.9}),
        CaseOutcome("b", True, "", (), {"refund-tone": 0.7}),
        CaseOutcome("c", False, "late", (), {}),
    ]
    figures = selection.measured(outcomes, [0.02, 0.04, None])
    assert figures["pass-rate"] == pytest.approx(2 / 3)
    assert figures["refund-tone.score"] == pytest.approx(0.8)
    assert figures["refund-tone.cases"] == 2
    assert figures["cost"] == pytest.approx(0.03)
    v = Verdict("PASS", 2 / 3, 0.5, outcomes, measured=figures)
    doc = shown(TREE)
    held = lambda text: resolve._short_of({"accept-when": (_line(text),)}, v, doc)  # noqa: E731
    assert held("refund-tone.score >= 0.8") == ""
    assert "does not hold" in held("refund-tone.score >= 0.85")
    assert held("cost < 0.05 USD") == ""
    assert "does not hold" in held("pass-rate >= 90%")
    unmetered = Verdict("PASS", 1.0, 0.5, outcomes, measured=selection.measured(outcomes, [None] * 3))
    assert "never metered" in resolve._short_of({"accept-when": (_line("cost < 0.05 USD"),)}, unmetered, doc)


def test_a_metric_an_accept_line_reads_is_taken_on_every_case() -> None:
    """A mean over only the cases a model got past their first failure is a mean over an easier
    subset, and favours the model that failed more; so a metric `accept-when:` reads is taken on
    every case, and any other still stops at the first failure."""
    from pact_adapters.evals import check
    from pact_adapters.harness import RunResult
    from pact_adapters.providers import MetricSpec

    brevity = MetricSpec.parse({"uri": "pact:at_most_words", "name": "brevity", "with": {"words": 4}})
    cases = [Case("easy", "a refund?", {"answer": "refunded"}), Case("hard", "a refund?", {"answer": "refunded"})]
    answers = [RunResult("refunded"), RunResult("I cannot say anything about that refund at all today")]
    read = selection.metrics_read(
        [selection.parse("brevity.score >= 0.8", benchmarks=BENCH, metrics={"brevity"}), _line("mmlu > 50")]
    )
    assert read == {"brevity"}
    early = [check(c, r, [], metrics=[brevity]) for c, r in zip(cases, answers)]
    every = [check(c, r, [], metrics=[brevity], taken_on_every_case=read) for c, r in zip(cases, answers)]
    assert [o.passed for o in early] == [o.passed for o in every] == [True, False]
    assert every[1].why == early[1].why, "the case fails for the reason it failed before"
    assert selection.measured(early) == {"pass-rate": 0.5, "brevity.score": 1.0, "brevity.cases": 1.0}
    taken = selection.measured(every)
    assert taken["brevity.cases"] == 2.0 and taken["brevity.score"] < 1.0
    held = lambda outcomes: selection.held_after(  # noqa: E731
        selection.parse("brevity.score >= 0.8", benchmarks=BENCH, metrics={"brevity"}),
        selection.measured(outcomes),
    )
    assert held(early)[0] and not held(every)[0]


def test_the_desk_reads_its_own_lines_and_its_named_metric() -> None:
    doc = shown(TREE)
    needs = resolve.needs_of(doc, "front-desk")
    assert [l.measure for l in needs["accept-when"]] == ["mmmu", "refund-tone", "pass-rate", "cost"]
    assert needs["accept-when-unread"] == ()
    rows = {e.name: e for e in resolve.load_catalogue(workspace=TREE).entries}
    assert rows["qwen2.5-vl-7b-instruct"].satisfies(needs)[0]
    assert not rows["qwen2.5-7b-instruct"].satisfies(needs)[0]


def test_a_figure_is_recorded_with_where_it_came_from(tmp_path: Path) -> None:
    path = benchmarks.record(
        tmp_path, "qwen2.5-14b-instruct", "Terminal-Bench", 31.5,
        source="tb run on this machine", harness="terminal-bench-core 0.2",
        as_of=dt.date(2026, 10, 28),
    )
    row = yaml.safe_load(path.read_text())["models"]["qwen2.5-14b-instruct"]
    figure = row["benchmarks"]["terminal-bench"]
    assert figure["value"] == "31.5"
    assert figure["provenance"] == {
        "source": "tb run on this machine", "harness": "terminal-bench-core 0.2", "as-of": "2026-10-28",
    }
    rows = {e.name: e for e in resolve.load_catalogue(workspace=tmp_path).entries}
    assert rows["qwen2.5-14b-instruct"].scores["terminal-bench"] == pytest.approx(31.5)


@pytest.mark.parametrize(
    "benchmark, value, source, said",
    [
        ("banana-bench", 10.0, "x", "no benchmark is called"),
        ("mmlu", 140.0, "x", "out of 100"),
        ("mmlu", 70.0, " ", "say where the figure came from"),
    ],
)
def test_a_figure_that_cannot_be_traced_or_placed_is_refused(tmp_path, benchmark, value, source, said) -> None:
    with pytest.raises(benchmarks.Unrecordable) as why:
        benchmarks.record(tmp_path, "m", benchmark, value, source=source)
    assert said in str(why.value)


def test_a_catalogue_with_comments_is_never_rewritten(tmp_path: Path) -> None:
    (tmp_path / "models").mkdir()
    kept = "# ours\nversion: 1\nmodels: {}\n"
    (tmp_path / "models/catalog.yaml").write_text(kept)
    with pytest.raises(benchmarks.Unrecordable) as why:
        benchmarks.record(tmp_path, "m", "mmlu", 70.0, source="model card")
    assert "lines under the model's own row" in str(why.value)
    assert (tmp_path / "models/catalog.yaml").read_text() == kept


def test_the_shipped_benchmarks_say_how_each_is_measured() -> None:
    known = benchmarks.known()
    assert known["mmlu"].runner == "deepeval" and known["terminal-bench"].runner == "host"
    import os

    os.environ.setdefault("DEEPEVAL_TELEMETRY_OPT_OUT", "YES")
    import deepeval.benchmarks as shipped

    for b in known.values():
        if b.runner == "deepeval":
            assert hasattr(shipped, b.runs.split(":", 1)[1]), b.name
    # DeepEval's ARC runs the easy set by default; the row's figure is the challenge set's.
    from deepeval.benchmarks.modes import ARCMode

    assert benchmarks._settings_for(shipped.ARC, known["arc"].with_) == {"mode": ARCMode.CHALLENGE}


def test_deepeval_comes_with_what_its_benchmarks_import() -> None:
    """`datasets` (every benchmark) and `pandas` (MMLU) are imported when a benchmark is built,
    and DeepEval's own package declares neither, so the `deepeval` extra does."""
    import importlib

    for module in ("datasets", "pandas"):
        importlib.import_module(module)


def test_a_figure_recorded_under_an_alias_lands_on_the_rows_own_id(tmp_path: Path) -> None:
    path = benchmarks.record(tmp_path, "qwen2.5:7b-instruct", "mmlu", 70.0, source="a run on this machine")
    assert list(yaml.safe_load(path.read_text())["models"]) == ["qwen2.5-7b-instruct"]
    rows = [e for e in resolve.load_catalogue(workspace=tmp_path).entries if "qwen2.5:7b-instruct" in e.aliases]
    assert [e.name for e in rows] == ["qwen2.5-7b-instruct"], "one candidate, not the alias beside the row"
    assert rows[0].scores["mmlu"] == pytest.approx(70.0)
    again = benchmarks.record(tmp_path, "qwen2.5-7b-instruct", "gsm8k", 80.0, source="a run on this machine")
    figures = yaml.safe_load(again.read_text())["models"]["qwen2.5-7b-instruct"]["benchmarks"]
    assert set(figures) == {"mmlu", "gsm8k"}


def test_a_bound_model_says_which_of_an_agents_settings_it_would_throw_away() -> None:
    """96 §B5: the same reading `pact check` gives a pinned model, for whatever a host binds."""
    rows = {e.name: e for e in resolve.load_catalogue().entries}
    gpt = rows["gpt-5.5"]
    assert gpt.thinks_unless_told and "top-k" in gpt.ignores
    assert len(gpt.ignored_settings({"temperature": 0.2, "top-k": 40})) == 2
    assert gpt.ignored_settings({"thinking": "none", "temperature": 0.2}) == []
    assert rows["gpt-5.4"].ignored_settings({"temperature": 0.2}) == []
    assert rows["gpt-5.4"].ignored_settings({"thinking": "high", "temperature": 0.2})
    assert "at all" in rows["claude-opus-5"].ignored_settings({"temperature": 0.2})[0]
    assert rows["qwen2.5-7b-instruct"].ignored_settings({"top-k": 40}) == []


# ───────────── 96 §B4: a benchmark's `with:` read into the types DeepEval takes


class _Task(enum.Enum):
    HIGH_SCHOOL_COMPUTER_SCIENCE = "high_school_computer_science"
    ASTRONOMY = "astronomy"


class _Bench:  # the shape of DeepEval's `MMLU.__init__`
    def __init__(self, tasks: Optional[List[_Task]] = None, n_shots: int = 5,
                 n_problems_per_task: Optional[int] = None) -> None: ...


def test_a_benchmarks_settings_are_read_into_the_enum_its_constructor_names() -> None:
    from pact_adapters.benchmarks import Unrecordable, _settings_for

    read = _settings_for(_Bench, {"tasks": ["high_school_computer_science", "ASTRONOMY"], "n_shots": 0,
                                  "n_problems_per_task": 20})
    assert read == {"tasks": [_Task.HIGH_SCHOOL_COMPUTER_SCIENCE, _Task.ASTRONOMY], "n_shots": 0,
                    "n_problems_per_task": 20}
    with pytest.raises(Unrecordable, match=r"`with: tasks:` names 'cooking', which _Task does not have"):
        _settings_for(_Bench, {"tasks": ["cooking"]})


def test_a_benchmarks_one_field_answer_is_read_off_a_bare_reply() -> None:
    """DeepEval's MMLU asks for a letter with `MultipleChoiceSchema(answer: Literal[...])`, and a
    model that obeys the prompt answers `B` or `The answer is B.`, never JSON (seen live on
    gpt-4o-mini, 2026-11-12: every question raised `answer Field required`)."""
    from typing import Literal

    from pydantic import BaseModel

    from pact_adapters.providers import AskModel

    class Choice(BaseModel):
        answer: Literal["A", "B", "C", "D"]

    class Free(BaseModel):
        reason: str

    for said, read in (("B", "B"), ("The answer is C.", "C"), ('{"answer": "D"}', "D")):
        assert AskModel("m", lambda system, user, s=said: s).generate("Which?", schema=Choice).answer == read
    assert AskModel("m", lambda system, user: "  because  ").generate("Why?", schema=Free).reason == "because"
    with pytest.raises(Exception, match="answer"):  # no letter at all: nothing to read, as before
        AskModel("m", lambda system, user: "I am not sure").generate("Which?", schema=Choice)
