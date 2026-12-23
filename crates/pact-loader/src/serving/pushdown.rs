//! **Pushdown and run-time route rules (docs/101 §7.4, §10 price 4; docs/102
//! §5.4 (9), (10), §6.8, §12 price 4; plan §4.6).**
//!
//! Owner: slice S6 (phases 5-6). A route carries a run-time rule with no
//! expression language: a fork's `width` and `warmup` are numbers or names;
//! a `let` names the answer of an operator pool (asked through the stage
//! contract); `stops-when` sets a request setting an engine lists to a
//! `let`'s answer or a literal; a join may stop waiting when the answer it
//! gathers says it is `decided`. Every arithmetic is in an operator pool or
//! an engine plugin. And a binding may serve one of an agent's loops as one
//! forked request (`served-as:`), only of a deployment that serves the
//! agent's model and forks where its route starts.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/an-expression-in-a-route-value` | a fork's `width` or `warmup`, a `let`'s name, or `stops-when`'s `setting` or `value` holds anything beyond a number or a name — an operator, a space, a bracket (`let:s*2`, `3+1`) |
//! | `serving/a-route-value-that-names-nothing` | a `let:<name>` that names no `let` of the fork (or, in `stops-when`, of any fork of the route); a `settings.<name>` the forked work's pools neither write nor list; a bare word in a count; a `warmup` written `let:` (a warm-up is counted before any `let` is asked) |
//! | `serving/a-width-that-waits-for-its-own-fork` | a fork whose `width` is `let:<w>` with `<w>` a `let` of the same fork, and whose `warmup` is anything but `0`: the width would wait for requests the fork has not started |
//! | `serving/a-let-that-is-not-an-operator` | a `let` naming a work run by a pool whose engine (with its plugins) does not take the stage contract, or a work the fork does not reach — neither on the way to the fork's step nor after it |
//! | `serving/a-stop-rule-no-engine-takes` | `stops-when` on a route with no fork, or naming a setting that no engine (or installed plugin) of a forked work's pool lists bound per request (`bound-at: request`) |
//! | `serving/a-decided-join-without-the-stage-contract` | a join `until: all-or-decided` whose work runs on a pool whose engine does not take the stage contract, so no answer can say it decided |
//! | `serving/a-served-loop-on-a-deployment-that-does-not-fork` | a binding's `served-as.deployment` that does not serve the agent's model (its row's `served-by`), or whose route does not fork at its start (the step out of `starts-at` writes no `together:`) |
//! | `serving/a-served-loop-that-calls-tools` | said by `pact_ir::pushdown::served_stage` (the IR builder, and `served_loop` over the workspace): a served stage that may call a tool |
//! | `serving/a-served-loop-whose-stage-does-not-fork` | said by `pact_ir::pushdown::served_stage`: a served stage without `forks: yes`, whose attempts each read the one before |
//!
//! Each rule skips what the schema or the route checker already refused: a
//! step whose ends name no work, a `let` whose work is no work.

use std::collections::{BTreeMap, BTreeSet};

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::Node;

use super::capability::{self, Key, Lookup};
use super::{Catalogue, Merged, span_of, text_of, words};

pub const EXPRESSION: &str = "serving/an-expression-in-a-route-value";
pub const NAMES_NOTHING: &str = "serving/a-route-value-that-names-nothing";
pub const WAITS_FOR_ITS_OWN_FORK: &str = "serving/a-width-that-waits-for-its-own-fork";
pub const NOT_AN_OPERATOR: &str = "serving/a-let-that-is-not-an-operator";
pub const STOP_NO_ENGINE_TAKES: &str = "serving/a-stop-rule-no-engine-takes";
pub const UNDECIDED_JOIN: &str = "serving/a-decided-join-without-the-stage-contract";
pub const DOES_NOT_FORK: &str = "serving/a-served-loop-on-a-deployment-that-does-not-fork";
pub const CALLS_TOOLS: &str = "serving/a-served-loop-that-calls-tools";
pub const STAGE_DOES_NOT_FORK: &str = "serving/a-served-loop-whose-stage-does-not-fork";

/// How a value names a `let`'s answer.
pub const LET_PREFIX: &str = "let:";
/// How a count names a setting.
pub const SETTING_PREFIX: &str = "settings.";
/// The `until:` word that waits for a `decided` answer.
pub const ALL_OR_DECIDED: &str = "all-or-decided";
/// The bind time a stop rule's setting must have.
pub const PER_REQUEST: &str = "request";

/// What one value of a run-time slot is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Slot {
    /// A whole number.
    Number(u64),
    /// `let:<name>`.
    Let(String),
    /// `settings.<name>`.
    Setting(String),
    /// One name, with no prefix.
    Word(String),
    /// Anything else: something with an operator, a space or a bracket in
    /// it. The walker computes nothing, so this is never admitted.
    Expression,
}

/// Whether `text` is one name: lowercase letters, digits, `-`, `_` and `.`,
/// starting with a letter or a digit.
pub fn is_a_name(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && text.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.'))
}

/// Read one slot's value. A literal number with a point (`0.4`) is a
/// [`Slot::Word`]: one name-like token, no operator.
pub fn slot(text: &str) -> Slot {
    let t = text.trim();
    if !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()) {
        return t.parse().map_or(Slot::Expression, Slot::Number);
    }
    if let Some(name) = t.strip_prefix(LET_PREFIX) {
        return if is_a_name(name) { Slot::Let(name.to_string()) } else { Slot::Expression };
    }
    if let Some(name) = t.strip_prefix(SETTING_PREFIX)
        && is_a_name(name)
    {
        return Slot::Setting(name.to_string());
    }
    if is_a_name(t) { Slot::Word(t.to_string()) } else { Slot::Expression }
}

/// One step of a route, with its place in `route.then`.
struct Step<'a> {
    index: usize,
    from: String,
    to: String,
    node: &'a Node,
}

fn steps(route: &Node) -> Vec<Step<'_>> {
    route
        .get("then")
        .and_then(Node::as_list)
        .unwrap_or_default()
        .iter()
        .enumerate()
        .filter_map(|(index, node)| {
            Some(Step {
                index,
                from: node.get("from").and_then(text_of)?,
                to: node.get("to").and_then(text_of)?,
                node,
            })
        })
        .collect()
}

/// The pools of `deployment` that run `work`, by name, sorted.
fn pools_running(deployment: &Node, work: &str) -> Vec<String> {
    let mut out: Vec<String> = deployment
        .get("pools")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
        .filter(|(_, p)| words(p.node.get("runs")).iter().any(|w| w == work))
        .map(|(name, _)| name.clone())
        .collect();
    out.sort();
    out
}

fn pool_key(deployment: &Node, pool: &str) -> Option<Key> {
    deployment.get("pools").and_then(|p| p.get(pool)).map(Key::of_pool)
}

/// Whether the pool's engine (or a plugin installed into it) takes the
/// stage contract. A pool whose engine has no record decides nothing and is
/// taken to.
fn takes_the_contract(cat: &Catalogue, deployment: &Node, pool: &str) -> bool {
    let Some(key) = pool_key(deployment, pool) else {
        return true;
    };
    cat.engine(&key.engine).is_none() || capability::found_under(cat, &key, super::resolved::protocols::STAGE_CONTRACT, "").is_some()
}

/// Every work from which `to` is reached over the steps (itself included).
fn before(steps: &[Step], to: &str) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut queue = vec![to.to_string()];
    while let Some(w) = queue.pop() {
        if seen.insert(w.clone()) {
            queue.extend(steps.iter().filter(|s| s.to == w).map(|s| s.from.clone()));
        }
    }
    seen
}

/// Every work reached from `from` over the steps (itself included).
fn after(steps: &[Step], from: &str) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut queue = vec![from.to_string()];
    while let Some(w) = queue.pop() {
        if seen.insert(w.clone()) {
            queue.extend(steps.iter().filter(|s| s.from == w).map(|s| s.to.clone()));
        }
    }
    seen
}

fn span(m: &Merged, path: &str) -> Span {
    span_of(&m.node, path).unwrap_or_else(|| m.node.span.clone())
}

fn quoted(names: &[String]) -> String {
    names.iter().map(|n| format!("'{n}'")).collect::<Vec<_>>().join(", ")
}

fn expression(at: Span, what: &str, written: &str) -> Diagnostic {
    Diagnostic::error(
        EXPRESSION,
        at,
        format!(
            "{what} is `{written}`, which is not a number or a name. A route holds no expression: \
             a slot is a whole number, a setting's name, or `let:<name>` — the name of an \
             operator pool's answer, passed on as it is, never computed with."
        ),
        "Write a number or one name there. Whatever works the value out belongs in an operator pool \
         (a work its engine lists), whose answer a `let:` names, or in an engine plugin.",
    )
}

/// Every rule of this file over a merged catalogue.
pub fn check(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    for m in merged {
        deployment(cat, m, diags);
    }
    served_loops(cat, merged, diags);
}

/// The lets each fork names, by the fork step's index.
type Lets = BTreeMap<usize, BTreeMap<String, String>>;

fn deployment(cat: &Catalogue, m: &Merged, diags: &mut Diagnostics) {
    let Some(route) = m.node.get("route") else {
        return;
    };
    let steps = steps(route);
    let mut lets: Lets = BTreeMap::new();
    for s in &steps {
        let Some(together) = s.node.get("together") else {
            continue;
        };
        let at = format!("route.then.{}.together", s.index);
        let named: BTreeMap<String, String> = together
            .get("let")
            .and_then(Node::as_map)
            .into_iter()
            .flatten()
            .filter_map(|(name, e)| Some((name.clone(), text_of(&e.node)?)))
            .collect();
        for (name, work) in &named {
            if !is_a_name(name) {
                diags.push(expression(span(m, &format!("{at}.let.{name}")), "The name of a `let`", name));
                continue;
            }
            let_rule(cat, m, &steps, s, name, work, &format!("{at}.let.{name}"), diags);
        }
        fork_counts(cat, m, s, together, &named, &at, diags);
        lets.insert(s.index, named);
    }
    for s in &steps {
        let until = s.node.get("waits-for").and_then(|w| w.get("until")).and_then(text_of);
        if until.as_deref() != Some(ALL_OR_DECIDED) {
            continue;
        }
        let pools = pools_running(&m.node, &s.to);
        let without: Vec<String> = pools.iter().filter(|p| !takes_the_contract(cat, &m.node, p)).cloned().collect();
        if !without.is_empty() {
            diags.push(Diagnostic::error(
                UNDECIDED_JOIN,
                span(m, &format!("route.then.{}.waits-for.until", s.index)),
                format!(
                    "This step waits for the requests started together `until: all-or-decided`, and \
                     '{}' runs on {}, whose engine does not take the stage contract, so no answer it \
                     gives can say it decided (`/pact/stage/decided`).",
                    s.to,
                    quoted(&without)
                ),
                "Run the work on a pool whose engine lists `stage-contract:` (an operator pool that answers \
                 `decided`), or wait `until: all`.",
            ));
        }
    }
    stop_rule(cat, m, route, &steps, &lets, diags);
}

#[allow(clippy::too_many_arguments)]
fn let_rule(cat: &Catalogue, m: &Merged, steps: &[Step], fork: &Step, name: &str, work: &str, path: &str, diags: &mut Diagnostics) {
    let pools = pools_running(&m.node, work);
    if pools.is_empty() {
        return; // no work of that name, or nothing runs it: refused elsewhere
    }
    let reached = before(steps, &fork.from).contains(work) || after(steps, &fork.to).contains(work);
    let without: Vec<String> = pools.iter().filter(|p| !takes_the_contract(cat, &m.node, p)).cloned().collect();
    if reached && without.is_empty() {
        return;
    }
    let why = if reached {
        format!(
            "runs on {}, whose engine does not take the stage contract, so the walker cannot ask it",
            quoted(&without)
        )
    } else {
        format!(
            "is not on the way to this step ('{}') nor after it ('{}'), so the fork never reaches it",
            fork.from, fork.to
        )
    };
    diags.push(Diagnostic::error(
        NOT_AN_OPERATOR,
        span(m, path),
        format!("`let: {{{name}: {work}}}` names the answer of '{work}', which {why}."),
        "Name a work of an operator pool — a pool whose engine lists the work kind and `stage-contract:` — \
         that the route reaches before this step (asked before the fork, `warmup: 0`) or after it \
         (asked once the warm-up has finished).",
    ));
}

fn fork_counts(cat: &Catalogue, m: &Merged, s: &Step, together: &Node, lets: &BTreeMap<String, String>, at: &str, diags: &mut Diagnostics) {
    let pools = pools_running(&m.node, &s.to);
    let width = together.get("width").and_then(text_of);
    let warmup = together.get("warmup").and_then(text_of);
    for (slot_name, written) in [("width", &width), ("warmup", &warmup)] {
        let Some(written) = written else { continue };
        let place = span(m, &format!("{at}.{slot_name}"));
        match slot(written) {
            Slot::Expression => diags.push(expression(place, &format!("This fork's `{slot_name}`"), written)),
            Slot::Number(_) => {}
            Slot::Let(name) if slot_name == "warmup" => diags.push(Diagnostic::error(
                NAMES_NOTHING,
                place,
                format!(
                    "This fork's `warmup` is `let:{name}`. A warm-up is counted before any `let` is \
                     asked, so it cannot be one's answer."
                ),
                "Write the warm-up as a whole number, or `settings.<name>` for a setting of the pool that \
                 runs the forked work.",
            )),
            Slot::Let(name) if !lets.contains_key(&name) => diags.push(Diagnostic::error(
                NAMES_NOTHING,
                place,
                format!(
                    "This fork's `{slot_name}` is `let:{name}`, and the fork names no `let` '{name}' ({}).",
                    if lets.is_empty() { "it names none".to_string() } else { format!("it names {}", quoted(&lets.keys().cloned().collect::<Vec<_>>())) }
                ),
                format!("Add `let: {{{name}: <work>}}` to this `together:`, naming the operator pool's work whose answer it is."),
            )),
            Slot::Let(_) => {}
            Slot::Setting(name) => {
                let known = pools.iter().any(|p| {
                    let written = m.node.get("pools").and_then(|n| n.get(p)).and_then(|n| n.get("settings")).and_then(|n| n.get(&name)).is_some();
                    written
                        || pool_key(&m.node, p).is_some_and(|k| !matches!(capability::lookup_under(cat, &k, "settings", &name), Lookup::NotListed))
                });
                if !known {
                    diags.push(Diagnostic::error(
                        NAMES_NOTHING,
                        place,
                        format!(
                            "This fork's `{slot_name}` is `settings.{name}`, and no pool running '{}' ({}) writes that setting or has an engine that lists it.",
                            s.to,
                            quoted(&pools)
                        ),
                        format!("Write `settings: {{{name}: <count>}}` on the pool that runs '{}', or write the count itself.", s.to),
                    ));
                }
            }
            Slot::Word(w) => diags.push(Diagnostic::error(
                NAMES_NOTHING,
                place,
                format!("This fork's `{slot_name}` is `{w}`, which is no number, no `settings.<name>` and no `let:<name>`."),
                "Write a whole number, `settings.<name>` for a setting of the forked pool, or `let:<name>` for a `let` of this fork.",
            )),
        }
    }
    // A width the fork's own warm-up must finish before it is known.
    if let Some(Slot::Let(w)) = width.as_deref().map(slot)
        && lets.contains_key(&w)
        && warmup.as_deref().is_some_and(|x| slot(x) != Slot::Number(0))
    {
        diags.push(Diagnostic::error(
            WAITS_FOR_ITS_OWN_FORK,
            span(m, &format!("{at}.width")),
            format!(
                "This fork starts `let:{w}` requests, and `{w}` is asked only once {} of them have \
                 finished (`warmup`), so the number of requests to start waits for requests the fork \
                 has not started.",
                warmup.as_deref().unwrap_or_default()
            ),
            format!(
                "Write `warmup: \"0\"` so '{}' is asked before the fork starts, or give the fork a width \
                 of its own and use `{w}` elsewhere (a `stops-when` value).",
                lets.get(&w).cloned().unwrap_or_default()
            ),
        ));
    }
}

fn stop_rule(cat: &Catalogue, m: &Merged, route: &Node, steps: &[Step], lets: &Lets, diags: &mut Diagnostics) {
    let Some(rule) = route.get("stops-when") else {
        return;
    };
    let (Some(setting), Some(value)) = (rule.get("setting").and_then(text_of), rule.get("value").and_then(text_of)) else {
        return; // the schema's
    };
    let mut bad = false;
    if !is_a_name(&setting) {
        diags.push(expression(span(m, "route.stops-when.setting"), "The setting `stops-when` sets", &setting));
        bad = true;
    }
    let value_slot = slot(&value);
    let literal_with_operator = !value.starts_with(LET_PREFIX)
        && !value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if value_slot == Slot::Expression && (value.starts_with(LET_PREFIX) || literal_with_operator) {
        diags.push(expression(span(m, "route.stops-when.value"), "The value `stops-when` sets", &value));
        bad = true;
    }
    if bad {
        return;
    }
    // The forks whose requests the setting is set on: the one whose `let`
    // the value names, or every fork for a literal.
    let forks: Vec<&Step> = match &value_slot {
        Slot::Let(name) => {
            let owners: Vec<&Step> = steps.iter().filter(|s| lets.get(&s.index).is_some_and(|l| l.contains_key(name))).collect();
            if owners.is_empty() {
                let all: BTreeSet<String> = lets.values().flat_map(|l| l.keys().cloned()).collect();
                diags.push(Diagnostic::error(
                    NAMES_NOTHING,
                    span(m, "route.stops-when.value"),
                    format!(
                        "`stops-when` sets '{setting}' to `let:{name}`, and no fork of this route names a `let` '{name}' ({}).",
                        if all.is_empty() { "none names any".to_string() } else { format!("they name {}", quoted(&all.into_iter().collect::<Vec<_>>())) }
                    ),
                    format!("Add `let: {{{name}: <work>}}` to the `together:` of the fork whose requests it stops."),
                ));
                return;
            }
            owners
        }
        _ => steps.iter().filter(|s| s.node.get("together").is_some()).collect(),
    };
    if forks.is_empty() {
        diags.push(Diagnostic::error(
            STOP_NO_ENGINE_TAKES,
            span(m, "route.stops-when"),
            format!("`stops-when` sets '{setting}' on the requests a fork starts, and this route starts nothing together (`together:`)."),
            "Take `stops-when` off, or add `together:` to the step that starts the requests it stops.",
        ));
        return;
    }
    let pools: BTreeSet<String> = forks.iter().flat_map(|f| pools_running(&m.node, &f.to)).collect();
    let mut seen: Vec<String> = Vec::new();
    let takes = pools.iter().any(|p| {
        let Some(key) = pool_key(&m.node, p) else {
            return true;
        };
        if cat.engine(&key.engine).is_none() {
            return true; // no record: nothing can be decided
        }
        match capability::found_under(cat, &key, "settings", &setting) {
            Some(f) => {
                let bound = f.token.node.get("bound-at").and_then(text_of);
                if bound.as_deref() == Some(PER_REQUEST) {
                    true
                } else {
                    seen.push(format!("'{}' lists it bound at `{}`", key.engine, bound.unwrap_or_else(|| "start".to_string())));
                    false
                }
            }
            None => {
                seen.push(format!("'{}' does not list it", key.engine));
                false
            }
        }
    });
    if !takes {
        seen.sort();
        seen.dedup();
        diags.push(Diagnostic::error(
            STOP_NO_ENGINE_TAKES,
            span(m, "route.stops-when.setting"),
            format!(
                "`stops-when` sets '{setting}' on each request the fork starts, on {}, and {}: a stop rule \
                 sets a request setting, which an engine (or a plugin installed into it) must list bound \
                 per request (`bound-at: request`).",
                quoted(&pools.into_iter().collect::<Vec<_>>()),
                seen.join("; ")
            ),
            format!(
                "Install a plugin that lists `settings: {{{setting}: {{bound-at: request, …}}}}` for the engine, \
                 or name a setting its record lists bound per request."
            ),
        ));
    }
}

/// `serving/a-served-loop-on-a-deployment-that-does-not-fork`, over every
/// binding's `served-as:` lines.
fn served_loops(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    let mut bindings: Vec<(&String, &Node)> = cat.bindings().into_iter().flatten().map(|(n, e)| (n, &e.node)).collect();
    bindings.sort_by(|a, b| a.0.cmp(b.0));
    for (_, binding) in bindings {
        for line in binding.get("binds").and_then(Node::as_list).unwrap_or_default() {
            let Some(served) = line.get("served-as") else {
                continue;
            };
            let (Some(agent), Some(model), Some(deployment)) = (
                line.get("agent").and_then(text_of),
                line.get("model").and_then(text_of),
                served.get("deployment").and_then(text_of),
            ) else {
                continue;
            };
            let Some(m) = merged.iter().find(|m| !m.is_fixture && m.name == deployment) else {
                continue; // `names: deployments` refuses it
            };
            let at = served
                .as_map()
                .and_then(|map| map.get("deployment"))
                .map_or_else(|| served.span.clone(), |e| e.node.span.clone());
            let serves = super::bindings::served_by(cat, &deployment).contains(&model);
            let route = m.node.get("route");
            let start = route.and_then(|r| r.get("starts-at")).and_then(text_of);
            let forks_at_start = route.is_some_and(|r| {
                steps(r)
                    .iter()
                    .any(|s| Some(&s.from) == start.as_ref() && s.node.get("together").is_some())
            });
            if serves && forks_at_start {
                continue;
            }
            let why = if serves {
                format!(
                    "its route does not fork where it starts: no step out of '{}' writes `together:`",
                    start.unwrap_or_default()
                )
            } else {
                format!("it does not serve '{model}': the row of '{model}' names no `served-by` line for '{deployment}'")
            };
            diags.push(Diagnostic::error(
                DOES_NOT_FORK,
                at,
                format!(
                    "'{agent}' is bound with a loop served as one request of '{deployment}', and {why}. A \
                     served loop is the agent's model answering several times at once, started together \
                     where the deployment's route starts."
                ),
                format!(
                    "Name a deployment that serves '{model}' and whose first step forks (`together:` on the \
                     step out of `starts-at`) — one using served-vote@1 — or take `served-as:` off so the \
                     agent runs its loop itself."
                ),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: reading `let:` followed by anything as a `let`
    /// fails the `let:s*2` line; admitting spaces in a name fails `3 + 1`.
    #[test]
    fn a_slot_is_a_number_or_a_name_never_an_expression() {
        assert_eq!(slot("3"), Slot::Number(3));
        assert_eq!(slot("let:w"), Slot::Let("w".into()));
        assert_eq!(slot("settings.fork.width"), Slot::Setting("fork.width".into()));
        assert_eq!(slot("wide"), Slot::Word("wide".into()));
        assert_eq!(slot("0.4"), Slot::Word("0.4".into()));
        for bad in ["let:s*2", "3 + 1", "3+1", "let:", "(3)", "let:w/2", "max(3,w)"] {
            assert_eq!(slot(bad), Slot::Expression, "{bad}");
        }
    }
}
