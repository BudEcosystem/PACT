//! **Forks, joins and the run-time rule slots** (docs/102 §5.4 (9), (10),
//! §6.8, §12 price 4; docs/101 §7.4, §10 price 4): how the walker starts
//! several requests at once, what it asks an operator pool between them, what
//! it sets on the requests that follow, and when it stops waiting.
//!
//! Owner: slice S6 (phases 5-6).
//!
//! | Slot (`kernels.route`) | Written | Planned as |
//! |---|---|---|
//! | `fork`, `width` | `route.then[].together.width` | [`super::ForkPlan::width`]: a whole number, `settings.<name>` (with the value the pool writes, if it does), or `let:<name>` |
//! | `warmup` | `together.warmup` | how many of the requests started finish before a `let` asked after them is asked; `0` when unwritten |
//! | `let` | `together.let.<name>: <work>` | a stage-contract call to the operator pool running `<work>`, made before the fork when the warm-up is 0 and after it otherwise; the name holds the answer at the contract's token pointer, passed on as it is |
//! | `cancel` | `route.stops-when: {setting, value}` | a request edit: the engine's request setting set to the `let`'s answer (or a literal) on the requests that follow |
//! | `join`, `until` | `route.then[].waits-for.until` | `all`, `any`, or `all-or-decided`, which reads the contract's `decided` response pointer |
//!
//! **Billing per attempt.** A fork reports, for every attempt, the meters of
//! [`METERS`] it can: `attempts` and `time` always (each request started is
//! one attempt, and the walker sees when each call starts and ends);
//! `tokens` and `cost` when a step leaving a work the fork started bills its
//! completion (`bills: completion` or `all`), so each attempt's usage reaches
//! the run record on its own (docs/102 §7.4 V15).
//!
//! **Nothing is computed.** A count is read as a whole number or a name; a
//! `let:` value is a name for an answer, never an expression over one. A
//! value that is none of these is the checker's to refuse
//! (`serving/an-expression-in-a-route-value`); a plan of an unchecked
//! deployment that holds one carries the same refusal and plans no fork for
//! the step.

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::Catalogue;
use pact_loader::serving::capability::{self, Key};
use pact_loader::serving::resolved::{ResolvedDeployment, StepNode};
use serde_json::Value;

use super::{CancelPlan, Count, DispatchPlan, ForkPlan, JoinPlan, LetPlan, StopValue, WalkPlan};
use crate::Refusal;

/// How a value names a `let`'s answer.
pub const LET_PREFIX: &str = "let:";

/// How a count names a setting of the forked pool.
pub const SETTING_PREFIX: &str = "settings.";

/// When a `let` is asked: before the fork starts (warm-up 0).
pub const BEFORE_THE_FORK: &str = "before-the-fork";

/// When a `let` is asked: once the warm-up's requests have finished.
pub const AFTER_THE_WARMUP: &str = "after-the-warmup";

/// What a stop rule valued by a `let` is set on.
pub const THE_ATTEMPTS_THAT_FOLLOW: &str = "the-attempts-that-follow";

/// What a stop rule valued by a literal is set on.
pub const EVERY_ATTEMPT: &str = "every-attempt";

/// The meters a walker reports for an attempt, sorted. Each is a value of
/// `spec/serving-ir.yaml` `ceilings:` (a test of `pact-ir` holds them so).
pub const METERS: &[&str] = &["attempts", "cost", "time", "tokens"];

/// What a join waits for when `until:` is not written.
pub const UNTIL_ABSENT: &str = "all";

/// The `until:` word that reads the contract's `decided` flag.
pub const ALL_OR_DECIDED: &str = "all-or-decided";

/// The rule a value that is no number, setting or `let:` name falls under
/// (the checker's: `pact_loader::serving::pushdown`).
pub const EXPRESSION: &str = "serving/an-expression-in-a-route-value";

/// Whether `text` is one name: lowercase letters, digits, `-`, `_` and `.`,
/// starting with a letter or a digit.
pub fn is_a_name(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && text.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.'))
}

/// A count as written: a whole number, `settings.<name>`, or `let:<name>`;
/// `None` for anything else (an expression, or a word that names neither).
/// `value` is left `None`: [`forks`] fills it from the pool.
pub fn read_count(text: &str) -> Option<Count> {
    let t = text.trim();
    if !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()) {
        return t.parse().ok().map(Count::Literal);
    }
    if let Some(name) = t.strip_prefix(LET_PREFIX) {
        return is_a_name(name).then(|| Count::Let(name.to_string()));
    }
    let name = t.strip_prefix(SETTING_PREFIX)?;
    is_a_name(name).then(|| Count::Setting {
        name: name.to_string(),
        value: None,
    })
}

/// A stop rule's value: `let:<name>`, or a literal. `None` when it is
/// `let:` followed by something that is not one name.
pub fn read_stop_value(text: &str) -> Option<StopValue> {
    let t = text.trim();
    match t.strip_prefix(LET_PREFIX) {
        Some(name) => is_a_name(name).then(|| StopValue::Let(name.to_string())),
        None => Some(StopValue::Literal(t.to_string())),
    }
}

/// A field's value as text: a string as it is, a number as written.
fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn base(step: &StepNode) -> String {
    format!("route.then.{}->{}", step.from, step.to)
}

fn field_text(rd: &ResolvedDeployment, path: &str) -> Option<String> {
    rd.field(path).and_then(|f| text(&f.value))
}

/// Whether a step is written with `waits-for:`.
fn is_join(rd: &ResolvedDeployment, step: &StepNode) -> bool {
    let prefix = format!("{}.waits-for", base(step));
    rd.fields.iter().any(|f| f.path == prefix || f.path.starts_with(&format!("{prefix}.")))
}

/// Whether a step is written with `together:`.
fn is_fork(rd: &ResolvedDeployment, step: &StepNode) -> bool {
    let prefix = format!("{}.together", base(step));
    rd.fields.iter().any(|f| f.path == prefix || f.path.starts_with(&format!("{prefix}.")))
}

/// The works a fork starts: every work reached from its `to` over walked
/// steps that do not wait for them (as the route checker reads a fork).
pub fn members(rd: &ResolvedDeployment, fork: &StepNode) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut queue = vec![fork.to.clone()];
    while let Some(w) = queue.pop() {
        if !seen.insert(w.clone()) {
            continue;
        }
        for s in rd.route.steps.iter().filter(|s| s.walked && s.from == w && !is_join(rd, s)) {
            queue.push(s.to.clone());
        }
    }
    seen
}

/// The meters `fork` reports for every attempt, sorted.
fn per_attempt(rd: &ResolvedDeployment, fork: &StepNode) -> Vec<String> {
    let started = members(rd, fork);
    let usage = rd
        .route
        .steps
        .iter()
        .filter(|s| started.contains(&s.from))
        .any(|s| matches!(s.bills.as_deref(), Some("completion" | "all")));
    let mut out: Vec<String> = ["attempts", "time"].iter().map(|m| (*m).to_string()).collect();
    if usage {
        out.extend(["cost", "tokens"].iter().map(|m| (*m).to_string()));
    }
    out.sort();
    out
}

/// The stage contract's response pointer whose last segment is `last`.
fn response_pointer(last: &str) -> Option<String> {
    super::dispatch::envelope()
        .into_iter()
        .find(|r| r.r#in == "response" && r.pointer.rsplit('/').next() == Some(last))
        .map(|r| r.pointer)
}

fn expression(rd: &ResolvedDeployment, path: &str, written: &str) -> Refusal {
    Refusal::new(
        EXPRESSION,
        format!(
            "'{}' writes `{written}` at {path}, which is not a whole number, a setting's name (`settings.<name>`) or the name of a `let` (`let:<name>`); the walker computes nothing",
            rd.deployment
        ),
        "a whole number, `settings.<name>` or `let:<name>`",
        "",
        "Write a number or a name there; put what works the value out in an operator pool, and name its answer with `let:`.",
    )
    .on(path.to_string())
}

/// The fork and join plans of `rd`'s walked steps, keyed by step id, and
/// the refusals of values the walker cannot read.
pub fn forks(rd: &ResolvedDeployment, revision: &str) -> (BTreeMap<String, ForkPlan>, BTreeMap<String, JoinPlan>, Vec<Refusal>) {
    let mut out = BTreeMap::new();
    let mut joins = BTreeMap::new();
    let mut refusals = Vec::new();
    let stop_setting = field_text(rd, "route.stops-when.setting");
    let stop_value = field_text(rd, "route.stops-when.value");
    for step in rd.route.steps.iter().filter(|s| s.walked) {
        let at = base(step);
        if is_join(rd, step) {
            let until = field_text(rd, &format!("{at}.waits-for.until")).unwrap_or_else(|| UNTIL_ABSENT.to_string());
            let decided_from = (until == ALL_OR_DECIDED).then(|| response_pointer("decided")).flatten();
            joins.insert(
                step.id.clone(),
                JoinPlan {
                    step: step.id.clone(),
                    until,
                    decided_from,
                },
            );
        }
        if !is_fork(rd, step) {
            continue;
        }
        let pools = rd.work(&step.to).map(|w| w.pools.clone()).unwrap_or_default();
        let count = |slot: &str, absent: Option<u64>, refusals: &mut Vec<Refusal>| -> Option<Count> {
            let path = format!("{at}.together.{slot}");
            let Some(written) = field_text(rd, &path) else {
                return absent.map(Count::Literal);
            };
            let Some(count) = read_count(&written) else {
                refusals.push(expression(rd, &path, &written));
                return None;
            };
            Some(match count {
                Count::Setting { name, .. } => {
                    let value = pools.iter().find_map(|p| {
                        rd.pool(p)?
                            .engine
                            .settings
                            .iter()
                            .find(|s| s.neutral == name)
                            .map(|s| s.value.clone())
                    });
                    Count::Setting { name, value }
                }
                c => c,
            })
        };
        // A fork with no width written starts what its engine decides; the
        // checker owns whether that is allowed. Plan it as one request.
        let (Some(width), Some(warmup)) = (count("width", Some(1), &mut refusals), count("warmup", Some(0), &mut refusals)) else {
            continue;
        };
        let when = if warmup == Count::Literal(0) { BEFORE_THE_FORK } else { AFTER_THE_WARMUP };
        let prefix = format!("{at}.together.let.");
        let mut lets: Vec<LetPlan> = rd
            .fields
            .iter()
            .filter_map(|f| Some((f.path.strip_prefix(&prefix)?.to_string(), text(&f.value)?)))
            .map(|(name, work)| {
                let call = super::dispatch::stage_contract(revision, &format!("{}/let/{name}", step.id));
                let value_from = match &call {
                    DispatchPlan::StageContract { token_from, .. } => token_from.clone(),
                    _ => String::new(),
                };
                LetPlan {
                    pools: rd.work(&work).map(|w| w.pools.clone()).unwrap_or_default(),
                    name,
                    work,
                    when: when.to_string(),
                    call,
                    value_from,
                }
            })
            .collect();
        lets.sort_by(|a, b| a.name.cmp(&b.name));
        let cancel = match (&stop_setting, &stop_value) {
            (Some(setting), Some(value)) => match read_stop_value(value) {
                None => {
                    refusals.push(expression(rd, "route.stops-when.value", value));
                    None
                }
                Some(StopValue::Let(name)) if !lets.iter().any(|l| l.name == name) => None,
                Some(v) => Some(CancelPlan {
                    setting: setting.clone(),
                    pointer: None,
                    on: match v {
                        StopValue::Let(_) => THE_ATTEMPTS_THAT_FOLLOW,
                        StopValue::Literal(_) => EVERY_ATTEMPT,
                    }
                    .to_string(),
                    value: v,
                    pools: pools.clone(),
                }),
            },
            _ => None,
        };
        out.insert(
            step.id.clone(),
            ForkPlan {
                step: step.id.clone(),
                work: step.to.clone(),
                width,
                warmup,
                shares: field_text(rd, &format!("{at}.together.shares")),
                lets,
                cancel,
                per_attempt: per_attempt(rd, step),
            },
        );
    }
    (out, joins, refusals)
}

/// Fill each stop rule's `pointer` with the engine's own key for its
/// setting, as the record of the pool's engine (or a plugin installed into
/// it) names it (`setting-token.name`). A setting no record names keeps
/// `None`: the checker refuses a stop rule no engine lists.
pub fn name_settings(plan: &mut WalkPlan, cat: &Catalogue, rd: &ResolvedDeployment) {
    for hop in &mut plan.hops {
        let Some(cancel) = hop.fork.as_mut().and_then(|f| f.cancel.as_mut()) else {
            continue;
        };
        cancel.pointer = cancel.pools.iter().find_map(|p| {
            let k = &rd.pool(p)?.engine.key;
            let key = Key {
                engine: k.engine.clone(),
                platform: k.platform.as_ref().and_then(|pl| Some((pl.name.clone(), pl.version.clone()?))),
                device_class: k.device_class.clone(),
                connector: k.connector.clone(),
                layout: k.layout.clone(),
            };
            let found = capability::found_under(cat, &key, "settings", &cancel.setting)?;
            found.token.node.get("name").and_then(pact_loader::serving::text_of)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: reading anything after `let:` as a name (no
    /// `is_a_name`) fails the `let:s*2` line.
    #[test]
    fn a_count_is_a_number_or_a_name_never_an_expression() {
        assert_eq!(read_count("3"), Some(Count::Literal(3)));
        assert_eq!(read_count("let:w"), Some(Count::Let("w".into())));
        assert_eq!(
            read_count("settings.fork.width"),
            Some(Count::Setting {
                name: "fork.width".into(),
                value: None
            })
        );
        for bad in ["let:s*2", "let:", "3+1", "settings.", "wide", "let:w / 2", "-1"] {
            assert_eq!(read_count(bad), None, "{bad}");
        }
        assert_eq!(read_stop_value("let:s"), Some(StopValue::Let("s".into())));
        assert_eq!(read_stop_value("0.4"), Some(StopValue::Literal("0.4".into())));
        assert_eq!(read_stop_value("let:s*2"), None);
    }
}
