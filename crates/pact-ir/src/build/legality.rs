//! **Render legality** (docs/102 §7.3 "Render legality"; plan §4.1). Owner:
//! slice S1.
//!
//! Per node and per render target the deployment was rendered on, read from
//! that target's render outcome ([`pact_render::Rendered`]) — never from a
//! target's name:
//!
//! - a node whose op is a plugin's (`plugin:<record>/<name>`) is
//!   `decomposes(<rewrite>)` when a rewrite record's `decomposes:` names its
//!   op (the first such rewrite by name), and `opaque` otherwise: it renders
//!   only through its engine's settings;
//! - any other node that renders (its op's interfaces hold `renderable`) is
//!   `refused(<rule>)` when a refusal of the target is about one of its spec
//!   paths, `unrendered` (with the target's why) when the target leaves one
//!   of them out, and `renders` otherwise.
//!
//! A node's spec paths are the rows of the fields table it holds
//! ([`super::lower::Lower::holders`]), `absent-means` rows included, so a
//! `never` field a target owes counts. A path matches a refusal's or an
//! unrendered row's path when one is the other or lies beneath it. No target
//! given: no legality at all.

use std::collections::{BTreeMap, BTreeSet};

use super::Inputs;
use super::lower::Lower;
use crate::ir::{Interface, Ir, Legal, Legality, plugin_op};

fn under(a: &str, b: &str) -> bool {
    a == b || a.starts_with(&format!("{b}.")) || b.starts_with(&format!("{a}."))
}

pub(crate) fn fill(inputs: &Inputs, ir: &mut Ir) {
    let Some(renders) = inputs.renders else {
        return;
    };
    if renders.targets.is_empty() {
        return;
    }
    let rd = inputs.deployment;
    let low = Lower::new(rd, ir);
    let mut paths: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for f in &rd.fields {
        for id in low.holders(&f.path).0 {
            paths.entry(id).or_default().insert(f.path.clone());
        }
    }
    let (records, _) = crate::rewrite::records(&inputs.catalogue);
    let mut decomposes: BTreeMap<String, String> = BTreeMap::new();
    let mut by_name: Vec<_> = records.iter().collect();
    by_name.sort_by(|a, b| a.name.cmp(&b.name));
    for r in by_name {
        if let Some(op) = &r.decomposes {
            decomposes.entry(op.trim().to_string()).or_insert_with(|| r.name.clone());
        }
    }
    for n in &mut ir.nodes {
        let plugin = plugin_op(&n.op).is_some();
        if !plugin && !n.interfaces.contains(&Interface::Renderable) {
            continue;
        }
        let mine = paths.get(&n.id).cloned().unwrap_or_default();
        for t in &renders.targets {
            let legal = if plugin {
                match decomposes.get(&n.op) {
                    Some(rewrite) => Legal::Decomposes { rewrite: rewrite.clone() },
                    None => Legal::Opaque,
                }
            } else if let Some(r) =
                t.refusals.iter().find(|r| r.path.as_deref().is_some_and(|p| mine.iter().any(|m| under(m, p))))
            {
                Legal::Refused { rule: r.rule.to_string() }
            } else if let Some(u) = t.unrendered.iter().find(|u| mine.iter().any(|m| under(m, &u.path))) {
                Legal::Unrendered { why: format!("`{}`: {}", u.path, u.why) }
            } else {
                Legal::Renders
            };
            n.legality.push(Legality { target: t.target.clone(), mode: Some(t.mode.word().to_string()), legal });
        }
    }
}
