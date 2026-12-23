//! **Settings reach the engine in its own spelling** (docs/102 §4.5, the
//! `settings` section; §17.3): a pool writes a neutral name and a neutral
//! value, and the engine record's setting token, resolved under the pool's
//! capability key, says how it reaches the engine — as a flag, a variable, a
//! line of a file, or a key of a document handed to one flag — under which of
//! the engine's own names, in which of its own words (`written-as`) and in
//! which unit. Several settings in one flag's document assemble into one
//! JSON object, keys placed in the order of their paths; settings into a file
//! become its entries. Whether a value may change an answer (`lossy`,
//! `lossy-values`) is carried with it.
//!
//! Fixture: `tests/trees/serving-resolved/deployments/chat-settings`, whose
//! engine reads one setting each as a flag, a variable and a file line, and
//! three as keys of one document; and `examples/serving` `moe-pd`
//! (`expert.placement: balanced`, written `dynamic`).
//!
//! Mutations, measured (each in a copy of the tree, restored after; in
//! `crates/pact-loader/src/serving/resolved/settings.rs`):
//! - `written-as` not read (the neutral word sent): `each_way_in_is_the_engines_own`,
//!   `a_neutral_value_goes_out_as_the_engines_word` and
//!   `one_flags_keys_are_one_document_in_path_order` fail;
//! - `into` left `None` when the token says none (no default `flag`):
//!   `each_way_in_is_the_engines_own` fails;
//! - `unit` ignored (the value sent as written): `each_way_in_is_the_engines_own`
//!   and `one_flags_keys_are_one_document_in_path_order` fail;
//! - `documents` placing keys in the order the settings are sorted, not by
//!   path: `one_flags_keys_are_one_document_in_path_order` fails;
//! - the settings object printing no `lossy` (`resolved/json.rs`):
//!   `a_value_that_may_change_an_answer_is_said_to` fails;
//! - `lossy` reading only `lossy:` (not `lossy-values`):
//!   `a_value_that_may_change_an_answer_is_said_to` fails.

mod serving_support;

use serde_json::Value;
use serving_support::*;

fn settings(path: impl AsRef<std::path::Path>, pool: &str) -> Vec<Value> {
    let r = compile(path);
    assert!(r.ok(), "{}", r.stderr);
    let v = r.json();
    v["pools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == pool)
        .unwrap()["engine"]["settings"]
        .as_array()
        .unwrap()
        .clone()
}

fn one<'a>(all: &'a [Value], neutral: &str) -> &'a Value {
    all.iter().find(|s| s["neutral"] == neutral).unwrap_or_else(|| panic!("no setting {neutral}"))
}

fn loaded(root: &str) -> pact_loader::serving::Checked {
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let schema = pact_schema::from_doc::schema_from_yaml(&text, &mut d);
    let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
    pact_loader::serving::checked(camino::Utf8Path::new(root), &schema, &models)
}

fn merged(c: &pact_loader::serving::Checked, name: &str) -> pact_loader::serving::Merged {
    pact_loader::serving::resolve::merged(&c.catalogue())
        .into_iter()
        .find(|m| !m.is_fixture && m.name == name)
        .unwrap()
}

#[test]
fn each_way_in_is_the_engines_own() {
    let all = settings(tree("serving-resolved").join("deployments/chat-settings"), "together");
    let row = |n: &str| {
        let s = one(&all, n);
        (
            s["name"].as_str().unwrap().to_string(),
            s["into"].as_str().unwrap().to_string(),
            s["in"].as_str().map(str::to_string),
            s["path"].as_str().map(str::to_string),
            s["spelled"].as_str().unwrap().to_string(),
        )
    };
    assert_eq!(
        row("batch.max-running"),
        ("--max-running".into(), "flag".into(), None, None, "128".into()),
        "a flag when the token says no other way"
    );
    assert_eq!(row("log.level"), ("ENGINE_LOG_LEVEL".into(), "env".into(), None, None, "debug".into()));
    assert_eq!(
        row("cache.size"),
        ("cache-size".into(), "file".into(), Some("/etc/engine/engine.conf".into()), Some("cache.bytes".into()), "2000000000".into()),
        "2 GB in the bytes the engine reads"
    );
    assert_eq!(one(&all, "cache.size")["unit"], "bytes");
    assert_eq!(
        row("cache.block-size"),
        ("block-size".into(), "json-path-in".into(), Some("--cache-config".into()), Some("block.size".into()), "16".into())
    );
    let ids: Vec<&str> = all.iter().map(|s| s["id"].as_str().unwrap()).collect();
    assert!(ids.windows(2).all(|w| w[0] < w[1]), "sorted by id: {ids:?}");
    assert_eq!(ids[0], "chat-settings#pool/together/setting/batch.max-running");
}

#[test]
fn a_neutral_value_goes_out_as_the_engines_word() {
    let all = settings(tree("serving-resolved").join("deployments/chat-settings"), "together");
    assert_eq!(one(&all, "log.level")["value"], "chatty", "the pool's own word is kept");
    assert_eq!(one(&all, "log.level")["spelled"], "debug");
    assert_eq!(one(&all, "cache.offload")["spelled"], "true");
    let moe = settings(example().join("deployments/moe-pd"), "writers");
    let placement = one(&moe, "expert.placement");
    assert_eq!((placement["value"].as_str(), placement["spelled"].as_str()), (Some("balanced"), Some("dynamic")));
    assert_eq!(placement["name"], "--expert-placement");
}

#[test]
fn one_flags_keys_are_one_document_in_path_order() {
    let root = tree("serving-resolved");
    let c = loaded(root.to_str().unwrap());
    let m = merged(&c, "chat-settings");
    let all = pact_loader::serving::resolved::settings::settings(&c.catalogue(), &m, "together");
    let docs = pact_loader::serving::resolved::settings::documents(&all);
    assert_eq!(docs.len(), 1, "three settings, one flag, one document");
    assert_eq!(docs[0].0, "--cache-config");
    assert_eq!(
        serde_json::to_string(&docs[0].1).unwrap(),
        r#"{"block":{"layout":"paged","size":16},"offload":true}"#,
        "keys in the order of their paths, numbers and yes-no as JSON"
    );
    let files = pact_loader::serving::resolved::settings::files(&all);
    assert_eq!(files, [("/etc/engine/engine.conf".to_string(), vec![("cache.bytes".to_string(), "2000000000".to_string())])]);
    // The pool writing them in another order changes nothing.
    let reordered = edited(
        "serving-resolved",
        "deployments/chat-settings/deployment.yaml",
        "      cache.offload: \"on\"\n      cache.layout: paged\n      cache.block-size: \"16\"",
        "      cache.block-size: \"16\"\n      cache.layout: paged\n      cache.offload: \"on\"",
    );
    let c2 = loaded(&reordered);
    let m2 = merged(&c2, "chat-settings");
    let again = pact_loader::serving::resolved::settings::settings(&c2.catalogue(), &m2, "together");
    let docs2 = pact_loader::serving::resolved::settings::documents(&again);
    assert_eq!(serde_json::to_string(&docs2[0].1).unwrap(), serde_json::to_string(&docs[0].1).unwrap());
}

#[test]
fn a_value_that_may_change_an_answer_is_said_to() {
    let root = tree("serving-resolved");
    let c = loaded(root.to_str().unwrap());
    let m = merged(&c, "chat-settings");
    let lossy = |c: &pact_loader::serving::Checked, m: &pact_loader::serving::Merged, n: &str| {
        pact_loader::serving::resolved::settings::lossy(&c.catalogue(), m, "together", n)
    };
    assert!(!lossy(&c, &m, "sampling.shortcut"), "`none` is not among its lossy values");
    assert!(!lossy(&c, &m, "batch.max-running"));
    let distilled = edited(
        "serving-resolved",
        "deployments/chat-settings/deployment.yaml",
        "sampling.shortcut: none",
        "sampling.shortcut: distilled",
    );
    let c2 = loaded(&distilled);
    let m2 = merged(&c2, "chat-settings");
    assert!(lossy(&c2, &m2, "sampling.shortcut"), "`distilled` is listed under `lossy-values`");

    // And `pact compile` says so on the setting.
    let printed = |root: &str| -> Vec<(String, bool)> {
        let r = compile(format!("{root}/deployments/chat-settings"));
        assert!(r.ok(), "{}", r.stderr);
        let v = r.json();
        let pool = v["pools"].as_array().unwrap().iter().find(|p| p["name"] == "together").unwrap().clone();
        pool["engine"]["settings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| (s["neutral"].as_str().unwrap().to_string(), s["lossy"].as_bool().expect("`lossy` printed as true or false")))
            .collect()
    };
    let as_written = printed(root.to_str().unwrap());
    assert!(as_written.iter().all(|(_, l)| !l), "{as_written:?}");
    let shortcut = printed(&distilled);
    assert_eq!(
        shortcut.iter().filter(|(_, l)| *l).map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
        ["sampling.shortcut"],
        "{shortcut:?}"
    );
}
