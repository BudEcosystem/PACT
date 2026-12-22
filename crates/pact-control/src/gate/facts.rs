//! **The facts of one change** (docs/102 §6.11): which of the closed list of
//! [`Fact`]s hold between what runs and the target.
//!
//! Each running revision's stored compile output and the target's are read
//! one way ([`Side`]); a fact holds when it holds against **any** revision a
//! unit runs. The diff over observed state ([`Diff`]) adds what only it
//! knows: a field that changed under a revision (its `changes`), a topology
//! change, and a platform input that moved (class P).
//!
//! | Fact | Holds when |
//! |---|---|
//! | `class-worsens` | a work on both sides derives a worse class, or the deployment's worst class worsens |
//! | `models-change` | a pool on both sides loads other models, or a work names another model; or the diff changes `pools.<p>.models` of a pool on both sides / `work.<w>.model`, or a model's row moved under the revision's lock (a pool only the target has is no models change: what the work reaches is compared as a set, by `reachable-models-change`) |
//! | `compute-precision-changes` | a pool on both sides holds something in another number format, or loads a model whose checkpoint is in another; or the diff changes `pools.<p>.precision…` of a pool on both sides |
//! | `fallback-added` | a caller class falls back to a model it did not; or the diff adds to `callers.<c>.falls-back-to` |
//! | `reachable-models-change` | the set of reachable models differs, or — where more than one model is reachable — what chooses among them does |
//! | `models-change` (adapters) | a pool on both sides loads an adapter name as other weights, or loads other adapter names |
//! | `numerics-change` | for work not derived `exact`: a pool on both sides changes engine, build, platform, device class, connector, layout, device classes assigned or settings; a platform input that moved (P); the diff changes such a field of a pool on both sides |
//! | `topology-changes` | the diff says the topology changes (class T): smoke always, whatever the class |
//! | `first-binding-of-package` | the target uses a package version no running revision uses |
//! | `newly-bound-or-suite-changed` | decided by the caller from the verdicts (`super::decide`) |
//! | `unpinned` | a work of the target derives `unpinned` |
//! | `counts-or-placement-only` | something changed and none of the above holds |
//!
//! Owner: slice S9.

use std::collections::BTreeSet;

use pact_loader::serving::answers::AnswerClass;
use serde_json::Value;

use super::sides::Side;
use super::table::Fact;
use crate::change::{Class, Diff, UnitAction};

/// The lock input of a model's row: one that moved under a revision is a
/// model that changed under its name.
const MODEL_ROW: &str = "catalog.yaml#models/";

/// One fact, with what made it hold, for the reasons a decision gives.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Found {
    pub fact: Fact,
    pub why: String,
}

/// Whether a diff path is `pools.<p>.<rest…>` for some `rest` starting with
/// one of `heads`.
fn pool_path(path: &str, heads: &[&str]) -> bool {
    let Some(rest) = path.strip_prefix("pools.") else {
        return false;
    };
    let Some((_, field)) = rest.split_once('.') else {
        return false;
    };
    heads
        .iter()
        .any(|h| field == *h || field.starts_with(&format!("{h}.")))
}

fn names(set: &BTreeSet<String>) -> String {
    if set.is_empty() {
        return "none".to_string();
    }
    set.iter()
        .map(|m| format!("`{m}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Every fact of the closed list that holds of the change from `before` (the
/// revisions units run) to `after` (the target), given the diff, except
/// `newly-bound-or-suite-changed` (the catalogue's verdicts decide it).
pub fn facts(before: &[Side], after: &Side, diff: &Diff) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    let mut say = |fact: Fact, why: String| out.push(Found { fact, why });

    for b in before {
        // class-worsens
        for (w, now) in &after.works {
            if let (Some(was), Some(is)) = (b.class(w), AnswerClass::from_word(&now.class))
                && was.is_better_than(is)
            {
                say(
                    Fact::ClassWorsens,
                    format!(
                        "`{w}` answers `{}` in {}, and `{}` in {}",
                        was.word(),
                        b.short,
                        is.word(),
                        after.short
                    ),
                );
            }
        }
        if let (Some(was), Some(is)) = (b.worst(), after.worst())
            && was.is_better_than(is)
        {
            say(
                Fact::ClassWorsens,
                format!(
                    "the deployment answers `{}` at worst in {}, and `{}` in {}",
                    was.word(),
                    b.short,
                    is.word(),
                    after.short
                ),
            );
        }
        // models-change, compute-precision-changes, numerics-change
        for (p, now) in &after.pools {
            let Some(was) = b.pools.get(p) else {
                continue;
            };
            if was.adapters != now.adapters {
                let words = |m: &std::collections::BTreeMap<String, String>| {
                    if m.is_empty() {
                        "no adapter".to_string()
                    } else {
                        m.iter().map(|(a, w)| format!("`{a}` as `{w}`")).collect::<Vec<_>>().join(", ")
                    }
                };
                say(
                    Fact::ModelsChange,
                    format!("pool `{p}` loads {} in {}, and {} in {}", words(&was.adapters), b.short, words(&now.adapters), after.short),
                );
            }
            if was.models != now.models {
                say(
                    Fact::ModelsChange,
                    format!(
                        "pool `{p}` loads {} in {}, and {} in {}",
                        names(&was.models.iter().cloned().collect()),
                        b.short,
                        names(&now.models.iter().cloned().collect()),
                        after.short
                    ),
                );
            }
            if was.precision != now.precision {
                let words = |m: &std::collections::BTreeMap<String, String>| {
                    if m.is_empty() {
                        "the checkpoint's own format".to_string()
                    } else {
                        m.iter()
                            .map(|(k, v)| format!("{k}: {v}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    }
                };
                say(
                    Fact::ComputePrecisionChanges,
                    format!(
                        "pool `{p}` holds {} in {}, and {} in {}",
                        words(&was.precision),
                        b.short,
                        words(&now.precision),
                        after.short
                    ),
                );
            }
            if was.models == now.models && was.checkpoints != now.checkpoints {
                say(
                    Fact::ComputePrecisionChanges,
                    format!("a model pool `{p}` loads is in another number format in {} than in {}", after.short, b.short),
                );
            }
            let not_exact = now
                .runs
                .iter()
                .any(|w| after.class(w).is_none_or(|c| c != AnswerClass::Exact));
            if not_exact && was.numerics != now.numerics {
                let differ = differing(&was.numerics, &now.numerics);
                say(
                    Fact::NumericsChange,
                    format!(
                        "pool `{p}` changes its {} between {} and {}, and what it runs is not derived `exact`",
                        differ.join(", "),
                        b.short,
                        after.short
                    ),
                );
            }
        }
        for (w, now) in &after.works {
            if let Some(was) = b.works.get(w)
                && let (Some(m0), Some(m1)) = (&was.model, &now.model)
                && m0 != m1
            {
                say(
                    Fact::ModelsChange,
                    format!(
                        "`{w}` names `{m0}` in {} and `{m1}` in {}",
                        b.short, after.short
                    ),
                );
            }
        }
        // fallback-added
        let added: BTreeSet<String> = after
            .fallback_models()
            .difference(&b.fallback_models())
            .cloned()
            .collect();
        if !added.is_empty() {
            say(
                Fact::FallbackAdded,
                format!("callers may now fall back to {}", names(&added)),
            );
        }
        // reachable-models-change
        let (r0, r1) = (b.reachable(), after.reachable());
        if r0 != r1 {
            say(
                Fact::ReachableModelsChange,
                format!(
                    "the models a caller reaches are {} in {} and {} in {}",
                    names(&r0),
                    b.short,
                    names(&r1),
                    after.short
                ),
            );
        } else if r1.len() > 1 && b.condition != after.condition {
            say(
                Fact::ReachableModelsChange,
                format!(
                    "what chooses among {} changes between {} and {}",
                    names(&r1),
                    b.short,
                    after.short
                ),
            );
        }
        // first-binding-of-package
        let first: BTreeSet<String> = after.packages.difference(&b.packages).cloned().collect();
        if !first.is_empty() {
            say(
                Fact::FirstBindingOfPackage,
                format!("{} is used for the first time", names(&first)),
            );
        }
    }
    if before.is_empty() && !after.reachable().is_empty() {
        say(
            Fact::ReachableModelsChange,
            format!(
                "nothing runs yet, and {} would answer",
                names(&after.reachable())
            ),
        );
    }

    // What only the diff knows. A pool's own fields count only for a pool
    // both sides have: a pool the target adds is topology, and what its
    // work reaches is compared as a set above.
    let not_exact = after.worst().is_none_or(|c| c != AnswerClass::Exact);
    let on_both = |path: &str| {
        let Some(pool) = path.strip_prefix("pools.").and_then(|r| r.split('.').next()) else {
            return false;
        };
        after.pools.contains_key(pool) && before.iter().any(|b| b.pools.contains_key(pool))
    };
    for c in &diff.changes {
        let added_to = |v: &Option<Value>| {
            v.as_ref()
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect::<BTreeSet<_>>()
                })
                .unwrap_or_default()
        };
        if (pool_path(&c.path, &["models", "adapters"]) && on_both(&c.path))
            || (c.path.starts_with("work.") && c.path.ends_with(".model"))
            || c.path.starts_with(MODEL_ROW)
        {
            say(Fact::ModelsChange, format!("`{}` changes", c.path));
        } else if pool_path(&c.path, &["models", "adapters", "precision"]) && !on_both(&c.path) {
            // A pool only one side has: topology, below.
        } else if pool_path(&c.path, &["precision"]) {
            say(
                Fact::ComputePrecisionChanges,
                format!("`{}` changes", c.path),
            );
        } else if c.path.starts_with("callers.") && c.path.ends_with(".falls-back-to") {
            if !added_to(&c.target).is_subset(&added_to(&c.running)) {
                say(Fact::FallbackAdded, format!("`{}` gains a model", c.path));
            }
        } else if not_exact && on_both(&c.path) && pool_path(&c.path, &["engine", "unit", "runs-on", "settings"]) {
            say(
                Fact::NumericsChange,
                format!(
                    "`{}` changes, and what the deployment answers is not derived `exact`",
                    c.path
                ),
            );
        }
    }
    if diff.topology || diff.classes.contains(&Class::T) {
        say(
            Fact::TopologyChanges,
            "the topology changes (what pools run, or how units are made): smoke always".to_string(),
        );
    }
    if not_exact && diff.classes.contains(&Class::P) {
        say(Fact::NumericsChange, "an engine, plugin, target or cluster record under the revision moved (class P), and what the deployment answers is not derived `exact`".to_string());
    }
    // unpinned
    for (w, now) in &after.works {
        if AnswerClass::from_word(&now.class) == Some(AnswerClass::Unpinned) {
            say(
                Fact::Unpinned,
                format!("`{w}` is answered by a managed model that cannot be pinned"),
            );
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Whether anything changed at all between `before` and `after`, or in the
/// diff: when it did and no fact holds, the change is counts or placement.
pub fn anything_changed(before: &[Side], after: &Side, diff: &Diff) -> bool {
    !diff.changes.is_empty()
        || diff.topology
        || diff.units.iter().any(|u| u.action != UnitAction::Keep)
        || before.iter().any(|b| b.fields != after.fields)
}

/// The top-level keys under which two values differ, for a message.
fn differing(a: &Value, b: &Value) -> Vec<String> {
    let (Some(a), Some(b)) = (a.as_object(), b.as_object()) else {
        return vec!["engine".to_string()];
    };
    let keys: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    keys.into_iter()
        .filter(|k| a.get(*k) != b.get(*k))
        .map(|k| match k.as_str() {
            "key" => {
                "capability key (build, platform, device class, connector or layout)".to_string()
            }
            "classes" => "device classes".to_string(),
            "unit" => "layout".to_string(),
            other => other.to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::{FieldChange, RevisionRef};
    use serde_json::json;

    fn diff() -> Diff {
        Diff {
            deployment: "d".to_string(),
            target: RevisionRef::default(),
            running: Vec::new(),
            changes: Vec::new(),
            classes: Default::default(),
            topology: false,
            edges_added: Vec::new(),
            edges_removed: Vec::new(),
            units: Vec::new(),
            migrations: Vec::new(),
            drift: Vec::new(),
            refusals: Vec::new(),
        }
    }

    fn side(
        short: &str,
        class: &str,
        models: &[&str],
        precision: Option<&str>,
        tp: i64,
        fallback: Option<&str>,
        replicas: i64,
    ) -> Side {
        let mut fields = vec![json!({"path": "replicas.pools.p.at-least", "value": replicas})];
        if let Some(p) = precision {
            fields.push(json!({"path": "pools.p.precision.weights", "value": p}));
        }
        if let Some(f) = fallback {
            fields.push(json!({"path": "callers.premium.falls-back-to", "value": [f]}));
        }
        Side::of(
            &json!({
                "works": [{"name": "w", "answers": class, "model": null, "pools": ["p"]}],
                "pools": [{"name": "p", "models": models, "runs": ["w"],
                           "engine": {"name": "e", "key": {"layout": {"tp": tp}}, "settings": []},
                           "unit": {"parallel": {"tp": tp}}, "assignment": [{"class": "c"}]}],
                "fields": fields,
                "packages": [{"name": "pd-split", "version": "2"}],
                "route": {"steps": [], "choosers": []},
            }),
            short,
        )
    }

    fn only(found: &[Found]) -> BTreeSet<Fact> {
        found.iter().map(|f| f.fact).collect()
    }

    /// Mutation measured: comparing a work's class to itself on the target
    /// (no worsening ever found) fails this.
    #[test]
    fn a_narrower_precision_worsens_the_class_and_changes_the_format() {
        let r1 = side("r1", "exact-up-to-numerics", &["m"], None, 2, None, 1);
        let r2 = side("r2", "approximate", &["m"], Some("fp8"), 2, None, 1);
        let f = only(&facts(&[r1], &r2, &diff()));
        assert_eq!(
            f,
            [Fact::ClassWorsens, Fact::ComputePrecisionChanges].into()
        );
    }

    /// Mutation measured: treating any change as a numerics change (counts
    /// included) fails this — doc 101 test 11 at the level of facts.
    #[test]
    fn counts_alone_are_no_fact() {
        let r1 = side("r1", "exact-up-to-numerics", &["m"], None, 2, None, 1);
        let r2 = side("r2", "exact-up-to-numerics", &["m"], None, 2, None, 4);
        assert!(facts(std::slice::from_ref(&r1), &r2, &diff()).is_empty());
        assert!(anything_changed(&[r1], &r2, &diff()));
    }

    /// Mutation measured: skipping numerics for work that is not exact
    /// (reading the class the wrong way round) fails this.
    #[test]
    fn a_layout_change_is_numerics_unless_the_work_is_exact() {
        let r1 = side("r1", "exact-up-to-numerics", &["m"], None, 2, None, 1);
        let r2 = side("r2", "exact-up-to-numerics", &["m"], None, 4, None, 1);
        assert_eq!(
            only(&facts(&[r1], &r2, &diff())),
            [Fact::NumericsChange].into()
        );
        let e1 = side("r1", "exact", &["m"], None, 2, None, 1);
        let e2 = side("r2", "exact", &["m"], None, 4, None, 1);
        assert!(facts(&[e1], &e2, &diff()).is_empty());
    }

    /// Mutation measured: leaving fallbacks out of the reachable set fails
    /// this (the reachable-models fact would not hold).
    #[test]
    fn a_fallback_added_changes_what_is_reachable() {
        let r1 = side("r1", "exact-up-to-numerics", &["m"], None, 2, None, 1);
        let r2 = side(
            "r2",
            "exact-up-to-numerics",
            &["m"],
            None,
            2,
            Some("other"),
            1,
        );
        assert_eq!(
            only(&facts(&[r1], &r2, &diff())),
            [Fact::FallbackAdded, Fact::ReachableModelsChange].into()
        );
    }

    /// The diff alone is enough: hand-built changes name the facts. Mutation
    /// measured: ignoring `diff.changes` fails this.
    #[test]
    fn the_diff_names_facts_the_sides_may_not() {
        let r = side("r1", "exact-up-to-numerics", &["m"], None, 2, None, 1);
        let change = |path: &str, running: Value, target: Value| FieldChange {
            path: path.to_string(),
            running: Some(running),
            target: Some(target),
            bound_at: "start".to_string(),
            class: Class::U,
            pools: vec!["p".to_string()],
        };
        let mut d = diff();
        d.changes = vec![
            change("pools.p.precision.kv", json!("bf16"), json!("fp8")),
            change("pools.p.models", json!(["m"]), json!(["n"])),
            change(
                "callers.premium.falls-back-to",
                json!(["a"]),
                json!(["a", "b"]),
            ),
            change(
                "pools.p.settings.batch.max-running",
                json!("64"),
                json!("128"),
            ),
        ];
        d.classes.insert(Class::P);
        let f = only(&facts(std::slice::from_ref(&r), &r, &d));
        assert_eq!(
            f,
            [
                Fact::ComputePrecisionChanges,
                Fact::ModelsChange,
                Fact::FallbackAdded,
                Fact::NumericsChange
            ]
            .into()
        );
        let mut shrink = diff();
        shrink.changes = vec![change(
            "callers.premium.falls-back-to",
            json!(["a", "b"]),
            json!(["a"]),
        )];
        assert!(
            facts(std::slice::from_ref(&r), &r, &shrink).is_empty(),
            "a fallback taken away adds none"
        );
    }

    /// Mutation measured: comparing only the set of reachable models (never
    /// what chooses among them) fails this — docs/102 test 25's split.
    #[test]
    fn a_split_between_two_models_reweighted_changes_reachability() {
        let two = |short: &str, likely: f64| {
            Side::of(
                &json!({
                    "works": [{"name": "a", "answers": "exact-up-to-numerics", "model": "m1", "pools": ["p"]},
                              {"name": "b", "answers": "exact-up-to-numerics", "model": "m2", "pools": ["q"]},
                              {"name": "start", "answers": "exact-up-to-numerics", "model": null, "pools": ["p"]}],
                    "pools": [{"name": "p", "models": ["m1"], "runs": ["a", "start"], "engine": {}},
                              {"name": "q", "models": ["m2"], "runs": ["b"], "engine": {}}],
                    "fields": [],
                    "route": {"steps": [{"from": "start", "to": "a", "likely": likely}, {"from": "start", "to": "b", "likely": 1.0 - likely}], "choosers": []},
                }),
                short,
            )
        };
        let f = only(&facts(&[two("r1", 0.5)], &two("r2", 0.9), &diff()));
        assert_eq!(f, [Fact::ReachableModelsChange].into());
        assert!(facts(&[two("r1", 0.5)], &two("r2", 0.5), &diff()).is_empty());
    }

    /// Mutation measured: comparing packages by name alone fails this.
    #[test]
    fn a_package_version_used_for_the_first_time_is_named() {
        let r1 = side("r1", "exact-up-to-numerics", &["m"], None, 2, None, 1);
        let mut r2 = r1.clone();
        r2.packages = ["pd-split@3".to_string()].into();
        assert_eq!(
            only(&facts(&[r1], &r2, &diff())),
            [Fact::FirstBindingOfPackage].into()
        );
    }
}
