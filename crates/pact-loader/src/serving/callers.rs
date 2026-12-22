//! **Caller classes (docs/102 §6.8; plan §4.9, D11).**
//!
//! Owner: slice S9 (phases 5-6): `served-first` derived from a bound agent's
//! feel, and `mirrors-to` with its tenancy rule. Wired into
//! [`super::check`] after `research::check`.
//!
//! **A class per feel (D11).** The caller class of an agent is the
//! `callers:` key equal to its `feel:` word (`interactive`, `voice`, …).
//! `served-first` left unwritten on such a class is derived from the feel —
//! `yes` when the feel is one of `spec/serving-fit.yaml`
//! `served-first-feels:` ([`served_first_feels`]) — one class at a time,
//! never deployment-wide ([`served_first`]). Written `no` against such a
//! feel, the deployment promises less than every agent of that feel needs.
//!
//! **What a catalogue check can see.** A binding records each agent and the
//! model it is bound to, never its `feel:` (bindings carry no workspace
//! text). So the catalogue check reads the class's name as the feel it
//! serves — the class *is* where an agent of that feel calls — and names
//! the agents bound to what the deployment serves without saying which of
//! them feel so; [`agent_needs`] holds one agent whose feel is known (a
//! caller with the workspace in hand: `pact demand --against`, `pact ir
//! --workspace`) to its class, in its own terms.
//!
//! **Mirrors.** `callers.<class>.mirrors-to: {deployment, share}` sends a
//! share of the class's calls, as copies, to another deployment whose
//! answers are read and never returned. The copies carry the callers'
//! prompts, so the mirror must keep them apart at least as finely as the
//! source does and keep them in the source's region.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/a-promise-below-what-a-bound-agent-needs` | a class named after a feel in `served-first-feels:` is written `served-first: no` — said in the terms of an agent of that feel |
//! | `serving/served-first-for-everyone` (warning) | a deployment of two or more classes writes `served-first: yes` on one and every class is served first (written or derived): nobody goes ahead of anybody |
//! | `serving/a-mirror-to-no-other-deployment` | `mirrors-to.deployment` names no deployment of the catalogue, or the deployment itself (`mirror.deployment` has no `names:`, foundation F-D1, so this is where a name for nothing is refused) |
//! | `serving/a-mirror-share-that-does-not-read` | `mirrors-to.share` is not a number above `0` and at most `1` |
//! | `serving/a-mirror-without-a-tenancy-match` | a kept store of the mirror's deployment is kept apart more coarsely (`nothing` < `tenant` < `project` < `caller`) than the finest `kept-apart-by` of the source's stores (`tenant` when the source keeps none, its `absent-means`); or the source's cluster states a region and the mirror's cluster is not in it (the source's data stays in its region) |
//!
//! # Why each one is Rust
//!
//! Each reads two places: a class's name with a table of feels in
//! `spec/serving-fit.yaml`; a class's line with every other class's; a
//! mirror's name with the catalogue's deployments; the source's stores and
//! cluster with the mirror's. None of it names an engine.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use pact_diag::{Diagnostic, Diagnostics};
use pact_doc::Node;

use super::{Catalogue, Merged, at, span_of, text_of};

pub const BELOW_NEEDS: &str = "serving/a-promise-below-what-a-bound-agent-needs";
pub const FOR_EVERYONE: &str = "serving/served-first-for-everyone";
pub const NO_OTHER_DEPLOYMENT: &str = "serving/a-mirror-to-no-other-deployment";
pub const SHARE: &str = "serving/a-mirror-share-that-does-not-read";
pub const NO_TENANCY_MATCH: &str = "serving/a-mirror-without-a-tenancy-match";

/// `kept-apart-by`'s words, from the coarsest partition to the finest.
pub const APART_COARSE_TO_FINE: [&str; 4] = ["nothing", "tenant", "project", "caller"];

/// What `kept-apart-by` means when a store says nothing (its schema
/// `absent-means:`).
pub const APART_WHEN_UNSAID: &str = "tenant";

/// `spec/serving-fit.yaml`, read once.
fn fit() -> Option<&'static Node> {
    static FIT: OnceLock<Option<Node>> = OnceLock::new();
    FIT.get_or_init(|| pact_doc::parse_yaml(super::lock::SPEC_SERVING_FIT, camino::Utf8Path::new("spec/serving-fit.yaml")).ok())
        .as_ref()
}

/// The feels whose class is served first when it does not say
/// (`spec/serving-fit.yaml` `served-first-feels:`), as written.
pub fn served_first_feels() -> Vec<String> {
    super::words(fit().and_then(|f| f.get("served-first-feels")))
}

/// The promise words a feel stands for (`spec/serving-fit.yaml` `feels:`),
/// word → value, without the `feel` key; empty for a word no row names.
pub fn feel_promises(feel: &str) -> BTreeMap<String, String> {
    fit()
        .and_then(|f| f.get("feels"))
        .and_then(Node::as_list)
        .unwrap_or_default()
        .iter()
        .find(|r| r.get("feel").and_then(text_of).as_deref() == Some(feel))
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
        .filter(|(k, _)| k.as_str() != "feel")
        .filter_map(|(k, e)| Some((k.clone(), text_of(&e.node)?)))
        .collect()
}

/// Whether a class's calls go ahead of the others', and on whose word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServedFirst {
    /// The class writes `served-first:`.
    Written(bool),
    /// The class writes nothing and is named after this feel, which
    /// `served-first-feels:` lists: derived `yes`.
    FromFeel(String),
    /// Nothing says so: not served first.
    Unsaid,
}

impl ServedFirst {
    pub fn yes(&self) -> bool {
        matches!(self, ServedFirst::Written(true) | ServedFirst::FromFeel(_))
    }
}

/// Whether `class` of the deployment `node` is served first: as written,
/// else derived from the feel the class is named after (D11) — one class,
/// never the deployment as a whole.
pub fn served_first(node: &Node, class: &str) -> ServedFirst {
    let written = node
        .get("callers")
        .and_then(|c| c.get(class))
        .and_then(|c| c.get("served-first"))
        .and_then(text_of);
    match written.as_deref() {
        Some("yes") => ServedFirst::Written(true),
        Some("no") => ServedFirst::Written(false),
        _ if served_first_feels().iter().any(|f| f == class) => ServedFirst::FromFeel(class.to_string()),
        _ => ServedFirst::Unsaid,
    }
}

/// Every caller class of `node` and whether it is served first, sorted by
/// class.
pub fn classes(node: &Node) -> Vec<(String, ServedFirst)> {
    let mut out: Vec<(String, ServedFirst)> = node
        .get("callers")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
        .map(|(c, _)| (c.clone(), served_first(node, c)))
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// What an agent of `feel` is promised by its feel, as a clause.
fn feel_clause(feel: &str) -> String {
    let promises = feel_promises(feel);
    match promises.get("first-reply-within") {
        Some(within) => format!("a first reply within {within}"),
        None => "its replies first".to_string(),
    }
}

/// One agent whose feel is known, held to the class it calls (D11): `None`
/// when the deployment keeps its promise. Said in the agent's terms. Used by
/// a caller holding the workspace; the catalogue check, which cannot see a
/// feel, reads the class's name instead ([`check`]).
pub fn agent_needs(deployment: &str, node: &Node, agent: &str, feel: &str) -> Option<Diagnostic> {
    if !served_first_feels().iter().any(|f| f == feel) {
        return None;
    }
    if served_first(node, feel) != ServedFirst::Written(false) {
        return None;
    }
    let base = format!("callers.{feel}.served-first");
    Some(Diagnostic::error(
        BELOW_NEEDS,
        span_of(node, &base).unwrap_or_else(|| node.span.clone()),
        format!(
            "The agent '{agent}' feels '{feel}' and calls '{deployment}' as its class '{feel}', which \
             is written `served-first: no`: its calls would wait behind every other class's when \
             calls queue, and its feel promises {}.",
            feel_clause(feel)
        ),
        format!("Take `served-first: no` out of `callers.{feel}` (a '{feel}' class is served first unless it says), or bind the agent to a deployment that serves its feel first."),
    ))
}

/// The rules of this facet over a merged catalogue.
pub fn check(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    let feels = served_first_feels();
    for m in merged {
        let Some(callers) = m.node.get("callers").and_then(Node::as_map) else {
            continue;
        };
        if !m.is_fixture {
            below_needs(cat, m, &feels, diags);
            for_everyone(m, diags);
        }
        for (class, entry) in callers {
            if entry.node.get("mirrors-to").is_some() {
                mirror(cat, merged, m, class, diags);
            }
        }
    }
}

/// `serving/a-promise-below-what-a-bound-agent-needs`, by the class's name.
fn below_needs(cat: &Catalogue, m: &Merged, feels: &[String], diags: &mut Diagnostics) {
    let mut bound: Vec<String> = super::bindings::bound(cat, &m.name)
        .iter()
        .filter(|b| !b.through_fallback())
        .flat_map(|b| {
            let here = super::bindings::served_by(cat, &m.name);
            b.record
                .binds
                .iter()
                .filter(|a| here.contains(&a.model))
                .map(|a| format!("'{}/{}'", b.record.workspace, a.agent))
                .collect::<Vec<_>>()
        })
        .collect();
    bound.sort();
    bound.dedup();
    for (class, first) in classes(&m.node) {
        if first != ServedFirst::Written(false) || !feels.contains(&class) {
            continue;
        }
        let who = if bound.is_empty() {
            String::new()
        } else {
            format!(
                " Bound to what it serves: {} — which of them feel '{class}' is their workspace's to say; a \
                 binding does not record it.",
                bound.join(", ")
            )
        };
        diags.push(Diagnostic::error(
            BELOW_NEEDS,
            span_of(&m.node, &format!("callers.{class}.served-first")).unwrap_or_else(|| m.node.span.clone()),
            format!(
                "An agent that feels '{class}' calls '{}' as the class '{class}' (the class named after \
                 its feel), and that class is written `served-first: no`: its calls would wait behind \
                 every other class's when calls queue, while its feel promises {}.{who}",
                m.name,
                feel_clause(&class)
            ),
            format!(
                "Take `served-first: no` out of `callers.{class}`: a '{class}' class is served first unless \
                 it says, because '{class}' is one of `served-first-feels:` in spec/serving-fit.yaml."
            ),
        ));
    }
}

/// `serving/served-first-for-everyone`.
fn for_everyone(m: &Merged, diags: &mut Diagnostics) {
    let classes = classes(&m.node);
    if classes.len() < 2 || !classes.iter().all(|(_, f)| f.yes()) || !classes.iter().any(|(_, f)| *f == ServedFirst::Written(true)) {
        return;
    }
    let said: Vec<String> = classes
        .iter()
        .map(|(c, f)| match f {
            ServedFirst::FromFeel(feel) => format!("'{c}' (from its feel '{feel}')"),
            _ => format!("'{c}'"),
        })
        .collect();
    diags.push(Diagnostic::warning(
        FOR_EVERYONE,
        span_of(&m.node, "callers").unwrap_or_else(|| m.node.span.clone()),
        format!(
            "Every class of caller of '{}' is served first — {}: when calls wait, nobody goes ahead of \
             anybody, so `served-first:` changes nothing.",
            m.name,
            said.join(", ")
        ),
        "Write `served-first: yes` only on the classes whose calls go ahead — the ones whose agents feel \
         `voice` or `interactive` — and leave it off the others."
            .to_string(),
    ));
}

/// How finely a `kept-apart-by` word keeps entries apart: its place in
/// [`APART_COARSE_TO_FINE`].
fn fineness(word: &str) -> usize {
    APART_COARSE_TO_FINE.iter().position(|w| *w == word).unwrap_or(1)
}

/// Each kept store of `node` and how it is kept apart, sorted by store.
fn kept_apart(node: &Node) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = node
        .get("keeps")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
        .map(|(k, e)| {
            let word = e.node.get("kept-apart-by").and_then(text_of).unwrap_or_else(|| APART_WHEN_UNSAID.to_string());
            (k.clone(), word)
        })
        .collect();
    out.sort();
    out
}

/// The region of the cluster `node` runs on, when its record states one.
fn region(cat: &Catalogue, node: &Node) -> Option<(String, String)> {
    let cluster = node.get("cluster").and_then(text_of)?;
    let region = cat.cluster(&cluster).and_then(|c| c.get("region")).and_then(text_of)?;
    Some((cluster, region))
}

/// The mirror rules of one class.
fn mirror(cat: &Catalogue, merged: &[Merged], m: &Merged, class: &str, diags: &mut Diagnostics) {
    let base = format!("callers.{class}.mirrors-to");
    let here = |path: &str| span_of(&m.node, &format!("{base}.{path}")).or_else(|| span_of(&m.node, &base)).unwrap_or_else(|| m.node.span.clone());
    if let Some(share) = at(&m.node, &format!("{base}.share")).and_then(text_of) {
        let reads = share.trim().parse::<f64>().ok().filter(|s| s.is_finite() && *s > 0.0 && *s <= 1.0);
        if reads.is_none() {
            diags.push(Diagnostic::error(
                SHARE,
                here("share"),
                format!("Callers of the class '{class}' mirror `share: {share}` of their calls, and a share is a number above 0 and at most 1."),
                "Write the share of the class's calls copied as a number above 0 and at most 1 — `0.1` for one in ten.".to_string(),
            ));
        }
    }
    if m.is_fixture {
        return;
    }
    let Some(to) = at(&m.node, &format!("{base}.deployment")).and_then(text_of) else {
        return; // `required:`, the schema's refusal
    };
    let target = merged.iter().find(|o| !o.is_fixture && o.name == to);
    if to == m.name || target.is_none() {
        let why = if to == m.name {
            format!("'{to}' is the deployment itself: its own calls would be sent to it again, and their answers thrown away")
        } else {
            format!("no deployment of this catalogue is called '{to}'")
        };
        diags.push(Diagnostic::error(
            NO_OTHER_DEPLOYMENT,
            here("deployment"),
            format!("Callers of the class '{class}' of '{}' are mirrored to '{to}', and {why}.", m.name),
            "Name another deployment of this catalogue under `mirrors-to.deployment`, or take `mirrors-to:` out.".to_string(),
        ));
        return;
    }
    let Some(target) = target else {
        return;
    };
    let mut short: Vec<String> = Vec::new();
    let source = kept_apart(&m.node);
    let need = source.iter().map(|(_, w)| w.as_str()).max_by_key(|w| fineness(w)).unwrap_or(APART_WHEN_UNSAID);
    for (store, word) in kept_apart(&target.node) {
        if fineness(&word) < fineness(need) {
            short.push(format!(
                "'{to}' keeps '{store}' apart by '{word}', and '{}' keeps its callers' entries apart by '{need}'",
                m.name
            ));
        }
    }
    if let Some((cluster, wanted)) = region(cat, &m.node) {
        match region(cat, &target.node) {
            Some((_, r)) if r == wanted => {}
            Some((theirs, r)) => short.push(format!(
                "'{to}' runs on '{theirs}' in '{r}', and the calls of '{}' stay in '{wanted}', where '{cluster}' is",
                m.name
            )),
            None => short.push(format!(
                "'{to}' runs where no region is stated, and the calls of '{}' stay in '{wanted}', where '{cluster}' is",
                m.name
            )),
        }
    }
    if short.is_empty() {
        return;
    }
    diags.push(Diagnostic::error(
        NO_TENANCY_MATCH,
        here("deployment"),
        format!(
            "Callers of the class '{class}' of '{}' are mirrored to '{to}', and the copies carry their \
             prompts: {}.",
            m.name,
            short.join("; ")
        ),
        format!(
            "Mirror to a deployment that keeps every store apart at least by '{need}' and runs in the \
             source's region, or take `mirrors-to:` out."
        ),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deployment(text: &str) -> Node {
        pact_doc::parse_yaml(text, camino::Utf8Path::new("deployment.yaml")).unwrap()
    }

    /// Mutation, measured: deriving `yes` for every class with nothing
    /// written (deployment-wide) fails the `batch` line; ignoring
    /// `served-first-feels:` (deriving nothing) fails the `interactive` one.
    #[test]
    fn served_first_is_derived_one_class_at_a_time() {
        let d = deployment("callers:\n  interactive: {}\n  batch: {}\n  voice: {served-first: no}\n  conversational: {served-first: yes}\n");
        assert_eq!(served_first(&d, "interactive"), ServedFirst::FromFeel("interactive".into()));
        assert_eq!(served_first(&d, "batch"), ServedFirst::Unsaid);
        assert_eq!(served_first(&d, "voice"), ServedFirst::Written(false));
        assert_eq!(served_first(&d, "conversational"), ServedFirst::Written(true));
        assert_eq!(served_first_feels(), ["voice", "interactive"]);
    }

    #[test]
    fn an_agent_is_held_to_the_class_of_its_feel() {
        let d = deployment("callers:\n  interactive: {served-first: no}\n");
        let said = agent_needs("chat", &d, "desk", "interactive").expect("refused");
        assert_eq!(said.rule, BELOW_NEEDS);
        assert!(said.message.contains("The agent 'desk' feels 'interactive'"), "{}", said.message);
        assert!(said.message.contains("a first reply within 1s"), "{}", said.message);
        assert!(agent_needs("chat", &d, "desk", "batch").is_none(), "batch is not a served-first feel");
        assert!(agent_needs("chat", &deployment("callers:\n  interactive: {}\n"), "desk", "interactive").is_none());
    }
}
