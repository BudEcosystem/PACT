//! **A package upgrade is a new revision** (docs/102 §8.6, plan §9 last row):
//! `tests/trees/serving-lock-upgrade/` lays `pd-split@3` — `pd-split@2` with
//! the same roles and one new field, `route.admits` — over a copy of the
//! worked catalogue. `chat-b-pd`, locked on `@2`, moves its pin to `@3`:
//!
//! - its old lock is stale, naming `packages/pd-split/2` (gone),
//!   `packages/pd-split/3` (now read) and the deployment's own text, and
//!   compile refuses it;
//! - `pact check --lock` makes a new revision: a new lock digest, a new spec
//!   digest, and a lock that names `@3` and not `@2`;
//! - the ids of every node are unchanged (the roles bind the same pools), the
//!   signature of the route — the one node the new field changes — moves, and
//!   the pools' and works' do not;
//! - phase 1's `serving/a-package-field-masked-by-the-deployment` still warns,
//!   once, at the `memory-under` the deployment writes over `@3`'s, before
//!   and after the new lock, and the warning does not stand in the way of
//!   locking.
//!
//! Mutations, measured:
//! - `lock::inputs` leaving out the packages (`crates/pact-loader/src/serving/lock.rs`):
//!   `moving_the_pin_makes_the_old_lock_stale_naming_the_package` (only the
//!   deployment's own text is named) and
//!   `locking_again_is_a_new_revision_with_the_same_ids` fail;
//! - `write_locks` refusing on warnings as well as errors
//!   (`crates/pact-cli/src/serving/lock.rs`):
//!   `locking_again_is_a_new_revision_with_the_same_ids` fails.

mod serving_support;

use std::collections::BTreeMap;

use serde_json::Value;
use serving_support::*;

const D: &str = "chat-b-pd";
const STALE: &str = "serving/a-stale-lock";
const MASKED: &str = "serving/a-package-field-masked-by-the-deployment";
const PIN_2: &str = "{package: pd-split, version: 2,";
const PIN_3: &str = "{package: pd-split, version: 3,";

/// The worked catalogue with the overlay laid over it, and `chat-b-pd`
/// locked on `pd-split@2`.
fn locked_on_2() -> String {
    let copy = edited_example(&[]);
    copy_tree(&tree("serving-lock-upgrade"), std::path::Path::new(&copy));
    assert_clean(&check_with(&["--deny-warnings"], &copy));
    let r = run_in(None, &["check", "--lock", &format!("{copy}/deployments/{D}")]);
    assert!(r.ok(), "{}{}", r.stdout, r.stderr);
    copy
}

/// Move `chat-b-pd`'s pin from `@2` to `@3`, at `@3`'s digest, as its
/// author would: the other deployments that pin `@2` keep it.
fn move_pin(copy: &str) {
    let d = format!("{copy}/deployments/{D}/deployment.yaml");
    let text = std::fs::read_to_string(&d).unwrap();
    assert!(text.contains(PIN_2), "example drifted: chat-b-pd no longer pins pd-split@2");
    std::fs::write(&d, text.replacen(PIN_2, PIN_3, 1)).unwrap();
    // The pin's digest is `@2`'s; the check names `@3`'s.
    let out = check(copy);
    let line = out.stdout.lines().find(|l| l.contains("pinned 'pd-split@3' at digest '")).unwrap_or_else(|| panic!("{}", out.stdout));
    let digest = |after: &str| {
        let rest = &line[line.find(after).unwrap() + after.len()..];
        rest[..rest.find('\'').unwrap()].to_string()
    };
    let (old, new) = (digest("at digest '"), digest("now has digest '"));
    let text = std::fs::read_to_string(&d).unwrap();
    std::fs::write(&d, text.replacen(&old, &new, 1)).unwrap();
}

fn blocks<'a>(stdout: &'a str, rule: &str) -> Vec<&'a str> {
    stdout.split("\n\n").filter(|b| b.contains(&format!("rule: {rule}"))).collect()
}

/// Every `id` in a compiled deployment, with the `sig` beside it (or none).
fn ids(v: &Value, out: &mut BTreeMap<String, Option<String>>) {
    match v {
        Value::Object(m) => {
            if let Some(Value::String(id)) = m.get("id") {
                out.insert(id.clone(), m.get("sig").and_then(Value::as_str).map(str::to_string));
            }
            m.values().for_each(|x| ids(x, out));
        }
        Value::Array(a) => a.iter().for_each(|x| ids(x, out)),
        _ => {}
    }
}

#[test]
fn moving_the_pin_makes_the_old_lock_stale_naming_the_package() {
    let copy = locked_on_2();
    move_pin(&copy);
    let out = check(&copy);
    assert_refused(&out, STALE);
    let said = blocks(&out.stdout, STALE);
    assert_eq!(said.len(), 3, "{}", out.stdout);
    assert!(said.iter().any(|b| b.contains("against 'packages/pd-split/2' at sha256:") && b.contains("it is gone")), "{}", out.stdout);
    assert!(said.iter().any(|b| b.contains("now reads 'packages/pd-split/3'")), "{}", out.stdout);
    assert!(said.iter().any(|b| b.contains("against 'deployment' at sha256:")), "{}", out.stdout);
    let c = compile(format!("{copy}/deployments/{D}"));
    assert_eq!((c.code, c.stdout.as_str()), (1, ""), "{}", c.stderr);
}

#[test]
fn the_masked_field_still_warns_where_it_should() {
    let copy = locked_on_2();
    move_pin(&copy);
    let out = check(&copy);
    let warned = blocks(&out.stdout, MASKED);
    assert_eq!(warned.len(), 1, "{}", out.stdout);
    assert_eq!(out.severity_of(MASKED), Some("warning"));
    assert!(warned[0].contains("'route.admits.memory-under', which 'pd-split@3' sets and 'pd-split@2' did not"), "{}", warned[0]);
    assert!(warned[0].contains(&format!("deployments/{D}/deployment.yaml:")), "{}", warned[0]);
}

#[test]
fn locking_again_is_a_new_revision_with_the_same_ids() {
    let copy = locked_on_2();
    let before = compile(format!("{copy}/deployments/{D}"));
    assert!(before.ok(), "{}", before.stderr);
    move_pin(&copy);
    let r = run_in(None, &["check", "--lock", &format!("{copy}/deployments/{D}")]);
    assert!(r.ok(), "a warning refused the lock:\n{}", r.stderr);
    let lock = std::fs::read_to_string(format!("{copy}/deployments/{D}/lock.yaml")).unwrap();
    assert!(lock.contains("\"packages/pd-split/3\": \"sha256:") && !lock.contains("packages/pd-split/2"), "{lock}");

    // The warning is still said once, and nothing else is.
    let out = check(&copy);
    assert!(out.ok, "{}", out.stdout);
    assert_eq!(out.told, vec![("warning".to_string(), MASKED.to_string())], "{}", out.stdout);

    let after = compile(format!("{copy}/deployments/{D}"));
    assert!(after.ok(), "{}", after.stderr);
    let (was, now) = (before.json(), after.json());
    assert_ne!(was["revision"]["lock"], now["revision"]["lock"], "the same revision for another package");
    assert_ne!(was["revision"]["spec"], now["revision"]["spec"], "the pin is the deployment's own text");
    assert_eq!(now["revision"]["locked"], true);

    let (mut a, mut b) = (BTreeMap::new(), BTreeMap::new());
    ids(&was, &mut a);
    ids(&now, &mut b);
    assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>(), "an id moved with the package version");
    let route = format!("{D}#route");
    assert_ne!(a[&route], b[&route], "the route took a new field and kept its signature");
    for id in a.keys().filter(|id| id.contains("#pool/") || id.contains("#work/")) {
        assert_eq!(a[id], b[id], "{id} did not change, and its signature moved");
    }
    assert_eq!(now["route"]["admission"]["queued-at-most"], 64);
    assert_eq!(now["route"]["admission"]["memory-under"], 0.9, "the deployment's value stands");
}
