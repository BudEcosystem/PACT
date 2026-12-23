//! **Answer classes** of the serving extension (docs/101
//! §4.2, §4.11a, §8.1 rule 15; docs/102 §4.4, §5.4).
//!
//! How far a work's answers may differ from one engine running the model
//! alone is never taken on trust. It is **derived** from the work and the
//! record tokens on its path, and a written `work.<name>.answers:` is held to
//! what was derived. Leaving `answers:` out is always clean: the class is
//! derived either way.
//!
//! ## The classes
//!
//! Six words (`&answer-classes` in `spec/schema.yaml`), ordered best first:
//!
//! `exact` > `exact-up-to-numerics` > `verified` > `approximate`
//!
//! with `unverified` (a claim nobody backed) and `unpinned` (a managed model
//! that may move) treated as `approximate` when two classes are compared.
//!
//! ## How a work's class is derived ([`class_of`], [`derive`])
//!
//! A work's **path** is the work itself and every work the route reaches it
//! from (`route.then`, walked backwards): an answer is no better than what it
//! was computed from. For every work on the path, and every pool that `runs`
//! it, the tokens of that pool's engine are read (through
//! [`capability::lookup`], so the plugins installed into an engine count):
//!
//! | Fact | Class it allows |
//! |---|---|
//! | the work-kind token lists `exact-by:` (`batch-invariant`, `bitwise-verified`) | `exact` |
//! | it lists none, or the engine has no record, or does not list the kind | `exact-up-to-numerics` |
//! | the token's `at-best:` | at most that (a draft's best is `verified`) |
//! | the token claims `at-best: exact` with no `exact-by:`, or its `exact-by:` has `source: unknown` | `unverified` |
//! | a pool `precision:` (`weights`, `kv`, `activations`) of fewer `bits:` than the model row's `checkpoint-precision` | `approximate` |
//! | any token on the path with `lossy: yes` — the work kind, a precision, a parallel axis, a setting the pool writes, a payload or transport a hand-off into the pool uses, a kept store's kind, and the codec a hand-off or kept store is `packed-as` (looked up under `precisions:`) | `approximate` |
//! | a setting the pool writes at a value its token lists in `lossy-values:` | `approximate` |
//! | a setting the pool writes below the model fact its token names in `lossy-below: model.<fact>` — fewer sampling steps than the row's `facts.steps` | `approximate` |
//! | a part run in fewer `bits:` than its checkpoint: `precision.parts.<part>` against the part's `checkpoint-precision`, else the row's, for the work whose `uses-part:` is that part | `approximate` |
//! | `stale-at-most:` other than `none` (or zero) on a hand-off into the pool, or on a kept store it reads | `approximate` |
//! | a cache of whole answers (`kind: answers`) the pool reads, or that stands before the route's `answers-from` work when no pool reads it, found by `similar-meaning` and answered from (`mode:` absent, `reads` or `reads-and-writes`) — a request may be given what was answered to another (docs/101 §4.11k) | `approximate` |
//!
//! A kept store is read by a pool when a hand-off leaves it for that pool, or
//! its `home` is that pool. A hand-off is on the path when it arrives at
//! (`to:`) or moves inside (`within:`) a pool running a work on the path, or
//! arrives at a kept store such a pool reads.
//!
//! A part's own format replaces `precision.weights` for the work that runs
//! that part: `parts: {denoiser: bf16}` beside `weights: fp8` says the
//! denoiser's weights are in `bf16`.
//!
//! A fact that is not known — a precision with no `bits:`, a model row with no
//! `checkpoint-precision`, a codec no engine at either end lists, a model fact
//! a `lossy-below:` names and the row does not record, a setting value or a
//! fact that is not a number — decides nothing. Where a written claim would
//! otherwise stand, a note says what was not decided.
//!
//! ## Rules
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/approximate-answers-unmarked` | a written `answers:` claims a better class than the derived one; the message names every cause and the line it is on |
//! | `serving/a-narrower-precision-unmarked` | the cause is a pool precision, or a part's precision, of fewer bits than the checkpoint (docs/101 §4.11a). Said instead of the rule above for that cause, so one mistake draws one message |
//! | `serving/a-part-the-model-does-not-have` | a key of `precision.parts:` names no part of any model the pool loads, so the format written for it decides nothing |
//! | `serving/an-answer-cache-that-does-not-read` | a kept store writes `mode:` or `skips-when:` and is not a cache of whole answers (`kind: answers`), so they decide nothing; or a cache of whole answers says no `found-by:`, or one that is neither `same-request` (exact) nor `similar-meaning` (approximate), so whether its answers may change cannot be derived |
//! | `serving/a-tuned-range-that-changes-answers` | a `decided:` entry `how: tuned` with `within: [low, high]` over `pools.<pool>.settings.<name>`, where a value in the range is in the setting token's `lossy-values:` (or the token is `lossy: yes`), and some work through that pool would be better than `approximate` at the value written |
//!
//! A refusal decided on a baseline record arrives as a note under the same
//! rule ([`decide_on`]). A written `answers:` that came from a package is left
//! to `serving/a-package-that-writes-what-is-derived`. The eval gate on a
//! revision that makes work approximate is `pact-control`'s gate (docs/101
//! §7.1), which reads the class derived here.

use std::collections::{BTreeMap, BTreeSet};

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::Node;

use super::capability::{self, Lookup, Token};
use super::{Basis, Catalogue, Merged, Origin, decide_on, text_of, words};

const UNMARKED: &str = "serving/approximate-answers-unmarked";
const NARROWER: &str = "serving/a-narrower-precision-unmarked";
const TUNED: &str = "serving/a-tuned-range-that-changes-answers";
const NO_SUCH_PART: &str = "serving/a-part-the-model-does-not-have";
/// A cache of whole answers that cannot be read, or its words on a store
/// that is not one.
pub const ANSWER_CACHE: &str = "serving/an-answer-cache-that-does-not-read";

/// The kind of kept store that holds whole answers (docs/101 §4.11k).
pub const ANSWERS_KIND: &str = "answers";
/// How a cache of whole answers is found: exact, and approximate.
pub const FOUND_BY_SAME_REQUEST: &str = "same-request";
pub const FOUND_BY_SIMILAR_MEANING: &str = "similar-meaning";
/// The `mode:`s in which a cache of whole answers never answers a request.
const NEVER_ANSWERS: [&str; 3] = ["off", "shadow", "writes"];

/// The three number formats a pool may set, in the order they are read.
const PRECISION_FIELDS: [&str; 3] = ["weights", "kv", "activations"];

/// How far a work's answers may differ from one engine running the model alone
/// (docs/102 §4.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AnswerClass {
    /// What one engine running the model alone would produce, with evidence.
    Exact,
    /// The same function; the order of floating-point work may differ.
    ExactUpToNumerics,
    /// A check keeps the output distribution (a draft that is verified).
    Verified,
    /// Answers may change.
    Approximate,
    /// A claim nobody backed: treated as approximate.
    Unverified,
    /// A managed model that cannot be pinned: treated as approximate.
    Unpinned,
}

impl AnswerClass {
    /// The word an author writes for it.
    pub fn word(self) -> &'static str {
        match self {
            AnswerClass::Exact => "exact",
            AnswerClass::ExactUpToNumerics => "exact-up-to-numerics",
            AnswerClass::Verified => "verified",
            AnswerClass::Approximate => "approximate",
            AnswerClass::Unverified => "unverified",
            AnswerClass::Unpinned => "unpinned",
        }
    }

    /// The class an author's word names, or `None` for a word that is not one
    /// (the schema has already refused it).
    pub fn from_word(word: &str) -> Option<Self> {
        match word.trim() {
            "exact" => Some(AnswerClass::Exact),
            "exact-up-to-numerics" => Some(AnswerClass::ExactUpToNumerics),
            "verified" => Some(AnswerClass::Verified),
            "approximate" => Some(AnswerClass::Approximate),
            "unverified" => Some(AnswerClass::Unverified),
            "unpinned" => Some(AnswerClass::Unpinned),
            _ => None,
        }
    }

    /// How good it is, for comparing two classes: higher is better, and the
    /// three that may change an answer share the lowest rank.
    pub fn rank(self) -> u8 {
        match self {
            AnswerClass::Exact => 3,
            AnswerClass::ExactUpToNumerics => 2,
            AnswerClass::Verified => 1,
            AnswerClass::Approximate | AnswerClass::Unverified | AnswerClass::Unpinned => 0,
        }
    }

    /// Whether it promises more than `other`.
    pub fn is_better_than(self, other: AnswerClass) -> bool {
        self.rank() > other.rank()
    }

    /// The class of an answer that has to satisfy both: the worse of the two.
    /// Between two of the lowest rank, a fact that answers may change
    /// (`approximate`) is said before a claim nobody backed, and that before a
    /// model that may move.
    pub fn meet(self, other: AnswerClass) -> AnswerClass {
        match self.rank().cmp(&other.rank()) {
            std::cmp::Ordering::Less => self,
            std::cmp::Ordering::Greater => other,
            std::cmp::Ordering::Equal => self.min(other),
        }
    }
}

/// Which kind of fact made a work's class what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CauseKind {
    /// No evidence that the work's answers are exact.
    NoEvidence,
    /// The work kind's token caps the class (`at-best:`).
    AtBest,
    /// A record claims `exact` with nothing behind it.
    Unbacked,
    /// A token with `lossy: yes`, or a setting at a value in `lossy-values:`.
    Lossy,
    /// A pool precision of fewer bits than the checkpoint.
    Narrower,
    /// A setting written below the model fact its token names in
    /// `lossy-below: model.<fact>` — fewer sampling steps than the row's.
    BelowModel,
    /// A part run in fewer bits than its checkpoint
    /// (`precision.parts.<part>` against `checkpoint-precision`).
    NarrowerPart,
    /// A `stale-at-most:` other than `none`.
    Stale,
    /// A cache of whole answers found by similar meaning, answered from.
    SimilarMeaning,
}

/// One fact on a work's path that holds its class down.
#[derive(Debug, Clone)]
pub struct Cause {
    pub kind: CauseKind,
    /// The best class the fact allows.
    pub class: AnswerClass,
    /// What the fact is, in a sentence fragment that names its line's words.
    pub says: String,
    /// The line that carries it.
    pub at: Span,
    /// How far the record it was read from is known to be true.
    pub basis: Basis,
}

/// One fact that could have held the class down and is not known.
#[derive(Debug, Clone)]
pub struct Unknown {
    /// Whether it is about a precision against the checkpoint.
    pub precision: bool,
    pub says: String,
    pub at: Span,
    pub fix: String,
}

/// A work's derived class, with every fact that holds it down and every fact
/// that could not be read.
#[derive(Debug, Clone)]
pub struct Derivation {
    pub class: AnswerClass,
    pub causes: Vec<Cause>,
    pub unknown: Vec<Unknown>,
}

/// The answer class of `work` in `deployment`, derived from the work and the
/// record tokens on its path. See the module documentation for the facts it
/// reads.
pub fn class_of(cat: &Catalogue, deployment: &Merged, work: &str) -> AnswerClass {
    derive(cat, deployment, work).class
}

/// [`class_of`], with the facts behind it.
pub fn derive(cat: &Catalogue, deployment: &Merged, work: &str) -> Derivation {
    let mut walk = Walk {
        cat,
        d: &deployment.node,
        deployment: &deployment.name,
        causes: Vec::new(),
        unknown: Vec::new(),
        seen: BTreeSet::new(),
    };
    for on_path in path_of(&deployment.node, work) {
        walk.work(&on_path);
    }
    let class = walk
        .causes
        .iter()
        .fold(AnswerClass::Exact, |class, cause| class.meet(cause.class));
    Derivation {
        class,
        causes: walk.causes,
        unknown: walk.unknown,
    }
}

/// The work itself, then every work the route reaches it from, in name order.
fn path_of(d: &Node, work: &str) -> Vec<String> {
    let mut into: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for step in d
        .get("route")
        .and_then(|r| r.get("then"))
        .and_then(Node::as_list)
        .unwrap_or_default()
    {
        if let (Some(from), Some(to)) = (
            step.get("from").and_then(text_of),
            step.get("to").and_then(text_of),
        ) {
            into.entry(to).or_default().insert(from);
        }
    }
    let mut found = BTreeSet::new();
    let mut todo = vec![work.to_string()];
    while let Some(w) = todo.pop() {
        for before in into.get(&w).into_iter().flatten() {
            if before != work && found.insert(before.clone()) {
                todo.push(before.clone());
            }
        }
    }
    std::iter::once(work.to_string()).chain(found).collect()
}

/// The pools of `d` that run `work`, with their names.
fn pools_running<'a>(d: &'a Node, work: &str) -> Vec<(&'a str, &'a Node)> {
    d.get("pools")
        .and_then(Node::as_map)
        .map(|pools| {
            pools
                .iter()
                .filter(|(_, p)| words(p.node.get("runs")).iter().any(|w| w == work))
                .map(|(name, p)| (name.as_str(), &p.node))
                .collect()
        })
        .unwrap_or_default()
}

fn says_yes(node: Option<&Node>) -> bool {
    node.and_then(text_of)
        .is_some_and(|t| matches!(t.as_str(), "yes" | "true"))
}

fn bits_of(token: &Token) -> Option<u32> {
    token.node.get("bits").and_then(text_of)?.parse().ok()
}

/// Whether a `stale-at-most:` lets what is read be stale: anything but `none`
/// or a length of time of zero.
fn lets_stale(written: &str) -> bool {
    let w = written.trim();
    if w.is_empty() || w == "none" {
        return false;
    }
    let number: String = w
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    !number.parse::<f64>().is_ok_and(|n| n == 0.0)
}

/// The token's name for where it is written: `engines/<engine>.yaml`.
fn record_file(engine: &str) -> String {
    format!("engines/{engine}.yaml")
}

/// Whether a kept store is a cache of whole answers (`kind: answers`).
fn is_answer_cache(k: &Node) -> bool {
    k.get("kind").and_then(text_of).as_deref() == Some(ANSWERS_KIND)
}

/// Whether a cache of whole answers in `mode` answers requests from what it
/// holds: absent, `reads` or `reads-and-writes`; never `off`, `shadow` or
/// `writes`.
fn answers_from(mode: Option<&str>) -> bool {
    mode.is_none_or(|m| !NEVER_ANSWERS.contains(&m))
}

/// The caches of whole answers no pool reads — no pool is their `home` and no
/// hand-off leaves them — by name: they stand before the route.
fn at_the_door(d: &Node) -> Vec<String> {
    let Some(keeps) = d.get("keeps").and_then(Node::as_map) else {
        return Vec::new();
    };
    let left: BTreeSet<String> = d
        .get("hand-offs")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
        .filter_map(|(_, h)| h.node.get("from").and_then(text_of))
        .collect();
    keeps
        .iter()
        .filter(|(name, k)| {
            is_answer_cache(&k.node)
                && k.node.get("home").is_none()
                && !left.contains(name.as_str())
        })
        .map(|(name, _)| name.clone())
        .collect()
}

/// One number format a pool holds something in, as [`Walk::held_in`] reads
/// it.
struct Held<'h> {
    kind: CauseKind,
    pool: &'h str,
    /// What the pool does in the format — `holds its weights`, `runs the part
    /// `denoiser``.
    what: String,
    format: &'h str,
    line: Span,
    /// The part the work runs, whose own checkpoint is read first.
    part: Option<&'h str>,
}

/// One setting a pool writes, as [`Walk::below_model`] reads it.
struct Written<'w> {
    pool: &'w str,
    name: &'w str,
    value: &'w str,
    at: Span,
}

struct Walk<'c, 'a> {
    cat: &'c Catalogue<'a>,
    d: &'c Node,
    deployment: &'c str,
    causes: Vec<Cause>,
    unknown: Vec<Unknown>,
    /// (what, where) pairs already said, so a fact met twice is said once.
    seen: BTreeSet<(String, String)>,
}

impl Walk<'_, '_> {
    fn cause(&mut self, kind: CauseKind, class: AnswerClass, says: String, at: Span, basis: Basis) {
        if self.seen.insert((says.clone(), at.to_string())) {
            self.causes.push(Cause {
                kind,
                class,
                says,
                at,
                basis,
            });
        }
    }

    fn unknown(&mut self, precision: bool, says: String, at: Span, fix: String) {
        if self.seen.insert((says.clone(), at.to_string())) {
            self.unknown.push(Unknown {
                precision,
                says,
                at,
                fix,
            });
        }
    }

    /// A token's own `lossy: yes`, said as a cause.
    fn lossy_token(&mut self, token: &Token, what: String, at: Span) {
        if says_yes(token.node.get("lossy")) {
            self.cause(
                CauseKind::Lossy,
                AnswerClass::Approximate,
                format!("{what}, which the engine record marks `lossy: yes`"),
                at,
                token.basis,
            );
        }
    }

    fn work(&mut self, work: &str) {
        let Some(kind) = self
            .d
            .get("work")
            .and_then(|w| w.get(work))
            .and_then(|w| w.get("kind"))
            .and_then(text_of)
        else {
            return;
        };
        let work_at = self
            .d
            .get("work")
            .and_then(|w| w.get(work))
            .map(|n| n.span.clone())
            .unwrap_or_else(|| self.d.span.clone());
        let pools = pools_running(self.d, work);
        if pools.is_empty() {
            self.cause(
                CauseKind::NoEvidence,
                AnswerClass::ExactUpToNumerics,
                format!(
                    "no pool runs `{work}`, so no engine gives evidence that its answers are exact"
                ),
                work_at.clone(),
                Basis::Exact,
            );
        }
        for (pool, p) in pools {
            let Some(engine) = p.get("engine").and_then(text_of) else {
                continue;
            };
            self.work_kind(work, &kind, &engine, &work_at);
            self.precision(work, pool, p, &engine);
            self.settings(work, pool, p, &engine);
            self.axes(pool, p, &engine);
            self.arriving(pool, &engine);
        }
        // A cache of whole answers no pool reads stands before the work the
        // route answers from: on a hit, that work's answer is the cache's.
        if self
            .d
            .get("route")
            .and_then(|r| r.get("answers-from"))
            .and_then(text_of)
            .as_deref()
            == Some(work)
        {
            for keep in at_the_door(self.d) {
                self.answer_cache(&keep);
            }
        }
    }

    /// The work kind's own token: evidence, `at-best:`, `lossy:`.
    fn work_kind(&mut self, work: &str, kind: &str, engine: &str, work_at: &Span) {
        let token = match capability::lookup(self.cat, engine, "work-kinds", kind) {
            Lookup::Listed(t) => t,
            Lookup::NotListed => {
                self.cause(
                    CauseKind::NoEvidence,
                    AnswerClass::ExactUpToNumerics,
                    format!("the engine `{engine}` does not list the work kind `{kind}`, so nothing gives evidence that `{work}` is exact"),
                    work_at.clone(),
                    Basis::Exact,
                );
                return;
            }
            Lookup::NoRecord => {
                self.cause(
                    CauseKind::NoEvidence,
                    AnswerClass::ExactUpToNumerics,
                    format!("there is no record of the engine `{engine}`, so nothing gives evidence that `{work}` is exact"),
                    work_at.clone(),
                    Basis::Exact,
                );
                return;
            }
        };
        let at = token.node.span.clone();
        let file = record_file(engine);
        let evidence = token.node.get("exact-by").and_then(text_of);
        let at_best = token
            .node
            .get("at-best")
            .and_then(text_of)
            .and_then(|w| AnswerClass::from_word(&w));
        match evidence.as_deref() {
            Some(by @ ("batch-invariant" | "bitwise-verified"))
                if token.basis == Basis::Unsourced =>
            {
                self.cause(
                    CauseKind::Unbacked,
                    AnswerClass::Unverified,
                    format!("the work kind `{kind}` in {file} says `exact-by: {by}` with `source: unknown`, a claim nobody backed"),
                    at.clone(),
                    token.basis,
                );
            }
            Some("batch-invariant" | "bitwise-verified") => {}
            _ if at_best == Some(AnswerClass::Exact) => {
                self.cause(
                    CauseKind::Unbacked,
                    AnswerClass::Unverified,
                    format!("the work kind `{kind}` in {file} claims `at-best: exact` with no `exact-by:` evidence, a claim nobody backed"),
                    at.clone(),
                    token.basis,
                );
            }
            _ => {
                self.cause(
                    CauseKind::NoEvidence,
                    AnswerClass::ExactUpToNumerics,
                    format!("the work kind `{kind}` in {file} gives no `exact-by:` evidence, so the order of the engine's arithmetic may change the last digits"),
                    at.clone(),
                    token.basis,
                );
            }
        }
        if let Some(best) = at_best
            && best != AnswerClass::Exact
        {
            self.cause(
                CauseKind::AtBest,
                best,
                format!(
                    "the work kind `{kind}` in {file} is `at-best: {}`",
                    best.word()
                ),
                at.clone(),
                token.basis,
            );
        }
        self.lossy_token(&token, format!("the work kind `{kind}` in {file}"), at);
    }

    /// The models a work on `pool` runs: the work's own `model:`, else the
    /// pool's `models:`, else every catalogue row served by this deployment.
    fn models_of(&self, work: &str, pool: &Node) -> Vec<String> {
        if let Some(m) = self
            .d
            .get("work")
            .and_then(|w| w.get(work))
            .and_then(|w| w.get("model"))
            .and_then(text_of)
        {
            return vec![m];
        }
        let listed = words(pool.get("models"));
        if !listed.is_empty() {
            return listed;
        }
        self.cat
            .models()
            .into_iter()
            .flatten()
            .filter(|(_, row)| {
                row.node
                    .get("served-by")
                    .and_then(Node::as_list)
                    .unwrap_or_default()
                    .iter()
                    .any(|s| {
                        s.get("deployment").and_then(text_of).as_deref() == Some(self.deployment)
                    })
            })
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// The bits of a format, read from `engine`'s `precisions:` first and then
    /// from any engine of the catalogue that lists it with `bits:`.
    fn format_bits(&self, engine: &str, format: &str) -> Option<u32> {
        if let Lookup::Listed(t) = capability::lookup(self.cat, engine, "precisions", format)
            && let Some(bits) = bits_of(&t)
        {
            return Some(bits);
        }
        self.cat
            .engines()
            .into_iter()
            .flatten()
            .find_map(|(other, _)| {
                match capability::lookup(self.cat, other, "precisions", format) {
                    Lookup::Listed(t) => bits_of(&t),
                    _ => None,
                }
            })
    }

    /// The part of its model a work runs, when it says (`uses-part:`).
    fn part_of(&self, work: &str) -> Option<String> {
        self.d
            .get("work")?
            .get(work)?
            .get("uses-part")
            .and_then(text_of)
    }

    fn precision(&mut self, work: &str, pool: &str, p: &Node, engine: &str) {
        let Some(precision) = p.get("precision") else {
            return;
        };
        let models = self.models_of(work, p);
        let part = self.part_of(work);
        // A part's own format replaces `weights` for the work that runs it.
        let part_format = part
            .as_deref()
            .and_then(|name| precision.get("parts")?.get(name))
            .and_then(text_of);
        for field in PRECISION_FIELDS {
            if field == "weights" && part_format.is_some() {
                continue;
            }
            let Some(format) = precision.get(field).and_then(text_of) else {
                continue;
            };
            let line = super::span_of(p, &format!("precision.{field}"))
                .unwrap_or_else(|| precision.span.clone());
            let held = Held {
                kind: CauseKind::Narrower,
                pool,
                what: format!("holds its {field}"),
                format: &format,
                line,
                part: part.as_deref(),
            };
            self.held_in(&held, &models, engine);
        }
        if let (Some(name), Some(format)) = (part.as_deref(), part_format) {
            let line = super::span_of(p, &format!("precision.parts.{name}"))
                .unwrap_or_else(|| precision.span.clone());
            let held = Held {
                kind: CauseKind::NarrowerPart,
                pool,
                what: format!("runs the part `{name}`"),
                format: &format,
                line,
                part: Some(name),
            };
            self.held_in(&held, &models, engine);
        }
    }

    /// One number format a pool holds something in, against the checkpoint
    /// of each model it runs: the part's own `checkpoint-precision` when the
    /// work runs a part that has one, else the row's.
    fn held_in(&mut self, held: &Held, models: &[String], engine: &str) {
        let Held {
            kind,
            pool,
            what,
            format,
            line,
            part,
        } = held;
        let (format, line) = (*format, line.clone());
        let file = record_file(engine);
        let token = match capability::lookup(self.cat, engine, "precisions", format) {
            Lookup::Listed(t) => t,
            // Not listed, or no record: the records rules refuse the name. Nothing to decide on.
            Lookup::NotListed | Lookup::NoRecord => {
                self.unknown(
                    true,
                    format!("the engine `{engine}` lists no `{format}` under `precisions:`, so how many bits pool `{pool}` {what} in is not known"),
                    line,
                    format!("Add `{format}: {{source: <where it is documented>, bits: 8}}` under `precisions:` in {file}, with its real number of bits."),
                );
                return;
            }
        };
        let mut narrower = false;
        match bits_of(&token) {
            None => self.unknown(
                true,
                format!("`{format}` under `precisions:` in {file} says no `bits:`, so whether pool `{pool}` {what} in fewer bits than the checkpoint is not known"),
                line.clone(),
                format!("Add `bits:` to `{format}` under `precisions:` in {file} — `bits: 8`."),
            ),
            Some(bits) => {
                for model in models {
                    let Some(row) = self.cat.model(model) else {
                        continue;
                    };
                    let of_part = part.and_then(|name| {
                        row.get("parts")?
                            .get(name)?
                            .get("checkpoint-precision")
                            .and_then(text_of)
                    });
                    let published_in = match (&of_part, part) {
                        (Some(_), Some(name)) => format!("the part `{name}` of `{model}`"),
                        _ => format!("`{model}`"),
                    };
                    let Some(checkpoint) = of_part
                        .or_else(|| row.get("checkpoint-precision").and_then(text_of))
                    else {
                        self.unknown(
                            true,
                            format!("the model `{model}` says no `checkpoint-precision`, so whether `{format}` is narrower than its published weights is not known"),
                            line.clone(),
                            format!("Add `checkpoint-precision: bf16` (the format its weights are published in) to the row `{model}` in catalog.yaml."),
                        );
                        continue;
                    };
                    if checkpoint == format {
                        continue;
                    }
                    let Some(published) = self.format_bits(engine, &checkpoint) else {
                        self.unknown(
                            true,
                            format!("no engine lists `{checkpoint}`, the checkpoint format of {published_in}, with its `bits:`, so whether `{format}` is narrower is not known"),
                            line.clone(),
                            format!("Add `{checkpoint}: {{source: <where it is documented>, bits: 16}}` under `precisions:` in {file}, with its real number of bits."),
                        );
                        continue;
                    };
                    if bits < published {
                        narrower = true;
                        self.cause(
                            *kind,
                            AnswerClass::Approximate,
                            format!("pool `{pool}` {what} in `{format}` ({bits} bits), fewer than the {published} bits of `{checkpoint}`, the format {published_in} is published in"),
                            line.clone(),
                            token.basis,
                        );
                    }
                }
            }
        }
        if !narrower {
            self.lossy_token(&token, format!("pool `{pool}` {what} in `{format}`"), line);
        }
    }

    fn settings(&mut self, work: &str, pool: &str, p: &Node, engine: &str) {
        let Some(settings) = p.get("settings").and_then(Node::as_map) else {
            return;
        };
        let file = record_file(engine);
        for (name, entry) in settings {
            let Lookup::Listed(token) = capability::lookup(self.cat, engine, "settings", name)
            else {
                continue;
            };
            let value = text_of(&entry.node).unwrap_or_default();
            if words(token.node.get("lossy-values")).contains(&value) {
                self.cause(
                    CauseKind::Lossy,
                    AnswerClass::Approximate,
                    format!("pool `{pool}` sets `{name}` to `{value}`, a value {file} lists under `lossy-values:`"),
                    entry.key_span.clone(),
                    token.basis,
                );
            } else {
                self.lossy_token(
                    &token,
                    format!("pool `{pool}` sets `{name}`"),
                    entry.key_span.clone(),
                );
            }
            if let Some(below) = token.node.get("lossy-below").and_then(text_of) {
                let written = Written {
                    pool,
                    name,
                    value: &value,
                    at: entry.key_span.clone(),
                };
                self.below_model(work, p, &written, &below, &token, &file);
            }
        }
    }

    /// A setting whose token says `lossy-below: model.<fact>`, against that
    /// fact of each model the work runs: written below it, the work is
    /// `approximate`. A fact the row does not record, or a value or fact that
    /// is not a number, decides nothing.
    fn below_model(
        &mut self,
        work: &str,
        p: &Node,
        written: &Written,
        below: &str,
        token: &Token,
        file: &str,
    ) {
        let Written {
            pool,
            name,
            value,
            at,
        } = written;
        let Some(fact) = below.strip_prefix("model.").filter(|f| !f.is_empty()) else {
            // The records rules refuse a reference that does not read.
            return;
        };
        let Ok(number) = value.parse::<f64>() else {
            self.unknown(
                false,
                format!("pool `{pool}` sets `{name}` to `{value}`, which is not a number, so whether it falls below the model's `{fact}` ({file} says `lossy-below: {below}`) is not known"),
                at.clone(),
                format!("Write `{name}:` as a number — the count the engine reads."),
            );
            return;
        };
        for model in self.models_of(work, p) {
            let Some(row) = self.cat.model(&model) else {
                continue;
            };
            let recorded = super::at(row, &format!("facts.{fact}"))
                .or_else(|| super::at(row, fact))
                .and_then(text_of);
            let Some(recorded) = recorded else {
                self.unknown(
                    false,
                    format!("the model `{model}` records no `{fact}`, so whether pool `{pool}`'s `{name}: {value}` falls below it ({file} says `lossy-below: {below}`) is not known"),
                    at.clone(),
                    format!("Add `facts: {{{fact}: <the figure its model card gives>}}` to the row `{model}` in catalog.yaml."),
                );
                continue;
            };
            let Ok(floor) = recorded.parse::<f64>() else {
                self.unknown(
                    false,
                    format!("the model `{model}` records `{fact}: {recorded}`, which is not a number, so whether pool `{pool}`'s `{name}: {value}` falls below it is not known"),
                    at.clone(),
                    format!("Write `{fact}:` in the row `{model}` in catalog.yaml as a number."),
                );
                continue;
            };
            if number < floor {
                self.cause(
                    CauseKind::BelowModel,
                    AnswerClass::Approximate,
                    format!("pool `{pool}` sets `{name}` to `{value}`, below the `{fact}: {recorded}` the model `{model}` records, and {file} says `{name}` changes answers below it (`lossy-below: {below}`)"),
                    at.clone(),
                    token.basis,
                );
            }
        }
    }

    fn axes(&mut self, pool: &str, p: &Node, engine: &str) {
        let Some(axes) = p
            .get("unit")
            .and_then(|u| u.get("parallel"))
            .and_then(Node::as_map)
        else {
            return;
        };
        for (axis, entry) in axes {
            if let Lookup::Listed(token) =
                capability::lookup(self.cat, engine, "parallel-axes", axis)
            {
                self.lossy_token(
                    &token,
                    format!("pool `{pool}` splits its work by `{axis}`"),
                    entry.key_span.clone(),
                );
            }
        }
    }

    /// The engines at the two ends of a hand-off that are pools.
    fn end_engines(&self, hand_off: &Node) -> Vec<String> {
        ["to", "from", "within"]
            .into_iter()
            .filter_map(|end| hand_off.get(end).and_then(text_of))
            .filter_map(|name| {
                self.d
                    .get("pools")
                    .and_then(|p| p.get(&name))
                    .and_then(|p| p.get("engine"))
                    .and_then(text_of)
            })
            .collect()
    }

    /// A codec named by `packed-as:`, looked up under `precisions:` of each
    /// engine in `engines`: the first that lists it decides.
    fn codec(&mut self, codec: &str, engines: &[String], what: String, at: Span) {
        for engine in engines {
            if let Lookup::Listed(token) = capability::lookup(self.cat, engine, "precisions", codec)
            {
                self.lossy_token(&token, what, at);
                return;
            }
        }
        if let Some(engine) = engines.first() {
            self.unknown(
                false,
                format!("{what}, and no engine at either end lists `{codec}` under `precisions:`, so whether it loses anything is not known"),
                at,
                format!(
                    "Add `{codec}: {{source: <where it is documented>, bits: 8, lossy: yes}}` under `precisions:` in {} — `lossy: yes` only if it may change an answer.",
                    record_file(engine)
                ),
            );
        }
    }

    fn stale(&mut self, owner: &Node, what: String) {
        let Some(written) = owner.get("stale-at-most").and_then(text_of) else {
            return;
        };
        if lets_stale(&written) {
            let at = super::span_of(owner, "stale-at-most").unwrap_or_else(|| owner.span.clone());
            self.cause(
                CauseKind::Stale,
                AnswerClass::Approximate,
                format!("{what} may be read up to `{written}` stale"),
                at,
                Basis::Exact,
            );
        }
    }

    /// Everything that arrives at `pool`: hand-offs into it or inside it, the
    /// kept stores it reads, and hand-offs into those stores.
    fn arriving(&mut self, pool: &str, engine: &str) {
        let Some(hand_offs) = self.d.get("hand-offs").and_then(Node::as_map) else {
            self.kept_homes(pool, engine);
            return;
        };
        let mut read: BTreeSet<String> = BTreeSet::new();
        let into: Vec<(String, Node)> = hand_offs
            .iter()
            .filter(|(_, h)| {
                h.node.get("to").and_then(text_of).as_deref() == Some(pool)
                    || h.node.get("within").and_then(text_of).as_deref() == Some(pool)
            })
            .map(|(n, h)| (n.clone(), h.node.clone()))
            .collect();
        for (name, h) in &into {
            self.hand_off(name, h, engine);
            if let Some(from) = h.get("from").and_then(text_of)
                && self.d.get("keeps").and_then(|k| k.get(&from)).is_some()
            {
                read.insert(from);
            }
        }
        for keep in self.homes(pool) {
            read.insert(keep);
        }
        for keep in &read {
            self.kept(keep, engine);
            let feeding: Vec<(String, Node)> = hand_offs
                .iter()
                .filter(|(_, h)| {
                    h.node.get("to").and_then(text_of).as_deref() == Some(keep.as_str())
                })
                .map(|(n, h)| (n.clone(), h.node.clone()))
                .collect();
            for (name, h) in &feeding {
                self.hand_off(name, h, engine);
            }
        }
    }

    fn homes(&self, pool: &str) -> Vec<String> {
        self.d
            .get("keeps")
            .and_then(Node::as_map)
            .map(|keeps| {
                keeps
                    .iter()
                    .filter(|(_, k)| k.node.get("home").and_then(text_of).as_deref() == Some(pool))
                    .map(|(n, _)| n.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn kept_homes(&mut self, pool: &str, engine: &str) {
        for keep in self.homes(pool) {
            self.kept(&keep, engine);
        }
    }

    fn hand_off(&mut self, name: &str, h: &Node, engine: &str) {
        let mut engines = self.end_engines(h);
        if engines.is_empty() {
            engines.push(engine.to_string());
        }
        if let Some(codec) = h.get("packed-as").and_then(text_of) {
            let at = super::span_of(h, "packed-as").unwrap_or_else(|| h.span.clone());
            self.codec(
                &codec,
                &engines,
                format!("the hand-off `{name}` is `packed-as: {codec}`"),
                at,
            );
        }
        self.stale(h, format!("what the hand-off `{name}` carries"));
        if let Some(payload) = h.get("carries").and_then(text_of)
            && let Lookup::Listed(token) =
                capability::lookup(self.cat, engine, "payloads", &payload)
        {
            let at = super::span_of(h, "carries").unwrap_or_else(|| h.span.clone());
            self.lossy_token(
                &token,
                format!("the hand-off `{name}` carries `{payload}`"),
                at,
            );
        }
        for transport in words(h.get("over")) {
            if let Lookup::Listed(token) =
                capability::lookup(self.cat, engine, "transports", &transport)
            {
                let at = super::span_of(h, "over").unwrap_or_else(|| h.span.clone());
                self.lossy_token(
                    &token,
                    format!("the hand-off `{name}` travels over `{transport}`"),
                    at,
                );
            }
        }
    }

    /// A cache of whole answers found by similar meaning and answered from
    /// gives a request what was answered to another: `approximate`.
    fn answer_cache(&mut self, keep: &str) {
        let Some(k) = self.d.get("keeps").and_then(|k| k.get(keep)) else {
            return;
        };
        if !is_answer_cache(k) {
            return;
        }
        let found_by = k.get("found-by").and_then(text_of);
        let mode = k.get("mode").and_then(text_of);
        if found_by.as_deref() != Some(FOUND_BY_SIMILAR_MEANING) || !answers_from(mode.as_deref()) {
            return;
        }
        let at = super::span_of(k, "found-by").unwrap_or_else(|| k.span.clone());
        let mode_words = mode.map_or_else(String::new, |m| format!(" in `mode: {m}`"));
        self.cause(
            CauseKind::SimilarMeaning,
            AnswerClass::Approximate,
            format!("the kept store `{keep}` is a cache of whole answers found by `similar-meaning`{mode_words}, so a request may be given the answer to another that only means much the same"),
            at,
            Basis::Exact,
        );
    }

    fn kept(&mut self, keep: &str, engine: &str) {
        let Some(k) = self.d.get("keeps").and_then(|k| k.get(keep)).cloned() else {
            return;
        };
        if let Some(codec) = k.get("packed-as").and_then(text_of) {
            let at = super::span_of(&k, "packed-as").unwrap_or_else(|| k.span.clone());
            self.codec(
                &codec,
                &[engine.to_string()],
                format!("the kept store `{keep}` is `packed-as: {codec}`"),
                at,
            );
        }
        self.stale(&k, format!("what the kept store `{keep}` holds"));
        self.answer_cache(keep);
        if let Some(kind) = k.get("kind").and_then(text_of)
            && let Lookup::Listed(token) = capability::lookup(self.cat, engine, "keeps", &kind)
        {
            let at = super::span_of(&k, "kind").unwrap_or_else(|| k.span.clone());
            self.lossy_token(
                &token,
                format!("the kept store `{keep}` keeps `{kind}`"),
                at,
            );
        }
    }
}

/// Every rule of this module, over one merged catalogue.
pub fn check(cat: &Catalogue, resolved: &[Merged], diags: &mut Diagnostics) {
    for deployment in resolved {
        claims(cat, deployment, diags);
        tuned_ranges(cat, deployment, diags);
        part_precisions(cat, deployment, diags);
        answer_caches(deployment, diags);
    }
}

/// `serving/an-answer-cache-that-does-not-read`: `mode:` and `skips-when:`
/// written where they decide nothing, and a cache of whole answers whose
/// `found-by:` says neither how an exact nor how an approximate one is found.
fn answer_caches(deployment: &Merged, diags: &mut Diagnostics) {
    let Some(keeps) = deployment.node.get("keeps").and_then(Node::as_map) else {
        return;
    };
    for (name, entry) in keeps {
        let k = &entry.node;
        let kind = k.get("kind").and_then(text_of).unwrap_or_default();
        if !is_answer_cache(k) {
            for field in ["mode", "skips-when"] {
                if k.get(field).is_none() {
                    continue;
                }
                let at = super::span_of(k, field).unwrap_or_else(|| k.span.clone());
                diags.push(Diagnostic::error(
                    ANSWER_CACHE,
                    at,
                    format!(
                        "The kept store `{name}` in the deployment `{}` writes `{field}:`, which says how a cache of whole answers is used, and it keeps `{kind}`, not `{ANSWERS_KIND}`: the line decides nothing.",
                        deployment.name
                    ),
                    format!("Delete `{field}:`, or make `{name}` a cache of whole answers (`kind: {ANSWERS_KIND}`)."),
                ));
            }
            continue;
        }
        let found_by = k.get("found-by").and_then(text_of);
        if matches!(
            found_by.as_deref(),
            Some(FOUND_BY_SAME_REQUEST | FOUND_BY_SIMILAR_MEANING)
        ) {
            continue;
        }
        let (at, said) = match &found_by {
            Some(f) => (
                super::span_of(k, "found-by").unwrap_or_else(|| k.span.clone()),
                format!("is found by `{f}`, which is"),
            ),
            None => (
                entry.key_span.clone(),
                "says no `found-by:`, so it is".to_string(),
            ),
        };
        diags.push(Diagnostic::error(
            ANSWER_CACHE,
            at,
            format!(
                "The cache of whole answers `{name}` in the deployment `{}` {said} neither `{FOUND_BY_SAME_REQUEST}` (the same request answered again: exact) nor `{FOUND_BY_SIMILAR_MEANING}` (a request that means much the same: answers may change), so whether its answers may change cannot be derived.",
                deployment.name
            ),
            format!("Write `found-by: {FOUND_BY_SAME_REQUEST}` or `found-by: {FOUND_BY_SIMILAR_MEANING}` on `{name}`."),
        ));
    }
}

/// Whether a cause is a number format narrower than the checkpoint, reported
/// under its own rule.
fn narrower(kind: CauseKind) -> bool {
    matches!(kind, CauseKind::Narrower | CauseKind::NarrowerPart)
}

/// A key of `precision.parts:` that names no part of any model the pool
/// loads: the format written for it would decide nothing, in silence.
fn part_precisions(cat: &Catalogue, deployment: &Merged, diags: &mut Diagnostics) {
    let Some(pools) = deployment.node.get("pools").and_then(Node::as_map) else {
        return;
    };
    for (pool, entry) in pools {
        let Some(parts) = entry
            .node
            .get("precision")
            .and_then(|p| p.get("parts"))
            .and_then(Node::as_map)
        else {
            continue;
        };
        let rows: Vec<(String, &Node)> = words(entry.node.get("models"))
            .into_iter()
            .filter_map(|m| cat.model(&m).map(|row| (m, row)))
            .collect();
        // A pool that names no model row this catalogue holds is left to the
        // rules about its models.
        if rows.is_empty() {
            continue;
        }
        let known: BTreeSet<String> = rows
            .iter()
            .flat_map(|(_, row)| {
                row.get("parts")
                    .and_then(Node::as_map)
                    .map(|m| m.keys().cloned().collect::<Vec<_>>())
                    .unwrap_or_default()
            })
            .collect();
        for (part, written) in parts {
            if known.contains(part) {
                continue;
            }
            let models: Vec<String> = rows.iter().map(|(m, _)| format!("`{m}`")).collect();
            let fix = match known.iter().next() {
                Some(first) => format!(
                    "Write the format under one of the parts the model has — `{first}: {}` — or delete the line.",
                    text_of(&written.node).unwrap_or_else(|| "bf16".to_string())
                ),
                None => "Delete the line: the model is served whole, so `precision.weights:` is its format.".to_string(),
            };
            diags.push(Diagnostic::error(
                NO_SUCH_PART,
                written.key_span.clone(),
                format!(
                    "Pool `{pool}` in the deployment `{}` writes a number format for the part `{part}`, and no model it loads ({}) has a part of that name, so the format decides nothing.",
                    deployment.name,
                    models.join(", ")
                ),
                fix,
            ));
        }
    }
}

/// The most cautious basis of a set of causes: a refusal is enforced unless
/// every fact behind it comes from a baseline record.
fn basis_of<'a>(causes: impl IntoIterator<Item = &'a Cause>) -> Basis {
    let mut all_baseline = true;
    let mut any = false;
    for c in causes {
        any = true;
        all_baseline &= c.basis == Basis::Baseline;
    }
    if any && all_baseline {
        Basis::Baseline
    } else {
        Basis::Exact
    }
}

/// Rules 1 and 2: each written `answers:` against the derived class.
fn claims(cat: &Catalogue, deployment: &Merged, diags: &mut Diagnostics) {
    let Some(work) = deployment.node.get("work").and_then(Node::as_map) else {
        return;
    };
    for (name, entry) in work {
        let Some(written) = entry.node.get("answers").and_then(text_of) else {
            continue;
        };
        let Some(claimed) = AnswerClass::from_word(&written) else {
            continue;
        };
        let path = format!("work.{name}.answers");
        // A package that writes `answers:` is refused by the packages rule; one
        // mistake, one message.
        if matches!(deployment.origin_of(&path), Origin::Package { .. }) {
            continue;
        }
        let at = super::span_of(&deployment.node, &path).unwrap_or_else(|| entry.node.span.clone());
        let derived = derive(cat, deployment, name);
        if !claimed.is_better_than(derived.class) {
            if claimed.is_better_than(AnswerClass::Approximate) {
                for u in &derived.unknown {
                    diags.push(
                        Diagnostic::note(
                            if u.precision { NARROWER } else { UNMARKED },
                            at.clone(),
                            format!(
                                "`{name}` in the deployment `{}` is marked `answers: {written}`, and nothing was decided about one fact behind it: {}.",
                                deployment.name, u.says
                            ),
                            u.fix.clone(),
                        )
                        .with_related(u.at.clone(), "the line it is about"),
                    );
                }
            }
            continue;
        }
        let worse: Vec<&Cause> = derived
            .causes
            .iter()
            .filter(|c| claimed.is_better_than(c.class))
            .collect();
        for c in worse.iter().filter(|c| narrower(c.kind)) {
            let run_as = if c.kind == CauseKind::NarrowerPart {
                "run the part in its checkpoint's own format"
            } else {
                "run the pool in the checkpoint's own format"
            };
            diags.push(decide_on(
                c.basis,
                Diagnostic::error(
                    NARROWER,
                    at.clone(),
                    format!(
                        "`{name}` in the deployment `{}` is marked `answers: {written}`, but {}. Weights or state held in fewer bits than the model was published in give answers that may change, so `{name}` is `approximate`.",
                        deployment.name, c.says
                    ),
                    format!(
                        "Write `answers: approximate` on `{name}` — or delete the `answers:` line and let the checker work it out — or {run_as}."
                    ),
                )
                .with_related(c.at.clone(), "the number format"),
            ));
        }
        let rest: Vec<&&Cause> = worse.iter().filter(|c| !narrower(c.kind)).collect();
        if rest.is_empty() {
            continue;
        }
        let derived_without_narrower = rest
            .iter()
            .fold(AnswerClass::Exact, |class, c| class.meet(c.class));
        let reasons: Vec<String> = rest.iter().map(|c| c.says.clone()).collect();
        let mut d = Diagnostic::error(
            UNMARKED,
            at.clone(),
            format!(
                "`{name}` in the deployment `{}` is marked `answers: {written}`, but what serves it gives `{}` at best: {}.",
                deployment.name,
                derived_without_narrower.word(),
                reasons.join("; ")
            ),
            format!(
                "Write `answers: {}` on `{name}` — or delete the `answers:` line and let the checker work it out — or remove what holds it down: the line{} named below.",
                derived.class.word(),
                if rest.len() == 1 { "" } else { "s" }
            ),
        );
        for c in &rest {
            d = d.with_related(c.at.clone(), "what holds it down");
        }
        diags.push(decide_on(basis_of(rest.iter().map(|c| **c)), d));
    }
}

/// The numbers of a `within:` written as `[low, high]`.
fn range_of(node: &Node) -> Option<(f64, f64)> {
    let bounds: Vec<f64> = node
        .as_list()?
        .iter()
        .filter_map(|n| text_of(n)?.parse().ok())
        .collect();
    match bounds.as_slice() {
        [low, high] => Some((low.min(*high), low.max(*high))),
        _ => None,
    }
}

/// `pools.<pool>.settings.<name>` as (pool, name), where `<pool>` is a pool of
/// `d` and `<name>` may hold dots.
fn setting_path<'p>(d: &Node, path: &'p str) -> Option<(String, &'p str)> {
    let rest = path.strip_prefix("pools.")?;
    let pools = d.get("pools")?.as_map()?;
    pools.keys().find_map(|pool| {
        let name = rest
            .strip_prefix(pool.as_str())?
            .strip_prefix(".settings.")?;
        (!name.is_empty()).then(|| (pool.clone(), name))
    })
}

/// Rule 3: a tuned range that reaches a value that changes answers.
fn tuned_ranges(cat: &Catalogue, deployment: &Merged, diags: &mut Diagnostics) {
    let d = &deployment.node;
    let Some(decided) = d.get("decided").and_then(Node::as_map) else {
        return;
    };
    for (path, entry) in decided {
        if entry.node.get("how").and_then(text_of).as_deref() != Some("tuned") {
            continue;
        }
        let Some(within) = entry.node.get("within") else {
            continue;
        };
        let Some((low, high)) = range_of(within) else {
            continue;
        };
        let Some((pool, setting)) = setting_path(d, path) else {
            continue;
        };
        let Some(engine) = d
            .get("pools")
            .and_then(|p| p.get(&pool))
            .and_then(|p| p.get("engine"))
            .and_then(text_of)
        else {
            continue;
        };
        let Lookup::Listed(token) = capability::lookup(cat, &engine, "settings", setting) else {
            continue;
        };
        let file = record_file(&engine);
        let reached: Vec<String> = if says_yes(token.node.get("lossy")) {
            vec![format!(
                "every value, because {file} marks `{setting}` `lossy: yes`"
            )]
        } else {
            words(token.node.get("lossy-values"))
                .into_iter()
                .filter(|v| v.parse::<f64>().is_ok_and(|n| low <= n && n <= high))
                .map(|v| format!("`{v}`"))
                .collect()
        };
        if reached.is_empty() {
            continue;
        }
        // The works whose answers pass through this pool, and the class each
        // has at the value written (or claims, where the claim is lower).
        let Some(work) = d.get("work").and_then(Node::as_map) else {
            continue;
        };
        let crossing = work.iter().find_map(|(name, w)| {
            let through = path_of(d, name)
                .iter()
                .any(|on| pools_running(d, on).iter().any(|(p, _)| *p == pool));
            if !through {
                return None;
            }
            let mut class = class_of(cat, deployment, name);
            if let Some(claimed) = w
                .node
                .get("answers")
                .and_then(text_of)
                .and_then(|t| AnswerClass::from_word(&t))
            {
                class = class.meet(claimed);
            }
            class
                .is_better_than(AnswerClass::Approximate)
                .then(|| (name.clone(), class))
        });
        let Some((work_name, class)) = crossing else {
            continue;
        };
        let range_at = within.span.clone();
        let written = d
            .get("pools")
            .and_then(|p| p.get(&pool))
            .and_then(|p| p.get("settings"))
            .and_then(|s| s.get(setting))
            .and_then(text_of);
        let at_written = match &written {
            Some(v) => format!("At the value written, `{v}`,"),
            None => "As written,".to_string(),
        };
        diags.push(decide_on(
            token.basis,
            Diagnostic::error(
                TUNED,
                entry.key_span.clone(),
                format!(
                    "`{path}` in the deployment `{}` may be tuned anywhere from {low} to {high}, and that reaches {}, which {file} lists under `lossy-values:` for `{setting}` as changing answers. {at_written} `{work_name}` gives `{}` answers; tuned there it would give `approximate` ones, and the line between the two would be crossed while serving with no eval run.",
                    deployment.name,
                    reached.join(", "),
                    class.word()
                ),
                format!(
                    "Narrow `within:` so it stops short of every value in `lossy-values:` — or, if answers that may change are acceptable here, write `answers: approximate` on `{work_name}` so the whole range is what was gated."
                ),
            )
            .with_related(range_at, "the range"),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_classes_are_ordered_and_the_three_that_may_change_share_a_rank() {
        use AnswerClass::*;
        assert!(Exact.is_better_than(ExactUpToNumerics));
        assert!(ExactUpToNumerics.is_better_than(Verified));
        assert!(Verified.is_better_than(Approximate));
        assert!(!Approximate.is_better_than(Unverified));
        assert!(!Unpinned.is_better_than(Approximate));
        assert_eq!(Verified.meet(Unverified), Unverified);
        assert_eq!(Unverified.meet(Approximate), Approximate);
        assert_eq!(Exact.meet(Verified), Verified);
        for word in [
            "exact",
            "exact-up-to-numerics",
            "verified",
            "approximate",
            "unverified",
            "unpinned",
        ] {
            assert_eq!(
                AnswerClass::from_word(word).map(AnswerClass::word),
                Some(word)
            );
        }
    }

    #[test]
    fn stale_means_anything_but_none_or_nothing() {
        assert!(!lets_stale("none"));
        assert!(!lets_stale("0s"));
        assert!(!lets_stale("0"));
        assert!(lets_stale("5s"));
        assert!(lets_stale("0.5s"));
    }

    #[test]
    fn a_path_is_the_work_and_what_the_route_reaches_it_from() {
        let d = pact_doc::parse_yaml(
            "route:\n  then:\n    - {from: a, to: b}\n    - {from: b, to: c}\n    - {from: c, to: b}\n    - {from: x, to: y}\n",
            camino::Utf8Path::new("deployment.yaml"),
        )
        .unwrap();
        assert_eq!(path_of(&d, "c"), vec!["c", "a", "b"]);
        assert_eq!(path_of(&d, "a"), vec!["a"]);
    }

    #[test]
    fn a_setting_path_finds_a_name_that_holds_dots() {
        let d = pact_doc::parse_yaml(
            "pools:\n  writers: {engine: e}\n",
            camino::Utf8Path::new("deployment.yaml"),
        )
        .unwrap();
        assert_eq!(
            setting_path(&d, "pools.writers.settings.spec.drafts-per-round"),
            Some(("writers".to_string(), "spec.drafts-per-round"))
        );
        assert_eq!(setting_path(&d, "pools.writers.unit.parallel.tp"), None);
        assert_eq!(setting_path(&d, "pools.readers.settings.x"), None);
    }
}
