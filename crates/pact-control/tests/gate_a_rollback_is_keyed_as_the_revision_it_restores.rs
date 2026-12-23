//! `gate::key` for a rollback (docs/102 §8.4: "gate-exempt if the key
//! matches"): the key of a revision that `restores:` another is the key of
//! the restored revision — its `<deployment digest>@<lock digest>` read from
//! its stored compile output — with the bound set, suites and judges as they
//! are now. So it equals the restored revision's verdict key exactly when
//! nothing else moved (S7 compares the two).
//!
//! Mutation measured: keying a rollback by its own revision (ignoring
//! `restores:`) fails both tests.

mod gate_scene;
mod support;

use gate_scene::*;

#[test]
fn a_rollback_is_keyed_as_what_it_restores() {
    let s = Scene::new(&[FP8], &[]);
    let r1 = s.running_key();
    let lock = s.running.1.digest.clone();
    let restores = format!("{}@{lock}", s.running.1.short());
    assert_eq!(s.key_restoring(&restores), Some(r1.clone()));
    assert_ne!(s.key(), r1, "r2 itself is keyed as r2");
    assert_eq!(s.key_restoring(&format!("r9@sha256:{}", "f".repeat(64))), None, "a revision not stored has no key");
}

#[test]
fn a_rollback_after_a_new_binding_has_another_key() {
    let mut s = Scene::new(&[FP8], &[]);
    let r1 = s.running_key();
    let restores = format!("{}@{}", s.running.1.short(), s.running.1.digest);
    s.write("bindings/help-desk.yaml", &help_desk("chat-model-b", 4));
    let now = s.key_restoring(&restores).unwrap();
    assert_eq!(now.revision, r1.revision);
    assert_ne!(now.digest, r1.digest);
}
