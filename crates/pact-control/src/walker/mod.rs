//! **The route walker's planning function** (docs/102 §6.6, §6.8): every hop
//! of a resolved deployment's route, how each is dispatched (the stage
//! contract, or a hand-off protocol map read as data), how each member is
//! chosen, what each hop bills, and what the walker cannot carry.
//!
//! Owner: slice S2. The foundation wrote the types and the stubs; S2 fills
//! the bodies and may add private submodules, and public ones only below
//! the marker at the end of this file.
//!
//! The walker parses no connector's own fields: a hand-off protocol is a
//! closed set of moves over JSON pointers ([`ValueSource`], [`FieldSet`],
//! [`Member`]), never code per connector.

use std::collections::BTreeMap;

use pact_loader::serving::resolved::ResolvedDeployment;
use serde_json::{Map, Value, json};

use crate::Refusal;
use crate::agent::VerbCall;

/// The route kernel (`spec/kernel.yaml` `kernels.route`): the control kinds
/// and slots the walker executes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RouteKind {
    Sequence,
    Fork,
    Join,
    Loop,
    Width,
    Until,
    /// A name bound to an operator pool's answer (`together.let`; phase 5).
    Let,
    /// How many started requests finish before a `let` is asked
    /// (`together.warmup`; phase 5).
    Warmup,
    /// A request setting set from a `let` name on the requests that follow
    /// (`route.stops-when`; phase 5).
    Cancel,
}

impl RouteKind {
    pub const ALL: [RouteKind; 9] = [
        RouteKind::Sequence,
        RouteKind::Fork,
        RouteKind::Join,
        RouteKind::Loop,
        RouteKind::Width,
        RouteKind::Until,
        RouteKind::Let,
        RouteKind::Warmup,
        RouteKind::Cancel,
    ];
    pub const WORDS: &'static [&'static str] = &["sequence", "fork", "join", "loop", "width", "until", "let", "warmup", "cancel"];

    pub fn word(self) -> &'static str {
        match self {
            RouteKind::Sequence => "sequence",
            RouteKind::Fork => "fork",
            RouteKind::Join => "join",
            RouteKind::Loop => "loop",
            RouteKind::Width => "width",
            RouteKind::Until => "until",
            RouteKind::Let => "let",
            RouteKind::Warmup => "warmup",
            RouteKind::Cancel => "cancel",
        }
    }
}

/// The dispatch kernel (`spec/kernel.yaml` `kernels.dispatch`): how the two
/// requests of a hand-off are sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Member {
    SequentialForward,
    ConcurrentRendezvous,
    ConsumerOnly,
}

impl Member {
    pub const ALL: [Member; 3] = [Member::SequentialForward, Member::ConcurrentRendezvous, Member::ConsumerOnly];
    pub const WORDS: &'static [&'static str] = &["sequential-forward", "concurrent-rendezvous", "consumer-only"];

    pub fn word(self) -> &'static str {
        match self {
            Member::SequentialForward => "sequential-forward",
            Member::ConcurrentRendezvous => "concurrent-rendezvous",
            Member::ConsumerOnly => "consumer-only",
        }
    }

    pub fn from_word(word: &str) -> Option<Member> {
        Member::ALL.into_iter().find(|m| m.word() == word.trim())
    }
}

/// The value-sources kernel's words (`spec/kernel.yaml`
/// `kernels.value-sources`), the field names of the schema's `value-source`.
pub const VALUE_SOURCES: &[&str] = &["literal", "minted", "member", "from-response"];

/// The minted kernel's words (`kernels.minted`).
pub const MINTED: &[&str] = &["uuid", "u63"];

/// The producer-failure kernel's words (`kernels.producer-failure`), the
/// schema's `failure-call.then`.
pub const PRODUCER_FAILURE: &[&str] = &["fail-consumer", "abort-consumer", "retry", "recompute"];

/// Where one value of a request comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum ValueSource {
    Literal(Value),
    /// A member of [`MINTED`].
    Minted(String),
    /// A member fact, by its name under `member-facts:`.
    Member(String),
    /// A JSON pointer into the first pool's answer.
    FromResponse(String),
}

impl ValueSource {
    pub fn word(&self) -> &'static str {
        match self {
            ValueSource::Literal(_) => "literal",
            ValueSource::Minted(_) => "minted",
            ValueSource::Member(_) => "member",
            ValueSource::FromResponse(_) => "from-response",
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            ValueSource::Literal(v) => json!({"literal": v}),
            ValueSource::Minted(m) => json!({"minted": m}),
            ValueSource::Member(m) => json!({"member": m}),
            ValueSource::FromResponse(p) => json!({"from-response": p}),
        }
    }
}

/// One JSON pointer set in a request.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldSet {
    pub pointer: String,
    pub source: ValueSource,
}

impl FieldSet {
    pub fn to_json(&self) -> Value {
        json!({"pointer": self.pointer, "source": self.source.to_json()})
    }
}

/// How one hop is dispatched.
// One plan per hop, a handful per deployment: the size of the protocol
// variant costs nothing, and boxing it would change the shape the plan fixed.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum DispatchPlan {
    /// Both works run on one pool, or nothing is handed over.
    Local,
    /// The stage contract (`spec/serving-fit.yaml` `stage-contract:`).
    StageContract { request: Vec<FieldSet>, token_from: String },
    /// A record's hand-off protocol entry, as data.
    Protocol {
        connector: String,
        member: Member,
        producer: Vec<FieldSet>,
        consumer: Vec<FieldSet>,
        /// `(from-response, to-request)`.
        copy: Option<(String, String)>,
        /// `(fact, probe, pointer, per)`, sorted by fact.
        member_facts: Vec<(String, String, String, String)>,
        /// A member of [`PRODUCER_FAILURE`].
        on_producer_failure: String,
        failure_call: Option<VerbCall>,
    },
}

impl DispatchPlan {
    pub fn to_json(&self) -> Value {
        let sets = |v: &[FieldSet]| Value::Array(v.iter().map(FieldSet::to_json).collect());
        match self {
            DispatchPlan::Local => json!({"kind": "local"}),
            DispatchPlan::StageContract { request, token_from } => {
                json!({"kind": "stage-contract", "request": sets(request), "token-from": token_from})
            }
            DispatchPlan::Protocol {
                connector,
                member,
                producer,
                consumer,
                copy,
                member_facts,
                on_producer_failure,
                failure_call,
            } => {
                let mut o = Map::new();
                o.insert("kind".into(), json!("protocol"));
                o.insert("connector".into(), json!(connector));
                o.insert("dispatch".into(), json!(member.word()));
                o.insert("producer".into(), sets(producer));
                o.insert("consumer".into(), sets(consumer));
                o.insert("copy".into(), copy.as_ref().map_or(Value::Null, |(f, t)| json!({"from-response": f, "to-request": t})));
                o.insert(
                    "member-facts".into(),
                    Value::Array(member_facts.iter().map(|(n, probe, ptr, per)| json!({"fact": n, "probe": probe, "pointer": ptr, "per": per})).collect()),
                );
                o.insert("on-producer-failure".into(), json!(on_producer_failure));
                o.insert("failure-call".into(), failure_call.as_ref().map_or(Value::Null, |c| json!({"verb": c.verb, "shape": c.shape.word()})));
                Value::Object(o)
            }
        }
    }
}

/// One hop of the route: one step from one work to the next.
#[derive(Debug, Clone, PartialEq)]
pub struct Hop {
    /// The route step's id.
    pub id: String,
    pub from_work: String,
    pub to_work: String,
    pub from_pool: String,
    pub to_pool: String,
    pub carries: Option<String>,
    pub cadence: String,
    /// `revision` or `fingerprint` (`route.pairs-within`).
    pub pairs_within: String,
    pub dispatch: DispatchPlan,
    pub returns: Option<String>,
    pub bills: Option<String>,
    /// The step starts several requests at once (`together:`; phase 5):
    /// its width, warm-up, `let`s and stop rule. `None` on any other step.
    pub fork: Option<ForkPlan>,
    /// The step waits for requests started together (`waits-for:`; phase
    /// 5). `None` on any other step.
    pub join: Option<JoinPlan>,
}

/// How a member is chosen for one scorer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChooserPlan {
    pub scorer: String,
    pub at: Option<String>,
    /// `gateway`, `remote` or `walker`.
    pub how: String,
    pub by_pool: Option<String>,
    pub within: Option<String>,
    /// How much its score counts beside the others'.
    pub weight: Option<f64>,
    /// The kept store it scores by.
    pub keeps: Option<String>,
}

/// What the walker does for one deployment.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WalkPlan {
    pub deployment: String,
    /// The revision label it routes within.
    pub revision: String,
    pub api: Option<String>,
    pub starts_at: Option<String>,
    /// Sorted by id.
    pub hops: Vec<Hop>,
    /// Sorted by scorer.
    pub choosers: Vec<ChooserPlan>,
    pub picker_fallback: Option<String>,
    /// Quantity billed → how many of the steps one request takes bill it
    /// (prompt tokens are billed once per request).
    pub billing: BTreeMap<String, u32>,
    pub refusals: Vec<Refusal>,
    /// The copies of a caller class's calls sent to another deployment
    /// (`callers.<class>.mirrors-to`, [`mirror::mirrors`]); sorted by class.
    pub mirrors: Vec<mirror::MirrorHop>,
    /// The other works a request may start at.
    pub also_starts_at: Vec<String>,
    /// The work whose answer is the caller's.
    pub answers_from: Option<String>,
    /// How many times a request may go round the route.
    pub turns_at_most: Option<i64>,
    /// Work → how many rounds of it one request may take.
    pub rounds: BTreeMap<String, String>,
    /// `route.splits`: each line of it, as the fields table holds it.
    pub splits: BTreeMap<String, Value>,
    /// Hand-off → each of its lines, as the fields table holds them.
    pub hand_offs: BTreeMap<String, Value>,
}

impl WalkPlan {
    /// Keys in one order, every list sorted by its key.
    pub fn to_json(&self) -> Value {
        let mut hops: Vec<&Hop> = self.hops.iter().collect();
        hops.sort_by(|a, b| a.id.cmp(&b.id));
        let mut choosers: Vec<&ChooserPlan> = self.choosers.iter().collect();
        choosers.sort_by(|a, b| a.scorer.cmp(&b.scorer));
        // A hop's `fork` and `join`, and the plan's `mirrors`, are printed
        // only when there is one, so a plan of a route that writes none
        // prints as it did before phase 5.
        let hop_json = |h: &Hop| {
            let mut o = json!({
                "id": h.id,
                "from-work": h.from_work,
                "to-work": h.to_work,
                "from-pool": h.from_pool,
                "to-pool": h.to_pool,
                "carries": h.carries,
                "cadence": h.cadence,
                "pairs-within": h.pairs_within,
                "dispatch": h.dispatch.to_json(),
                "returns": h.returns,
                "bills": h.bills,
            });
            if let Some(m) = o.as_object_mut() {
                if let Some(f) = &h.fork {
                    m.insert("fork".into(), f.to_json());
                }
                if let Some(j) = &h.join {
                    m.insert("join".into(), j.to_json());
                }
            }
            o
        };
        let mut out = json!({
            "deployment": self.deployment,
            "revision": self.revision,
            "api": self.api,
            "starts-at": self.starts_at,
            "also-starts-at": self.also_starts_at,
            "answers-from": self.answers_from,
            "turns-at-most": self.turns_at_most,
            "rounds": self.rounds,
            "splits": self.splits,
            "hand-offs": self.hand_offs,
            "hops": hops.iter().map(|h| hop_json(h)).collect::<Vec<_>>(),
            "choosers": choosers.iter().map(|c| json!({
                "scorer": c.scorer,
                "at": c.at,
                "how": c.how,
                "by-pool": c.by_pool,
                "within": c.within,
                "weight": c.weight,
                "keeps": c.keeps,
            })).collect::<Vec<_>>(),
            "when-the-picker-is-down": self.picker_fallback,
            "billing": self.billing,
            "refusals": crate::change::refusals_json(&self.refusals),
        });
        if !self.mirrors.is_empty()
            && let Some(m) = out.as_object_mut()
        {
            let mut mirrors: Vec<&mirror::MirrorHop> = self.mirrors.iter().collect();
            mirrors.sort_by(|a, b| a.class.cmp(&b.class).then_with(|| a.to.cmp(&b.to)));
            m.insert(
                "mirrors".into(),
                Value::Array(mirrors.iter().map(|h| json!({"class": h.class, "to": h.to, "share": h.share})).collect()),
            );
        }
        out
    }
}

/// The walker's plan for `rd`.
///
/// Every scorer is planned as the walker's until the resolved deployment
/// carries its record's facts; [`plan::plan_with`] given [`plan::scorers`]
/// plans them from the records, as `pact walk` does.
pub fn plan(rd: &ResolvedDeployment) -> WalkPlan {
    plan::plan(rd)
}

/// What of `plan` the walker build `walker_record` (a record listing its
/// `kernel-members:`) cannot carry; empty when it carries all of it, and
/// when no record is named. [`carry::carriable_with`] adds the route kinds
/// read off the resolved deployment ([`plan::kinds`]).
pub fn carriable(plan: &WalkPlan, walker_record: Option<&Value>) -> Vec<Refusal> {
    carry::carriable(plan, walker_record)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kernel_word_is_its_variants_word() {
        assert_eq!(RouteKind::ALL.map(RouteKind::word).to_vec(), RouteKind::WORDS.to_vec());
        assert_eq!(Member::ALL.map(Member::word).to_vec(), Member::WORDS.to_vec());
        assert_eq!(Member::from_word("consumer-only"), Some(Member::ConsumerOnly));
    }
}

// ---- S2 submodules ----

pub mod carry;
pub mod dispatch;
pub mod plan;

// ---- Phase 6 (S9): the mirror hops of `callers.<class>.mirrors-to` ----

pub mod mirror;

// ---- Phases 5-6 (S6): forks, joins and the run-time rule slots ----
//
// docs/102 §5.4 (9), (10), §6.8: a fork's `width` and `warmup`, its `let`s
// (each the answer of an operator pool, asked through the stage contract),
// the route's stop rule (`cancel`: a request setting set from a `let` on the
// requests that follow), and a join's `until`. Every slot holds a number, a
// setting's name or a `let:` name: the walker computes nothing.

pub mod fork;

/// Where a count a fork needs comes from (`together.width`,
/// `together.warmup`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Count {
    /// A whole number written in the route.
    Literal(u64),
    /// `settings.<name>`: a setting of the pool that runs the forked work,
    /// with the value the pool writes for it, when it writes one.
    Setting { name: String, value: Option<String> },
    /// `let:<name>`: the answer a `let` of the fork names, passed on as it
    /// is.
    Let(String),
}

impl Count {
    /// `literal`, `setting` or `let`.
    pub fn word(&self) -> &'static str {
        match self {
            Count::Literal(_) => "literal",
            Count::Setting { .. } => "setting",
            Count::Let(_) => RouteKind::Let.word(),
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Count::Literal(n) => json!({"literal": n}),
            Count::Setting { name, value } => json!({"setting": name, "value": value}),
            Count::Let(name) => json!({"let": name}),
        }
    }

    /// As a person reads it: `3`, `settings.fork.width (= 4)`, `let:w`.
    pub fn text(&self) -> String {
        match self {
            Count::Literal(n) => n.to_string(),
            Count::Setting { name, value } => match value {
                Some(v) => format!("settings.{name} (= {v})"),
                None => format!("settings.{name}"),
            },
            Count::Let(name) => format!("{}{name}", fork::LET_PREFIX),
        }
    }
}

/// One `let` of a fork: a name for the answer of an operator pool's work,
/// asked once per request through the stage contract.
#[derive(Debug, Clone, PartialEq)]
pub struct LetPlan {
    pub name: String,
    /// The work whose answer it holds.
    pub work: String,
    /// The operator pools that run it, sorted.
    pub pools: Vec<String>,
    /// [`fork::BEFORE_THE_FORK`] when the warm-up is 0, else
    /// [`fork::AFTER_THE_WARMUP`].
    pub when: String,
    /// The stage-contract call that asks it.
    pub call: DispatchPlan,
    /// The response pointer whose value the name holds; the walker reads it
    /// as an opaque value and passes it on as it is.
    pub value_from: String,
}

impl LetPlan {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "work": self.work,
            "pools": self.pools,
            "when": self.when,
            "call": self.call.to_json(),
            "value-from": self.value_from,
        })
    }
}

/// What a stop rule sets its request setting to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopValue {
    /// `let:<name>`.
    Let(String),
    /// Anything else written, passed as it is.
    Literal(String),
}

impl StopValue {
    pub fn to_json(&self) -> Value {
        match self {
            StopValue::Let(n) => json!({"let": n}),
            StopValue::Literal(v) => json!({"literal": v}),
        }
    }

    pub fn text(&self) -> String {
        match self {
            StopValue::Let(n) => format!("{}{n}", fork::LET_PREFIX),
            StopValue::Literal(v) => v.clone(),
        }
    }
}

/// `route.stops-when` on a fork: a request edit (the route kernel's
/// `cancel`).
#[derive(Debug, Clone, PartialEq)]
pub struct CancelPlan {
    /// The neutral name of the request setting an engine (or a plugin
    /// installed into it) lists, bound per request.
    pub setting: String,
    /// The engine's own key for it in the request, when its record names
    /// one (`setting-token.name`); `pact walk` reads it from the records
    /// ([`fork::name_settings`]).
    pub pointer: Option<String>,
    pub value: StopValue,
    /// The requests it is set on: [`fork::THE_ATTEMPTS_THAT_FOLLOW`] (those
    /// started, or sent on, after its `let` is answered), or every attempt
    /// for a literal.
    pub on: String,
    /// The pools running the forked work, whose engine reads the setting,
    /// sorted.
    pub pools: Vec<String>,
}

impl CancelPlan {
    pub fn to_json(&self) -> Value {
        json!({
            "setting": self.setting,
            "pointer": self.pointer,
            "value": self.value.to_json(),
            "on": self.on,
            "pools": self.pools,
        })
    }
}

/// A step that starts several requests at once.
#[derive(Debug, Clone, PartialEq)]
pub struct ForkPlan {
    /// The route step's id.
    pub step: String,
    /// The work started several times (the step's `to`).
    pub work: String,
    pub width: Count,
    /// How many of them finish before the `let`s asked after the warm-up
    /// are asked: `Literal(0)` when unwritten.
    pub warmup: Count,
    /// `together.shares`, as written.
    pub shares: Option<String>,
    /// Sorted by name.
    pub lets: Vec<LetPlan>,
    pub cancel: Option<CancelPlan>,
    /// The meters the walker reports for every attempt, sorted
    /// ([`fork::METERS`]): `attempts` and `time` always; `tokens` and `cost`
    /// when a step leaving a forked work bills its completion.
    pub per_attempt: Vec<String>,
}

impl ForkPlan {
    pub fn to_json(&self) -> Value {
        json!({
            "step": self.step,
            "work": self.work,
            "width": self.width.to_json(),
            "warmup": self.warmup.to_json(),
            "shares": self.shares,
            "lets": self.lets.iter().map(LetPlan::to_json).collect::<Vec<_>>(),
            "cancel": self.cancel.as_ref().map(CancelPlan::to_json),
            "per-attempt": self.per_attempt,
        })
    }
}

/// A step that waits for requests started together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinPlan {
    /// The route step's id.
    pub step: String,
    /// `all`, `any` or `all-or-decided` (`all` when unwritten).
    pub until: String,
    /// For `all-or-decided`: the stage contract's response pointer that
    /// says an answer decides the join (`/pact/stage/decided`).
    pub decided_from: Option<String>,
}

impl JoinPlan {
    pub fn to_json(&self) -> Value {
        json!({"step": self.step, "until": self.until, "decided-from": self.decided_from})
    }
}
