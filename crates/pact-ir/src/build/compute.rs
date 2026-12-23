//! **L5 and L6, observed** (docs/102 §7.1 rows L5–L6, §7.5's last table;
//! plan §4.7). Owner: slice S7.
//!
//! L5 is the model as an engine computes it — its layers, its blocks, its
//! routed experts; L6 is what the engine ran it with — the graphs it
//! captured, the batch sizes it saw, its kernels. Both are **observed, never
//! authored**: no schema field describes a kernel or a captured graph. A
//! graph is captured because a setting asked for it, so the lever at these
//! levels is a setting, a record or an artefact (a rewrite's settings patch),
//! never a hand-written kernel graph.
//!
//! What this step adds, for every pool the deployment runs:
//!
//! | Node | Id | From |
//! |---|---|---|
//! | L5, one per model the pool loads (one per part, for a model served as parts) | `<pool id>/model/<model>`, `<pool id>/model/<model>/part/<part>` | the model row (`facts:`, `parts:`), the engine's `describe` (its tokens, as `described`), the profile's `model:` (as `observed`) |
//! | L6 graphs, when the profile observed graphs or batch sizes | `<pool id>/graphs` | the profile's `graphs:` (as `observed.graphs`, with `largest`, the largest size captured) and `batch-sizes:` (as `observed.batch-sizes`, with `seen-as-text`, the sizes seen written as a setting is), and `keyed-to`: the settings as running, each with the L4 unit holding the setting that asked for it (`unit`, `setting`) |
//! | L6 kernel, one per kernel the profile names | `<pool id>/kernel/<name>` | the profile's `kernels:` (the name is opaque: nothing branches on it) |
//!
//! Lowerings, all `exact`: the pool's L4 unit (`<pool id>/unit`, when the
//! IR holds it) → its L5 nodes; each L5 node → the pool's L6 nodes. Every
//! node's status is its level's (`observed`), and a node the profile
//! contributed to names the profile by its content (`observed:profile:sha256:…`,
//! [`Profile::name`]), never by the file it was read from; a refusal of a
//! profile carries no file either (the command line points it at the file).
//!
//! A profile is held to what it profiles (rule
//! `ir/a-profile-of-another-engine`): a profile of another deployment is
//! refused and read for nothing; a pool's profile whose engine is not the
//! pool's, or whose build is not the engine record's, is refused and that
//! pool gets **no L5 or L6 node at all** — a model shape or a graph observed
//! on another build says nothing of this one; a pool the deployment does not
//! have is refused.

use std::collections::BTreeMap;

use pact_loader::serving::resolved::PoolNode;
use serde_json::{Map, Value, json};

use super::Inputs;
use crate::Refusal;
use crate::ir::{A_PROFILE_OF_ANOTHER_ENGINE, Ir, Level, Lowering, Node, Obligation, Status, interfaces_of};
use crate::profile::{PoolProfile, Profile};

/// The op an L5 node is: the model, as computed. Two op names are spelt
/// here, never three (`there_is_one_kernel_table`); both are rows of
/// `spec/kernel.yaml`.
const L5_OP: &str = "actor.model";
/// The op an L6 node is: what the engine runs — a captured graph or a
/// kernel.
const L6_OP: &str = "actor.program";

pub(crate) fn build(inputs: &Inputs, ir: &mut Ir) {
    let rd = inputs.deployment;
    let profile = inputs.profile.filter(|p| of_this_deployment(p, &rd.deployment, ir));
    if let Some(p) = profile {
        for name in p.pools.keys() {
            if !rd.pools.iter().any(|pool| pool.name == *name && !pool.outside) {
                ir.refusals.push(
                    Refusal::new(
                        A_PROFILE_OF_ANOTHER_ENGINE,
                        format!("the profile {} observed a pool '{name}', and '{}' runs no pool of that name", p.name(), rd.deployment),
                        format!("a profile of the pools of '{}'", rd.deployment),
                        format!("its pools: {}", pool_names(&rd.pools)),
                        "Profile the deployment's own pools, or leave this one out of the profile.",
                    )
                    .on(format!("pools.{name}")),
                );
            }
        }
    }
    for pool in rd.pools.iter().filter(|p| !p.outside) {
        let observed = match profile.and_then(|p| p.pools.get(&pool.name).map(|pp| (p, pp))) {
            Some((p, pp)) => match another_engine(pool, pp) {
                Some(why) => {
                    ir.refusals.push(
                        Refusal::new(
                            A_PROFILE_OF_ANOTHER_ENGINE,
                            format!("the profile {} observed pool '{}' {why}", p.name(), pool.name),
                            format!("a profile of '{}'", engine_at(&pool.engine.name, pool.engine.build.as_deref())),
                            format!("a profile of '{}'", engine_at(&pp.engine, pp.build.as_deref())),
                            "Profile the pool as it runs now, on its own engine and build; until then nothing is \
                             known of its model as computed or what it ran.",
                        )
                        .on(format!("pools.{}", pool.name)),
                    );
                    continue;
                }
                None => Some((p, pp)),
            },
            None => None,
        };
        let mut l5 = model_nodes(inputs, pool, observed);
        let l6 = observed.map(|(p, pp)| program_nodes(pool, p, pp)).unwrap_or_default();
        if l6.is_empty() {
            for n in &mut l5 {
                n.attrs.insert(super::lower::LEAF_ATTR.into(), json!("no profile observed what the engine ran it with, so nothing at L6 is known"));
            }
        }
        let unit = pool.unit.id.clone();
        let l5_ids: Vec<String> = l5.iter().map(|n| n.id.clone()).collect();
        let l6_ids: Vec<String> = l6.iter().map(|n| n.id.clone()).collect();
        if !l5_ids.is_empty() && ir.node(&unit).is_some() {
            let mut l = Lowering::new(format!("{unit}=>model"), unit.clone(), l5_ids.clone(), Obligation::Exact);
            l.assumes.push(format!("the engine '{}' runs the pool's models", engine_at(&pool.engine.name, pool.engine.build.as_deref())));
            ir.lowerings.push(l);
        }
        if !l6_ids.is_empty() {
            for from in &l5_ids {
                let mut l = Lowering::new(format!("{from}=>program"), from.clone(), l6_ids.clone(), Obligation::Exact);
                if let Some((p, _)) = observed {
                    l.assumes.push(format!("observed in {}", p.name()));
                }
                ir.lowerings.push(l);
            }
        }
        ir.nodes.extend(l5);
        ir.nodes.extend(l6);
    }
}

/// Whether `p` is a profile of `deployment`; a refusal pushed when it is not.
fn of_this_deployment(p: &Profile, deployment: &str, ir: &mut Ir) -> bool {
    if p.deployment == deployment {
        return true;
    }
    ir.refusals.push(
        Refusal::new(
            A_PROFILE_OF_ANOTHER_ENGINE,
            format!("the profile {} is of the deployment '{}'", p.name(), p.deployment),
            format!("a profile of '{deployment}'"),
            format!("a profile of '{}'", p.deployment),
            format!("Profile '{deployment}' itself; nothing observed of '{}' is read into its graph.", p.deployment),
        )
        .on("deployment"),
    );
    false
}

/// Why `pp` was not observed on `pool`'s engine: another engine, or another
/// build of it. `None` when it was. A profile that names no build is held to
/// the engine alone; a record that names no build cannot be told apart from
/// one, so only two builds both written can differ.
fn another_engine(pool: &PoolNode, pp: &PoolProfile) -> Option<String> {
    if pp.engine != pool.engine.name {
        return Some(format!("running on the engine '{}', and the pool runs on '{}'", pp.engine, pool.engine.name));
    }
    match (&pp.build, &pool.engine.build) {
        (Some(seen), Some(record)) if seen != record => Some(format!(
            "running build '{seen}' of '{}', and the engine record describes build '{record}'",
            pp.engine
        )),
        _ => None,
    }
}

fn engine_at(engine: &str, build: Option<&str>) -> String {
    match build {
        Some(b) => format!("{engine}@{b}"),
        None => engine.to_string(),
    }
}

fn pool_names(pools: &[PoolNode]) -> String {
    let names: Vec<String> = pools.iter().filter(|p| !p.outside).map(|p| format!("'{}'", p.name)).collect();
    if names.is_empty() { "none".to_string() } else { names.join(", ") }
}

fn node(id: String, level: Level, op: &str) -> Node {
    let mut n = Node::new(id, level, "serving", op, level.status().unwrap_or(Status::Observed));
    n.interfaces = interfaces_of(op);
    n
}

/// L5: one node per model the pool loads, or per part of a model served as
/// parts.
fn model_nodes(inputs: &Inputs, pool: &PoolNode, observed: Option<(&Profile, &PoolProfile)>) -> Vec<Node> {
    let rd = inputs.deployment;
    let described = described(inputs, pool);
    let mut out = Vec::new();
    for model in &pool.models {
        let row = inputs.catalogue.model(model);
        let facts: BTreeMap<String, String> = rd.models.iter().find(|m| m.name == *model).map(|m| m.facts.clone()).unwrap_or_default();
        let parts: Vec<(String, Option<String>)> = row
            .and_then(|r| r.get("parts"))
            .and_then(pact_doc::Node::as_map)
            .map(|m| {
                m.iter()
                    .map(|(part, e)| (part.clone(), e.node.get("does").and_then(pact_doc::Node::as_str).map(|s| s.trim().to_string())))
                    .collect()
            })
            .unwrap_or_default();
        let base = format!("{}/model/{model}", pool.id);
        let wholes: Vec<(String, Option<String>, Option<String>)> = if parts.is_empty() {
            vec![(base, None, None)]
        } else {
            parts.into_iter().map(|(part, does)| (format!("{base}/part/{part}"), Some(part), does)).collect()
        };
        for (id, part, does) in wholes {
            let mut n = node(id, Level::L5, L5_OP);
            // V14: the model as computed answers as the model.
            n.origin = vec![super::upper::MODEL_ORIGIN.to_string()];
            n.kind = does.clone();
            n.attrs.insert("model".into(), json!(model));
            if let Some(part) = &part {
                n.attrs.insert("part".into(), json!(part));
            }
            if !facts.is_empty() {
                n.attrs.insert("facts".into(), json!(facts));
            }
            if let Some(d) = &described {
                n.attrs.insert("described".into(), d.clone());
            }
            n.provenance.spec = Some(match &part {
                Some(p) => format!("models.{model}.parts.{p}"),
                None => format!("models.{model}"),
            });
            if let Some((p, pp)) = observed
                && let Some(shape) = &pp.model
            {
                let mut o = Map::new();
                if let Some(l) = shape.layers {
                    o.insert("layers".into(), json!(l));
                }
                if !shape.blocks.is_empty() {
                    o.insert("blocks".into(), json!(shape.blocks));
                }
                if let Some(e) = shape.experts {
                    o.insert("experts".into(), json!({"routed": e.routed, "active": e.active}));
                }
                n.attrs.insert("observed".into(), Value::Object(o));
                n.provenance.observed = Some(format!("observed:{}", p.name()));
            }
            out.push(n);
        }
    }
    out
}

/// What the pool's engine said of itself when it started (`describe`), when
/// one was given for its engine and build: its tokens, by section.
fn described(inputs: &Inputs, pool: &PoolNode) -> Option<Value> {
    let d = inputs.describe.iter().find(|d| {
        d.engine == pool.engine.name && pool.engine.build.as_deref().is_none_or(|b| b == d.build)
    })?;
    Some(json!({"engine": engine_at(&d.engine, Some(&d.build)), "tokens": d.tokens}))
}

/// L6: the pool's graphs node (with the batch sizes seen) and one node per
/// kernel, all from the profile.
fn program_nodes(pool: &PoolNode, p: &Profile, pp: &PoolProfile) -> Vec<Node> {
    let observed = format!("observed:{}", p.name());
    let mut out = Vec::new();
    if pp.graphs.is_some() || pp.batch_sizes.is_some() {
        let mut n = node(format!("{}/graphs", pool.id), Level::L6, L6_OP);
        let mut o = Map::new();
        if let Some(g) = &pp.graphs {
            o.insert(
                "graphs".into(),
                json!({"captured": g.captured, "mode": g.mode, "sizes": g.sizes, "largest": pp.largest_size()}),
            );
        }
        if let Some(b) = &pp.batch_sizes {
            // `seen-as-text`: the same sizes written as a count-list setting
            // is written (`1, 2, 4`), so a settings patch can bind them as
            // they are (a pool's settings are text).
            let text: Vec<String> = b.seen.iter().map(u64::to_string).collect();
            o.insert(
                "batch-sizes".into(),
                json!({"samples": b.samples, "p50": b.p50, "p95": b.p95, "p99": b.p99, "seen": b.seen, "seen-as-text": text.join(", ")}),
            );
        }
        n.attrs.insert("observed".into(), Value::Object(o));
        n.attrs.insert("keyed-to".into(), keyed_to(pool, pp));
        n.origin = vec![super::upper::MODEL_ORIGIN.to_string()];
        n.provenance.observed = Some(observed.clone());
        out.push(n);
    }
    for k in &pp.kernels {
        let mut n = node(format!("{}/kernel/{}", pool.id, k.name), Level::L6, L6_OP);
        n.origin = vec![super::upper::MODEL_ORIGIN.to_string()];
        n.attrs.insert("observed".into(), json!({"share": k.share}));
        n.provenance.observed = Some(observed.clone());
        out.push(n);
    }
    out
}

/// Each setting as running, by its neutral name, with the L4 node that
/// holds the setting that asked for it: the pool's unit (a node of the IR;
/// a setting is an entry of its `settings` attribute, under `setting`),
/// the path and the value written — `written` null where the deployment
/// wrote none and the engine ran its own default.
fn keyed_to(pool: &PoolNode, pp: &PoolProfile) -> Value {
    let mut o = Map::new();
    for (name, running) in &pp.keyed_to {
        let setting = pool.engine.settings.iter().find(|s| s.neutral == *name);
        o.insert(
            name.clone(),
            json!({
                "running": running,
                "unit": pool.unit.id,
                "setting": setting.map(|s| s.neutral.clone()),
                "path": format!("pools.{}.settings.{name}", pool.name),
                "written": setting.map(|s| s.value.clone()),
            }),
        );
    }
    Value::Object(o)
}

#[cfg(test)]
mod tests {
    // The behaviour on a real catalogue is held by
    // `crates/pact-ir/tests/compute_*.rs` (on `tests/trees/serving-step-loop`);
    // here, what needs an IR the L4 step has (or has not) filled.
    use super::*;
    use crate::ir::Key;
    use pact_loader::serving::Catalogue;
    use pact_loader::serving::resolved::{EngineNode, ResolvedDeployment, UnitNode};

    const PROFILE: &str = "profile-version: 1\ndeployment: d\nsource: {harness: h, sample-size: 10}\npools:\n  p:\n    engine: e\n    build: \"1.0\"\n    graphs: {captured: yes, sizes: [1, 2]}\n    kernels: [{name: k, share: 0.5}]\n";

    fn deployment() -> ResolvedDeployment {
        let mut rd = ResolvedDeployment { deployment: "d".into(), ..ResolvedDeployment::default() };
        rd.pools.push(PoolNode {
            id: "d#pool/p".into(),
            name: "p".into(),
            engine: EngineNode { name: "e".into(), build: Some("1.0".into()), ..EngineNode::default() },
            models: vec!["m".into()],
            unit: UnitNode { id: "d#pool/p/unit".into(), ..UnitNode::default() },
            ..PoolNode::default()
        });
        rd
    }

    fn built(seed_unit: bool, profile: &str) -> Ir {
        let doc = pact_doc::Node::map(pact_doc::Map::new(), pact_diag::Span::whole_file("catalog.yaml"));
        let schema = pact_schema::Schema::default();
        let rd = deployment();
        let p = crate::profile::read(profile, "p.yaml").unwrap_or_else(|d| panic!("{d:?}"));
        let mut inputs = Inputs::new(Catalogue::new(&doc, &schema), &rd);
        inputs.profile = Some(&p);
        let mut ir = Ir::new("d", Key::default());
        if seed_unit {
            // The unit node as the L4 step writes it: its op read from the table.
            let op = crate::ir::spec_row("pools.p.unit").and_then(|r| r.op).unwrap_or_default();
            ir.nodes.push(Node::new("d#pool/p/unit", Level::L4, "serving", op, Status::Constrained));
        }
        build(&inputs, &mut ir);
        ir
    }

    /// The pool's L4 unit lowers to its L5 node, and the L5 node to its L6
    /// nodes, exactly; with no unit node in the IR, no lowering names one.
    ///
    /// Mutation, measured: dropping the `ir.node(&unit).is_some()` guard
    /// fails the second half; writing the L4 → L5 lowering `approximate`
    /// fails the first.
    #[test]
    fn the_unit_lowers_to_l5_and_l5_to_l6_exactly() {
        let ir = built(true, PROFILE);
        let down = ir.realised_by("d#pool/p/unit");
        assert_eq!(down.len(), 1);
        assert_eq!(down[0].to, vec!["d#pool/p/model/m".to_string()]);
        assert_eq!(down[0].obligation, Obligation::Exact);
        let l6 = ir.realised_by("d#pool/p/model/m");
        assert_eq!(l6.len(), 1);
        assert_eq!(l6[0].to, vec!["d#pool/p/graphs".to_string(), "d#pool/p/kernel/k".to_string()]);
        let ir = built(false, PROFILE);
        assert!(ir.realised_by("d#pool/p/unit").is_empty(), "no lowering from a unit the IR does not hold");
        assert!(ir.node("d#pool/p/model/m").is_some());
    }

    /// A profile of another build of the pool's engine is refused, and the
    /// pool has no L5 or L6 node at all.
    ///
    /// Mutation, measured: comparing the engine name only (ignoring the
    /// build) fails it.
    #[test]
    fn a_profile_of_another_build_leaves_the_pool_without_l5_or_l6() {
        let ir = built(true, &PROFILE.replace("build: \"1.0\"", "build: \"1.1\""));
        assert_eq!(ir.refusals.iter().filter(|r| r.rule == A_PROFILE_OF_ANOTHER_ENGINE).count(), 1);
        assert!(ir.nodes.iter().all(|n| n.level != Level::L5 && n.level != Level::L6));
        assert!(ir.lowerings.is_empty());
    }
}
