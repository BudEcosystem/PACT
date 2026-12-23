//! **What a StormService says back** (plan §5.7): each role read as a unit
//! — its pool's unit id and its pool from the standard labels, the revision
//! label, the fence generation it was rendered under (`pact/generation`),
//! whether the engine agent drained it (`pact/drained: yes`, never written
//! by a renderer), the role's name, the object's mode and the role's count —
//! and each co-writer's state. A StormService's status fields are not in the
//! clone (its API types are pruned; the design document names a status of
//! replicas without its field names), so ready replicas and restarts are
//! left unknown. Every place is found through the record's own slots, so a record
//! that moves a field moves where it is read back from too.

use pact_loader::serving::resolved::ids;
use serde_json::Value;

use crate::contract::{Body, CoWriterState, Object, ObservedSlice, ObservedUnit};
use crate::names;
use crate::record::TargetRecord;

use super::OBJECT;

/// The value at a dotted path, `[]` stripped (the caller walks lists).
fn at<'v>(v: &'v Value, path: &str) -> Option<&'v Value> {
    path.split('.').filter(|s| !s.is_empty()).try_fold(v, |here, key| here.get(key.trim_end_matches("[]")))
}

/// Slot `name`'s full path, and that path below `within`.
fn place(record: &TargetRecord, name: &str) -> Option<String> {
    record.slot(name).ok().map(|s| s.full())
}

fn below(full: &str, prefix: &str) -> String {
    full.strip_prefix(prefix).unwrap_or(full).trim_start_matches('.').to_string()
}

/// Read `objects` back.
pub fn observe(objects: &[Object], record: &TargetRecord) -> ObservedSlice {
    let kind = record.objects.get(OBJECT).map(|k| k.kind.clone()).unwrap_or_default();
    let roles_at = place(record, "roles").unwrap_or_default();
    let in_role = format!("{roles_at}[]");
    let rel = |slot: &str| place(record, slot).map(|full| below(&full, &in_role));
    let (name_at, replicas_at, template_at) = (rel("role-name"), rel("role-replicas"), rel("role-template"));
    let labels_at = record.slot("role-label").ok().and_then(|s| s.within).unwrap_or_default();
    let mode_at = place(record, "mode");
    let mut out = ObservedSlice::default();
    for ob in objects.iter().filter(|o| o.kind == kind) {
        let Body::Manifest(v) = &ob.body else {
            continue;
        };
        let mode = mode_at.as_deref().and_then(|p| at(v, p)).and_then(Value::as_str).map(str::to_string);
        let roles = at(v, &roles_at).and_then(Value::as_array).cloned().unwrap_or_default();
        for role in &roles {
            let text = |p: &Option<String>| p.as_deref().and_then(|p| at(role, p)).and_then(Value::as_str).map(str::to_string);
            let labels = template_at.as_deref().and_then(|t| at(role, t)).and_then(|t| at(t, &labels_at));
            let label = |k: &str| labels.and_then(|l| l.get(k)).and_then(Value::as_str).map(str::to_string);
            let unit = match (label(names::DEPLOYMENT), label(names::POOL)) {
                (Some(d), Some(p)) => ids::unit(&d, &p),
                _ => label(names::UNIT).unwrap_or_default(),
            };
            out.units.push(ObservedUnit {
                unit,
                revision: names::stamped(v, labels, names::REVISION),
                role: text(&name_at),
                mode: mode.clone(),
                drained: label(names::DRAINED).as_deref() == Some("yes"),
                replicas: replicas_at.as_deref().and_then(|p| at(role, p)).and_then(Value::as_i64),
                pool: label(names::POOL),
                generation: names::stamped(v, labels, names::GENERATION).and_then(|g| g.parse().ok()),
                ready: None,
                restarts: None,
                started_at: None,
                rotations: None,
            });
        }
    }
    out.units.sort_by(|a, b| (&a.unit, &a.role).cmp(&(&b.unit, &b.role)));
    for cw in &record.co_writers {
        // Turned off by leaving its objects out: on when the cluster has one.
        // Turned off by a slot: on unless that slot holds its value in every
        // object. A co-writer with neither has no switch, and is on.
        let enabled = match (cw.disabled_by.as_str(), &cw.slot) {
            ("omitting", _) => {
                let theirs = record.objects.get(&cw.name).map(|k| k.kind.clone());
                theirs.is_some_and(|k| objects.iter().any(|o| o.kind == k))
            }
            ("setting", Some(slot)) => {
                let path = place(record, slot);
                let want = cw.value.clone().unwrap_or_default();
                !objects.iter().filter(|o| o.kind == kind).all(|o| match (&o.body, &path) {
                    (Body::Manifest(v), Some(p)) => at(v, p).is_some_and(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string) == want),
                    _ => false,
                })
            }
            _ => true,
        };
        out.co_writers.push((cw.name.clone(), if enabled { CoWriterState::Enabled } else { CoWriterState::Disabled }));
    }
    out.co_writers.sort_by(|a, b| a.0.cmp(&b.0));
    out
}
