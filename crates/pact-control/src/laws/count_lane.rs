//! **The count lane** (docs/102 §6.1 C9, §8.3, §8.7 rules 1, 2 and 11;
//! docs/101 §4.11i): the sole writer of every pool's count, deciding all the
//! pools of one deployment together.
//!
//! One decision runs in four stages, each a pure function of its inputs:
//!
//! 1. **The law** ([`super::kernel`]) proposes the members that serve the
//!    load, from the signal the pool follows and the line it is held to.
//!    A signal the observed state does not know is the pool's
//!    `on-signal-loss`: `hold` where it is, or go to its `floor`.
//!    `follow-ratio` with no signal of its own keeps the ratio it holds to
//!    the pool it follows.
//! 2. **How the count moves** (`replica-bounds`): a pool asleep wakes with
//!    `wakes-with` members when its signal is above nothing; it goes to zero
//!    only with `at-least: 0` and `sleeps-after` passed idle; `kept-warm`
//!    adds its members on top of the load's need (`asleep` only where the
//!    engine lists `memory.release`, otherwise they are kept running);
//!    `spends-at-most` stops growth when the period's money is spent
//!    (`when-it-runs-out`: `hold-at-floor`, or `shrink-to-floor`);
//!    `settles-for` keeps a count still inside its window after the last
//!    change (`since_last_change`, an input); `grows-by-at-most` and
//!    `shrinks-by-at-most` limit one step, and none at all inside `every`.
//! 3. **The bounds**: every count is clamped to `[at-least, at-most]`. A law
//!    that asked for more than `at-most` names a unit-replacement proposal
//!    (docs/102 §10: "a unit replacement if counts are at their bounds").
//! 4. **Together** (`replicas.ratio`, `devices-at-most`, the devices
//!    available): the pools' bounds are narrowed jointly by the checker's own
//!    solver ([`pact_loader::serving::fit::solve`]), each count is moved to
//!    the nearest that keeps every ratio and the ceiling (raising the lower
//!    side of a ratio first, so no law's growth is undone; then lowering
//!    toward the solver's least counts, which always hold), and pools that
//!    `yields-first` give devices back first under contention. Where the
//!    bounds cannot all hold, they give way in `when-bounds-conflict` order
//!    (default `[floors, ratio, ceiling]`, the first kept longest), the
//!    critical-path pool — the one the route's `answers-from` runs on — is
//!    kept at its floor throughout, and an event names what gave way.
//!
//! At run time ([`at_run_time`]) a pool whose count a target's own
//! controller is observed writing (`co-writers: {x: enabled}` touching
//! `replicas.pools.<p>`, as the render-target record says) is not written:
//! the decision holds its count and says why, under
//! `serving/two-writers-at-run-time` (docs/102 §15 test 29).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use pact_loader::serving::Catalogue;
use pact_loader::serving::capability::{self, Lookup};
use pact_loader::serving::exposure::{PROMISED_WHEN_UNSAID, quantile};
use pact_loader::serving::fit::{self, Count, Proportion, Ratio, Solved};
use pact_loader::serving::resolved::ResolvedDeployment;
use pact_render::TargetRecord;
use serde_json::{Value, json};

use super::kernel::{self, Reading};
use super::writer_table;
use super::{Behaviour, CountDecision, CountInput, Law, Measure, RatioBound, StepLimit};
use crate::Refusal;
use crate::observed::{MetricSample, Observed};

/// The order bounds give way in when nothing says otherwise.
pub const DEFAULT_ORDER: [&str; 3] = ["floors", "ratio", "ceiling"];

/// The signal a pool's count follows and the line the law holds it to: the
/// per-member target for `target-track`, the quantile's line for
/// `at-least-quantile`, the mark `step-bounded` steps around.
#[derive(Debug, Clone, PartialEq)]
pub struct Signal {
    pub reads: Measure,
    pub line: f64,
}

/// A spending ceiling and where it stands (`spends-at-most`,
/// `resets-every`, `when-it-runs-out`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Spend {
    /// Money in one period.
    pub at_most: f64,
    /// Spent since the period began.
    pub spent: f64,
    pub resets_every: Duration,
    /// How long ago the period began; at or past `resets_every`, nothing is
    /// spent yet.
    pub since_reset: Option<Duration>,
    /// What one more member costs over the rest of the period, when known.
    pub per_member: Option<f64>,
    /// `hold-at-floor` (when not written) or `shrink-to-floor`.
    pub when_it_runs_out: String,
}

/// What the count lane knows of a pool beyond [`CountInput`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Extra {
    /// `None`: the first of the input's metrics is the signal, with no line.
    pub signal: Option<Signal>,
    /// The route's `answers-from` runs on this pool.
    pub critical: bool,
    /// The engine lists `memory.release`, so members may be kept asleep.
    pub may_sleep: bool,
    /// How long the pool has had nothing to do.
    pub idle_for: Option<Duration>,
    /// Devices one member takes.
    pub devices_per_member: f64,
    pub spend: Option<Spend>,
}

/// What the pools decide together.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Joint {
    /// `replicas.devices-at-most`.
    pub devices_at_most: Option<u64>,
    /// The devices the deployment can have now (after a fault, fewer). Never
    /// exceeded, whatever gives way.
    pub devices_available: Option<u64>,
    /// Devices another claim needs given back (contention): pools that
    /// `yields-first` give them first.
    pub devices_short: u64,
}

/// Something the count lane did that a reader should be told of.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Event {
    /// `bounds-gave-way`, `yielded`, `still-short`, `unit-replacement`.
    pub what: String,
    pub pools: Vec<String>,
    pub says: String,
}

/// A count at its bound with a law asking for more: what a unit
/// replacement (larger members, or a revision raising `at-most`) has to
/// meet.
#[derive(Debug, Clone, PartialEq)]
pub struct UnitProposal {
    pub pool: String,
    pub wants: i64,
    pub at_most: i64,
    pub says: String,
}

/// Everything one decision of the count lane came to.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CountOutcome {
    /// One per pool, sorted by pool.
    pub decisions: Vec<CountDecision>,
    pub events: Vec<Event>,
    pub proposals: Vec<UnitProposal>,
    pub refusals: Vec<Refusal>,
}

impl CountOutcome {
    /// Keys in one order, every list sorted.
    pub fn to_json(&self) -> Value {
        let mut events = self.events.clone();
        events.sort();
        let mut proposals = self.proposals.clone();
        proposals.sort_by(|a, b| a.pool.cmp(&b.pool));
        json!({
            "decisions": self.decisions.iter().map(|d| json!({
                "pool": d.pool, "value": d.value, "clamped-by": d.clamped_by, "why": d.why,
            })).collect::<Vec<_>>(),
            "events": events.iter().map(|e| json!({"what": e.what, "pools": e.pools, "says": e.says})).collect::<Vec<_>>(),
            "proposals": proposals.iter().map(|p| json!({
                "pool": p.pool, "wants": p.wants, "at-most": p.at_most, "says": p.says,
            })).collect::<Vec<_>>(),
            "refusals": crate::change::refusals_json(&self.refusals),
        })
    }
}

/// The foundation's entry: [`decide`] with nothing known beyond the inputs.
pub fn counts(inputs: &[CountInput], conflict_order: &[String]) -> Vec<CountDecision> {
    decide(inputs, &BTreeMap::new(), &Joint::default(), conflict_order).decisions
}

/// One pool on its way through the stages.
#[derive(Debug, Clone)]
struct Pool<'a> {
    input: &'a CountInput,
    extra: Extra,
    /// After stages 1-3.
    alone: i64,
    /// After stage 4.
    value: i64,
    clamped_by: Option<String>,
    notes: Vec<String>,
    /// Held where it is (a co-writer): stage 4 treats its count as fixed.
    fixed: bool,
}

/// Every pool's count, decided together.
pub fn decide(
    inputs: &[CountInput],
    extras: &BTreeMap<String, Extra>,
    joint: &Joint,
    conflict_order: &[String],
) -> CountOutcome {
    decide_holding(inputs, extras, joint, conflict_order, &BTreeMap::new())
}

/// [`decide`], after refusing to write any count a target controller is
/// observed writing too (`records` are the render-target records of the
/// targets the deployment runs on, which say what each controller touches),
/// or that the writer table does not give the count lane.
pub fn at_run_time(
    inputs: &[CountInput],
    extras: &BTreeMap<String, Extra>,
    joint: &Joint,
    conflict_order: &[String],
    observed: &Observed,
    records: &[TargetRecord],
) -> CountOutcome {
    let mut held: BTreeMap<String, Refusal> = BTreeMap::new();
    for input in inputs {
        let path = writer_table::count_path(&input.pool);
        let writer = writer_table::writer_word(&path, None);
        if writer.as_deref().and_then(writer_table::lane_of) != Some(super::Lane::Count) {
            let said = writer.unwrap_or_else(|| "no row".to_string());
            held.insert(
                input.pool.clone(),
                Refusal::new(
                    writer_table::TWO_WRITERS_AT_RUN_TIME,
                    format!("spec/serving-change.yaml gives `{path}` to '{said}', not the count lane"),
                    "the count lane as the one writer of every count".to_string(),
                    said,
                    "Give `replicas.pools.*.count` to `count-lane` in the writers table.".to_string(),
                )
                .on(path),
            );
            continue;
        }
        if let Some((name, record)) = writer_table::co_writers_on(&input.pool, observed, records)
            .into_iter()
            .next()
        {
            held.insert(
                input.pool.clone(),
                writer_table::refusal(&input.pool, &name, record.as_deref()),
            );
        }
    }
    decide_holding(inputs, extras, joint, conflict_order, &held)
}

fn decide_holding(
    inputs: &[CountInput],
    extras: &BTreeMap<String, Extra>,
    joint: &Joint,
    conflict_order: &[String],
    held: &BTreeMap<String, Refusal>,
) -> CountOutcome {
    let mut sorted: Vec<&CountInput> = inputs.iter().collect();
    sorted.sort_by(|a, b| a.pool.cmp(&b.pool));
    sorted.dedup_by(|a, b| a.pool == b.pool);
    let mut out = CountOutcome::default();
    let mut pools: Vec<Pool> = sorted
        .iter()
        .map(|input| Pool {
            input,
            extra: extras.get(&input.pool).cloned().unwrap_or_default(),
            alone: input.current,
            value: input.current,
            clamped_by: None,
            notes: Vec::new(),
            fixed: false,
        })
        .collect();

    // Stages 1-3, pools with a signal of their own first, then the pools
    // that follow a ratio.
    let follows_alone = |p: &Pool| p.input.law == Law::FollowRatio && p.extra.signal.is_none();
    for p in &mut pools {
        if let Some(refusal) = held.get(&p.input.pool) {
            p.fixed = true;
            p.clamped_by = Some("co-writer".to_string());
            p.notes.push(format!("not written: {}", refusal.message()));
            out.refusals.push(refusal.clone());
            continue;
        }
        if !follows_alone(p) {
            let (value, clamped, notes, proposal) = alone(p, None);
            (p.alone, p.clamped_by, p.notes) = (value, clamped, notes);
            out.proposals.extend(proposal);
        }
    }
    for i in 0..pools.len() {
        if pools[i].fixed || !follows_alone(&pools[i]) {
            continue;
        }
        let partner = partner_of(&pools[i].input.pool, &pools[i].input.ratios).and_then(|name| {
            pools
                .iter()
                .find(|q| q.input.pool == name && !follows_alone(q))
                .map(|q| (q.input.current, q.alone))
        });
        let (alone, clamped, notes, proposal) = alone(&pools[i], Some(partner));
        let p = &mut pools[i];
        (p.alone, p.clamped_by, p.notes) = (alone, clamped, notes);
        out.proposals.extend(proposal);
    }
    for p in &mut pools {
        p.value = p.alone;
    }

    together(&mut pools, joint, conflict_order, &mut out.events);

    for p in &pools {
        out.decisions.push(CountDecision {
            pool: p.input.pool.clone(),
            value: p.value,
            clamped_by: p.clamped_by.clone(),
            why: p.notes.join("; "),
        });
    }
    for proposal in &out.proposals {
        out.events.push(Event {
            what: "unit-replacement".to_string(),
            pools: vec![proposal.pool.clone()],
            says: proposal.says.clone(),
        });
    }
    out.events.sort();
    out
}

/// The pool a `follow-ratio` pool follows: the other end of the first ratio
/// line that names it.
fn partner_of(pool: &str, ratios: &[RatioBound]) -> Option<String> {
    ratios.iter().find_map(|r| {
        if r.of == pool {
            Some(r.to.clone())
        } else if r.to == pool {
            Some(r.of.clone())
        } else {
            None
        }
    })
}

/// The signal and its line: the one [`Extra`] names, else the first metric
/// with no line.
fn signal_of(p: &Pool) -> Option<(String, Option<f64>, Option<f64>)> {
    let (reads, line) = match &p.extra.signal {
        Some(s) => (s.reads.clone(), Some(s.line)),
        None => (Measure::named(&p.input.metrics.first()?.name), None),
    };
    let value = reads.value(&p.input.metrics);
    Some((reads.said(), value, line))
}

fn limit(step: Option<&StepLimit>, now: i64) -> Option<(i64, Duration)> {
    let step = step?;
    let by_share = step.share.map(|s| ((s * now as f64).floor() as i64).max(1));
    let n = match (step.count, by_share) {
        (Some(c), Some(s)) => c.min(s),
        (Some(c), None) => c,
        (None, Some(s)) => s,
        (None, None) => return None,
    };
    Some((n.max(1), step.every))
}

type Alone = (i64, Option<String>, Vec<String>, Option<UnitProposal>);

/// Stages 1-3 for one pool. `partner` is `Some` for a `follow-ratio` pool
/// with no signal of its own: the partner's count now and next, or `None`
/// when it has no partner that decides alone.
fn alone(p: &Pool, partner: Option<Option<(i64, i64)>>) -> Alone {
    let input = p.input;
    let b: &Behaviour = &input.behaviour;
    let now = input.current.max(0);
    let (floor, ceiling) = (input.at_least.max(0), input.at_most.max(input.at_least.max(0)));
    let mut notes = Vec::new();
    let mut clamped: Option<String> = None;
    let (warm, warm_as) = b.kept_warm.clone().map_or((0, String::new()), |(n, a)| (n.max(0), a));
    let serving_now = (now - warm.min(now)).max(0);

    // Stage 1: the law.
    let signal = signal_of(p);
    let lost = matches!(&signal, Some((_, None, _)));
    let wanted_total: f64;
    let mut want: i64;
    let mut skip_moves = false;
    if lost {
        let name = signal.as_ref().map(|s| s.0.clone()).unwrap_or_default();
        if b.on_signal_loss.trim() == "floor" {
            want = floor;
            skip_moves = true;
            notes.push(format!("the signal '{name}' is not known: `on-signal-loss: floor`"));
        } else {
            want = now;
            notes.push(format!("the signal '{name}' is not known: `on-signal-loss: hold`"));
        }
        wanted_total = want as f64;
    } else {
        let (up, _) = limit(b.grows_by_at_most.as_ref(), serving_now).unwrap_or((1, Duration::ZERO));
        let (down, _) = limit(b.shrinks_by_at_most.as_ref(), serving_now).unwrap_or((1, Duration::ZERO));
        let reading = Reading {
            now: serving_now as f64,
            signal: signal.as_ref().and_then(|s| s.1),
            line: signal.as_ref().and_then(|s| s.2),
            up: up as f64,
            down: down as f64,
            at_least: 0.0,
            at_most: f64::MAX,
        };
        let next = match partner {
            Some(Some((partner_now, partner_next))) => {
                let warm_free = Reading {
                    now: now as f64,
                    ..reading
                };
                kernel::follow(&warm_free, partner_now as f64, partner_next as f64)
            }
            Some(None) => kernel::next(
                Law::FollowRatio,
                &Reading {
                    signal: None,
                    ..reading
                },
            ),
            None => kernel::next(input.law, &reading),
        };
        notes.push(next.why.clone());
        let follows_whole = matches!(partner, Some(Some(_)));
        let mut serving = next.value.ceil() as i64;
        wanted_total = next.wanted + if follows_whole { 0.0 } else { warm as f64 };

        // Stage 2: sleep and wake, then kept-warm.
        let asks = signal.as_ref().and_then(|s| s.1).is_some_and(|v| v > 0.0);
        if serving_now == 0 && asks && serving < 1 {
            serving = b.wakes_with.unwrap_or(1).max(1);
            notes.push(format!("wakes with {serving}"));
        } else if serving_now == 0 && asks && b.wakes_with.is_some() {
            serving = serving.max(b.wakes_with.unwrap_or(1));
            notes.push(format!("wakes with {serving}"));
        }
        if serving < 1 && !follows_whole {
            let may = floor == 0
                && b.sleeps_after
                    .is_some_and(|after| p.extra.idle_for.is_some_and(|idle| idle >= after));
            let quiet = signal.as_ref().and_then(|s| s.1).is_some_and(|v| v <= 0.0);
            if floor == 0 && serving_now == 0 && quiet {
                serving = 0;
                notes.push("stays at zero: nothing serves and the signal asks for nothing".to_string());
            } else if may {
                serving = 0;
                notes.push("sleeps: `at-least: 0` and idle past `sleeps-after`".to_string());
            } else {
                serving = 1;
                if floor == 0 {
                    notes.push("stays at one: a pool goes to zero only idle past `sleeps-after`".to_string());
                }
            }
        }
        want = if follows_whole { serving } else { serving + warm };
        if warm > 0 && !follows_whole {
            let asleep = warm_as.trim() == "asleep";
            if asleep && p.extra.may_sleep {
                notes.push(format!("{warm} kept warm, asleep"));
            } else if asleep {
                notes.push(format!(
                    "{warm} kept warm and running: the engine lists no `memory.release`, so none can be kept asleep"
                ));
            } else {
                notes.push(format!("{warm} kept warm, running"));
            }
        }
    }

    // Stage 2: money.
    if let Some(spend) = &p.extra.spend {
        let reset = spend.since_reset.is_some_and(|s| s >= spend.resets_every);
        let spent = if reset { 0.0 } else { spend.spent };
        let left = spend.at_most - spent;
        if left <= 0.0 {
            if spend.when_it_runs_out.trim() == "shrink-to-floor" {
                want = floor;
                skip_moves = true;
                notes.push("the spending ceiling is reached: `when-it-runs-out: shrink-to-floor`".to_string());
            } else if want > now {
                want = now;
                notes.push("the spending ceiling is reached: `when-it-runs-out: hold-at-floor`, no growth".to_string());
            }
            clamped = Some("spends-at-most".to_string());
        } else if let Some(each) = spend.per_member.filter(|c| *c > 0.0)
            && want > now
        {
            let more = (left / each).floor() as i64;
            if want > now + more {
                want = now + more;
                clamped = Some("spends-at-most".to_string());
                notes.push(format!("the money left in the period pays for {more} more"));
            }
        }
    }

    // Stage 2: settling and steps.
    if !skip_moves {
        let since = input.since_last_change;
        let inside = |window: Option<Duration>| match (since, window) {
            (Some(s), Some(w)) => s < w,
            _ => false,
        };
        if want > now && inside(b.settles_up) {
            want = now;
            clamped = Some("settles-for.up".to_string());
            notes.push("settling after the last change: no growth yet".to_string());
        } else if want < now && inside(b.settles_down) {
            want = now;
            clamped = Some("settles-for.down".to_string());
            notes.push("settling after the last change: no shrink yet".to_string());
        }
        if want > now
            && let Some((n, every)) = limit(b.grows_by_at_most.as_ref(), now)
        {
            if inside(Some(every)) {
                want = now;
                clamped = Some("grows-by-at-most".to_string());
                notes.push("it grew inside `grows-by-at-most.every`: no growth yet".to_string());
            } else if want > now + n {
                want = now + n;
                clamped = Some("grows-by-at-most".to_string());
                notes.push(format!("grows by at most {n}"));
            }
        }
        if want < now
            && let Some((n, every)) = limit(b.shrinks_by_at_most.as_ref(), now)
        {
            if inside(Some(every)) {
                want = now;
                clamped = Some("shrinks-by-at-most".to_string());
                notes.push("it shrank inside `shrinks-by-at-most.every`: no shrink yet".to_string());
            } else if want < now - n {
                want = now - n;
                clamped = Some("shrinks-by-at-most".to_string());
                notes.push(format!("shrinks by at most {n}"));
            }
        }
    }

    // Stage 3: the revision's bounds, always last.
    let mut proposal = None;
    let (value, bound) = kernel::clamp(want as f64, floor as f64, ceiling as f64);
    if let Some(bound) = bound {
        clamped = Some(bound.to_string());
    }
    if wanted_total > ceiling as f64 && !lost {
        let wants = wanted_total.ceil().min(i64::MAX as f64) as i64;
        let says = format!(
            "'{}' is at its `at-most: {ceiling}` and its law asks for {wants}: a unit replacement is proposed — larger members, or a revision that raises `at-most`",
            input.pool
        );
        notes.push(says.clone());
        proposal = Some(UnitProposal {
            pool: input.pool.clone(),
            wants,
            at_most: ceiling,
            says,
        });
    }
    (value as i64, clamped, notes, proposal)
}

/// The `when-bounds-conflict` words in the order they are kept: those
/// written, then the rest of the default order.
pub fn order_of(written: &[String]) -> Vec<&'static str> {
    let mut order: Vec<&'static str> = Vec::new();
    for w in written {
        if let Some(word) = DEFAULT_ORDER.iter().find(|d| **d == w.trim())
            && !order.contains(word)
        {
            order.push(word);
        }
    }
    for word in DEFAULT_ORDER {
        if !order.contains(&word) {
            order.push(word);
        }
    }
    order
}

/// Stage 4: every count together.
fn together(pools: &mut [Pool], joint: &Joint, conflict_order: &[String], events: &mut Vec<Event>) {
    if pools.is_empty() {
        return;
    }
    let mut lines: Vec<RatioBound> = Vec::new();
    for p in pools.iter() {
        for r in &p.input.ratios {
            let known = |name: &str| pools.iter().any(|q| q.input.pool == name);
            if known(&r.of) && known(&r.to) && !lines.contains(r) {
                lines.push(r.clone());
            }
        }
    }
    let order = order_of(conflict_order);
    // The bounds `on` names, as the solver reads them; the critical-path
    // pool keeps its floor whatever is on, and the devices there are are
    // never exceeded.
    let system = |on: &[&str]| -> (BTreeMap<String, Count>, Vec<Ratio>, Option<u64>) {
        let floors = on.contains(&"floors");
        let counts: BTreeMap<String, Count> = pools
            .iter()
            .map(|p| {
                let (lo, hi) = if p.fixed {
                    (p.input.current.max(0), p.input.current.max(0))
                } else {
                    let lo = if floors || p.extra.critical {
                        p.input.at_least.max(0)
                    } else {
                        0
                    };
                    (lo, p.input.at_most.max(p.input.at_least.max(0)))
                };
                (
                    p.input.pool.clone(),
                    Count {
                        at_least: Some(lo as u64),
                        at_most: Some(hi as u64),
                        listed: true,
                        devices: p.extra.devices_per_member,
                    },
                )
            })
            .collect();
        let ratios: Vec<Ratio> = if on.contains(&"ratio") {
            lines
                .iter()
                .map(|r| Ratio {
                    of: r.of.clone(),
                    to: r.to.clone(),
                    at_least: r.at_least,
                    at_most: r.at_most,
                })
                .collect()
        } else {
            Vec::new()
        };
        let cap = match (
            if on.contains(&"ceiling") {
                joint.devices_at_most
            } else {
                None
            },
            joint.devices_available,
        ) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        (counts, ratios, cap)
    };
    let holds = |on: &[&str]| {
        let (counts, ratios, cap) = system(on);
        matches!(fit::solve(&counts, &ratios, cap), Solved::Holds(_))
    };
    // Everything, if it holds; otherwise each bound in the written order,
    // kept if it still holds with those kept before it.
    let mut on: Vec<&str> = order.clone();
    let mut first_conflict: Option<Vec<String>> = None;
    if !holds(&on) {
        let (counts, ratios, cap) = system(&on);
        if let Solved::Conflict(why) = fit::solve(&counts, &ratios, cap) {
            first_conflict = Some(why.iter().map(fit::Bound::key).collect());
        }
        on.clear();
        for word in &order {
            let mut tried = on.clone();
            tried.push(word);
            if holds(&tried) {
                on = tried;
            }
        }
    }
    let (counts, ratios, cap) = system(&on);
    if let Solved::Holds(ranges) = fit::solve(&counts, &ratios, cap) {
        place(pools, &ranges, &ratios, cap, joint.devices_short, events);
        if on.len() < order.len() {
            // What the counts chosen actually break, of what was let go.
            let gave: Vec<&str> = order
                .iter()
                .copied()
                .filter(|w| !on.contains(w))
                .filter(|word| broken(pools, &lines, joint.devices_at_most, word))
                .collect();
            let names: Vec<String> = pools.iter().map(|p| p.input.pool.clone()).collect();
            events.push(Event {
                what: "bounds-gave-way".to_string(),
                pools: names,
                says: format!(
                    "the bounds cannot all hold ({}); kept {}, gave way: {}; the critical-path pool{} kept at {} floor",
                    first_conflict.clone().unwrap_or_default().join(", "),
                    if on.is_empty() {
                        "nothing but the devices there are".to_string()
                    } else {
                        on.join(", ")
                    },
                    if gave.is_empty() {
                        "nothing the counts chosen break".to_string()
                    } else {
                        gave.join(", ")
                    },
                    critical_names(pools),
                    if pools.iter().filter(|p| p.extra.critical).count() > 1 {
                        "their"
                    } else {
                        "its"
                    },
                ),
            });
            for p in pools.iter_mut() {
                if p.value < p.input.at_least && !p.fixed {
                    p.clamped_by = Some("when-bounds-conflict".to_string());
                    p.notes.push(format!(
                        "below its floor: `when-bounds-conflict` gave way on {}",
                        gave.join(", ")
                    ));
                }
            }
        }
        return;
    }
    // Not even the critical-path floor fits the devices there are.
    let available = joint.devices_available.unwrap_or(u64::MAX) as f64;
    let mut left = available;
    for p in pools.iter_mut() {
        if p.fixed {
            left -= p.input.current as f64 * p.extra.devices_per_member;
        }
    }
    for p in pools.iter_mut().filter(|p| !p.fixed) {
        let n = if p.extra.critical {
            let fits = if p.extra.devices_per_member > 0.0 {
                (left / p.extra.devices_per_member).floor().max(0.0) as i64
            } else {
                p.input.at_least
            };
            fits.min(p.input.at_least.max(0))
        } else {
            0
        };
        left -= n as f64 * p.extra.devices_per_member;
        p.value = n;
        p.clamped_by = Some("when-bounds-conflict".to_string());
        p.notes
            .push("no bounds fit the devices there are; only the critical-path pool is kept".to_string());
    }
    events.push(Event {
        what: "bounds-gave-way".to_string(),
        pools: pools.iter().map(|p| p.input.pool.clone()).collect(),
        says: format!(
            "not even the critical-path floor fits the {available} devices there are ({}); every other pool gave way",
            first_conflict.unwrap_or_default().join(", ")
        ),
    });
}

/// Whether the counts chosen break the bounds `word` names.
fn broken(pools: &[Pool], lines: &[RatioBound], devices_at_most: Option<u64>, word: &str) -> bool {
    let n = |name: &str| {
        pools
            .iter()
            .find(|p| p.input.pool == name)
            .map_or(0, |p| p.value.max(0) as u64)
    };
    match word {
        "floors" => pools.iter().any(|p| p.value < p.input.at_least),
        "ratio" => lines.iter().any(|r| {
            let (of, to) = (n(&r.of), n(&r.to));
            r.at_least.is_some_and(|lo| of < Proportion::of(lo).ceil_times(to))
                || r.at_most.is_some_and(|hi| of > Proportion::of(hi).floor_times(to))
        }),
        "ceiling" => devices_at_most.is_some_and(|cap| {
            pools
                .iter()
                .map(|p| p.value.max(0) as f64 * p.extra.devices_per_member)
                .sum::<f64>()
                > cap as f64 + 1e-9
        }),
        _ => false,
    }
}

fn critical_names(pools: &[Pool]) -> String {
    let names: Vec<String> = pools
        .iter()
        .filter(|p| p.extra.critical)
        .map(|p| format!("'{}'", p.input.pool))
        .collect();
    if names.is_empty() {
        " (none named)".to_string()
    } else {
        format!(" {}", names.join(", "))
    }
}

/// One ratio line by pool index: `(of, to, at-least, at-most, its index)`.
type Line = (usize, usize, Option<Proportion>, Option<Proportion>, usize);

/// Each count as near its own decision as the ratios and the ceiling allow,
/// inside the solver's ranges.
fn place(
    pools: &mut [Pool],
    ranges: &BTreeMap<String, (u64, Option<u64>)>,
    ratios: &[Ratio],
    cap: Option<u64>,
    short: u64,
    events: &mut Vec<Event>,
) {
    let index: BTreeMap<String, usize> = pools
        .iter()
        .enumerate()
        .map(|(i, p)| (p.input.pool.clone(), i))
        .collect();
    let least: Vec<u64> = pools.iter().map(|p| ranges[&p.input.pool].0).collect();
    let most: Vec<u64> = pools
        .iter()
        .map(|p| ranges[&p.input.pool].1.unwrap_or(p.input.at_most.max(0) as u64))
        .collect();
    let mut n: Vec<u64> = pools
        .iter()
        .enumerate()
        .map(|(i, p)| (p.alone.max(0) as u64).clamp(least[i], most[i].max(least[i])))
        .collect();
    let lines: Vec<Line> = ratios
        .iter()
        .enumerate()
        .map(|(k, r)| {
            (
                index[&r.of],
                index[&r.to],
                r.at_least.map(Proportion::of),
                r.at_most.map(Proportion::of),
                k,
            )
        })
        .collect();
    let mut why: BTreeMap<usize, String> = BTreeMap::new();

    // Raise the lower side of every ratio first.
    for _ in 0..(64 * (lines.len() + 1)) {
        let mut changed = false;
        for &(of, to, lo, hi, k) in &lines {
            if let Some(lo) = lo {
                let need = lo.ceil_times(n[to]);
                if n[of] < need && need <= most[of] {
                    n[of] = need;
                    why.insert(of, format!("ratio.{k}.at-least"));
                    changed = true;
                }
            }
            if let Some(hi) = hi
                && let Some(need) = hi.ceil_over(n[of])
                && n[to] < need
                && need <= most[to]
            {
                n[to] = need;
                why.insert(to, format!("ratio.{k}.at-most"));
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let devices: Vec<f64> = pools.iter().map(|p| p.extra.devices_per_member.max(0.0)).collect();
    // Contention: pools that yield first give devices back.
    if short > 0 {
        let mut owed = short as f64;
        let mut gave: Vec<String> = Vec::new();
        for (i, p) in pools.iter().enumerate() {
            if owed <= 0.0 || !p.input.behaviour.yields_first || p.fixed || devices[i] <= 0.0 {
                continue;
            }
            let room = n[i] - least[i];
            let take = ((owed / devices[i]).ceil() as u64).min(room);
            if take > 0 {
                n[i] -= take;
                owed -= take as f64 * devices[i];
                why.insert(i, "yields-first".to_string());
                gave.push(format!("'{}' gives back {take}", p.input.pool));
            }
        }
        if !gave.is_empty() {
            events.push(Event {
                what: "yielded".to_string(),
                pools: pools
                    .iter()
                    .filter(|p| p.input.behaviour.yields_first)
                    .map(|p| p.input.pool.clone())
                    .collect(),
                says: format!("devices were short: {}", gave.join(", ")),
            });
        }
        if owed > 0.0 {
            events.push(Event {
                what: "still-short".to_string(),
                pools: Vec::new(),
                says: format!("{owed} devices are still short once every pool that yields first is at its floor"),
            });
        }
    }

    // Then lower toward the least counts, which always hold, until every
    // ratio and the ceiling hold.
    let taken = |n: &[u64]| -> f64 { n.iter().zip(&devices).map(|(c, d)| *c as f64 * d).sum() };
    let mut guard = 0;
    loop {
        guard += 1;
        if guard > 100_000 {
            n.clone_from(&least);
            break;
        }
        let mut changed = false;
        for &(of, to, lo, hi, k) in &lines {
            if let Some(lo) = lo
                && n[of] < lo.ceil_times(n[to])
            {
                let to_now = lo.floor_over(n[of]).unwrap_or(n[to]).max(least[to]);
                if to_now < n[to] {
                    n[to] = to_now;
                    why.insert(to, format!("ratio.{k}.at-least"));
                    changed = true;
                }
            }
            if let Some(hi) = hi
                && n[of] > hi.floor_times(n[to])
            {
                let of_now = hi.floor_times(n[to]).max(least[of]);
                if of_now < n[of] {
                    n[of] = of_now;
                    why.insert(of, format!("ratio.{k}.at-most"));
                    changed = true;
                }
            }
        }
        if let Some(cap) = cap
            && taken(&n) > cap as f64 + 1e-9
        {
            // The pool to give way: one that yields first, then one off the
            // critical path, then the one taking the most devices.
            let pick = (0..pools.len())
                .filter(|&i| n[i] > least[i] && devices[i] > 0.0 && !pools[i].fixed)
                .min_by(|&a, &b| {
                    let key = |i: usize| (!pools[i].input.behaviour.yields_first, pools[i].extra.critical);
                    key(a)
                        .cmp(&key(b))
                        .then((n[b] as f64 * devices[b]).total_cmp(&(n[a] as f64 * devices[a])))
                        .then(a.cmp(&b))
                });
            if let Some(i) = pick {
                let over = taken(&n) - cap as f64;
                let drop = ((over / devices[i]).ceil() as u64).clamp(1, n[i] - least[i]);
                n[i] -= drop;
                why.insert(i, "devices-at-most".to_string());
                changed = true;
            } else {
                n.clone_from(&least);
                break;
            }
        }
        if !changed {
            break;
        }
    }

    for (i, p) in pools.iter_mut().enumerate() {
        if p.fixed {
            continue;
        }
        let v = n[i] as i64;
        if v != p.alone
            && let Some(w) = why.get(&i)
        {
            p.clamped_by = Some(w.clone());
            p.notes.push(format!("moved from {} to {v} to keep `{w}`", p.alone));
        }
        p.value = v;
    }
}

// ---------------------------------------------------------------------------
// Reading the inputs off a resolved deployment and an observed state.

fn field<'a>(rd: &'a ResolvedDeployment, path: &str) -> Option<&'a Value> {
    rd.fields.iter().find(|f| f.path == path).map(|f| &f.value)
}

fn text(rd: &ResolvedDeployment, path: &str) -> Option<String> {
    match field(rd, path)? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(if *b { "yes".into() } else { "no".into() }),
        _ => None,
    }
}

fn int(rd: &ResolvedDeployment, path: &str) -> Option<i64> {
    field(rd, path)?.as_i64()
}

fn duration(rd: &ResolvedDeployment, path: &str) -> Option<Duration> {
    text(rd, path).and_then(|t| crate::duration(&t))
}

fn step(rd: &ResolvedDeployment, path: &str) -> Option<StepLimit> {
    Some(StepLimit {
        count: int(rd, &format!("{path}.count")),
        share: field(rd, &format!("{path}.share")).and_then(Value::as_f64),
        every: duration(rd, &format!("{path}.every"))?,
    })
}

/// The measure a followed signal is read at: a promise's own statistic
/// (`promises.statistic`, else [`PROMISED_WHEN_UNSAID`]), whose line it is
/// held to. Nothing says one for any other signal.
fn measure_of(rd: &ResolvedDeployment, name: &str) -> Measure {
    let mut reads = Measure::named(name);
    if field(rd, &format!("promises.{name}")).is_some() {
        let held_at = text(rd, "promises.statistic").unwrap_or_else(|| PROMISED_WHEN_UNSAID.to_string());
        if quantile(&held_at).is_some() {
            reads.statistic = Some("percentile".to_string());
            reads.at = Some(held_at);
        } else {
            reads.statistic = Some(held_at);
        }
    }
    reads
}

/// What one deployment's count lane reads, from its resolved form, the
/// observed state, the time since each pool's count last changed, and the
/// line each followed signal is held to (`lines`, by signal name: where a
/// signal is one of the deployment's promise words, its promise is the line
/// when `lines` says nothing).
pub struct Read {
    pub inputs: Vec<CountInput>,
    pub extras: BTreeMap<String, Extra>,
    pub joint: Joint,
    pub order: Vec<String>,
}

/// The figure a `follows-at:` line is held at: a time in seconds, a share, or
/// a plain count.
fn line_of(written: &str) -> Option<f64> {
    written.trim().parse::<f64>().ok().or_else(|| crate::duration(written).map(|d| d.as_secs_f64()))
}

/// Read the count lane's inputs.
pub fn read(
    cat: &Catalogue,
    rd: &ResolvedDeployment,
    observed: &Observed,
    since: &BTreeMap<String, Duration>,
    lines: &BTreeMap<String, f64>,
) -> Read {
    let critical: BTreeSet<String> = rd
        .route
        .answers_from
        .as_ref()
        .map(|w| {
            rd.pools
                .iter()
                .filter(|p| p.runs.contains(w))
                .map(|p| p.name.clone())
                .collect()
        })
        .unwrap_or_default();
    let ratios: Vec<RatioBound> = field(rd, "replicas.ratio")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| {
            Some(RatioBound {
                of: r.get("of")?.as_str()?.to_string(),
                to: r.get("to")?.as_str()?.to_string(),
                at_least: r.get("at-least").and_then(Value::as_f64),
                at_most: r.get("at-most").and_then(Value::as_f64),
            })
        })
        .collect();
    let ratio_law = rd
        .fields
        .iter()
        .find(|f| f.path == "replicas.ratio")
        .and_then(|f| f.decided.as_ref())
        .and_then(|d| d.get("law"))
        .and_then(Value::as_str)
        .and_then(Law::from_word);
    let mut inputs = Vec::new();
    let mut extras = BTreeMap::new();
    // Counts something else sets are no lane of ours: a second writer would
    // undo each of its changes (docs/102 §9.1).
    let outside = text(rd, "replicas.counted-by").as_deref() == Some("outside");
    for pool in rd.pools.iter().filter(|_| !outside) {
        let Some(bounds) = &pool.replicas else { continue };
        let name = &pool.name;
        let at = |leaf: &str| format!("replicas.pools.{name}.{leaf}");
        let at_least = bounds.at_least.unwrap_or(1);
        let at_most = bounds.at_most.unwrap_or(at_least);
        let current: i64 = observed
            .slice
            .units
            .iter()
            .filter(|u| u.pool.as_deref() == Some(name.as_str()))
            .filter_map(|u| u.replicas)
            .sum::<i64>();
        let observed_any = observed
            .slice
            .units
            .iter()
            .any(|u| u.pool.as_deref() == Some(name.as_str()));
        let law = rd
            .fields
            .iter()
            .find(|f| f.path == format!("replicas.pools.{name}"))
            .and_then(|f| f.decided.as_ref())
            .and_then(|d| d.get("law"))
            .and_then(Value::as_str)
            .and_then(Law::from_word)
            .or_else(|| ratio_law.filter(|_| ratios.iter().any(|r| &r.of == name)))
            .unwrap_or(Law::TargetTrack);
        let follows = bounds.follows.clone();
        let metrics: Vec<MetricSample> = observed
            .metrics
            .iter()
            .filter(|m| follows.as_deref() == Some(m.name.as_str()))
            .cloned()
            .collect();
        let line = follows.as_ref().and_then(|f| {
            lines.get(f).copied().or_else(|| bounds.follows_at.as_deref().and_then(line_of)).or_else(|| {
                text(rd, &format!("promises.{f}"))
                    .and_then(|t| crate::duration(&t))
                    .map(|d| d.as_secs_f64())
            })
        });
        let behaviour = Behaviour {
            kept_warm: int(rd, &at("kept-warm.count")).map(|n| {
                (
                    n,
                    text(rd, &at("kept-warm.as")).unwrap_or_else(|| "running".to_string()),
                )
            }),
            yields_first: text(rd, &at("yields-first")).as_deref() == Some("yes")
                || field(rd, &at("yields-first")) == Some(&Value::Bool(true)),
            settles_up: duration(rd, &at("settles-for.up")),
            settles_down: duration(rd, &at("settles-for.down")),
            grows_by_at_most: step(rd, &at("grows-by-at-most")),
            shrinks_by_at_most: step(rd, &at("shrinks-by-at-most")),
            sleeps_after: duration(rd, &at("sleeps-after")),
            wakes_with: int(rd, &at("wakes-with")),
            on_signal_loss: text(rd, &at("on-signal-loss")).unwrap_or_else(|| "hold".to_string()),
        };
        let spend = text(rd, &at("spends-at-most")).and_then(|money| {
            let amount: f64 = money.split_whitespace().next()?.parse().ok()?;
            Some(Spend {
                at_most: amount,
                spent: 0.0,
                resets_every: duration(rd, &at("resets-every")).unwrap_or(Duration::MAX),
                since_reset: None,
                per_member: None,
                when_it_runs_out: text(rd, &at("when-it-runs-out")).unwrap_or_else(|| "hold-at-floor".to_string()),
            })
        });
        let may_sleep = matches!(
            capability::lookup(cat, &pool.engine.name, "verbs", "memory.release"),
            Lookup::Listed(_)
        );
        inputs.push(CountInput {
            pool: name.clone(),
            law,
            current: if observed_any { current } else { at_least },
            at_least,
            at_most,
            metrics,
            ratios: ratios
                .iter()
                .filter(|r| &r.of == name || &r.to == name)
                .cloned()
                .collect(),
            behaviour,
            since_last_change: since.get(name).copied(),
        });
        extras.insert(
            name.clone(),
            Extra {
                signal: follows.zip(line).map(|(name, line)| Signal {
                    reads: measure_of(rd, &name),
                    line,
                }),
                critical: critical.contains(name),
                may_sleep,
                idle_for: None,
                devices_per_member: (pool.unit.pods.max(1) * pool.unit.devices_per_pod) as f64,
                spend,
            },
        );
    }
    // The devices it can have now: those its members hold, and those free
    // on the classes it runs on.
    let available: Option<u64> = {
        let classes: BTreeSet<&str> = rd
            .pools
            .iter()
            .flat_map(|p| p.assignment.iter().map(|a| a.class.as_str()))
            .collect();
        let free: Vec<u64> = classes
            .iter()
            .filter_map(|c| observed.capacity.get(*c).map(|cap| cap.free))
            .collect();
        let held: f64 = inputs
            .iter()
            .map(|i| i.current.max(0) as f64 * extras.get(&i.pool).map_or(0.0, |e: &Extra| e.devices_per_member))
            .sum();
        (!free.is_empty()).then(|| free.iter().sum::<u64>() + held as u64)
    };
    let order: Vec<String> = field(rd, "replicas.when-bounds-conflict")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|w| w.as_str().map(str::to_string)).collect())
        .unwrap_or_else(|| DEFAULT_ORDER.iter().map(|w| (*w).to_string()).collect());
    Read {
        inputs,
        extras,
        joint: Joint {
            devices_at_most: int(rd, "replicas.devices-at-most").map(|n| n.max(0) as u64),
            devices_available: available,
            devices_short: 0,
        },
        order,
    }
}
