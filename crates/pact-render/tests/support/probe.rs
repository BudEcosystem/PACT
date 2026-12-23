//! A renderer for tests only: it names no real target, and what it writes is
//! a script each test chooses, so every rule of the harness can be driven.

use pact_render::{Description, Lock, Mode, Object, ObservedSlice, Refusal, Renderer, Slice, TargetKind, TargetRecord, Writer};

pub type Script = fn(&Slice, &Lock, Mode, &mut Writer);

pub struct Probe {
    pub id: &'static str,
    pub kind: TargetKind,
    pub modes: &'static [Mode],
    pub script: Script,
}

/// The slots, objects and co-writers the probe's scripts use.
pub const SLOTS: [&str; 4] = ["replicas", "pod-template", "scaler-off", "ready"];

impl Renderer for Probe {
    fn id(&self) -> &'static str {
        self.id
    }

    fn version(&self) -> u32 {
        1
    }

    fn kind(&self) -> TargetKind {
        self.kind
    }

    fn modes(&self) -> &'static [Mode] {
        self.modes
    }

    fn describe(&self, record: &TargetRecord) -> Result<Description, Vec<Refusal>> {
        let missing: Vec<Refusal> = SLOTS
            .iter()
            .filter(|s| !record.slots.contains_key(**s))
            .map(|s| Refusal::new("serving/a-target-that-cannot-carry-it", format!("no slot {s}"), "", "", ""))
            .collect();
        if !missing.is_empty() {
            return Err(missing);
        }
        Ok(Description {
            slots: SLOTS.iter().map(|s| s.to_string()).collect(),
            objects: vec!["workload".into()],
            modes: self.modes.to_vec(),
            co_writers: vec!["scaler".into()],
        })
    }

    fn render(&self, slice: &Slice, lock: &Lock, mode: Mode, w: &mut Writer) {
        (self.script)(slice, lock, mode, w);
    }

    fn observe(&self, objects: &[Object], _record: &TargetRecord) -> ObservedSlice {
        let mut o = ObservedSlice::default();
        let off = objects.iter().all(|ob| match &ob.body {
            pact_render::Body::Manifest(v) => v.pointer("/spec/scaling/off").and_then(|x| x.as_str()) == Some("true"),
            pact_render::Body::Text { .. } => true,
        });
        let state = if off { pact_render::CoWriterState::Disabled } else { pact_render::CoWriterState::Enabled };
        o.co_writers.push(("scaler".to_string(), state));
        o
    }
}

/// The probe's record: two modes, one co-writer turned off by a setting,
/// slots with two alternatives by version, and the pod template's substrate.
pub const RECORD: &str = r#"
description: A target for testing the harness, and nothing else.
build: {version: "2.0"}
renderer: probe
substrate: kubernetes
objects:
  workload: {api-version: "example.test/v1", kind: Workload, read-from: "unverified: a target made up for tests"}
modes:
  native: {carries: ["pools.*", "work.*", "replicas.**"], loses: []}
  staged: {carries: ["pools.*"], loses: ["one object per pool, with nothing between them"]}
co-writers:
  scaler: {touches: ["replicas.pools.*"], disabled-by: setting, slot: scaler-off, value: "true", read-from: "unverified: a target made up for tests"}
rollout-coupling: all-workers
limits:
  name-length: {value: "40", says: "names are at most forty characters", read-from: "unverified: a target made up for tests"}
slots:
  replicas:
    - {path: replicas, within: spec, versions: ">=2.0", read-from: "unverified: a target made up for tests"}
    - {path: count, within: spec, versions: "<2.0", read-from: "unverified: a target made up for tests"}
  pod-template:
    - {path: template, within: spec, read-from: "unverified: a target made up for tests"}
  scaler-off:
    - {path: scaling.off, within: spec, read-from: "unverified: a target made up for tests"}
  ready:
    - {path: status.ready, read-from: "unverified: a target made up for tests"}
supplies:
  node-rank: {as: "$(NODE_RANK)", read-from: "unverified: a target made up for tests"}
  leader-address: {as: "$(LEADER)", read-from: "unverified: a target made up for tests"}
  leader-port: {as: "$(LEADER_PORT)", read-from: "unverified: a target made up for tests"}
"#;
