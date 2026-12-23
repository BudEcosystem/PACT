//! What the targets that start plain pods share: which of a pool's fields its
//! pods hold, the device-class groups one is started as, and the account of
//! every field left over — carried by a piece of `pact` the site runs, or left
//! out with why. No target is named here.

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::resolved::{FieldFact, PoolNode};
use serde_json::{Value, json};

use crate::contract::*;
use crate::harness::{CarrierRow, carriers, matches, piece_carries};
use crate::launch;
use crate::record::{CANNOT_CARRY, TargetRecord};
use crate::write::{Draft, Writer};

/// The pieces of `pact` tried, in order, for a field the objects do not hold.
const PIECES: [Piece; 5] = [Piece::Walker, Piece::Gateway, Piece::EngineAgent, Piece::Controller, Piece::Observer];

/// What this render has decided about the fields: written into its objects,
/// or already refused (so nothing else is said of them), with why a field of
/// a pool it rendered was not written.
#[derive(Default)]
pub(super) struct Said {
    pub written: BTreeSet<String>,
    pub refused: Vec<String>,
    pub why_not: BTreeMap<String, String>,
}

/// Which of pool `pool`'s fields, and of its works', the objects hold: what
/// its launch and settings write. `object` is what the target calls one.
pub(super) fn pool_fields(s: &Slice, w: &Writer, pool: &PoolNode, a: &launch::Assembled, object: &str, said: &mut Said) {
    let rd = s.resolved;
    let engine = &pool.engine.name;

    // Which of the pool's fields the objects hold.
    let unspelled: BTreeSet<&str> = a.unspelled.iter().map(String::as_str).collect();
    let prefix = format!("pools.{}", pool.name);
    let restart = pool.unit.fails_as.as_deref().map(|v| (v, s.record.spelling("fails-as", v, "restart-policy")));
    for f in rd.fields.iter().filter(|f| matches(&prefix, &f.path)) {
        let rest = &f.path[prefix.len() + 1..];
        let why = if let Some(why) = a.unwritten(rest) {
            Some(why.to_string())
        } else if let Some(neutral) = rest.strip_prefix("settings.") {
            unspelled.contains(neutral).then(|| format!("engine '{engine}' spells no name for setting '{neutral}'"))
        } else if rest == "unit.fails-as" {
            match restart {
                Some((v, None)) => Some(format!("{} spells no restart policy for `fails-as: {v}`", w.record().file)),
                _ => None,
            }
        } else if ["engine", "models", "can-run", "runs", "settings", "unit", "runs-on.devices"].iter().any(|k| matches(k, rest))
            || (rest == "precision" && f.value.as_str() == Some("checkpoint"))
        {
            None
        } else if matches("runs-on.keep-together", rest) {
            Some(format!("the fields {object} places its pods by are not in the sources it was read from"))
        } else if matches("runs-on.sharing", rest) {
            Some("a pod asks for whole devices".to_string())
        } else {
            Some(format!("{object} starts engine '{engine}' with its launch and settings only, and nothing there writes it"))
        };
        match why {
            None => {
                said.written.insert(f.path.clone());
            }
            Some(why) => {
                said.why_not.insert(f.path.clone(), why);
            }
        }
    }
    for wk in &pool.runs {
        let work = format!("work.{wk}");
        for f in rd.fields.iter().filter(|f| matches(&work, &f.path)) {
            match a.work_unwritten(&f.path[work.len() + 1..]) {
                Some(why) => {
                    said.why_not.insert(f.path.clone(), why.to_string());
                }
                None => {
                    said.written.insert(f.path.clone());
                }
            }
        }
    }
}

/// How many members of `pool` may be extra, and how many missing, while they
/// are replaced, written through `update-extra` and `update-missing`.
pub(super) fn updates(w: &mut Writer, d: &mut Draft, pool: &PoolNode, said: &mut Said) {
    let Some(u) = &pool.updates else { return };
    for (slot, leaf, n) in [("update-extra", "extra-at-most", u.extra_at_most), ("update-missing", "missing-at-most", u.missing_at_most)] {
        w.set(d, slot, &[], json!(n));
        said.written.insert(format!("pools.{}.updates.{leaf}", pool.name));
    }
}

/// Each device-class group of `pool`: its class, and the count it starts at.
pub(super) fn class_groups(pool: &PoolNode) -> Vec<(Option<String>, Option<i64>)> {
    if pool.assignment.is_empty() {
        vec![(pool.engine.key.device_class.clone(), pool.replicas.as_ref().and_then(|r| r.at_least))]
    } else {
        pool.assignment
            .iter()
            .map(|g| (Some(g.class.clone()), g.members_at_least.or_else(|| pool.replicas.as_ref().and_then(|r| r.at_least))))
            .collect()
    }
}

/// Every field this render did not write: read when written, carried by a
/// piece the site runs that can carry it, or — when it was this target's to
/// write — left out with why (the harness refuses a `never` one). A field
/// given to another target of the set is left to it.
pub(super) fn the_rest(s: &Slice, w: &mut Writer, said: &Said) {
    let rows = carriers();
    let target = s.target;
    for f in s.resolved.fields.iter().filter(|f| !f.consumed_by_compiler) {
        if said.refused.iter().any(|r| matches(r, &f.path)) {
            continue;
        }
        if said.written.contains(&f.path) {
            w.read(&f.path);
            continue;
        }
        if let Some(piece) = carrier(s, &rows, f).filter(|_| s.assigned.contains(&f.path) || s.unassigned.contains(&f.path) || said.why_not.contains_key(&f.path)) {
            w.carried(&f.path, piece, &format!("{target} has no field for it; the {} carries it", piece.word()));
            continue;
        }
        if let Some(why) = said.why_not.get(&f.path) {
            w.unrendered(&f.path, why);
        } else if s.assigned.contains(&f.path) {
            w.unrendered(&f.path, &format!("{target} has no field for it, and no piece this site runs carries it"));
        }
    }
}

/// The first piece the site runs that `spec/serving-fit.yaml` lets carry `f`.
fn carrier(s: &Slice, rows: &[CarrierRow], f: &FieldFact) -> Option<Piece> {
    PIECES.into_iter().find(|p| s.profile.contains(p) && piece_carries(rows, *p, f))
}

/// The value at a dotted path, with no places in it.
pub(super) fn get<'v>(v: &'v Value, dotted: &str) -> Option<&'v Value> {
    dotted.split('.').filter(|k| !k.is_empty()).try_fold(v, |here, k| here.get(k))
}

pub(super) fn lacks(record: &TargetRecord, what: &str, add: &str) -> Refusal {
    Refusal::new(
        CANNOT_CARRY,
        format!("{} lists no {what}", record.file),
        format!("{what}, with where it was read"),
        String::new(),
        format!("Add {add} to {}.", record.file),
    )
    .at(record.file.clone())
}
