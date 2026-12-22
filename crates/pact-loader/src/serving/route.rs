//! **The route** of the serving extension (docs/101, docs/102).
//!
//! The route graph: reachability, cycles and their bounds, forks and joins,
//! what happens when the picker is down, and what a change does to a session
//! that sticks to its member (docs/101 §4.6, docs/102 §5.4, §6.2, §6.8).
//!
//! | Rule | Research rule | Fires when |
//! |---|---|---|
//! | `serving/work-nothing-reaches` | 1 | a work no step of `route.then` reaches from `starts-at` or `also-starts-at`, and that is not run only by pools a scorer is answered by (`route.chooses-by[].by-pool`) |
//! | `serving/work-that-never-reaches-the-answer` | — | a work the route reaches from which no step leads to `answers-from`: what it does never reaches the caller; a work run only by pools a scorer is answered by answers the chooser, not the caller, and is not held to it |
//! | `serving/a-route-that-can-go-round-forever` | 8 | a circle of `route.then` steps with no `turns-at-most` on the route and no `rounds:` entry on any work in it; or a `rounds:` bound that is neither a whole number nor a setting the pool writes, a package leaves to be filled in, or a decision sets |
//! | `serving/a-fork-that-never-joins` | 14 | a work started together with others (a step with `together:`) from which no path reaches a step that waits for them (`waits-for:`) |
//! | `serving/a-join-with-nothing-forked` | 14 | a step that waits for requests started together, leaving a work no `together:` step started |
//! | `serving/a-fallback-the-route-cannot-survive` | docs/102 §6.2 | `when-the-picker-is-down: any-member` on a route whose works run on more than one pool; or a hand-off that says `on-failure: recompute` to a pool that cannot run the work that produced it, or cannot hold it: the weights of the producer's model (or of the part it runs), added to what the receiving pool already holds, are more than one member of it has (docs/102 §17.10) |
//! | `serving/prompt-billed-twice` | — | one request bills its prompt more than once: from one of the works a request may start at, more than one step it can reach says `bills: prompt` or `all` ([`billed_from`]) |
//! | `serving/a-drain-shorter-than-a-session` | docs/102 §6.2 | on a route that `sticks-by: session`, a change whose `drain-within` is shorter than the load's `session-seconds` p95, and which does not say `in-flight: abort` |
//!
//! **Fork and join (research rule 14).** docs/101 §4.6 reads the research's
//! fork–join rules as the ones `workflows.rs` holds for a workflow's
//! `together`. There are none to call or to mirror: a workflow's `together` is
//! a block whose `steps:` all start at once and all finish inside it, so a
//! branch that never comes back cannot be written there, and no shipped rule
//! names one. A route's fork and join are two separate steps (`together:` on
//! one, `waits-for:` on another), so the branch between them can miss the join.
//! The two rules above are new, named in the `serving/` family beside the rest
//! of this module, and written in the shape of `reachability.rs`'s
//! `loader/stage-nothing-reaches`: a walk from where things start, and a
//! sentence naming what it did not reach.
//!
//! **Loops the walker does not walk.** A loop inside one pool at a cadence
//! finer than `request` (a draft and its check) is the engine's own and is
//! never walked by the route walker (docs/102 §4.2). It still needs a bound,
//! so the circle rule above does not ask which loops are walked.
//!
//! Each rule skips what the schema already refused: a step whose ends name no
//! work, a route with no `starts-at` that names one.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::Node;

use super::capability::{self, Lookup};
use super::{Basis, Catalogue, Merged, at, decide_on, span_of, text_of, words};
use crate::hardware::{self, Term, Verdict};

const RECOMPUTE: &str = "serving/a-fallback-the-route-cannot-survive";

/// Every rule of this module, over one merged catalogue.
pub fn check(cat: &Catalogue, resolved: &[Merged], diags: &mut Diagnostics) {
    for deployment in resolved {
        let Some(graph) = Graph::of(&deployment.node) else {
            continue;
        };
        unreached(deployment, &graph, diags);
        dead_ends(deployment, &graph, diags);
        round_forever(cat, deployment, &graph, diags);
        forks_and_joins(&graph, diags);
        picker_fallback(deployment, &graph, diags);
        recompute(cat, deployment, &graph, diags);
        drain(deployment, diags);
        billed_once(deployment, &graph, diags);
    }
}

/// The rule a prompt paid for more than once is refused under.
pub const PROMPT_BILLED_TWICE: &str = "serving/prompt-billed-twice";

/// For each work a request may start at (`starts`), the places in `steps`
/// (`(from, to, bills)`) of the steps it can reach that bill `quantity`
/// (`prompt` or `completion`; `all` bills both). A request starts at one of
/// them, so steps on the ways in from two of them bill two requests, not one
/// twice. The checker and the route walker both count through here.
pub fn billed_from(steps: &[(&str, &str, Option<&str>)], starts: &[String], quantity: &str) -> Vec<(String, Vec<usize>)> {
    starts
        .iter()
        .map(|start| {
            let mut seen: BTreeSet<&str> = BTreeSet::new();
            let mut queue: Vec<&str> = vec![start];
            while let Some(w) = queue.pop() {
                if seen.insert(w) {
                    queue.extend(steps.iter().filter(|(from, _, _)| *from == w).map(|(_, to, _)| *to));
                }
            }
            let billed = steps
                .iter()
                .enumerate()
                .filter(|(_, (from, _, bills))| seen.contains(from) && bills.is_some_and(|b| b == quantity || b == "all"))
                .map(|(i, _)| i)
                .collect();
            (start.clone(), billed)
        })
        .collect()
}

fn billed_once(deployment: &Merged, graph: &Graph, diags: &mut Diagnostics) {
    let bills: Vec<Option<String>> = graph.steps.iter().map(|s| s.node.get("bills").and_then(text_of)).collect();
    let steps: Vec<(&str, &str, Option<&str>)> =
        graph.steps.iter().zip(&bills).map(|(s, b)| (s.from.as_str(), s.to.as_str(), b.as_deref())).collect();
    for (start, billed) in billed_from(&steps, &graph.starts, "prompt") {
        if billed.len() < 2 {
            continue;
        }
        let named: Vec<String> = billed.iter().map(|i| format!("'{}' to '{}'", steps[*i].0, steps[*i].1)).collect();
        let last = billed[billed.len() - 1];
        let span = span_of(graph.steps[last].node, "bills").unwrap_or_else(|| graph.spans[last].clone());
        diags.push(Diagnostic::error(
            PROMPT_BILLED_TWICE,
            span,
            format!(
                "A request to '{}' that starts at '{start}' has its prompt billed {} times: by the steps {}. A caller pays for one prompt once.",
                deployment.name,
                billed.len(),
                named.join(", ")
            ),
            "Write `bills: prompt` (or `all`) on the one step that reads the prompt, and `bills: completion` or `none` on the others.",
        ));
        return;
    }
}

// ─────────────────────────────────────────────────────────── the graph

/// One step of `route.then`, both of whose ends name a work.
pub(crate) struct Step<'a> {
    pub from: String,
    pub to: String,
    pub node: &'a Node,
}

impl Step<'_> {
    /// What the step sends back towards the caller, as written (`returns:`).
    pub fn returns(&self) -> Option<String> {
        self.node.get("returns").and_then(text_of)
    }
}

/// A deployment's route, read as a graph over its works.
pub(crate) struct Graph<'a> {
    /// The works the deployment lists under `work:`.
    pub works: BTreeSet<String>,
    /// `starts-at` and `also-starts-at`, those that name a work. Empty when
    /// `starts-at` names none (the schema's refusal).
    pub starts: Vec<String>,
    pub steps: Vec<Step<'a>>,
    /// Where each step was written, by its place in `steps`.
    pub spans: Vec<Span>,
    /// The route itself.
    pub route: &'a Node,
}

impl<'a> Graph<'a> {
    /// The route of `deployment`, or `None` where it has no `route:` or no
    /// `work:` to route over.
    pub fn of(deployment: &'a Node) -> Option<Graph<'a>> {
        let route = deployment.get("route")?;
        let works: BTreeSet<String> = deployment.get("work")?.as_map()?.keys().cloned().collect();
        let mut starts = Vec::new();
        if let Some(first) = route.get("starts-at").and_then(text_of)
            && works.contains(&first)
        {
            starts.push(first);
            for also in words(route.get("also-starts-at")) {
                if works.contains(&also) && !starts.contains(&also) {
                    starts.push(also);
                }
            }
        }
        let mut steps = Vec::new();
        let mut spans = Vec::new();
        for item in route.get("then").and_then(Node::as_list).unwrap_or_default() {
            let end = |k: &str| item.get(k).and_then(text_of).filter(|w| works.contains(w));
            if let (Some(from), Some(to)) = (end("from"), end("to")) {
                spans.push(item.span.clone());
                steps.push(Step { from, to, node: item });
            }
        }
        Some(Graph {
            works,
            starts,
            steps,
            spans,
            route,
        })
    }

    /// The works a request can get to, or `None` when the route has no start
    /// that names a work (nothing can be said about what it reaches).
    pub fn reachable(&self) -> Option<BTreeSet<String>> {
        if self.starts.is_empty() {
            return None;
        }
        Some(self.walk(self.starts.iter().cloned(), |_| true))
    }

    /// Every work reached from `from` over the steps `follow` lets through.
    fn walk(
        &self,
        from: impl IntoIterator<Item = String>,
        follow: impl Fn(&Step) -> bool,
    ) -> BTreeSet<String> {
        let mut seen = BTreeSet::new();
        let mut queue: VecDeque<String> = from.into_iter().collect();
        while let Some(w) = queue.pop_front() {
            if !seen.insert(w.clone()) {
                continue;
            }
            for s in self.steps.iter().filter(|s| s.from == w && follow(s)) {
                queue.push_back(s.to.clone());
            }
        }
        seen
    }

    /// The works every pool running which answers a scorer of the route
    /// (`chooses-by[].by-pool`): the gateway asks that operator pool when it
    /// chooses a member for a request (docs/102 §6.8, Q1 closed), so its work
    /// is reached by the chooser, and its answer goes to the chooser.
    pub fn chosen_by(&self, deployment: &Node) -> BTreeSet<String> {
        let by: BTreeSet<String> = self
            .route
            .get("chooses-by")
            .and_then(Node::as_list)
            .unwrap_or_default()
            .iter()
            .filter_map(|c| c.get("by-pool").and_then(text_of))
            .collect();
        self.works
            .iter()
            .filter(|w| {
                let pools = pools_running(deployment, w);
                !pools.is_empty() && pools.iter().all(|p| by.contains(p))
            })
            .cloned()
            .collect()
    }

    /// The steps that leave `work`.
    pub fn out_of<'s>(&'s self, work: &'s str) -> impl Iterator<Item = &'s Step<'a>> + 's {
        self.steps.iter().filter(move |s| s.from == work)
    }
}

/// The pools of `deployment` that run `work`, by name.
pub(crate) fn pools_running(deployment: &Node, work: &str) -> Vec<String> {
    deployment
        .get("pools")
        .and_then(Node::as_map)
        .map(|pools| {
            pools
                .iter()
                .filter(|(_, p)| words(p.node.get("runs")).iter().any(|w| w == work))
                .map(|(name, _)| name.clone())
                .collect()
        })
        .unwrap_or_default()
}

fn quoted(names: &[String]) -> String {
    let q: Vec<String> = names.iter().map(|n| format!("'{n}'")).collect();
    match q.len() {
        0 => String::new(),
        1 => q[0].clone(),
        _ => format!("{} and {}", q[..q.len() - 1].join(", "), q[q.len() - 1]),
    }
}

fn span_or(node: &Node, path: &str, fallback: &Node) -> Span {
    span_of(node, path).unwrap_or_else(|| fallback.span.clone())
}

// ─────────────────────────────────────────────────────────── work nothing reaches

/// `serving/work-nothing-reaches` (research rule 1).
fn unreached(deployment: &Merged, graph: &Graph, diags: &mut Diagnostics) {
    let Some(reached) = graph.reachable() else {
        return;
    };
    let chosen = graph.chosen_by(&deployment.node);
    for work in graph.works.iter().filter(|w| !reached.contains(*w) && !chosen.contains(*w)) {
        diags.push(Diagnostic::error(
            "serving/work-nothing-reaches",
            span_or(&deployment.node, &format!("work.{work}"), &deployment.node),
            format!(
                "'{work}' is work this deployment lists, and no step of its route reaches it \
                 from where a request starts ({}), so it is never done.",
                quoted(&graph.starts)
            ),
            format!(
                "Add a step `- {{from: {}, to: {work}}}` under `route.then`, name it under \
                 `route.also-starts-at`, or delete '{work}'.",
                graph.starts[0]
            ),
        ));
    }
}

/// `serving/work-that-never-reaches-the-answer`: every work a request gets
/// to leads on, by some step, to the work that answers. One that does not is
/// a dead end: what it does is never part of the answer.
fn dead_ends(deployment: &Merged, graph: &Graph, diags: &mut Diagnostics) {
    let Some(reached) = graph.reachable() else {
        return;
    };
    let Some(answers) = graph
        .route
        .get("answers-from")
        .and_then(text_of)
        .filter(|w| graph.works.contains(w))
    else {
        return;
    };
    let chosen = graph.chosen_by(&deployment.node);
    for work in reached.iter().filter(|w| **w != answers && !chosen.contains(*w)) {
        if graph.walk([work.clone()], |_| true).contains(&answers) {
            continue;
        }
        diags.push(Diagnostic::error(
            "serving/work-that-never-reaches-the-answer",
            span_or(&deployment.node, &format!("work.{work}"), &deployment.node),
            format!(
                "A request reaches '{work}', and no step of the route leads from '{work}' to \
                 '{answers}', the work that answers: what '{work}' does is never part of the \
                 answer."
            ),
            format!(
                "Add a step that leads on from it — `- {{from: {work}, to: {answers}}}` under \
                 `route.then` — or take the step that leads to '{work}' out."
            ),
        ));
    }
}

// ─────────────────────────────────────────────────────────── circles

/// `serving/a-route-that-can-go-round-forever` (research rule 8).
///
/// `turns-at-most` bounds every circle of the route. A `rounds:` entry bounds
/// every circle that passes through its work. What is left is a circle among
/// the works no `rounds:` entry names; each such circle is refused once, where
/// its first step is written.
fn round_forever(cat: &Catalogue, deployment: &Merged, graph: &Graph, diags: &mut Diagnostics) {
    let rounds: Vec<&Node> = graph
        .route
        .get("rounds")
        .and_then(Node::as_list)
        .map(|l| l.iter().collect())
        .unwrap_or_default();
    for (i, round) in rounds.iter().enumerate() {
        round_bound(cat, deployment, i, round, diags);
    }
    if graph.route.get("turns-at-most").is_some() {
        return;
    }
    let bounded: BTreeSet<String> = rounds.iter().filter_map(|r| r.get("work").and_then(text_of)).collect();
    let free = |s: &Step| !bounded.contains(&s.from) && !bounded.contains(&s.to);
    let mut told: BTreeSet<String> = BTreeSet::new();
    for work in graph.works.iter().filter(|w| !bounded.contains(*w)) {
        if told.contains(work) {
            continue;
        }
        let from_here = graph.walk(graph.steps.iter().filter(|s| &s.from == work && free(s)).map(|s| s.to.clone()), free);
        if !from_here.contains(work) {
            continue;
        }
        // Everything on a circle through `work`: reached from it and reaching it.
        let circle: Vec<String> = from_here
            .iter()
            .filter(|w| graph.walk([(*w).clone()], free).contains(work))
            .cloned()
            .collect();
        told.extend(circle.iter().cloned());
        let Some(first) = graph
            .steps
            .iter()
            .position(|s| free(s) && circle.contains(&s.from) && circle.contains(&s.to))
        else {
            continue;
        };
        let elsewhere = if bounded.is_empty() {
            String::new()
        } else {
            let b: Vec<String> = bounded.iter().cloned().collect();
            format!(" The `rounds:` on {} do not bound it, because it never passes through them.", quoted(&b))
        };
        diags.push(Diagnostic::error(
            "serving/a-route-that-can-go-round-forever",
            graph.spans[first].clone(),
            format!(
                "A request can go round {} for ever: nothing bounds how many times it goes \
                 round this circle of steps.{elsewhere}",
                quoted(&circle)
            ),
            format!(
                "Add `rounds: [{{work: {}, at-most: 4}}]` under `route` for one work on the \
                 circle, or `turns-at-most: 4` to bound every circle of the route.",
                circle[0]
            ),
        ));
    }
}

/// A `rounds:` entry's `at-most`: a whole number of at least one, or
/// `settings.<name>` naming a setting a pool that runs the work writes, a
/// package the deployment uses leaves to be filled in, or a decision sets.
fn round_bound(cat: &Catalogue, deployment: &Merged, i: usize, round: &Node, diags: &mut Diagnostics) {
    let (Some(work), Some(bound)) = (
        round.get("work").and_then(text_of),
        round.get("at-most").and_then(text_of),
    ) else {
        return; // both are required: the schema's refusal
    };
    let span = span_or(&deployment.node, &format!("route.rounds.{i}.at-most"), round);
    if let Ok(n) = bound.parse::<i64>() {
        if n < 1 {
            diags.push(Diagnostic::error(
                "serving/a-route-that-can-go-round-forever",
                span,
                format!("'{work}' may repeat at most {n} times, and a work on the route is done at least once."),
                format!("Write `at-most: 1` or more for '{work}', or take its `rounds:` line out."),
            ));
        }
        return;
    }
    let Some(setting) = bound.strip_prefix("settings.").filter(|s| !s.is_empty()) else {
        diags.push(Diagnostic::error(
            "serving/a-route-that-can-go-round-forever",
            span,
            format!(
                "'{bound}' is neither a number nor a setting, so nothing says how many times \
                 '{work}' may repeat."
            ),
            format!(
                "Write a whole number — `at-most: 4` — or a setting the pool that runs '{work}' \
                 writes, as `at-most: settings.<name>`."
            ),
        ));
        return;
    };
    let node = &deployment.node;
    let pools: Vec<String> = node
        .get("pools")
        .and_then(Node::as_map)
        .map(|pools| {
            pools
                .iter()
                .filter(|(_, p)| {
                    words(p.node.get("runs"))
                        .iter()
                        .chain(words(p.node.get("can-run")).iter())
                        .any(|w| *w == work)
                })
                .map(|(name, _)| name.clone())
                .collect()
        })
        .unwrap_or_default();
    let filled_in = package_fill_ins(cat, node);
    let decided = node.get("decided").and_then(Node::as_map);
    let holds = pools.iter().any(|p| {
        let path = format!("pools.{p}.settings.{setting}");
        at(node, &path).is_some()
            || filled_in.contains(&path)
            || decided.is_some_and(|d| d.contains_key(path.as_str()))
    });
    if !holds {
        let pool = pools.first().map_or("<pool>", String::as_str);
        diags.push(Diagnostic::error(
            "serving/a-route-that-can-go-round-forever",
            span,
            format!(
                "'{work}' may repeat as many times as the setting '{setting}' says, and no pool \
                 that runs '{work}' writes it, no package leaves it to be filled in and no \
                 decision sets it, so nothing bounds the rounds."
            ),
            format!(
                "Write it under the pool — `pools.{pool}.settings: {{{setting}: \"4\"}}` — or \
                 write a whole number here: `at-most: 4`."
            ),
        ));
    }
}

/// Every `fill-in` path of every package `deployment` uses, with each role
/// replaced by the pools (or work) it is bound to.
fn package_fill_ins(cat: &Catalogue, deployment: &Node) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for pin in deployment.get("uses").and_then(Node::as_list).unwrap_or_default() {
        let (Some(name), Some(version)) = (
            pin.get("package").and_then(text_of),
            pin.get("version").and_then(text_of),
        ) else {
            continue;
        };
        let Some(package) = cat.packages(&name, &version) else {
            continue;
        };
        let roles: BTreeMap<String, Vec<String>> = pin
            .get("roles")
            .and_then(Node::as_map)
            .map(|m| m.iter().map(|(k, e)| (k.clone(), words(Some(&e.node)))).collect())
            .unwrap_or_default();
        for fill in package.get("fill-in").and_then(Node::as_list).unwrap_or_default() {
            let Some(path) = fill.get("path").and_then(text_of) else {
                continue;
            };
            let mut paths = vec![String::new()];
            for segment in path.split('.') {
                let names = roles.get(segment).cloned().unwrap_or_else(|| vec![segment.to_string()]);
                paths = paths
                    .iter()
                    .flat_map(|p| {
                        names.iter().map(move |n| {
                            if p.is_empty() { n.clone() } else { format!("{p}.{n}") }
                        })
                    })
                    .collect();
            }
            out.extend(paths);
        }
    }
    out
}

// ─────────────────────────────────────────────────────────── forks and joins

/// `serving/a-fork-that-never-joins` and `serving/a-join-with-nothing-forked`
/// (research rule 14).
///
/// What a `together:` step starts is every work reached from its `to` without
/// passing a step that `waits-for:` them. Each of those must reach such a step;
/// and each step that waits must leave a work some `together:` step started.
fn forks_and_joins(graph: &Graph, diags: &mut Diagnostics) {
    let is_fork = |s: &Step| s.node.get("together").is_some();
    let is_join = |s: &Step| s.node.get("waits-for").is_some();
    let joins_from: BTreeSet<&str> = graph.steps.iter().filter(|s| is_join(s)).map(|s| s.from.as_str()).collect();
    let mut started: BTreeSet<String> = BTreeSet::new();
    for (i, fork) in graph.steps.iter().enumerate() {
        if !is_fork(fork) || is_join(fork) {
            continue; // a step that both starts and waits joins where it forks
        }
        let members = graph.walk([fork.to.clone()], |s| !is_join(s));
        started.extend(members.iter().cloned());
        let lost: Vec<String> = members
            .iter()
            .filter(|m| {
                !graph
                    .walk([(*m).clone()], |s| !is_join(s) && members.contains(&s.to))
                    .iter()
                    .any(|w| joins_from.contains(w.as_str()))
            })
            .cloned()
            .collect();
        if lost.is_empty() {
            continue;
        }
        diags.push(Diagnostic::error(
            "serving/a-fork-that-never-joins",
            graph.spans[i].clone(),
            format!(
                "This step starts '{}' several times at once, and {} never {} a step that \
                 waits for them (`waits-for:`), so nothing gathers {} answer.",
                fork.to,
                quoted(&lost),
                if lost.len() == 1 { "reaches" } else { "reach" },
                if lost.len() == 1 { "its" } else { "their" }
            ),
            format!(
                "Add a step from {} that waits for them — `- {{from: {}, to: <work>, waits-for: \
                 {{until: all}}}}` — or take `together:` off this step.",
                quoted(&lost),
                lost[0]
            ),
        ));
    }
    for (i, join) in graph.steps.iter().enumerate() {
        if !is_join(join) || is_fork(join) || started.contains(&join.from) {
            continue;
        }
        diags.push(Diagnostic::error(
            "serving/a-join-with-nothing-forked",
            graph.spans[i].clone(),
            format!(
                "This step waits for requests started together, and no step that starts them \
                 (`together:`) leads to '{}', so there is nothing to wait for.",
                join.from
            ),
            "Add `together: {width: 3}` to the step that starts the requests this one waits \
             for, or take `waits-for:` off this step."
                .to_string(),
        ));
    }
}

// ─────────────────────────────────────────────────────────── fallbacks

/// `serving/a-fallback-the-route-cannot-survive`, the picker half
/// (docs/102 §6.8): on a route whose works run on more than one pool, a member
/// picked at random cannot do every step, so `any-member` loses the request
/// part-way. `refuse`, `queue` and `aggregated-members-only` (members whose
/// pool runs every step) never send it where it cannot go.
fn picker_fallback(deployment: &Merged, graph: &Graph, diags: &mut Diagnostics) {
    let Some(word) = graph.route.get("when-the-picker-is-down").and_then(text_of) else {
        return;
    };
    match word.as_str() {
        "any-member" => {}
        "refuse" | "aggregated-members-only" | "queue" => return,
        _ => return, // not one of the four: the schema's refusal
    }
    let works = graph.reachable().unwrap_or_else(|| graph.works.clone());
    let pools: BTreeSet<String> = works
        .iter()
        .flat_map(|w| pools_running(&deployment.node, w))
        .collect();
    if pools.len() < 2 {
        return;
    }
    let pools: Vec<String> = pools.into_iter().collect();
    diags.push(Diagnostic::error(
        "serving/a-fallback-the-route-cannot-survive",
        span_or(&deployment.node, "route.when-the-picker-is-down", graph.route),
        format!(
            "When the picker is down, `any-member` sends a request to any member at all, and \
             this route's work runs on {} pools ({}): a member of one cannot do the others' \
             work, so the request is lost part-way.",
            pools.len(),
            quoted(&pools)
        ),
        "Write `when-the-picker-is-down: refuse`, `queue`, or `aggregated-members-only` \
         (only members whose pool runs every step)."
            .to_string(),
    ));
}

/// `serving/a-fallback-the-route-cannot-survive`, the hand-off half: a
/// hand-off between two pools that says `on-failure: recompute` has the
/// receiving pool do the producer's work again, so that pool must be able to
/// run it ([`can_run`]) and to hold it ([`can_hold`]).
fn recompute(cat: &Catalogue, deployment: &Merged, graph: &Graph, diags: &mut Diagnostics) {
    let node = &deployment.node;
    let (Some(hand_offs), Some(pools)) = (
        node.get("hand-offs").and_then(Node::as_map),
        node.get("pools").and_then(Node::as_map),
    ) else {
        return;
    };
    for (name, hand_off) in hand_offs {
        match hand_off.node.get("on-failure").and_then(text_of).as_deref() {
            Some("recompute") => {}
            Some("fail") | None | Some(_) => continue,
        }
        let end = |k: &str| hand_off.node.get(k).and_then(text_of).filter(|p| pools.contains_key(p));
        let (Some(from), Some(to)) = (end("from"), end("to")) else {
            continue; // from or to kept state: nothing a pool recomputes
        };
        let runs = |p: &str| words(pools.get(p).and_then(|e| e.node.get("runs")));
        let (from_runs, to_runs) = (runs(&from), runs(&to));
        let mut produced: Vec<String> = graph
            .steps
            .iter()
            .filter(|s| from_runs.contains(&s.from) && to_runs.contains(&s.to))
            .map(|s| s.from.clone())
            .collect();
        if produced.is_empty() {
            produced = from_runs;
        }
        produced.sort();
        produced.dedup();
        let can = words(pools.get(&to).and_then(|e| e.node.get("can-run")));
        let missing: Vec<String> = produced
            .iter()
            .filter(|w| !can.contains(w))
            .cloned()
            .collect();
        if missing.is_empty() {
            let hand_off = Recompute {
                name,
                node: &hand_off.node,
                from: &from,
                to: &to,
            };
            can_hold(cat, deployment, &hand_off, &produced, diags);
            continue;
        }
        diags.push(Diagnostic::error(
            RECOMPUTE,
            span_or(node, &format!("hand-offs.{name}.on-failure"), &hand_off.node),
            format!(
                "If '{name}' does not arrive, `on-failure: recompute` has '{to}' do the work again, \
                 and '{to}' cannot run {} (it is not in its `can-run`), so the request fails anyway.",
                quoted(&missing)
            ),
            format!(
                "Add {} to `pools.{to}.can-run`, or write `on-failure: fail`.",
                quoted(&missing)
            ),
        ));
    }
}

/// One hand-off that says `on-failure: recompute`, between two pools.
struct Recompute<'h> {
    name: &'h str,
    node: &'h Node,
    from: &'h str,
    to: &'h str,
}

/// The fit half of `on-failure: recompute` (docs/102 §17.10): the receiving
/// pool's unit, with the weights of every work it would do again added to its
/// own terms ([`hardware::unit_fit`]), must still hold. A receiver already
/// over without them is refused by the unit rule, and a fit left open by a
/// figure written `unknown` decides nothing.
fn can_hold(
    cat: &Catalogue,
    deployment: &Merged,
    hand_off: &Recompute,
    produced: &[String],
    diags: &mut Diagnostics,
) {
    let node = &deployment.node;
    let (Some(from_pool), Some(to_pool)) = (
        at(node, &format!("pools.{}", hand_off.from)),
        at(node, &format!("pools.{}", hand_off.to)),
    ) else {
        return;
    };
    let mut extra: Vec<Term> = Vec::new();
    for work in produced {
        for term in weights_to_recompute(cat, node, work, from_pool, to_pool) {
            if !extra.iter().any(|t| t.what == term.what) {
                extra.push(term);
            }
        }
    }
    if extra.is_empty() {
        return;
    }
    let Some(own) = hardware::unit_fit(cat, deployment, hand_off.to, &[]) else {
        return;
    };
    if own.verdict() == Verdict::Over {
        return;
    }
    let Some(with) = hardware::unit_fit(cat, deployment, hand_off.to, &extra) else {
        return;
    };
    let (name, to) = (hand_off.name, hand_off.to);
    let at = span_or(node, &format!("hand-offs.{name}.on-failure"), hand_off.node);
    let basis = to_pool
        .get("engine")
        .and_then(text_of)
        .and_then(|e| cat.engine(&e))
        .map_or(Basis::Exact, Basis::of_record);
    match with.verdict() {
        Verdict::Over => {}
        Verdict::Unknown => {
            let open: Vec<&str> = extra
                .iter()
                .filter(|t| t.bytes.is_none())
                .map(|t| t.what.as_str())
                .collect();
            if !open.is_empty() {
                diags.push(Diagnostic::note(
                    RECOMPUTE,
                    at,
                    format!(
                        "Whether '{to}' can hold {} beside its own, to do it again when '{name}' \
                         does not arrive, is not decided: {} {} `unknown`.",
                        quoted(produced),
                        open.join(", "),
                        if open.len() == 1 { "is" } else { "are" },
                    ),
                    "Give the size once it is known — `size: {value: 12B}` on the model's row or \
                     its part."
                        .to_string(),
                ));
            }
            return;
        }
        Verdict::Fits | Verdict::Undecided => return,
    }
    let Some((class, (on_host, need, have))) = with
        .classes
        .iter()
        .find_map(|c| c.over().map(|o| (c, o)))
    else {
        return;
    };
    let budget =
        hardware::over_message(hand_off.to, &class.class, &class.unit, &with.terms, on_host, need, have);
    let added: Vec<String> = extra.iter().map(|t| t.what.clone()).collect();
    let refusal = Diagnostic::error(
        RECOMPUTE,
        at,
        format!(
            "If '{name}' does not arrive, `on-failure: recompute` has '{to}' do {} again, and \
             '{to}' cannot hold what that takes beside its own: {}. {budget} So the request \
             fails anyway.",
            quoted(produced),
            added.join(", "),
        ),
        format!(
            "Give '{to}' a unit that holds both — more `devices-per-pod`, or a device class with \
             more memory — or write `on-failure: fail`."
        ),
    );
    diags.push(decide_on(basis, refusal));
}

/// The weights `to_pool` would load to do `work` again, where it does not
/// hold them already: the part the work runs (`uses-part:`), else its whole
/// model, at the receiving pool's number format for it (`precision.parts`,
/// then `precision.weights`), else the checkpoint's. A size written
/// `unknown`, or a format with no `bits:`, is a term of unknown size.
fn weights_to_recompute(
    cat: &Catalogue,
    deployment: &Node,
    work: &str,
    from_pool: &Node,
    to_pool: &Node,
) -> Vec<Term> {
    let Some(w) = at(deployment, &format!("work.{work}")) else {
        return Vec::new();
    };
    let from_models = words(from_pool.get("models"));
    let Some(model) = w
        .get("model")
        .and_then(text_of)
        .or_else(|| (from_models.len() == 1).then(|| from_models[0].clone()))
    else {
        return Vec::new();
    };
    let Some(row) = cat.model(&model) else {
        return Vec::new();
    };
    let part = w.get("uses-part").and_then(text_of);
    // What the receiver holds already: a part some work it runs uses, or a
    // whole model it loads whose parts none of its works name.
    let mut held_parts: BTreeSet<(String, String)> = BTreeSet::new();
    let to_models = words(to_pool.get("models"));
    for own in words(to_pool.get("runs")) {
        let Some(ow) = at(deployment, &format!("work.{own}")) else {
            continue;
        };
        let Some(p) = ow.get("uses-part").and_then(text_of) else {
            continue;
        };
        if let Some(m) = ow
            .get("model")
            .and_then(text_of)
            .or_else(|| (to_models.len() == 1).then(|| to_models[0].clone()))
        {
            held_parts.insert((m, p));
        }
    }
    let whole_held = to_models.contains(&model) && !held_parts.iter().any(|(m, _)| *m == model);
    if whole_held {
        return Vec::new();
    }
    if let Some(p) = &part
        && held_parts.contains(&(model.clone(), p.clone()))
    {
        return Vec::new();
    }
    let holder = match &part {
        Some(p) => match row.get("parts").and_then(|parts| parts.get(p)) {
            Some(n) => n,
            // A part the model does not have is refused where it is written.
            None => return Vec::new(),
        },
        None => row,
    };
    let what = match &part {
        Some(p) => format!("weights of part '{p}' of '{model}'"),
        None => format!("weights of '{model}'"),
    };
    let format = part
        .as_deref()
        .and_then(|p| at(to_pool, &format!("precision.parts.{p}")))
        .or_else(|| at(to_pool, "precision.weights"))
        .or_else(|| holder.get("checkpoint-precision"))
        .or_else(|| row.get("checkpoint-precision"))
        .and_then(text_of);
    let engine = to_pool.get("engine").and_then(text_of).unwrap_or_default();
    let bits = format.as_deref().and_then(|f| format_bits(cat, &engine, f));
    let size = at(holder, "size.value").and_then(text_of);
    let parameters = size
        .as_deref()
        .filter(|s| *s != "unknown")
        .and_then(hardware::parameters);
    let term = match (parameters, bits, size.as_deref()) {
        (Some(n), Some(bits), Some(written)) => Term {
            what: format!("{what} ({written} at {bits} bits)"),
            bytes: Some(hardware::weight_bytes(n, bits)),
            on_host: false,
        },
        _ => {
            // No count to multiply: the row's own memory figure, when the whole
            // model is meant, else a term of unknown size.
            let required = part
                .is_none()
                .then(|| at(row, "requires.memory.value").and_then(text_of))
                .flatten();
            match required.as_deref().and_then(hardware::bytes) {
                Some(b) => Term {
                    what: format!("{what} ({}, its row's `requires.memory`)", hardware::shown(b)),
                    bytes: Some(b),
                    on_host: false,
                },
                None => Term {
                    what: format!("{what} (size unknown)"),
                    bytes: None,
                    on_host: false,
                },
            }
        }
    };
    vec![term]
}

/// The bits of a number format: the receiving engine's `precisions:` entry,
/// else any engine's of the catalogue that lists it with `bits:`.
fn format_bits(cat: &Catalogue, engine: &str, format: &str) -> Option<u64> {
    let bits = |e: &str| match capability::lookup(cat, e, "precisions", format) {
        Lookup::Listed(t) => t
            .node
            .get("bits")
            .and_then(text_of)
            .and_then(|b| b.parse::<u64>().ok())
            .filter(|b| *b >= 1),
        Lookup::NotListed | Lookup::NoRecord => None,
    };
    bits(engine).or_else(|| {
        cat.engines()
            .into_iter()
            .flatten()
            .find_map(|(other, _)| bits(other))
    })
}

// ─────────────────────────────────────────────────────────── drains and sessions

/// `serving/a-drain-shorter-than-a-session` (docs/102 §5.4 (8)).
///
/// On a route that keeps a session on one member, a change that gives running
/// requests less time to finish than a session lasts (the load's
/// `session-seconds` p95) cuts sessions short, unless it says it aborts them.
fn drain(deployment: &Merged, diags: &mut Diagnostics) {
    let node = &deployment.node;
    let sticks_by = node.get("route").and_then(|r| r.get("sticks-by"));
    match sticks_by.and_then(text_of).as_deref() {
        Some("session") => {}
        Some("caller" | "tenant") | Some(_) | None => return,
    }
    let Some((which, lasts)) = session_length(node) else {
        return; // no session length in the load: nothing to compare with
    };
    for (i, change) in node
        .get("changes")
        .and_then(Node::as_list)
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        // Cutting running requests off is what it says it does; moving them
        // to another member keeps each session going.
        if let Some("abort" | "migrate") = change.get("in-flight").and_then(text_of).as_deref() {
            continue;
        }
        let Some(line) = change.get("drain-within") else {
            continue;
        };
        let Some(pact_schema::coerce::Coerced::Duration(ms)) =
            pact_schema::coerce::check(line, &pact_schema::Ty::Duration)
        else {
            continue; // not a length of time: the schema's refusal
        };
        if (ms as f64) >= lasts * 1000.0 {
            continue;
        }
        let does = change.get("does").and_then(text_of).unwrap_or_else(|| "this change".into());
        let written = text_of(line).unwrap_or_default();
        diags.push(Diagnostic::error(
            "serving/a-drain-shorter-than-a-session",
            span_or(node, &format!("changes.{i}.drain-within"), change),
            format!(
                "'{does}' gives running requests {written} to finish, and on this route a session \
                 sticks to its member and lasts up to {lasts} seconds (the load's \
                 `session-seconds` {which}), so a session still open is cut short."
            ),
            format!(
                "Give it at least the session's length — `drain-within: {}s` — write \
                 `in-flight: migrate` if the engine moves a session to another member, or \
                 `in-flight: abort` if cutting sessions short is meant.",
                lasts.ceil()
            ),
        ));
    }
}

/// The longest a session lasts, in seconds, by any request shape of the
/// load: the largest figure its `session-seconds` gives
/// ([`super::load::largest`]), with which figure that was.
fn session_length(deployment: &Node) -> Option<(&'static str, f64)> {
    let shapes = at(deployment, "expects.requests").and_then(Node::as_list)?;
    shapes
        .iter()
        .flat_map(|shape| ["in", "out"].map(|side| at(shape, &format!("{side}.session-seconds"))))
        .flatten()
        .filter_map(|dist| super::load::largest(dist, "session-seconds"))
        .map(|(which, _, n)| (which, n))
        .reduce(|a, b| if b.1 > a.1 { b } else { a })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deployment(text: &str) -> Node {
        pact_doc::parse_yaml(text, camino::Utf8Path::new("deployment.yaml")).unwrap()
    }

    #[test]
    fn a_route_reaches_what_its_steps_lead_to_from_every_start() {
        let d = deployment(
            "work: {a: {kind: x}, b: {kind: x}, c: {kind: x}, d: {kind: x}}\n\
             route:\n  starts-at: a\n  also-starts-at: [c]\n  then:\n    - {from: a, to: b}\n    - {from: b, to: nowhere}\n",
        );
        let g = Graph::of(&d).unwrap();
        let reached = g.reachable().unwrap();
        assert_eq!(reached.into_iter().collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!(g.steps.len(), 1, "a step naming no work is the schema's");
    }

    #[test]
    fn a_fill_in_path_is_read_with_its_roles_bound() {
        let root = pact_doc::parse_yaml(
            "packages:\n  p:\n    \"1\":\n      fill-in:\n        - {path: pools.writers.settings.n, type: count}\n",
            camino::Utf8Path::new("catalog.yaml"),
        )
        .unwrap();
        let schema = pact_schema::Schema::new();
        let cat = Catalogue::new(&root, &schema);
        let d = deployment("uses:\n  - {package: p, version: \"1\", roles: {writers: [w1, w2]}}\n");
        let paths = package_fill_ins(&cat, &d);
        assert!(paths.contains("pools.w1.settings.n") && paths.contains("pools.w2.settings.n"));
    }
}
