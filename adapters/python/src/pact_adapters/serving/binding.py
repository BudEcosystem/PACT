"""Whether a demand binds to a catalogue row, against that row's measured figures.

The rules and the report are `crates/pact-control/src/figures/bind.rs`'s: a run
summed on the row's measured curves, a pessimistic and an optimistic bound of which
one decides, and a promise kept only by a figure measured at the same or a higher
percentile (`statistic.held`). The report is what `figures::report_json` prints, key
for key.

**The run.** A demand carries spreads and not one trace's steps, so the run summed is
the one they bound: as many steps as the p95 of a session's turns, rounded up; prompts
that grow in a straight line from the smallest to the largest; every answer the p95
answer.

**What is never guessed.** A prompt longer than the longest one measured has no figure,
and neither has a row whose measurement does not name its harness and sample size. A
promise on an unknown figure cannot be made, so it is refused. A row only research
deployments serve is never bound (`_waits_for_research`).
"""

from __future__ import annotations

import math
import re
from collections.abc import Iterator, Mapping
from dataclasses import dataclass
from typing import Any

from ..limits import seconds, whole_milliseconds
from ..machine import SPACE
from .curve import Curve, seconds_text, text_of, whole_of
from .statistic import PROMISED_WHEN_UNSAID, held
from .versions import decide_version

#: The promises the sums are held to, in the order they are checked.
CHECKED = ("per-word-under", "first-reply-within", "finishes-within")

#: How far requests that share a start reuse it, in the words a host says it.
REUSE = ("guaranteed", "opportunistic", "none")


@dataclass(frozen=True)
class _Run:
    """The run a demand's spreads bound."""

    steps: int
    smallest: float
    largest: float
    p95: float
    answer: float
    reuse: float

    @staticmethod
    def of(demand: Mapping[str, Any]) -> "_Run | None":
        def most(of: Any, *words: str) -> float:
            return max(float(of[w]) for w in words)

        shapes = demand.get("requests") or []
        if not shapes:
            return None
        smallest = min(
            float(s["in"]["at-least"]) if float(s["in"]["at-least"]) > 0 else float(s["in"]["typical"])
            for s in shapes
        )
        turns, reuse = demand.get("turns"), demand.get("reuse")
        return _Run(
            steps=max(1, math.ceil(most(turns["per-session"], "p95", "typical"))) if turns else 1,
            smallest=smallest,
            largest=max(smallest, *(most(s["in"], "at-most", "p95") for s in shapes)),
            p95=max(most(s["in"], "p95", "typical") for s in shapes),
            answer=max(most(s["out"], "p95", "typical") for s in shapes),
            reuse=max(float(reuse["typical"]), 0.0) if reuse else 0.0,
        )

    def prompts(self) -> list[float]:
        """The prompt of each step."""
        if self.steps <= 1:
            return [self.p95]
        between = float(self.steps) - 1.0
        return [
            self.smallest + (self.largest - self.smallest) * float(k) / between
            for k in range(self.steps)
        ]


@dataclass(frozen=True)
class _Bound:
    """The three sums of one bound, each `None` when a figure it needs is unknown."""

    first: "float | None" = None
    run: "float | None" = None
    per_word: "float | None" = None

    def of(self, word: str) -> "float | None":
        return {"per-word-under": self.per_word, "first-reply-within": self.first}.get(
            word, self.run
        )


_UNKNOWN = _Bound()


def _sums(run: _Run, reads: Curve, writes: Curve, with_reuse: bool) -> _Bound:
    def fresh(prompt: float) -> float:
        return max(prompt - run.reuse, 1.0) if with_reuse else prompt

    def rate(prompt: float) -> "float | None":
        said = writes.at(prompt)
        return said if said is not None and said > 0.0 else None

    def reply(prompt: float, unread: float) -> "float | None":
        read, words = reads.at(unread), rate(prompt)
        return None if read is None or words is None else read + 1.0 / words

    prompts = run.prompts()
    first = reply(run.p95, fresh(run.p95))
    if with_reuse and first is not None:
        # A run's first request has nothing to reuse, so it is read whole.
        cold = reply(prompts[0], prompts[0])
        first = None if cold is None else max(cold, first)
    total: "float | None" = 0.0
    for step, prompt in enumerate(prompts):
        read, words = reads.at(prompt if step == 0 else fresh(prompt)), rate(prompt)
        if read is None or words is None:
            total = None
            break
        total += read + run.answer / words
    slowest = rate(max(prompts))
    return _Bound(first, total, None if slowest is None else 1.0 / slowest)


def _limit(promised: str) -> "float | None":
    """A promised length of time in seconds, whole milliseconds as `pact` counts them;
    `None` for one that does not read."""
    read = seconds(promised)
    if read is None or not read * 1000.0 < 2.0**64:
        return None
    ms = whole_milliseconds(read)
    return float(ms // 1000) + float(ms % 1000 * 1_000_000) / 1e9


@dataclass(frozen=True)
class _Judged:
    """The verdicts of one bound, the words it refuses, and the words whose sum holds on
    figures at a statistic that does not keep the promise's."""

    verdicts: dict[str, Any]
    refused: tuple[str, ...]
    provisional: tuple[str, ...]


def _verdicts(demand: Mapping[str, Any], bound: _Bound, measured: "str | None") -> _Judged:
    promises = demand["promises"]
    promised_at = str(promises.get("statistic") or "").strip(SPACE) or PROMISED_WHEN_UNSAID
    kept = held(measured, promised_at)
    out: dict[str, Any] = {}
    refused: list[str] = []
    provisional: list[str] = []
    for word in CHECKED:
        limit = _limit(promises[word]) if word in promises else None
        if limit is None:
            continue
        predicted = bound.of(word)
        holds = None if predicted is None else predicted <= limit
        if not holds:
            refused.append(word)
        elif not kept.holds:
            provisional.append(word)
        out[word] = {
            "promised": promises[word],
            "predicted": _said(predicted),
            "holds": holds,
            "implied": word in demand["implied"],
            "statistic": {
                "measured": measured,
                "promised": promised_at,
                "keeps": kept.holds,
                "says": kept.says,
            },
        }
    return _Judged(out, tuple(refused), tuple(provisional))


def _said(sum_: "float | None") -> str:
    return "unknown" if sum_ is None else seconds_text(sum_)


def _bound_json(
    run: "_Run | None", bound: _Bound, decides: bool, verdicts: dict[str, Any], why: str
) -> dict[str, Any]:
    return {
        "decides": decides,
        "steps": None if run is None else run.steps,
        "first-reply": _said(bound.first),
        "run": _said(bound.run),
        "per-word": _said(bound.per_word),
        "verdicts": verdicts,
        "says": why,
    }


# ── what the catalogue says ─────────────────────────────────────────────────


def _get(node: Any, *path: str) -> Any:
    """The value under `path`, one key at a time; `None` where a step is not there."""
    for key in path:
        if not isinstance(node, Mapping):
            return None
        node = node.get(key)
    return node


def _items(node: Any) -> Iterator[tuple[str, Any]]:
    return iter(node.items() if isinstance(node, Mapping) else ())


def _words(node: Any) -> list[str]:
    """The words of a list, or one word written alone."""
    said = [text_of(n) for n in (node if isinstance(node, list) else [node])]
    return [w for w in said if w is not None]


def _served_by(catalogue: Mapping[str, Any], row: str) -> list[str]:
    """The deployments a row's `served-by` lines name, in the order written."""
    lines = _get(catalogue, "models", row, "served-by")
    named = [text_of(_get(line, "deployment")) for line in lines] if isinstance(lines, list) else []
    return [d for d in named if d is not None]


@dataclass(frozen=True)
class _Measured:
    deployment: str
    statistic: "str | None"
    reads: Curve
    writes: Curve


def _taken_elsewhere(record: Any, revision: "str | None") -> bool:
    """Whether a measurement was taken at another revision than `revision`, the digest of
    the deployment as it stands, or names none: `revision:` is that digest, or twelve or
    more of its first hex digits. `None`, where the host says no digest, decides nothing."""
    if revision is None:
        return False

    def digits(written: str) -> str:
        return written.strip(SPACE).removeprefix("sha256:").lower()

    taken = digits(text_of(_get(record, "revision")) or "")
    return len(taken) < 12 or not digits(revision).startswith(taken)


def _measured_of(
    catalogue: Mapping[str, Any], row: str, reuse: Mapping[str, Mapping[str, str]]
) -> "_Measured | None":
    """What a row is bound on: the first of its deployments that may be bound and whose
    measurement names its harness and sample size, has both tables, and was taken at the
    revision the host says the deployment is at."""
    for deployment in _served_by(catalogue, row):
        if not _bindable(catalogue, deployment):
            continue
        record = _get(catalogue, "measurements", deployment)
        if not text_of(_get(record, "provenance", "harness")):
            continue
        if whole_of(_get(record, "provenance", "sample-size")) is None:
            continue
        if _taken_elsewhere(record, reuse.get(deployment, {}).get("revision")):
            continue
        reads = Curve.read(_get(record, "input-seconds"))
        writes = Curve.read(_get(record, "output-per-second"))
        if reads is not None and writes is not None:
            return _Measured(deployment, text_of(_get(record, "statistic")) or None, reads, writes)
    return None


# ── research, which nothing binds ───────────────────────────────────────────
#
# `crates/pact-loader/src/serving/research.rs`. A research package's gate lifts when
# every capability it requires is listed, at an exposure anybody may use, by the engine
# of each pool its roles stand for or by a plugin installed into it.

_LIFTS_AT = ("stable", "plugin")

#: The one part of an engine record that is one capability and not a map of them, and
#: the one whose maps of capabilities are a level down. Held to the schema by a test.
ONE_CAPABILITY = "stage-contract"
CAPABILITIES_BELOW = {"parsers": ("tool-calls", "reasoning")}


def _bindable(catalogue: Mapping[str, Any], deployment: str) -> bool:
    """Whether the catalogue has this deployment and nothing makes it research."""
    written = _get(catalogue, "deployments", deployment)
    return written is not None and not _waits_for_research(catalogue, written)


def _waits_for_research(catalogue: Mapping[str, Any], deployment: Any) -> bool:
    uses = _get(deployment, "uses")
    for use in uses if isinstance(uses, list) else ():
        name, version = text_of(_get(use, "package")), text_of(_get(use, "version"))
        package = _get(catalogue, "packages", name or "", version or "")
        if text_of(_get(package, "status")) == "research" and not _lifted(
            catalogue, deployment, use, package
        ):
            return True
    return any(
        text_of(_get(catalogue, "engines", text_of(_get(pool, "engine")) or "", "kind")) == "research"
        for _, pool in _items(_get(deployment, "pools"))
    )


def _lifted(catalogue: Mapping[str, Any], deployment: Any, use: Any, package: Any) -> bool:
    """Whether every token `package` requires is there, on every pool that needs it. One
    that requires nothing never is: nothing listed could show an engine runs it."""
    needed = [
        (text_of(_get(pool, "engine")) or "", token)
        for role, tokens in _items(_get(package, "requires"))
        for pool in _pools_of(deployment, _words(_get(use, "roles", role)))
        for token in _words(tokens)
    ]
    return bool(needed) and all(
        _exposure(catalogue, engine, token) in _LIFTS_AT for engine, token in needed
    )


def _pools_of(deployment: Any, bound_to: list[str]) -> list[Any]:
    """The pools a role stands for: those it is bound to, and those that run the work it is."""
    pools = dict(_items(_get(deployment, "pools")))
    return [
        pool
        for name in bound_to
        for pool in (
            [pools[name]]
            if name in pools
            else [p for p in pools.values() if name in _words(_get(p, "runs"))]
        )
    ]


def _exposure(catalogue: Mapping[str, Any], engine: str, token: str) -> "str | None":
    """How exposed `<section>.<name>` is on an engine; `None` when nothing lists it."""
    section, _, name = token.strip(SPACE).partition(".")
    below, _, rest = name.partition(".")
    if rest and below in CAPABILITIES_BELOW.get(section, ()):
        section, name = f"{section}.{below}", rest
    found = _listed(catalogue, engine, section, name)
    if found is not None:
        return found[1]
    # `keeps.kv.found-by.prefix`: the token `kv`, whose `found-by:` holds `prefix`.
    first, _, deeper = name.partition(".")
    found = _listed(catalogue, engine, section, first) if deeper else None
    if found is None:
        return None
    path, _, last = deeper.rpartition(".")
    node = found[0]
    holds = _at(node, deeper) is not None or last in _words(_at(node, path) if path else node)
    return found[1] if holds else None


def _listed(
    catalogue: Mapping[str, Any], engine: str, section: str, name: str
) -> "tuple[Any, str] | None":
    """The capability and its exposure, from the engine's own record or, after it, from a
    plugin installed into it, in name order."""
    record = _get(catalogue, "engines", engine)
    if record is None:
        return None
    installed = _installed(catalogue, engine)
    sources = [(record, "stable")] + [(_get(p, "tokens"), "plugin") for _, p in installed]
    for source, unsaid in sources:
        node = _entry(_at(source, section), section, name)
        if node is not None and _token_holds(catalogue, engine, installed, node):
            said = _get(node, "exposure")
            return node, said.strip(SPACE) if isinstance(said, str) else unsaid
    return None


def _entry(section_node: Any, section: str, name: str) -> Any:
    if section_node is None or section == ONE_CAPABILITY:
        return section_node
    entries = dict(_items(section_node))
    if name in entries or "/" in name:
        return entries.get(name)
    # `hand-off-protocol.kv` is any `kv/<connector>`.
    return next((e for key, e in entries.items() if "/" in key and key.split("/", 1)[0] == name), None)


def _at(node: Any, path: str) -> Any:
    """The value at a dotted path, where a key may itself hold dots."""
    parts = [p for p in path.split(".") if p]
    if not parts:
        return node
    if isinstance(node, list):
        index = whole_of(parts[0])
        return _at(node[index], ".".join(parts[1:])) if index is not None and index < len(node) else None
    for take in range(1, len(parts) + 1):
        below = _get(node, ".".join(parts[:take]))
        found = None if below is None else _at(below, ".".join(parts[take:]))
        if found is not None:
            return found
    return None


def _ranges(written: Any) -> list[tuple[str, str, Any]]:
    """`(what kind of thing, its name, the range)` for each version range written."""
    out = []
    for entry in written if isinstance(written, list) else [written]:
        for kind in ("engine", "platform", "plugin"):
            name = _get(entry, kind)
            if isinstance(name, str):
                out.append((kind, name.strip(SPACE), _get(entry, "range")))
                break
    return out


def _admits(ranges: list[Any], record: Any) -> bool:
    """Whether any range admits the record's build. A range or a build that does not read
    decides nothing, so it admits."""
    build = text_of(_get(record, "build", "version"))
    if build is None or not re.fullmatch(r"[0-9]+(\.[0-9]+)*", build):
        return True
    for written in ranges:
        text = text_of(written)
        said = {} if text is None else decide_version({"written": text, "against": [build]})
        if "admits" not in said or said["admits"][0]:
            return True
    return False


def _installed(catalogue: Mapping[str, Any], engine: str) -> list[tuple[str, Any]]:
    """The plugins whose `versions:` name the engine and admit its build, in name order."""
    record = _get(catalogue, "engines", engine)
    out = []
    for name, plugin in sorted(_items(_get(catalogue, "records", "engine-plugins"))):
        mine = [r for kind, of, r in _ranges(_get(plugin, "versions")) if (kind, of) == ("engine", engine)]
        if mine and _admits(mine, record):
            out.append((name, plugin))
    return out


def _token_holds(
    catalogue: Mapping[str, Any], engine: str, installed: list[tuple[str, Any]], token: Any
) -> bool:
    """Whether a capability's own `versions:` hold. A platform's range is not decided here:
    nothing in a deployment names a platform's version."""
    written = _ranges(_get(token, "versions"))
    for kind, name in {(k, n) for k, n, _ in written}:
        ranges = [r for k, n, r in written if (k, n) == (kind, name)]
        if kind == "engine" and name == engine:
            if not _admits(ranges, _get(catalogue, "engines", engine)):
                return False
        elif kind == "plugin":
            record = dict(installed).get(name)
            if record is None or not _admits(ranges, record):
                return False
    return True


# ── the report ──────────────────────────────────────────────────────────────


def _reuse_of(reuse: Mapping[str, Mapping[str, str]], deployment: str) -> tuple[str, str]:
    said = reuse.get(deployment)
    if said is None:
        return "none", f"nothing says how '{deployment}' reuses a prefix, so no reuse is counted on"
    if said["reuse"] not in REUSE:
        raise ValueError(
            f"'{deployment}' reuses a prefix '{said['reuse']}', which is none of {', '.join(REUSE)}"
        )
    return said["reuse"], said["because"]


def _bind_one(
    demand: Mapping[str, Any],
    catalogue: Mapping[str, Any],
    row: str,
    reuse: Mapping[str, Mapping[str, str]],
) -> dict[str, Any]:
    """The report on `row` alone, naming no other."""
    run = _Run.of(demand)
    measured = _measured_of(catalogue, row, reuse)
    if measured is None:
        said = _verdicts(demand, _UNKNOWN, None)
        served = _served_by(catalogue, row)
        research = bool(served) and not any(_bindable(catalogue, d) for d in served)
        if research:
            named = " and ".join(f"'{d}'" for d in served)
            why = (
                f"'{row}' is served only by {named}, which nothing may bind until "
                "the research that keeps it from being bound is lifted"
            )
            said = _Judged(said.verdicts, tuple(w for w in CHECKED if w in demand["promises"]), ())
        else:
            why = (
                f"'{row}' has no measurement naming its harness and sample size and "
                "taken at the revision serving it: every figure is unknown"
            )
        report = _report(
            demand, row, said,
            _bound_json(run, _UNKNOWN, True, said.verdicts, why),
            _bound_json(run, _UNKNOWN, False, said.verdicts, why),
        )
        if research:
            report["binds"] = False
        return report
    word, because = _reuse_of(reuse, measured.deployment)
    guaranteed = word == "guaranteed"
    bounds = [
        _UNKNOWN if run is None else _sums(run, measured.reads, measured.writes, with_reuse)
        for with_reuse in (False, True)
    ]
    whole, past = (_verdicts(demand, b, measured.statistic) for b in bounds)
    return _report(
        demand, row, past if guaranteed else whole,
        _bound_json(
            run, bounds[0], not guaranteed, whole.verdicts,
            f"every prompt read whole, on the figures of measurements/{measured.deployment}.yaml",
        ),
        _bound_json(
            run, bounds[1], guaranteed, past.verdicts,
            "each prompt after the first read only past what repeats the one before; "
            f"reuse is {word}: {because}",
        ),
    )


def _report(
    demand: Mapping[str, Any],
    row: str,
    decides: _Judged,
    pessimistic: dict[str, Any],
    optimistic: dict[str, Any],
) -> dict[str, Any]:
    implied = demand["implied"]
    compared = any(w in demand["promises"] and w in implied for w in CHECKED)
    agent = demand.get("agent")
    return {
        "agent": demand["workspace"] if agent is None else agent,
        "row": row,
        "binds": all(w in implied for w in decides.refused),
        "provisional": compared or bool(decides.provisional),
        "provisional-on": sorted(decides.provisional),
        "refused-on": sorted(decides.refused),
        "would-bind": None,
        "pessimistic": pessimistic,
        "optimistic": optimistic,
    }


def bind(
    demand: Mapping[str, Any],
    catalogue: Mapping[str, Any],
    row: "str | None",
    reuse: Mapping[str, Mapping[str, str]],
) -> dict[str, Any]:
    """The bind report of `demand` (as `pact demand --json` prints one) against `row` of
    `catalogue` (as `pact show` prints it).

    `row` is the demand's own model when `None`. `reuse` says, for each deployment by
    name, how far requests that share a start reuse it, and why: `{"chat-a": {"reuse":
    "opportunistic", "because": "..."}}`, the word one of `guaranteed`, `opportunistic`
    and `none`. It follows from how a deployment is built, so only a host that can
    resolve one knows it. An entry's `revision`, where the host gives one, is the digest
    `pact compile` prints for the deployment as it stands: a measurement taken at another
    is no figure of it. Every measured deployment is asked for, not the one bound
    alone: a refusal names another row that would bind, on that row's own reuse. One
    that is not there is `none`.

    Answers `{agent, row, binds, provisional, provisional-on, refused-on, would-bind,
    pessimistic, optimistic}`.
    """
    asked = demand["model"] if row is None else row
    report = _bind_one(demand, catalogue, asked, reuse)
    if not report["binds"]:
        for other in sorted(name for name, _ in _items(_get(catalogue, "models"))):
            if other == asked or _measured_of(catalogue, other, reuse) is None:
                continue
            said = _bind_one(demand, catalogue, other, reuse)
            # A row named as one that would bind keeps every promise at its statistic.
            if said["binds"] and not said["provisional-on"]:
                report["would-bind"] = other
                break
    return report
