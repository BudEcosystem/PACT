//! What a patch writes, what a revision holds there, and how the revision
//! decided it (S4).
//!
//! A patch's paths are the dotted leaf paths of its body (RFC 7386: a map
//! merges key by key, anything else — a value, a list, a `null` that removes
//! — is one leaf), written the way the resolved deployment's fields table
//! writes its paths, so `pools.p.settings.requests.at-once` is the one path
//! `{pools: {p: {settings: {requests.at-once: …}}}}` writes. A revision is
//! that fields table, keyed by the revision's [`Key`]: what `accept`
//! compares a base and a head by, and what auto-accept reads `decided:` in.

use std::collections::BTreeMap;

use pact_loader::serving::lock::Lock;
use pact_loader::serving::resolved::ResolvedDeployment;
use serde_json::Value;

use super::{Prediction, Revision};
use crate::ir::Key;

/// Every leaf path `body` writes, sorted, once each. An empty map writes
/// nothing; a body that is not a map writes the empty path.
pub(super) fn paths(body: &Value) -> Vec<String> {
    fn go(v: &Value, at: &str, out: &mut Vec<String>) {
        match v {
            Value::Object(m) => {
                for (k, x) in m {
                    let p = if at.is_empty() { k.clone() } else { format!("{at}.{k}") };
                    go(x, &p, out);
                }
            }
            _ => out.push(at.to_string()),
        }
    }
    let mut out = Vec::new();
    go(body, "", &mut out);
    out.sort();
    out.dedup();
    out
}

/// The value `body` writes at the leaf `path` (as [`paths`] names it).
pub(super) fn written(body: &Value, path: &str) -> Option<Value> {
    fn go<'v>(v: &'v Value, rest: &str) -> Option<&'v Value> {
        if rest.is_empty() {
            return Some(v);
        }
        let m = v.as_object()?;
        // A key may hold dots itself (`requests.at-once`): try every split,
        // longest key first, so the one the body really has is found.
        let mut cuts: Vec<usize> = rest.match_indices('.').map(|(i, _)| i).collect();
        cuts.push(rest.len());
        for cut in cuts.into_iter().rev() {
            let (k, tail) = rest.split_at(cut);
            if let Some(x) = m.get(k) {
                let tail = tail.strip_prefix('.').unwrap_or(tail);
                if let Some(found) = go(x, tail) {
                    return Some(found);
                }
            }
        }
        None
    }
    go(body, path).cloned()
}

/// Whether two dotted paths overlap: one is the other, or lies under it.
pub(super) fn overlaps(a: &str, b: &str) -> bool {
    a == b || a.starts_with(&format!("{b}.")) || b.starts_with(&format!("{a}."))
}

/// A number written as a number or as a word (`"96"`).
pub(super) fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
}

impl Revision {
    /// The revision `rd` compiles to under `lock`: its key (the resolved
    /// deployment's digest and the lock's) and its fields table.
    pub fn of(rd: &ResolvedDeployment, lock: Option<&Lock>) -> Revision {
        let mut fields = BTreeMap::new();
        let mut decided = BTreeMap::new();
        for f in &rd.fields {
            fields.insert(f.path.clone(), f.value.clone());
            if let Some(d) = &f.decided {
                decided.insert(f.path.clone(), d.clone());
            }
        }
        Revision {
            key: Key { spec: rd.digest(), lock: lock.map(|l| l.digest.clone()), inputs: None },
            deployment: rd.deployment.clone(),
            fields,
            decided,
        }
    }

    /// `decided.<path>.how`, when the revision decides `path`.
    pub fn how(&self, path: &str) -> Option<String> {
        self.decided
            .get(path)
            .and_then(|d| d.get("how"))
            .or_else(|| self.fields.get(&format!("decided.{path}.how")))
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
    }

    /// `decided.<path>`'s field `key`, when written.
    fn decided_field(&self, path: &str, key: &str) -> Option<Value> {
        self.decided
            .get(path)
            .and_then(|d| d.get(key))
            .cloned()
            .or_else(|| self.fields.get(&format!("decided.{path}.{key}")).cloned())
    }

    /// The paths whose value differs between `self` and `other`, sorted.
    /// `decided.*` rows are the decisions about values, not values, and are
    /// compared too: a head that re-decided a path has changed it.
    pub fn changed_since(&self, other: &Revision) -> Vec<String> {
        let mut out: Vec<String> = self
            .fields
            .keys()
            .chain(other.fields.keys())
            .filter(|p| self.fields.get(*p) != other.fields.get(*p))
            .cloned()
            .collect();
        out.sort();
        out.dedup();
        out
    }
}

/// The predicted figures of the base (`befores`) and the predicted moves
/// (`deltas`), each by its term's word: what a `free` value's margin is held
/// to.
pub(super) type Margins<'m> = (&'m BTreeMap<String, Prediction>, &'m BTreeMap<String, Prediction>);

/// Why `path`, written `value` by a patch, may NOT be landed without its
/// owner in `rev` — empty when it may: `rev` decides it `tuned` and the value
/// is inside the decision's `within: [low, high]` (a tuned value with no such
/// range never lands alone), or `free` and the prediction for the promise it
/// is chosen `for:` shows it worsens that promise by at most its `within:
/// [ε]` margin. `margins` hold only predictions of predictors that read a
/// path the patch writes ([`super::propose::margins`]); without `margins`
/// a free value never lands alone (nothing predicted, nothing passes).
pub(super) fn blockers(rev: &Revision, path: &str, value: Option<&Value>, margins: Option<Margins>) -> Vec<String> {
    let mut why = Vec::new();
    match rev.how(path).as_deref() {
        Some("tuned") => {
            let within: Vec<f64> = rev.decided_field(path, "within").and_then(|w| w.as_array().cloned()).unwrap_or_default().iter().filter_map(number).collect();
            // A tuned value lands alone only inside a range its decision
            // writes: no range (or one that is not `[low, high]`) bounds
            // nothing, so its owner merges it.
            if let [low, high] = within[..] {
                match value.and_then(number) {
                    Some(v) if v >= low && v <= high => {}
                    Some(v) => why.push(format!("`{path}` is tuned within [{low}, {high}], and the patch writes {v}")),
                    None => why.push(format!("`{path}` is tuned within [{low}, {high}], and the patch writes no number there")),
                }
            } else {
                why.push(format!("`{path}` is tuned with no range (`within: [low, high]`), so nothing bounds what lands without its owner"));
            }
        }
        Some("free") => {
            let Some((befores, deltas)) = margins else {
                why.push(format!("`{path}` is free, and no prediction of what the patch does to it is at hand"));
                return why;
            };
            let margin = rev
                .decided_field(path, "within")
                .and_then(|w| w.as_array().and_then(|a| a.first().and_then(number)));
            let promise = rev.decided_field(path, "for").and_then(|f| f.as_str().map(str::to_string));
            match (margin, promise) {
                (Some(eps), Some(promise)) => {
                    let term = format!("latency:{promise}");
                    match worsening(befores.get(&term), deltas.get(&term)) {
                        Some(share) if share <= eps => {}
                        Some(share) => why.push(format!(
                            "`{path}` is free within {eps} of the best plan for `{promise}`, and the patch is predicted to worsen it by {share}"
                        )),
                        None => why.push(format!(
                            "`{path}` is free within {eps} of the best plan for `{promise}`, and nothing predicts what the patch does to `{promise}`"
                        )),
                    }
                }
                _ => why.push(format!("`{path}` is free, and its decision names no margin and promise to hold it to")),
            }
        }
        Some(other) => why.push(format!("`{path}` is decided `{other}`, and only a `tuned` or `free` value lands without its owner")),
        None => why.push(format!("`{path}` is not decided `tuned` or `free`, so its owner merges it")),
    }
    why
}

/// The worst predicted worsening of a term as a share of its figure before:
/// the delta's `high` over the before's middle. `None` when either is not
/// known (an unknown never passes). A delta whose worst is no worsening at
/// all needs no figure before.
fn worsening(before: Option<&Prediction>, delta: Option<&Prediction>) -> Option<f64> {
    let worst = delta?.high?;
    if worst <= 0.0 {
        return Some(0.0);
    }
    let base = middle(before?)?;
    (base > 0.0).then(|| worst / base)
}

/// The middle of a prediction's range: both ends known, or the one known.
pub(super) fn middle(p: &Prediction) -> Option<f64> {
    match (p.low, p.high) {
        (Some(l), Some(h)) => Some((l + h) / 2.0),
        (Some(x), None) | (None, Some(x)) => Some(x),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn rev(decided: Value) -> Revision {
        Revision {
            key: Key::default(),
            deployment: "d".into(),
            fields: BTreeMap::new(),
            decided: decided.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        }
    }

    fn p(term: &str, low: Option<f64>, high: Option<f64>) -> Prediction {
        Prediction { term: term.into(), low, high, unit: "s".into(), model: "m@1".into(), fidelity: "bound".into() }
    }

    /// Mutation, measured: leaving a `null` (a removal) out of the paths a
    /// patch writes fails this test.
    #[test]
    fn a_patch_writes_its_leaf_paths() {
        let body = json!({"pools": {"p": {"settings": {"requests.at-once": "96"}, "models": ["m"]}}, "x": null});
        assert_eq!(paths(&body), vec!["pools.p.models", "pools.p.settings.requests.at-once", "x"]);
        assert_eq!(written(&body, "pools.p.settings.requests.at-once"), Some(json!("96")));
        assert_eq!(written(&body, "x"), Some(Value::Null));
        assert!(overlaps("pools.p", "pools.p.models") && overlaps("a.b", "a.b") && !overlaps("pools.p", "pools.pp"));
    }

    /// Mutation, measured: ignoring a tuned value's range fails this test;
    /// so does landing a tuned value whose decision writes no range, or a
    /// free value with no margins at hand.
    #[test]
    fn only_tuned_inside_its_range_and_free_inside_its_margin_land_alone() {
        let r = rev(json!({
            "t": {"how": "tuned", "within": [16, 128]},
            "f": {"how": "free", "within": [0.05], "for": "first-reply-within"},
            "d": {"how": "derived"},
        }));
        let none = BTreeMap::new();
        assert!(blockers(&r, "t", Some(&json!("96")), Some((&none, &none))).is_empty());
        assert_eq!(blockers(&r, "t", Some(&json!(256)), Some((&none, &none))).len(), 1, "outside its range");
        assert_eq!(blockers(&r, "d", Some(&json!(1)), None).len(), 1, "derived");
        assert_eq!(blockers(&r, "models", Some(&json!(["x"])), None).len(), 1, "not decided");
        assert_eq!(blockers(&r, "f", Some(&json!(4)), Some((&none, &none))).len(), 1, "a free value with nothing predicted");
        assert_eq!(blockers(&r, "f", Some(&json!(4)), None).len(), 1, "a free value with no margin at hand never lands alone");
        let open = rev(json!({"u": {"how": "tuned", "law": "target-track"}, "w": {"how": "tuned", "within": [3]}}));
        assert_eq!(blockers(&open, "u", Some(&json!(100000)), None).len(), 1, "a tuned value with no range never lands alone");
        assert_eq!(blockers(&open, "w", Some(&json!(2)), None).len(), 1, "nor one whose range is not [low, high]");
        let term = "latency:first-reply-within".to_string();
        let befores: BTreeMap<String, Prediction> = [(term.clone(), p(&term, Some(1.0), Some(1.0)))].into();
        let small: BTreeMap<String, Prediction> = [(term.clone(), p(&term, Some(-0.1), Some(0.04)))].into();
        let big: BTreeMap<String, Prediction> = [(term.clone(), p(&term, Some(0.0), Some(0.2)))].into();
        assert!(blockers(&r, "f", Some(&json!(4)), Some((&befores, &small))).is_empty());
        assert_eq!(blockers(&r, "f", Some(&json!(4)), Some((&befores, &big))).len(), 1, "worse than its margin");
    }
}
