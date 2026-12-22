"""A median is not a tail: a speed measured at `p50` binds no agent that promises a `p95`.

An agent writes `accept-when: first-words-within < 500ms` and holds its limits at some
share of requests (`limits.measured-at:`, `p95` when unsaid). A catalogue row records a
speed and, in `speed.statistic:`, the share it was measured for. Each test here starts
from the files an author writes, checked by `pact check` and read by `pact show`, and
ends in the resolver a host calls.

Mutations, measured (each named test fails):

* `statistic.speed` that answers `(True, "")` whatever it is asked, which is a resolver
  that ignores the statistic: every test that expects a refusal;
* an unstated statistic read as `p95`: `test_a_row_that_does_not_say_is_refused_as_well`;
* `rank` on the figure alone: `test_fastest_offers_a_kept_promise_before_a_quicker_median`;
* `quantile` compared as a word: `spec/accept-when.yaml` and
  `tests/conformance/statistics.json`, by `test_an_accept_line_means_one_thing.py`.
"""

from __future__ import annotations

import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent))

from pact_adapters import resolve, scoring  # noqa: E402
from pact_adapters.ir import AgentSpec  # noqa: E402
from pact_adapters.script import Script, Turn  # noqa: E402
from pact_adapters.transports.mock import ReferenceTransport  # noqa: E402
from trees import pact, shown, write  # noqa: E402

LINE = "first-words-within < 500ms"
BELOW = (
    f"cannot be shown to keep `{LINE}` — measured at p50, promised at p95: a figure that holds "
    "for fewer requests than promised says nothing of the slowest ones the promise covers"
)

ROW = """\
  {name}:
    description: A model this machine serves.
    served-by:
      - {{ runtime: ollama, endpoint: local }}
    speed:
      first-words-within: {{ value: "{speed}", provenance: {{ source: a load test on this machine }} }}
{statistic}"""


def _row(name: str, speed: str, statistic: str = "") -> str:
    return ROW.format(name=name, speed=speed, statistic=f"      statistic: {statistic}\n" if statistic else "")


def _workspace(tmp_path: Path, *rows: str, needs: str = "", limits: str = "") -> Path:
    """One agent with no model of its own, five cases (the fewest a bar of 100% rests
    on), and a catalogue of `rows`."""
    root = write(tmp_path / "w", {
        "workspace.yaml": "name: speeds\nallow-egress: []\n",
        "agents/desk/agent.yaml": f"description: answers\ninstructions: Answer.\n{limits}",
        "agents/desk/needs.yaml": f"because: a caller is waiting\n{needs or f'accept-when: [{LINE}]'}\n",
        "evals/suite.yaml": (
            "description: It greets a caller.\npopulation: authored-enumeration\nmust-pass: 100%\n"
            "cases:\n" + "".join(
                f"  {name}: {{ when: {name}?, expect: {{ answer: hello }}, because: one way to begin }}\n"
                for name in ("hello", "anyone", "morning", "evening", "still-there")
            )
        ),
        "models/catalog.yaml": "version: 1\nmodels:\n" + "".join(rows),
    })
    checked = pact("check", str(root))
    assert checked.returncode == 0, checked.stdout + checked.stderr
    return root


def _asked_for(root: Path, model: str, answers: str = "hello") -> "tuple[resolve.PortabilityReport, list[str]]":
    """What `resolve` says about binding `model`, and each model it ran, in the order
    first tried."""
    document = shown(root)
    ran: list[str] = []

    def transport_for(name: str, strategy: str) -> ReferenceTransport:
        if name not in ran:
            ran.append(name)
        return ReferenceTransport(Script([Turn(text=answers)]))

    report = resolve.resolve(
        AgentSpec.from_document(document, "desk", source=root), document, model,
        transport_for=transport_for, agent_key="desk",
        catalogue=list(resolve.load_catalogue(workspace=root).entries),
    )
    return report, ran


def test_a_p50_row_is_refused_and_the_p95_row_binds(tmp_path: Path) -> None:
    root = _workspace(tmp_path, _row("median-a", "200ms", "p50"), _row("tail-b", "400ms", "p95"))
    report, ran = _asked_for(root, "median-a")
    assert report.verdict.outcome == "FAIL"
    assert report.verdict.note == f"median-a {BELOW}"
    assert report.instead is not None and report.instead.model == "tail-b"
    assert ran == ["tail-b"], "a row that keeps no promise is never run"
    report, ran = _asked_for(root, "tail-b")
    assert (report.verdict.outcome, ran) == ("PASS", ["tail-b"])


def test_the_suite_is_scored_on_the_row_that_keeps_the_promise(tmp_path: Path) -> None:
    """The other door: the model `pact-eval` picks, and the reason it gives for a pinned one."""
    root = _workspace(tmp_path, _row("median-a", "200ms", "p50"), _row("tail-b", "400ms", "p95"))
    document = shown(root)
    spec = AgentSpec.from_document(document, "desk", source=root)
    entry, _, problem = scoring._bind(document, spec, "desk", "", "", root)
    assert problem is None and entry is not None and entry.name == "tail-b"
    entry, said, _ = scoring._bind(document, spec, "desk", "median-a", "", root)
    assert entry is None and f"`median-a` {BELOW}" in said and "`tail-b` does meet it" in said


def test_a_row_that_does_not_say_is_refused_as_well(tmp_path: Path) -> None:
    root = _workspace(tmp_path, _row("silent-a", "200ms"))
    report, ran = _asked_for(root, "silent-a")
    assert report.verdict.note == (
        f"silent-a cannot be shown to keep `{LINE}` — promised at p95, and the measurement says "
        "nowhere which share of requests its figures hold for (`statistic:`)"
    )
    assert ran == []


@pytest.mark.parametrize(
    "measured_at, binds",
    [("p50", ["median-a", "tail-b", "worst-c"]), ("p90", ["tail-b", "worst-c"]), ("p99", ["worst-c"]),
     ("mean", []), ("max", [])],
)
def test_the_agents_own_limits_say_which_share_is_promised(
    tmp_path: Path, measured_at: str, binds: "list[str]",
) -> None:
    root = _workspace(
        tmp_path, _row("median-a", "200ms", "p50"), _row("tail-b", "300ms", "p95"), _row("worst-c", "400ms", "p99"),
        limits=f"limits: {{ first-reply-within: 500ms, measured-at: {measured_at} }}\n",
    )
    needs = resolve.needs_of(shown(root), "desk")
    rows = resolve.load_catalogue(workspace=root).entries
    assert [e.name for e in rows if e.satisfies(needs)[0]] == binds


def test_a_figure_over_the_bar_is_refused_for_the_figure(tmp_path: Path) -> None:
    root = _workspace(tmp_path, _row("slow-a", "600ms", "p50"))
    report, _ = _asked_for(root, "slow-a")
    assert report.verdict.note == f"slow-a has first-words-within 0.6, so `{LINE}` does not hold"


def test_fastest_offers_a_kept_promise_before_a_quicker_median(tmp_path: Path) -> None:
    """A preference orders and removes nothing: the median and the unmeasured row are still
    offered, after every row whose figure keeps the promise."""
    root = _workspace(
        tmp_path, _row("median-a", "200ms", "p50"), _row("silent-b", "100ms"), _row("tail-c", "400ms", "p95"),
        _row("worst-d", "450ms", "p99"), needs="prefer: fastest",
    )
    needs = resolve.needs_of(shown(root), "desk")
    rows = resolve.load_catalogue(workspace=root).entries
    offered = [e.name for e in sorted(rows, key=lambda e: e.ranks_after(needs))]
    assert offered[:4] == ["tail-c", "worst-d", "silent-b", "median-a"]
    assert len(offered) == len(rows) > 4, "the distribution's rows record no speed, and stay"
    # And the search a refusal starts runs them in that order.
    _, ran = _asked_for(root, "tail-c", answers="no")
    assert ran[:4] == ["tail-c", "worst-d", "silent-b", "median-a"]
