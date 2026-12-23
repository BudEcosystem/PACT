//! `confirm(pool, describe)` (docs/102 §6.2, §6.4): what an engine reports
//! when it starts is held to everything the pool was resolved under — the
//! engine, the build, the platform, each token, and each verb a change of the
//! deployment names on the pool. Each miss is one refusal under
//! `serving/a-record-the-engine-does-not-bear-out`. The describe output is
//! built here by hand from the fixture's resolved pool (the file form is
//! held by `pact-cli`'s `describe_confirms_every_resolved_token_at_start`).
//!
//! Mutation, measured: `confirm_verbs` skipping the engine name fails
//! `another_engine_or_platform_is_refused`; comparing the platform's name
//! alone fails it too; `verbs_named` keeping a change that writes another
//! pool fails `a_change_is_held_to_the_pool_it_writes`; not de-duplicating
//! the verbs fails `every_token_listed_confirms` (two refusals for one verb).

mod support;

use std::collections::BTreeMap;

use camino::Utf8PathBuf;
use pact_control::agent::Describe;
use pact_control::agent::start::{DOES_NOT_BEAR_OUT, confirm, confirm_in, confirm_verbs, verbs_named};
use pact_loader::serving::resolved::{ChangeNode, ResolvedDeployment};

fn assist() -> ResolvedDeployment {
    let root = Utf8PathBuf::from_path_buf(support::repo().join("tests/trees/serving-agent")).unwrap();
    let c = support::checked(&root);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    support::compile(&c, "assist").0
}

/// What the pool's engine would report if the record were exactly true.
fn as_resolved(rd: &ResolvedDeployment) -> Describe {
    let p = rd.pool("together").unwrap();
    let mut tokens: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for t in &p.engine.tokens {
        tokens.entry(t.section.clone()).or_default().push(t.name.clone());
    }
    Describe {
        engine: p.engine.name.clone(),
        build: p.engine.key.build.clone().unwrap(),
        platform: p.engine.key.platform.as_ref().map(|pl| (pl.name.clone(), pl.version.clone().unwrap())),
        tokens,
        verbs: verbs_named(rd, "together"),
        ports: vec![],
    }
}

#[test]
fn every_token_listed_confirms() {
    let rd = assist();
    let d = as_resolved(&rd);
    assert_eq!(confirm(rd.pool("together").unwrap(), &d), Ok(()));
    assert_eq!(confirm_in(&rd, "together", &d), Ok(()));
    let twice = vec!["drain".to_string(), "drain".to_string()];
    assert_eq!(confirm_verbs(rd.pool("together").unwrap(), &twice, &d), Ok(()));
    let mut no_drain = d.clone();
    no_drain.verbs.retain(|v| v != "drain");
    assert_eq!(confirm_verbs(rd.pool("together").unwrap(), &twice, &no_drain).unwrap_err().len(), 1);
}

#[test]
fn another_engine_or_platform_is_refused() {
    let rd = assist();
    let mut d = as_resolved(&rd);
    d.engine = "another-engine".into();
    d.platform = Some(("device-runtime".into(), "13.0".into()));
    let refused = confirm(rd.pool("together").unwrap(), &d).unwrap_err();
    assert_eq!(refused.len(), 2, "{refused:?}");
    assert!(refused.iter().all(|r| r.rule == DOES_NOT_BEAR_OUT));
    assert!(refused[0].message().contains("another-engine"));
    assert!(refused[1].message().contains("13.0") && refused[1].message().contains("12.4"));
    d.platform = None;
    let none = confirm(rd.pool("together").unwrap(), &d).unwrap_err();
    assert!(none.iter().any(|r| r.available == "it reports no platform"));
}

#[test]
fn a_change_is_held_to_the_pool_it_writes() {
    let mut rd = assist();
    assert_eq!(verbs_named(&rd, "together"), ["adapters.load", "drain", "replace"]);
    let mut other = rd.pools[0].clone();
    other.name = "other".into();
    rd.pools.push(other);
    rd.changes.push(ChangeNode { does: "resize".into(), writes: Some("pools.other.unit".into()), ..ChangeNode::default() });
    assert!(!verbs_named(&rd, "together").contains(&"resize".to_string()));
    assert!(verbs_named(&rd, "other").contains(&"resize".to_string()));
    assert!(verbs_named(&rd, "other").contains(&"drain".to_string()), "a change that names no pool is every pool's");
    assert!(confirm_in(&rd, "nowhere", &as_resolved(&rd)).is_err());
}
