//! **Graphs read back** into the observed slice (plan §5.7).
//!
//! From each object of the record's kind `graph` — as rendered, or as the
//! target returns it with a `status` — per component that is not the
//! frontend: the unit and its pool (from its pods' `pact/deployment` and
//! `pact/pool` labels), the revision label, the fence generation it was
//! rendered under (`pact/generation`), the component type as the role, the
//! mode the graph was rendered in, its replica count, its ready replicas,
//! and whether it is drained (no replicas, or `pact/drained: yes` on its
//! pods, which the engine agent sets and no renderer writes). The graph's
//! `status.observedGeneration` is the target's own generation.
//!
//! Ready replicas are the graph's per-component status,
//! `status.components.<component name>.readyReplicas` (read from dynamo
//! docs/fern/pages/reference/kubernetes-api/dynamo-graph-deployment.mdx:373
//! and :628), the component named through the record's `component-name`
//! slot. Restarts are not a count the graph's status carries (its
//! `status.restart` is the state of a requested restart, :383), so they are
//! left unknown.
//! A co-writer is `enabled` when a graph shows it as the record says it
//! would (`spellings.co-writers`: a component of the planner's type, or a
//! component carrying the scaling adapter's key), and `disabled` otherwise.
//!
//! Every path is read through the record's slots; inside a pod template, the
//! labels are where every pod template keeps them (`metadata.labels`).

use pact_loader::serving::resolved::ids::unit as unit_id;
use serde_json::Value;

use super::GRAPH;
use super::graph::MODE_ANNOTATION;
use crate::contract::{Body, CoWriterState, Object, ObservedSlice, ObservedUnit};
use crate::names::{DEPLOYMENT, DRAINED, GENERATION, POOL, REVISION, stamped};
use crate::record::TargetRecord;

fn segments(path: &str) -> Vec<String> {
    path.split('.').filter(|s| !s.is_empty()).map(|s| s.trim_end_matches("[]").to_string()).collect()
}

fn get<'v>(v: &'v Value, segs: &[String]) -> Option<&'v Value> {
    segs.iter().try_fold(v, |here, s| here.get(s))
}

/// The slot's path below its `within`, as segments.
fn below(record: &TargetRecord, slot: &str) -> Vec<String> {
    record.slot(slot).map(|s| segments(&s.path)).unwrap_or_default()
}

fn word(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).map(str::to_string)
}

/// Read `objects` of this target back.
pub fn observe(objects: &[Object], record: &TargetRecord) -> ObservedSlice {
    let mut o = ObservedSlice::default();
    let kind = record.objects.get(GRAPH).map(|k| k.kind.clone()).unwrap_or_default();
    let components_at = record.slot("components").map(|s| segments(&s.full())).unwrap_or_default();
    let annotations_at = record.slot("graph-annotation").ok().and_then(|s| s.within.clone()).map(|w| segments(&w)).unwrap_or_default();
    let type_at = below(record, "component-type");
    let name_at = below(record, "component-name");
    let replicas_at = below(record, "component-replicas");
    let pod_at = below(record, "component-pod-template");
    let roles_at = below(record, "component-roles");
    let role_pod_at = below(record, "role-pod-template");
    let front_type = record.spelling("frontend", "component", "component-type").map(str::to_string);
    let planner_type = record.spelling("co-writers", "planner", "component-type").map(str::to_string);
    let adapter_key = record.spelling("co-writers", "scaling-adapter", "key").map(str::to_string);
    let mut planner = false;
    let mut adapter = false;
    for ob in objects.iter().filter(|ob| ob.kind == kind) {
        let Body::Manifest(v) = &ob.body else { continue };
        if o.generation.is_none() {
            o.generation = get(v, &segments("status.observedGeneration")).map(|g| match g {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            });
        }
        let mode = word(get(v, &annotations_at).and_then(|a| a.get(MODE_ANNOTATION)));
        let Some(components) = get(v, &components_at).and_then(Value::as_array) else { continue };
        for c in components {
            let ty = word(get(c, &type_at));
            if ty.is_some() && ty == planner_type {
                planner = true;
            }
            if adapter_key.as_deref().is_some_and(|k| c.get(k).is_some()) {
                adapter = true;
            }
            if ty.is_some() && ty == front_type {
                continue;
            }
            let pod = get(c, &pod_at).or_else(|| {
                get(c, &roles_at)
                    .and_then(Value::as_array)
                    .and_then(|roles| roles.first())
                    .and_then(|r| get(r, &role_pod_at))
            });
            let labels = pod.and_then(|p| get(p, &segments("metadata.labels")));
            let label = |k: &str| word(labels.and_then(|l| l.get(k)));
            let (Some(d), Some(p)) = (label(DEPLOYMENT), label(POOL)) else { continue };
            let replicas = get(c, &replicas_at).and_then(Value::as_i64);
            let ready = word(get(c, &name_at))
                .and_then(|n| get(v, &segments("status.components")).and_then(|s| s.get(n.as_str())))
                .and_then(|s| s.get("readyReplicas"))
                .and_then(Value::as_i64);
            o.units.push(ObservedUnit {
                unit: unit_id(&d, &p),
                revision: stamped(v, labels, REVISION),
                role: ty,
                mode: mode.clone(),
                drained: replicas == Some(0) || label(DRAINED).as_deref() == Some("yes"),
                replicas,
                pool: Some(p),
                generation: stamped(v, labels, GENERATION).and_then(|g| g.parse().ok()),
                ready,
                restarts: None,
                started_at: None,
                rotations: None,
            });
        }
    }
    // A pool on several device classes is several components of one unit:
    // one entry, its replicas summed.
    o.units.sort_by(|a, b| a.unit.cmp(&b.unit));
    let mut merged: Vec<ObservedUnit> = Vec::new();
    for u in std::mem::take(&mut o.units) {
        match merged.last_mut() {
            Some(last) if last.unit == u.unit => {
                last.replicas = match (last.replicas, u.replicas) {
                    (Some(a), Some(b)) => Some(a + b),
                    (a, b) => a.or(b),
                };
                last.drained = last.drained && u.drained;
                last.ready = match (last.ready, u.ready) {
                    (Some(a), Some(b)) => Some(a + b),
                    _ => None,
                };
                last.generation = last.generation.min(u.generation);
            }
            _ => merged.push(u),
        }
    }
    o.units = merged;
    let state = |on: bool| if on { CoWriterState::Enabled } else { CoWriterState::Disabled };
    o.co_writers = vec![("planner".to_string(), state(planner)), ("scaling-adapter".to_string(), state(adapter))];
    o.co_writers.sort_by(|a, b| a.0.cmp(&b.0));
    o
}
