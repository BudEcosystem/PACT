//! **Dynamo**: a resolved deployment as `DynamoGraphDeployment`
//! objects (docs/102 §9.1, plan §8.2).
//!
//! Everything this module knows of Dynamo is in its record,
//! `records/render-targets/dynamo.yaml`: the object's interface version and
//! kind, every field path it writes (`slots:`), the target's own writers of a
//! replica count (`co-writers:`), and how Dynamo spells the catalogue's names
//! (`spellings:` — each engine's backend, each kind of work's component type,
//! each scorer's router mode, each level's pack domain, the frontend, the
//! values of never fields a graph holds by how it runs). The Rust here is how
//! a deployment becomes graphs; it branches on resolved names and the
//! record's spellings, never on an engine.
//!
//! | Mode | What it writes |
//! |---|---|
//! | native | one graph: a frontend and one component per pool (and device class), when every pool's engine spells the same backend, every kind of work spells a component type, and every step between pools is per request |
//! | staged | one graph per engine family, each with its own frontend; what passes between graphs is carried by `pact`'s walker |
//!
//! | Module | What it is |
//! |---|---|
//! | [`plan`] | which graphs, which pools in each, and each pool's component type |
//! | [`claims`] | what becomes of every field: read, held, carried by a piece, left out, or refused |
//! | [`graph`] | the graphs written, and their ops |
//! | [`observe`] | graphs read back |

pub mod claims;
pub mod graph;
pub mod observe;
pub mod plan;

use crate::contract::{Description, Lock, Mode, Object, ObservedSlice, Refusal, Renderer, Slice};
use crate::record::{CANNOT_CARRY, TargetRecord};
use crate::write::Writer;

/// The built-in Dynamo renderer; a record names it with `renderer: dynamo`.
pub struct Dynamo;

/// The record's own slots this renderer writes through.
pub const SLOTS: [&str; 34] = [
    "pod-annotation",
    "init-container-limit",
    "component-runtime-version",
    "pod-init-containers",
    "init-container-name",
    "init-container-image",
    "init-container-restart-policy",
    "init-container-command",
    "init-container-args",
    "init-container-env",
    "init-env-name",
    "init-env-value",
    "init-env-field",
    "init-env-secret",
    "init-env-secret-key",
    "init-container-request",
    "init-container-mounts",
    "component-scaling-adapter",
    "component-shared-memory",
    "graph-annotation",
    "backend-framework",
    "topology-name",
    "components",
    "component-name",
    "component-type",
    "component-replicas",
    "component-pod-template",
    "component-node-count",
    "component-roles",
    "role-name",
    "role-replicas",
    "role-pod-template",
    "component-pack-domain",
    // Not a write: where a `verify` op reads the graph's readiness.
    "graph-state",
];

/// The object kind it writes.
pub const GRAPH: &str = "graph";

/// The target's own writers it leaves off.
pub const CO_WRITERS: [&str; 2] = ["planner", ADAPTER];
/// The one of them that owns the counts when something outside `pact` moves
/// them.
pub const ADAPTER: &str = "scaling-adapter";

impl Renderer for Dynamo {
    fn id(&self) -> &'static str {
        "dynamo"
    }

    fn version(&self) -> u32 {
        2
    }

    fn modes(&self) -> &'static [Mode] {
        &[Mode::Native, Mode::Staged]
    }

    fn describe(&self, record: &TargetRecord) -> Result<Description, Vec<Refusal>> {
        let mut slots: Vec<String> = SLOTS.iter().map(|s| (*s).to_string()).collect();
        slots.sort();
        let missing = |what: &str, name: &str, section: &str| {
            Refusal::new(
                CANNOT_CARRY,
                format!("{} lists no {what} '{name}'", record.file),
                format!("'{name}' under `{section}:`, with where it was read"),
                String::new(),
                format!("Add `{name}:` under `{section}:` in {}.", record.file),
            )
            .at(record.file.clone())
        };
        let mut refusals: Vec<Refusal> = slots
            .iter()
            .filter(|s| !record.slots.contains_key(s.as_str()))
            .map(|s| missing("slot", s, "slots"))
            .collect();
        if !record.objects.contains_key(GRAPH) {
            refusals.push(missing("object", GRAPH, "objects"));
        }
        for c in CO_WRITERS {
            if record.co_writer(c).is_none() {
                refusals.push(missing("co-writer", c, "co-writers"));
            }
        }
        for m in self.modes() {
            if record.mode(*m).is_none() {
                refusals.push(missing("mode", m.word(), "modes"));
            }
        }
        if !refusals.is_empty() {
            return Err(refusals);
        }
        Ok(Description {
            slots,
            objects: vec![GRAPH.to_string()],
            modes: self.modes().to_vec(),
            co_writers: CO_WRITERS.iter().map(|c| (*c).to_string()).collect(),
        })
    }

    fn render(&self, slice: &Slice, lock: &Lock, mode: Mode, w: &mut Writer) {
        graph::render(slice, lock, mode, w);
    }

    fn observe(&self, objects: &[Object], record: &TargetRecord) -> ObservedSlice {
        observe::observe(objects, record)
    }
}
