//! **Field paths follow the target's version** (plan §5.2, §11): the same
//! deployment, rendered with the KServe record's `build.version` at 0.20 and
//! at 0.21 (temp copies of the record), is written through each slot's
//! alternative for that version — v1alpha1's or v1alpha2's, each citing its
//! own version's source — and the object entry the `service-object` slot
//! selects, so `apiVersion` follows. A version no alternative admits is
//! refused, naming the slot and the version.
//!
//! What the two KServe versions move: the conversion between them copies
//! every field PACT writes unchanged, so beside `apiVersion` the paths are
//! the same and each slot's citation is what changes; the test holds both.
//!
//! Mutations, measured:
//! - in `crates/pact-render/src/record.rs` `TargetRecord::slot`, the
//!   `versions:` check replaced by `true` (the first alternative always):
//!   `field_paths_follow_the_target_version` fails (0.21 writes
//!   `serving.kserve.io/v1alpha1`);
//! - in `crates/pact-render/src/targets/kserve.rs`, the object entry taken
//!   as a fixed `service-v1alpha2` instead of the slot's path:
//!   `field_paths_follow_the_target_version` fails (0.20 writes v1alpha2);
//! - the `let Some(object) = w.slot("service-object")… else { return }`
//!   falling back to a fixed entry instead of returning:
//!   `a_version_no_alternative_admits_is_refused_naming_the_slot` fails (an
//!   object is written for a version the record has no path for).

mod support;

use pact_loader::serving::Checked;
use pact_render::record::CANNOT_CARRY;
use pact_render::{Body, RenderSet, TargetRecord};
use serde_json::Value;
use support::*;

/// The KServe record of `examples/serving`, its `build.version` set to
/// `version`.
fn kserve_at(version: &str) -> TargetRecord {
    let text = std::fs::read_to_string(repo().join("examples/serving/records/render-targets/kserve.yaml")).unwrap();
    let line = "build: {version: \"0.21\"}";
    assert!(text.contains(line), "the example record builds 0.21");
    record("kserve", &text.replace(line, &format!("build: {{version: \"{version}\"}}")))
}

fn on(c: &Checked, d: &str, record: TargetRecord) -> RenderSet {
    let (rd, lock) = compile(c, d);
    let r = pact_render::renderer("kserve").unwrap();
    render(&rd, &lock, &[request("kserve", r, record, None)], &every_piece())
}

fn manifest(set: &RenderSet) -> Value {
    match &set.targets[0].objects[0].body {
        Body::Manifest(v) => v.clone(),
        Body::Text { .. } => panic!("a manifest"),
    }
}

#[test]
fn field_paths_follow_the_target_version() {
    let c = example();
    let old = kserve_at("0.20");
    let new = kserve_at("0.21");
    let (a, b) = (on(&c, "chat-b-pd", old.clone()), on(&c, "chat-b-pd", new.clone()));
    for set in [&a, &b] {
        assert!(!set.refused(), "{:#?}", set.targets[0].refusals);
    }
    let (va, vb) = (manifest(&a), manifest(&b));
    assert_eq!(va["apiVersion"], "serving.kserve.io/v1alpha1");
    assert_eq!(vb["apiVersion"], "serving.kserve.io/v1alpha2");

    // Every slot with an alternative per version resolves, at each version,
    // to the alternative citing that version's source.
    let mut versioned = 0;
    for (name, alts) in &new.slots {
        if alts.iter().all(|x| x.versions.is_none()) {
            continue;
        }
        versioned += 1;
        let (o, n) = (old.slot(name).unwrap(), new.slot(name).unwrap());
        assert_ne!(o.read_from, n.read_from, "slot '{name}' cites one source for both versions");
        let o_alt = alts.iter().find(|x| x.versions.as_deref() == Some("<0.21")).unwrap();
        let n_alt = alts.iter().find(|x| x.versions.as_deref() == Some(">=0.21")).unwrap();
        assert_eq!((o.path, n.path), (o_alt.path.clone(), n_alt.path.clone()), "slot '{name}'");
    }
    assert!(versioned >= 10, "the service's own slots are versioned ({versioned})");

    // The paths written are the alternatives' (here the same, the
    // conversion moving none of them), and only the version differs.
    let written = |s: &RenderSet| s.targets[0].written[0].1.clone();
    assert_eq!(written(&a), written(&b));
    let mut va = va;
    va["apiVersion"] = vb["apiVersion"].clone();
    assert_eq!(va, vb);
    assert_eq!(a.targets[0].slots_used, b.targets[0].slots_used);
}

#[test]
fn a_version_no_alternative_admits_is_refused_naming_the_slot() {
    let c = example();
    let set = on(&c, "chat-a", kserve_at("latest"));
    let t = &set.targets[0];
    let r = t.refusals.iter().find(|r| r.rule == CANNOT_CARRY).unwrap_or_else(|| panic!("{:#?}", t.refusals));
    assert!(r.fact.contains("slot 'service-object'") && r.fact.contains("latest"), "{}", r.fact);
    assert!(t.objects.is_empty(), "no object is written for a version the record has no path for");

    // One slot with no path for the version: that slot is named.
    let text = std::fs::read_to_string(repo().join("examples/serving/records/render-targets/kserve.yaml")).unwrap();
    let line = text.lines().find(|l| l.contains("within: spec.model, versions: \">=0.21\"") && l.contains("path: uri")).unwrap();
    let set = on(&c, "chat-a", record("kserve", &text.replace(line, "")));
    let r = set.targets[0].refusals.iter().find(|r| r.rule == CANNOT_CARRY).expect("refused");
    assert!(r.fact.contains("slot 'model-uri'") && r.fact.contains("0.21"), "{}", r.fact);
}
