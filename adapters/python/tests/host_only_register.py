"""The words only a host writes, which PACT carries to something else that acts on them.

`DELEGATED` and `SOMEBODY_ELSE_ACTS_ON_THE_WORD` are capped below thirty because
a long list of excuses is how a guard stops meaning anything, and neither cap
moves for serving. This is ONE separate register, for a narrower claim that is
CHECKED rather than believed. A line may be here only when:

* its group can be reached only through a `host-only: yes` line of the schema,
  which is computed (`schema_groups.host_only_groups`) — no agent author can
  write one of these;
* it names who acts on it; and
* the way it reaches them exists: every path down to it is held by a `carriers:`
  row of that piece in `spec/serving-fit.yaml` (which `pact render` writes into
  the target's contract), or the lines of code that pass it on are in the file
  named, or `pact compile` prints it.

`HOW_MANY` is an exact count. It goes down when something here gains a reader of
its own. It does not go up: a new word is wired, or it does not ship.
"""

from __future__ import annotations

from dataclasses import dataclass, field

import yaml
from schema_groups import REPO, groups, host_only_groups, paths_to
from shipping_code import holds

HOW_MANY = 17


@dataclass(frozen=True)
class Passed:
    """One field, and how what is written there reaches whoever acts on it."""

    #: Who acts on it, and what they do.
    who: str
    #: The words this is claimed for. A word added to the schema later is not
    #: covered, so it fails the guard until somebody decides about it.
    words: tuple[str, ...] = ()
    #: The piece a `carriers:` row gives every path of the field to.
    piece: str = ""
    #: `(file, line of code)`, in the order the word passes through them.
    code: tuple[tuple[str, str], ...] = field(default=())
    #: The path of `pact compile`'s `fields:` table it is printed under.
    printed: str = ""


BUILD = "crates/pact-loader/src/serving/resolved/build.rs"
JSON = "crates/pact-loader/src/serving/resolved/json.rs"
CALL = "crates/pact-control/src/agent/call.rs"
DISPATCH = "crates/pact-control/src/walker/dispatch.rs"

PASSED_ON: dict[str, Passed] = {
    # -- carried by a piece --------------------------------------------------
    "caller-rate.burst": Passed("the gateway lets this many through at once above the rate", piece="gateway"),
    "caller-rate.counted-by": Passed("the gateway counts the rate this way", piece="gateway",
                                     words=("token-bucket", "fixed-window", "sliding-window")),
    "caller-class.screened-by": Passed("the gateway puts each call of the class through this check first", piece="gateway"),
    "caller-class.shares-fairly-by": Passed("the gateway shares a busy pool out between these", piece="gateway"),
    "cache-skip.temperature-above": Passed("the gateway does not answer a call this random from kept answers", piece="gateway"),
    "stream-rate.overall": Passed("the observer adds up the speed of every stream and reports a promise not kept",
                                  piece="observer"),
    "adapters.applied": Passed("the engine agent loads an adapter beside the model or merges it in", piece="engine-agent",
                               words=("on-the-fly", "merged")),
    # -- handed on in what a command prints -----------------------------------
    "verb-token.needs-first": Passed(
        "the engine agent makes sure of it before it makes the call",
        words=("idle", "slots-free", "equal-fingerprint", "listed-in-place", "listed-elastic"),
        code=((CALL, 'let mut needs_first = words(token.get("needs-first"));'),
              ("crates/pact-control/src/change/mod.rs", '"needs-first": v.needs_first,'))),
    "call-shape.method": Passed(
        "the engine agent and the walker make the call with it",
        words=("GET", "PUT", "DELETE"),
        code=((CALL, 'method: field("method"),'), (DISPATCH, 'method: text(v, "method"),'))),
    "member-fact.per": Passed(
        "the walker asks each member, process or data-parallel rank for the fact",
        words=("dp-rank",),
        code=((DISPATCH, 'let per = f.get("per").and_then(Value::as_str).unwrap_or(PER_ABSENT);'),
              ("crates/pact-control/src/walker/mod.rs", '"pointer": ptr, "per": per'))),
    "session-policy.then": Passed(
        "whoever applies the plan does this with the sessions still pinned to the old revision",
        words=("re-pin-at-turn-boundary",),
        code=(("crates/pact-control/src/change/plan.rs", "op.in_flight = Some(self.s.sessions_then.clone());"),
              ("crates/pact-control/src/change/mod.rs", '"in-flight": self.in_flight,'))),
    "forgetting.by": Passed(
        "the engine or the store that keeps the entries chooses which goes first",
        words=("lru", "lfu", "ttl", "refcount"),
        code=((BUILD, 'forgets_by: forgets.and_then(|f| text(f, "by")),'),
              (JSON, '("forgets-by", opt(k.forgets_by.as_deref())),'))),
    "storage.holds": Passed(
        "the people who run the cluster keep the place for this; a member is told where it is by name",
        words=("caches", "kept-state"),
        code=((BUILD, 'holds: words(n.get("holds")),'), (JSON, '("holds", strs(&s.holds)),'))),
    "engine-port.serves": Passed(
        "whoever watches the engine asks this port whether it is well; a renderer looks up `api` and `metrics`",
        words=("health",),
        code=((BUILD, 'serves: words(p.get("serves")),'), (JSON, '("serves", strs(&p.serves)),'))),
    "record.artefact": Passed(
        "the bundle's manifest says what kind of file each one is, for whoever brings it into a closed site",
        words=("tokenizer",),
        code=(("crates/pact-control/src/bundle/manifest.rs",
               'let kind = record_text(record, "artefact").unwrap_or_else(|| wanted.to_string()); g.add(&kind, name,'),)),
    "arrivals.pattern": Passed(
        "the load generator a host measures with spaces its calls this way; PACT's planner uses the rate alone",
        words=("poisson", "gamma", "bursty", "constant", "diurnal", "weibull"),
        printed="expects.arrivals.pattern"),
    "distribution.spread": Passed(
        "the load generator a host measures with draws sizes from this shape; PACT's planner uses the figures beside it",
        words=("lognormal", "exponential", "fixed"),
        printed="expects.requests"),
}


def _matches(pattern: str, path: str) -> bool:
    """`matches` of `crates/pact-render/src/harness.rs`: a pattern holds everything below it."""
    def go(p: list[str], s: list[str]) -> bool:
        if not p:
            return True
        if p[0] == "**":
            return any(go(p[1:], s[k:]) for k in range(len(s) + 1))
        return bool(s) and p[0] in ("*", s[0]) and go(p[1:], s[1:])

    return go(pattern.split("."), path.split("."))


def carriers() -> list[dict[str, object]]:
    return yaml.safe_load((REPO / "spec/serving-fit.yaml").read_text())["carriers"]


def not_carried(name: str, piece: str, rows: list[dict[str, object]]) -> list[str]:
    """The ways down to the field that no row of this piece holds, whatever its bind time."""
    ways = paths_to(groups(), "deployment", *name.split("."))
    held = [p for r in rows if r["piece"] == piece and not r.get("bound-at") for p in r["carries"]]  # type: ignore[attr-defined]
    return sorted(w for w in ways if not any(_matches(p, w) for p in held)) if ways else ["no way down to it"]


def what_is_wrong() -> list[str]:
    """Every line of the register whose claim is not true today."""
    schema, wrong = groups(), []
    hosts, rows = host_only_groups(schema), carriers()
    for name, how in PASSED_ON.items():
        group, _, line = name.partition(".")
        spec = (schema.get(group, {}).get("fields") or {}).get(line)
        if spec is None:
            wrong.append(f"{name}: the schema has no such field")
            continue
        if group not in hosts:
            wrong.append(f"{name}: an agent's own files can hold `{group}`, so this register is not for it")
        if stale := set(how.words) - {str(c) for c in spec.get("choices") or []}:
            wrong.append(f"{name}: does not offer {sorted(stale)}")
        if len(how.who) < 20:
            wrong.append(f"{name}: does not say who acts on it")
        if not (how.piece or how.code or how.printed):
            wrong.append(f"{name}: says nothing about how it gets there")
        if how.piece and (loose := not_carried(name, how.piece, rows)):
            wrong.append(f"{name}: no `carriers:` row gives the {how.piece} {loose}")
        wrong += [f"{name}: `{code}` is not in the code of {file}" for file, code in how.code if not holds(file, code)]
    return wrong
