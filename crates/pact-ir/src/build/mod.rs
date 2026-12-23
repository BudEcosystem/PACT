//! **The IR builder** (docs/102 §7.1–§7.3, §7.6; plan §2.2, §4.1, §4.2, §4.7).
//!
//! Owner: the foundation wrote this file; it is shared after it (a change is
//! a request). Each part of the IR is built by the submodule its slice owns,
//! each given the whole [`Inputs`] and the IR so far, in this order:
//!
//! | Step | Submodule | Owner | Adds |
//! |---|---|---|---|
//! | 1 | `lower::build` | S1 | L2–L4, R and O from the resolved deployment; lowerings L2→L3→L4 |
//! | 2 | `upper::build` | S2 | L0 references and L1 calls from the workspace and its demand; L0→L1→L2 lowerings; the prompt-cache edge; a served loop |
//! | 3 | `compute::build` | S7 | L5 and L6 from the model row, `describe` and the profile; L4→L5→L6 lowerings |
//! | 4 | `choices::build` | S1 | a choice node per `decided.<path>` with `instead-of` |
//! | 5 | `legality::fill` | S1 | legality per node per render target |
//! | 6 | `costs::fill` | S2 | a demand vector, with provenance, on every node and edge |
//!
//! then [`crate::invariants::check`] (its refusals go inside the IR), every
//! node signed, everything sorted. The same inputs build a byte-identical IR
//! with the same digest.

use pact_control::agent::Describe;
use pact_control::demand::Demand;
use pact_control::observed::Observed;
use pact_doc::Node;
use pact_loader::serving::Catalogue;
use pact_loader::serving::lock::Lock;
use pact_loader::serving::resolved::ResolvedDeployment;
use pact_render::RenderSet;

use crate::ir::{Ir, Key};
use crate::profile::Profile;

pub(crate) mod choices;
pub(crate) mod compute;
pub(crate) mod costs;
pub(crate) mod legality;
pub(crate) mod lower;
pub(crate) mod upper;

/// A workspace whose agents are bound to the deployment, and what they ask
/// of their models.
pub struct WorkspaceInput<'a> {
    /// The workspace's name, as its binding names it.
    pub name: String,
    /// The loaded workspace.
    pub node: &'a Node,
    /// `sha256:` of the loaded workspace (`pact_doc::canonical::digest`),
    /// what an L0 reference and a binding's `served-as` hold.
    pub digest: String,
    /// What `pact demand` derived from its trace, one per (agent, model).
    pub demands: Vec<Demand>,
}

/// Everything the IR is built from.
pub struct Inputs<'a> {
    /// The checked catalogue the deployment belongs to.
    pub catalogue: Catalogue<'a>,
    pub deployment: &'a ResolvedDeployment,
    /// The deployment's lock, when it is locked.
    pub lock: Option<&'a Lock>,
    /// The deployment rendered on the targets asked for, when any were.
    pub renders: Option<&'a RenderSet>,
    pub observed: Option<&'a Observed>,
    pub workspace: Option<WorkspaceInput<'a>>,
    /// What each engine instance said of itself (`describe`).
    pub describe: Vec<Describe>,
    pub profile: Option<&'a Profile>,
}

impl<'a> Inputs<'a> {
    /// Inputs holding only the catalogue and the resolved deployment.
    pub fn new(catalogue: Catalogue<'a>, deployment: &'a ResolvedDeployment) -> Inputs<'a> {
        Inputs { catalogue, deployment, lock: None, renders: None, observed: None, workspace: None, describe: Vec::new(), profile: None }
    }
}

/// The IR's key: the resolved deployment's digest (what `pact compile`
/// prints as `digest`), the lock's digest, and the digest of every other
/// input the IR is built from ([`inputs_digest`]), so one key names one IR.
pub fn key(inputs: &Inputs) -> Key {
    Key {
        spec: pact_loader::serving::resolved::json::digest(inputs.deployment),
        lock: inputs.lock.map(|l| l.digest.clone()),
        inputs: inputs_digest(inputs),
    }
}

/// `sha256:` over every input besides the deployment and its lock that the
/// IR reads — the renders asked for (their targets' records included), the
/// observed state, each `describe`, the profile (by its content, never its
/// file's name), the workspace (its declared name and digest) and its
/// demand, and the deployment's measurement record — or `None` when it
/// reads none of them. Files are named by content, never by where they
/// were read from.
pub fn inputs_digest(inputs: &Inputs) -> Option<String> {
    let mut o = serde_json::Map::new();
    if let Some(r) = inputs.renders {
        o.insert("renders".into(), r.to_json());
    }
    if let Some(obs) = inputs.observed {
        o.insert("observed".into(), pact_control::observed::to_json(obs));
    }
    if !inputs.describe.is_empty() {
        let mut d: Vec<String> = inputs.describe.iter().map(|d| format!("{d:?}")).collect();
        d.sort();
        o.insert("describe".into(), serde_json::json!(d));
    }
    if let Some(p) = inputs.profile {
        o.insert("profile".into(), p.to_json());
    }
    if let Some(w) = &inputs.workspace {
        let mut demands: Vec<serde_json::Value> = w.demands.iter().map(Demand::to_json).collect();
        demands.sort_by_key(|v| v.to_string());
        o.insert("workspace".into(), serde_json::json!({"name": w.name, "digest": w.digest, "demands": demands}));
    }
    if let Some(m) = inputs.catalogue.measurement(&inputs.deployment.deployment) {
        o.insert("measurement".into(), m.to_json());
    }
    (!o.is_empty()).then(|| pact_loader::serving::resolved::json::digest_of(&serde_json::Value::Object(o)))
}

/// V15 down the chain: each lowering the builder wrote below L0 carries the
/// meters of every lowering into its `from` (what was metered above is
/// reported by what realises it, all the way down), in lowering order, with
/// an `assumes` saying so; a ceiling the agent keeps counting stays out.
/// The invariant then holds any lowering written otherwise — by hand, or a
/// rewrite's — to the same chain.
fn carry_meters(ir: &mut Ir) {
    let rank = |ir: &Ir, id: &str| ir.node(id).and_then(|n| n.level.rank()).unwrap_or(u8::MAX);
    let mut order: Vec<usize> = (0..ir.lowerings.len()).collect();
    order.sort_by_key(|&i| (rank(ir, &ir.lowerings[i].from), ir.lowerings[i].id.clone()));
    for i in order {
        let from = ir.lowerings[i].from.clone();
        if rank(ir, &from) == 0 {
            continue;
        }
        let inbound: std::collections::BTreeMap<String, String> = ir
            .lowerings
            .iter()
            .filter(|l| l.to.contains(&from))
            .flat_map(|l| l.meters.iter().map(|(k, v)| (k.clone(), v.clone())))
            .collect();
        let l = &mut ir.lowerings[i];
        let mut carried = Vec::new();
        for (word, meter) in inbound {
            if l.agent_counts.contains(&word) || l.meters.contains_key(&word) {
                continue;
            }
            l.meters.insert(word.clone(), meter);
            carried.push(word);
        }
        if !carried.is_empty() {
            l.assumes.push(format!("what realises '{from}' reports the meters of what is lowered onto it: {}", carried.join(", ")));
        }
    }
}

/// Build the IR of `inputs.deployment`.
pub fn build(inputs: &Inputs) -> Ir {
    let mut ir = Ir::new(inputs.deployment.deployment.clone(), key(inputs));
    lower::build(inputs, &mut ir);
    upper::build(inputs, &mut ir);
    compute::build(inputs, &mut ir);
    choices::build(inputs, &mut ir);
    legality::fill(inputs, &mut ir);
    costs::fill(inputs, &mut ir);
    crate::pushdown::annotate(&mut ir, inputs.deployment);
    carry_meters(&mut ir);
    ir.sign();
    let refusals = crate::invariants::check(&ir);
    ir.refusals.extend(refusals);
    ir.sort();
    ir
}
