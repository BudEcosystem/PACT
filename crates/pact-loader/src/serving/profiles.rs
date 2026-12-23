//! **Site profiles** (docs/102 §6.7 "Site profiles" and "Air-gapped", §10;
//! §15 tests 33 and 34): what a site that runs fewer pieces, or has no way
//! out, refuses to be given.
//!
//! Owner: slice S5 (phases 3-4).
//!
//! Every rule here is driven by the profile's own fields — `runs:`,
//! `egress:`, `gates-locally:` — and by records' fields; no profile is ever
//! known by its name.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/a-feature-this-profile-lacks` | a `decided:` entry `how: tuned` on a cluster whose profile does not run the `controller` (the piece whose tuner lane writes a tuned value, docs/102 §8.7 rule 2); or, on a profile with `egress: none`, a work whose derived answer class is `approximate` or worse (answers may change, so a revision of it waits on the eval gate) where the profile does not gate locally, or a judge of a workspace bound to the deployment is no artefact the bundle can hold (`records/artefacts/<judge>` with a `digest:`) |
//! | `serving/fetches-at-start-unknown-offline` | on a profile with `egress: none`: a pool's engine whose `image.fetches-at-start` is `yes`, `unknown` or unsaid; a plugin installed into it whose `fetches-at-start:` is `yes`, `unknown` or unsaid; an artefact a pool setting names whose `fetches-at-start:` is `yes` or `unknown` (a file says it only when it does) |
//!
//! A package's fixture deployments are not held to a site's profile: they
//! are never run there.
//!
//! A hand-off over a transport the cluster's `over:` does not list is
//! refused by the rule phase 1 wrote for any cluster (`serving/an-engine-that-cannot`,
//! `records.rs`); an edge box is one such cluster, so nothing is added here.

use std::collections::BTreeSet;

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::Node;

use super::answers::{AnswerClass, class_of};
use super::capability::{Key, installed};
use super::{Catalogue, Merged, span_of, text_of, words};

/// The rule a feature the site's profile cannot run is refused under.
pub const LACKS: &str = "serving/a-feature-this-profile-lacks";

/// The rule something that may fetch at start, at a site with no way out, is
/// refused under.
pub const FETCHES_OFFLINE: &str = "serving/fetches-at-start-unknown-offline";

/// The piece whose tuner lane writes a `tuned` decision's value (docs/102
/// §8.7 rule 2): a member of the closed `pieces` kernel, as the render
/// harness reads it.
const TUNES: &str = "controller";

/// A site profile, as the rules read it.
struct Profile<'a> {
    name: String,
    node: &'a Node,
    cluster: String,
}

impl Profile<'_> {
    fn runs(&self, piece: &str) -> bool {
        words(self.node.get("runs")).iter().any(|r| r == piece)
    }

    fn offline(&self) -> bool {
        self.node.get("egress").and_then(text_of).as_deref() == Some("none")
    }

    fn gates_locally(&self) -> bool {
        self.node.get("gates-locally").and_then(text_of).as_deref() == Some("yes")
    }

    fn file(&self) -> String {
        format!("records/profiles/{}.yaml", self.name)
    }
}

/// The profile of the cluster `d` names, when both are in the catalogue.
fn profile_of<'a>(cat: &Catalogue<'a>, d: &Merged) -> Option<Profile<'a>> {
    let cluster = d.node.get("cluster").and_then(text_of)?;
    let name = cat.cluster(&cluster)?.get("profile").and_then(text_of)?;
    let node = cat.records("profiles", &name)?;
    Some(Profile { name, node, cluster })
}

fn here(d: &Merged, path: &str) -> Span {
    span_of(&d.node, path).unwrap_or_else(|| d.node.span.clone())
}

/// Every rule of this file, over every merged deployment of the catalogue.
pub fn check(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    // A package's fixtures show the package composes; they are not run at
    // a site, so a site's profile asks nothing of them.
    for d in merged.iter().filter(|d| !d.is_fixture) {
        let Some(p) = profile_of(cat, d) else {
            continue;
        };
        tuned_without_a_tuner(d, &p, diags);
        if p.offline() {
            approximate_without_a_local_gate(cat, d, &p, diags);
            fetches_at_start(cat, d, &p, diags);
        }
    }
}

/// A `tuned` decision where the profile runs no piece that tunes.
fn tuned_without_a_tuner(d: &Merged, p: &Profile, diags: &mut Diagnostics) {
    if p.runs(TUNES) {
        return;
    }
    let runs = words(p.node.get("runs"));
    for (path, entry) in d.node.get("decided").and_then(Node::as_map).into_iter().flatten() {
        if entry.node.get("how").and_then(text_of).as_deref() != Some("tuned") {
            continue;
        }
        diags.push(Diagnostic::error(
            LACKS,
            entry.key_span.clone(),
            format!(
                "Deployment '{}' tunes '{path}' while it runs, and cluster '{}' runs profile '{}', which runs {} and no {TUNES}: nothing there would write a tuned value.",
                d.name,
                p.cluster,
                p.name,
                if runs.is_empty() { "none of pact's pieces".to_string() } else { runs.join(", ") }
            ),
            format!(
                "Write '{path}' as a fixed value (`how:` other than `tuned`), or run the deployment where the profile's `runs:` holds `{TUNES}` ({}).",
                p.file()
            ),
        ));
    }
}

/// The judges of the workspaces bound to `d` (directly or through a
/// fallback: [`super::bindings::bound`], the gate's bound set), and whether
/// each is an artefact the bundle can hold.
fn judges_held(cat: &Catalogue, d: &Merged) -> Vec<(String, bool)> {
    let mut out: BTreeSet<(String, bool)> = BTreeSet::new();
    for b in super::bindings::bound(cat, &d.name) {
        for judge in &b.record.judges {
            let held = cat
                .records("artefacts", judge)
                .and_then(|r| r.get("digest").and_then(text_of))
                .is_some_and(|x| !x.is_empty());
            out.insert((judge.clone(), held));
        }
    }
    out.into_iter().collect()
}

/// A work whose answers may change, at a site with no way out whose profile
/// cannot run the eval gate a revision of it waits on.
fn approximate_without_a_local_gate(cat: &Catalogue, d: &Merged, p: &Profile, diags: &mut Diagnostics) {
    let missing: Vec<String> = judges_held(cat, d).into_iter().filter(|(_, held)| !held).map(|(j, _)| j).collect();
    if p.gates_locally() && missing.is_empty() {
        return;
    }
    for (work, entry) in d.node.get("work").and_then(Node::as_map).into_iter().flatten() {
        let class = class_of(cat, d, work);
        if class.is_better_than(AnswerClass::Approximate) {
            continue;
        }
        let why = if p.gates_locally() {
            format!(
                "the judge(s) {} of the workspaces bound to it are no artefact the bundle can hold (no `records/artefacts/<judge>` with a `digest:`)",
                missing.iter().map(|j| format!("'{j}'")).collect::<Vec<_>>().join(", ")
            )
        } else {
            format!("profile '{}' does not gate locally (`gates-locally: yes`)", p.name)
        };
        diags.push(Diagnostic::error(
            LACKS,
            entry.key_span.clone(),
            format!(
                "Work '{work}' of deployment '{}' answers as '{}', so a revision of it waits on the eval gate, and cluster '{}' has no way out (`egress: none` in {}) and {why}.",
                d.name,
                class.word(),
                p.cluster,
                p.file()
            ),
            format!(
                "Run the gate at the site: write `gates-locally: yes` in {} and give every judge an artefact record with its digest under `records/artefacts/` — or serve '{work}' in a class better than approximate.",
                p.file()
            ),
        ));
        return;
    }
}

/// Whether a `fetches-at-start:` word (or its absence, when `unsaid_fetches`)
/// may reach outside a site.
fn may_fetch(word: Option<String>, unsaid_fetches: bool) -> Option<String> {
    match word.as_deref() {
        Some("no") => None,
        Some(w) => Some(format!("says `fetches-at-start: {w}`")),
        None if unsaid_fetches => Some("does not say whether it fetches at start".to_string()),
        None => None,
    }
}

/// Anything a pool starts that may fetch over the network when it starts,
/// at a site with no way out.
fn fetches_at_start(cat: &Catalogue, d: &Merged, p: &Profile, diags: &mut Diagnostics) {
    let mut said: BTreeSet<String> = BTreeSet::new();
    let mut refuse = |diags: &mut Diagnostics, what: String, why: String, at: Span, fix: String| {
        if said.insert(what.clone()) {
            diags.push(Diagnostic::error(
                FETCHES_OFFLINE,
                at,
                format!(
                    "{what} {why}, and cluster '{}' has no way out (`egress: none` in {}): what it fetches at start cannot be reached there.",
                    p.cluster,
                    p.file()
                ),
                fix,
            ));
        }
    };
    for (pool_name, entry) in d.node.get("pools").and_then(Node::as_map).into_iter().flatten() {
        let pool = &entry.node;
        let at = here(d, &format!("pools.{pool_name}.engine"));
        if let Some(engine) = pool.get("engine").and_then(text_of)
            && let Some(record) = cat.engine(&engine)
        {
            let word = record.get("image").and_then(|i| i.get("fetches-at-start")).and_then(text_of);
            if let Some(why) = may_fetch(word, true) {
                refuse(
                    diags,
                    format!("The image of engine '{engine}', which pool '{pool_name}' starts,"),
                    why,
                    at.clone(),
                    format!("Use a build that runs from what it was given and say so (`image.fetches-at-start: no` in engines/{engine}.yaml), with what it needs in the bundle."),
                );
            }
            for (plugin, node) in installed(cat, &Key::of_pool(pool)) {
                if let Some(why) = may_fetch(node.get("fetches-at-start").and_then(text_of), true) {
                    refuse(
                        diags,
                        format!("Plugin '{plugin}', installed into engine '{engine}' of pool '{pool_name}',"),
                        why,
                        at.clone(),
                        format!("Write `fetches-at-start: no` in records/engine-plugins/{plugin}.yaml for a build that fetches nothing, or leave the plugin out at this site."),
                    );
                }
            }
        }
        for (setting, s) in pool.get("settings").and_then(Node::as_map).into_iter().flatten() {
            for value in words(Some(&s.node)) {
                let Some(record) = cat.records("artefacts", &value) else {
                    continue;
                };
                if let Some(why) = may_fetch(record.get("fetches-at-start").and_then(text_of), false) {
                    refuse(
                        diags,
                        format!("Artefact '{value}', named by setting '{setting}' of pool '{pool_name}',"),
                        why,
                        here(d, &format!("pools.{pool_name}.settings.{setting}")),
                        format!("Bundle a copy that fetches nothing (`fetches-at-start: no` in records/artefacts/{value}.yaml), or name another."),
                    );
                }
            }
        }
    }
}
