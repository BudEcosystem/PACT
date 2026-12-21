//! The members of a heterogeneous unit (`unit.members`, docs/102 §4.2, §7.6).
//!
//! A unit whose devices do different work — attention on some, the
//! feed-forward layers on others, handing activations on every layer — is
//! still **one unit**: one failure domain, one rollout, one count, one id
//! (`<d>#pool/<p>/unit`). Each member is a sub-node of it
//! (`<d>#pool/<p>/unit/member/<m>`) with the work it does, its machines,
//! devices and layout, and the cadence the engine's `unit-members.<m>` token
//! gives for how often it passes work on, resolved under the pool's
//! capability key. The edges between members are derived with the other unit
//! edges ([`crate::serving::edges`]); the layout check holds each member's
//! own layout to its own devices ([`crate::serving::fit`]), and the unit's
//! devices are the sum of its members'.

use super::{MemberNode, ids};
use crate::serving::capability;
use crate::serving::fit;
use crate::serving::{Catalogue, Merged, text_of, words};

/// The members of pool `pool`'s unit, sorted by id; empty for a unit of one
/// member.
pub fn members(cat: &Catalogue, merged: &Merged, pool: &str) -> Vec<MemberNode> {
    let Some(node) = merged
        .node
        .get("pools")
        .and_then(|p| p.get(pool))
    else {
        return Vec::new();
    };
    let key = super::tokens::capability_key(cat, merged, pool);
    let mut out: Vec<MemberNode> = fit::members(node)
        .into_iter()
        .map(|(name, m)| {
            let (pods, devices_per_pod) = fit::member_size(m);
            let cadence = key
                .as_ref()
                .and_then(|k| capability::found_under(cat, k, "unit-members", name))
                .and_then(|f| f.token.node.get("cadence").and_then(text_of));
            MemberNode {
                id: ids::member(&merged.name, pool, name),
                name: name.to_string(),
                runs: {
                    let mut r = words(m.get("runs"));
                    r.sort();
                    r.dedup();
                    r
                },
                pods,
                devices_per_pod,
                parallel: super::fields::entries(m.get("parallel"))
                    .into_iter()
                    .filter_map(|(k, v)| match v.value {
                        pact_doc::Value::Int(i) => Some((k.clone(), i)),
                        _ => None,
                    })
                    .collect(),
                cadence,
            }
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}
