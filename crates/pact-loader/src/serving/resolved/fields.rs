//! **The fields table**: every leaf of the merged deployment, one row each
//! (plan §3.1, §3.4).
//!
//! The walk follows the schema's `deployment` group down the merged document,
//! so each leaf knows the field it is:
//!
//! - **path** — dotted; a map's entry by its key, a keyed list's item
//!   (`route.then`, `route.chooses-by`, `route.rounds`, `changes`) by its keys
//!   joined with `->` (`route.then.read-prompt->write-answer.carries`). The keys
//!   themselves are the item's address and are not rows of their own; an item
//!   with nothing but its keys is one row. A list that is not keyed is one row,
//!   its value the whole list.
//! - **value** — the leaf as JSON.
//! - **origin** — `deployment`, or `<package>@<version>` for a line a package
//!   wrote (read off the file the line is in), or `absent-means`.
//! - **bound-at** — the narrowest of the schema's `bound-at:` (the nearest one
//!   up the path; `start` when none says), the engine's `bound-at` for one of
//!   a pool's settings, and `decided.<path>.bound-at` when written.
//! - **decided** — the `decided:` entry keyed by exactly this path.
//! - **unrendered-allowed** — the nearest `unrendered-allowed:` up the path;
//!   `best-effort` when none says.
//! - **consumed-by-compiler** — the compiler reads `uses`, `cluster`,
//!   `decided`, `description`, `expects` and `lock` itself, so no render target
//!   owes them.
//!
//! A `never` field the author left out is a row too, valued with its
//! `absent-means:` (origin `absent-means`): every renderer writes PACT's own
//! value, and nothing is left to a target's default. The walk goes down into
//! a group that is not written (a pool with no `unit:`) for the `never`
//! fields inside it, and never into a map or a list that is not written.

use pact_diag::Span;
use pact_doc::{Map, Node};
use pact_schema::{Field, Group, Schema, Ty};

use super::FieldFact;
use crate::serving::capability::{Lookup, lookup};
use crate::serving::{Catalogue, Merged, at, text_of};

/// The top-level fields the compiler reads itself.
pub const CONSUMED_BY_COMPILER: [&str; 9] = [
    "uses",
    "cluster",
    "decided",
    "description",
    "expects",
    "lock",
    // Phases 3-4: read by the planner (docs/102 §8), never by a target.
    "revision",
    "if-it-will-not-start",
    "on-drift",
];

/// The bind times, earliest (narrowest) first.
pub const BIND_TIMES: [&str; 4] = ["start", "live", "request", "step"];

/// The default render allowance of a field that says none, and none above it.
pub const BEST_EFFORT: &str = "best-effort";

/// The narrower of two bind times: the earlier one.
pub fn narrowest(a: &str, b: &str) -> String {
    let rank = |t: &str| BIND_TIMES.iter().position(|x| *x == t).unwrap_or(0);
    if rank(b) < rank(a) { b } else { a }.to_string()
}

/// The fields table of one merged deployment, sorted by path. `prefix` is
/// what is cut off the front of a file to make it catalogue-relative
/// ([`super::build::prefix_of`]).
pub fn table(cat: &Catalogue, merged: &Merged, prefix: &str) -> Vec<FieldFact> {
    let Some(group) = cat.schema.group("deployment") else {
        return Vec::new();
    };
    let mut walk = Walk {
        cat,
        schema: cat.schema,
        deployment: &merged.node,
        packages: package_files(cat, merged),
        prefix,
        out: Vec::new(),
    };
    walk.group(&merged.node, group, "", &Inherited::top(), &[]);
    let mut out = walk.out;
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// What a field takes from the fields above it.
#[derive(Clone)]
struct Inherited {
    allowed: String,
    bound: String,
}

impl Inherited {
    fn top() -> Self {
        Inherited {
            allowed: BEST_EFFORT.to_string(),
            bound: "start".to_string(),
        }
    }

    fn under(&self, f: &Field) -> Self {
        Inherited {
            allowed: f.unrendered_allowed.clone().unwrap_or_else(|| self.allowed.clone()),
            bound: f.bound_at.clone().unwrap_or_else(|| self.bound.clone()),
        }
    }
}

struct Walk<'a> {
    cat: &'a Catalogue<'a>,
    schema: &'a Schema,
    deployment: &'a Node,
    /// `(file, package@version)` of every package the deployment uses.
    packages: Vec<(String, String)>,
    prefix: &'a str,
    out: Vec<FieldFact>,
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

impl Walk<'_> {
    fn group(&mut self, node: &Node, group: &Group, path: &str, up: &Inherited, skip: &[String]) {
        let Some(map) = node.as_map() else {
            self.leaf(node, &node.span, path, up);
            return;
        };
        for f in &group.fields {
            if skip.contains(&f.name) {
                continue;
            }
            let here = join(path, &f.name);
            let inherited = up.under(f);
            match map.get(f.name.as_str()) {
                Some(entry) => self.value(&entry.node, &entry.key_span, &f.ty, &f.keyed_by, &here, &inherited),
                None => self.absent(f, &here, &inherited, 0),
            }
        }
        // A key the schema does not know has been refused already; it is still
        // a leaf someone wrote.
        for (key, entry) in map {
            if skip.contains(key) || group.fields.iter().any(|f| &f.name == key) {
                continue;
            }
            self.leaf(&entry.node, &entry.key_span, &join(path, key), up);
        }
    }

    fn value(&mut self, node: &Node, key_span: &Span, ty: &Ty, keyed_by: &[String], path: &str, up: &Inherited) {
        match ty {
            Ty::Group(name) => match (self.schema.group(name), node.as_map()) {
                (Some(g), Some(m)) if !m.is_empty() => self.group(node, g, path, up, &[]),
                _ => self.leaf(node, key_span, path, up),
            },
            Ty::MapOf(inner) => match node.as_map() {
                Some(m) if !m.is_empty() => {
                    for (key, entry) in m {
                        self.value(&entry.node, &entry.key_span, inner, &[], &join(path, key), up);
                    }
                }
                _ => self.leaf(node, key_span, path, up),
            },
            Ty::ListOf(inner) if !keyed_by.is_empty() => {
                let (Ty::Group(name), Some(items)) = (inner.as_ref(), node.as_list()) else {
                    self.leaf(node, key_span, path, up);
                    return;
                };
                let Some(g) = self.schema.group(name) else {
                    self.leaf(node, key_span, path, up);
                    return;
                };
                for item in items {
                    let key: Vec<String> = keyed_by
                        .iter()
                        .map(|k| item.get(k).and_then(text_of).unwrap_or_default())
                        .collect();
                    let here = join(path, &key.join("->"));
                    let has_more = item
                        .as_map()
                        .is_some_and(|m| m.keys().any(|k| !keyed_by.contains(k)));
                    if has_more {
                        self.group(item, g, &here, up, keyed_by);
                    } else {
                        self.leaf(item, &item.span, &here, up);
                    }
                }
            }
            _ => self.leaf(node, key_span, path, up),
        }
    }

    /// A field nobody wrote: a row with its `absent-means` when it is never
    /// left to a target; the `never` fields of a group nobody wrote, below it.
    fn absent(&mut self, f: &Field, path: &str, up: &Inherited, depth: usize) {
        if up.allowed == "never"
            && let Some(means) = &f.absent_means
        {
            let bound = self.bound_at(path, &up.bound);
            self.out.push(FieldFact {
                path: path.to_string(),
                value: serde_json::Value::String(means.clone()),
                origin: "absent-means".to_string(),
                decided: self.decided(path),
                bound_at: bound,
                unrendered_allowed: up.allowed.clone(),
                consumed_by_compiler: consumed(path),
                at: None,
            });
            return;
        }
        if depth > 8 {
            return;
        }
        if let Ty::Group(name) = &f.ty
            && let Some(g) = self.schema.group(name)
        {
            for inner in &g.fields {
                self.absent(inner, &join(path, &inner.name), &up.under(inner), depth + 1);
            }
        }
    }

    fn leaf(&mut self, node: &Node, key_span: &Span, path: &str, up: &Inherited) {
        let bound = self.bound_at(path, &up.bound);
        self.out.push(FieldFact {
            path: path.to_string(),
            value: node.to_json(),
            origin: self.origin(key_span),
            decided: self.decided(path),
            bound_at: bound,
            unrendered_allowed: up.allowed.clone(),
            consumed_by_compiler: consumed(path),
            at: Some(super::build::at_of(self.prefix, key_span)),
        });
    }

    fn origin(&self, span: &Span) -> String {
        let file = span.file.as_str();
        self.packages
            .iter()
            .find(|(f, _)| f == file)
            .map_or_else(|| "deployment".to_string(), |(_, label)| label.clone())
    }

    fn decided(&self, path: &str) -> Option<serde_json::Value> {
        self.deployment
            .get("decided")
            .and_then(Node::as_map)
            .and_then(|m| m.get(path))
            .map(|e| e.node.to_json())
    }

    /// The narrowest of the schema's bind time, the engine's for a setting,
    /// and `decided.<path>.bound-at`.
    fn bound_at(&self, path: &str, schema: &str) -> String {
        let mut bound = schema.to_string();
        let segments: Vec<&str> = path.split('.').collect();
        if segments.len() >= 4 && segments[0] == "pools" && segments[2] == "settings" {
            let neutral = segments[3..].join(".");
            let engine = at(self.deployment, &format!("pools.{}.engine", segments[1])).and_then(text_of);
            if let Some(engine) = engine
                && let Lookup::Listed(token) = lookup(self.cat, &engine, "settings", &neutral)
            {
                let theirs = token.node.get("bound-at").and_then(text_of).unwrap_or_else(|| "start".to_string());
                bound = narrowest(&bound, &theirs);
            }
        }
        if let Some(said) = self
            .deployment
            .get("decided")
            .and_then(Node::as_map)
            .and_then(|m| m.get(path))
            .and_then(|e| e.node.get("bound-at"))
            .and_then(text_of)
        {
            bound = narrowest(&bound, &said);
        }
        bound
    }
}

fn consumed(path: &str) -> bool {
    let top = path.split('.').next().unwrap_or("");
    CONSUMED_BY_COMPILER.contains(&top)
}

/// The files of the packages a deployment uses, each with its label.
fn package_files(cat: &Catalogue, merged: &Merged) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for u in crate::serving::resolve::uses(&merged.node, cat.root.get("packages")) {
        for part in [u.package.get("shape"), u.package.get("decided")].into_iter().flatten() {
            let file = part.span.file.to_string();
            if !out.iter().any(|(f, _)| *f == file) {
                out.push((file, u.label()));
            }
        }
    }
    out
}

/// The entries of a map, by key, for a caller that only reads.
pub fn entries(node: Option<&Node>) -> Vec<(&String, &Node)> {
    node.and_then(Node::as_map)
        .map(|m: &Map| m.iter().map(|(k, e)| (k, &e.node)).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_narrower_bind_time_is_the_earlier() {
        assert_eq!(narrowest("live", "start"), "start");
        assert_eq!(narrowest("start", "step"), "start");
        assert_eq!(narrowest("request", "live"), "live");
    }

    /// Mutation, measured: leaving `revision` (or either other) out of
    /// `CONSUMED_BY_COMPILER` fails this test, and every render of a
    /// deployment that writes one is refused for a field no target writes.
    #[test]
    fn what_the_planner_reads_no_target_owes() {
        for path in ["revision.ramp", "revision.when-unknown", "if-it-will-not-start", "on-drift.counts"] {
            assert!(consumed(path), "{path}");
        }
        assert!(!consumed("route.pairs-within"));
        assert!(!consumed("callers.batch.rate.per-second"));
    }
}
