//! **The resolved deployment lifts back to the merged spec** (docs/102 §7.4
//! V16, narrowed to the resolved deployment: `lift(lower(spec)) == spec`).
//!
//! The fields table holds every leaf of the merged deployment — packages
//! merged — with its value, as a path the schema can read back. Rebuilding a
//! document from the table alone, walking each path down the schema's
//! `deployment` group, gives the merged deployment again, digest for digest
//! (`pact_doc::digest`), on every deployment of `examples/serving`, every
//! package fixture there, and every deployment of
//! `tests/trees/serving-resolved`.
//!
//! What the narrowing leaves out, by design: the rows an author did not write
//! (`origin: absent-means`) are PACT's own values for a `never` field and
//! are not lifted; and a keyed list (`route.then`, `chooses-by`, `rounds`,
//! `changes`) is compared as a set of items keyed by their keys, since the
//! table, like every id, never records a position. Both sides are put in the
//! keyed order before they are digested.
//!
//! The typed nodes the renderers read (each pool's engine, models, works,
//! layout and settings) are held to the fields table they were lowered beside
//! (`the_typed_nodes_say_what_the_fields_table_says`): a node that drifted
//! from its row — what §15 test 35 calls an IR-only rewrite — fails it. Still
//! narrowed: the typed nodes are compared, not lifted, and no lower(lift(ir))
//! half is run (docs/102 §17.11).
//!
//! Mutations, measured (each in a copy of the tree, restored after; in
//! `crates/pact-loader/src/serving/resolved/fields.rs`):
//! - a field dropped from the table (the walk skipping `hand-offs`): both
//!   tests fail;
//! - a keyed item's keys not written into its path (`join(path, "")`): both
//!   tests fail.

mod serving_support;

use pact_schema::{Group, Schema, Ty};
use serde_json::{Map, Value};
use serving_support::*;

enum Step {
    Key(String),
    Item(Vec<(String, String)>),
}

fn in_group(schema: &Schema, g: &Group, segs: &[&str]) -> Option<Vec<Step>> {
    let Some((first, rest)) = segs.split_first() else {
        return Some(Vec::new());
    };
    let f = g.fields.iter().find(|f| f.name == *first)?;
    let mut steps = vec![Step::Key(f.name.clone())];
    steps.extend(in_ty(schema, &f.ty, &f.keyed_by, rest)?);
    Some(steps)
}

fn in_ty(schema: &Schema, ty: &Ty, keyed_by: &[String], segs: &[&str]) -> Option<Vec<Step>> {
    if segs.is_empty() {
        return Some(Vec::new());
    }
    match ty {
        Ty::Group(name) => in_group(schema, schema.group(name)?, segs),
        Ty::MapOf(inner) => (1..=segs.len()).find_map(|k| {
            let rest = in_ty(schema, inner, &[], &segs[k..])?;
            let mut steps = vec![Step::Key(segs[..k].join("."))];
            steps.extend(rest);
            Some(steps)
        }),
        Ty::ListOf(inner) if !keyed_by.is_empty() => (1..=segs.len()).find_map(|k| {
            let key = segs[..k].join(".");
            let values: Vec<&str> = key.split("->").collect();
            if values.len() != keyed_by.len() {
                return None;
            }
            let rest = in_ty(schema, inner, &[], &segs[k..])?;
            let mut steps = vec![Step::Item(
                keyed_by.iter().cloned().zip(values.iter().map(|v| v.to_string())).collect(),
            )];
            steps.extend(rest);
            Some(steps)
        }),
        _ => None,
    }
}

/// Put `value` at `steps` of `doc`.
fn put(doc: &mut Value, steps: &[Step], value: Value) {
    let Some((first, rest)) = steps.split_first() else {
        match (doc.as_object_mut(), value) {
            (Some(item), Value::Object(fields)) => item.extend(fields),
            (_, value) => *doc = value,
        }
        return;
    };
    match first {
        Step::Key(k) => {
            if !doc.is_object() {
                *doc = Value::Object(Map::new());
            }
            let slot = doc.as_object_mut().unwrap().entry(k.clone()).or_insert(Value::Null);
            put(slot, rest, value);
        }
        Step::Item(keys) => {
            if !doc.is_array() {
                *doc = Value::Array(Vec::new());
            }
            let items = doc.as_array_mut().unwrap();
            let found = items
                .iter()
                .position(|i| keys.iter().all(|(k, v)| i.get(k).and_then(Value::as_str) == Some(v.as_str())));
            let at = found.unwrap_or_else(|| {
                items.push(Value::Object(keys.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect()));
                items.len() - 1
            });
            put(&mut items[at], rest, value);
        }
    }
}

/// Every keyed list of `v` in the order of its items' keys.
fn keyed_order(schema: &Schema, ty: &Ty, keyed_by: &[String], v: &mut Value) {
    match (ty, v) {
        (Ty::Group(name), Value::Object(m)) => {
            if let Some(g) = schema.group(name) {
                for f in &g.fields {
                    if let Some(x) = m.get_mut(&f.name) {
                        keyed_order(schema, &f.ty, &f.keyed_by, x);
                    }
                }
            }
        }
        (Ty::MapOf(inner), Value::Object(m)) => m.values_mut().for_each(|x| keyed_order(schema, inner, &[], x)),
        (Ty::ListOf(inner), Value::Array(items)) if !keyed_by.is_empty() => {
            let key = |i: &Value| -> String {
                keyed_by
                    .iter()
                    .map(|k| i.get(k).map(|x| x.to_string()).unwrap_or_default())
                    .collect::<Vec<_>>()
                    .join("->")
            };
            items.sort_by_key(key);
            items.iter_mut().for_each(|i| keyed_order(schema, inner, &[], i));
        }
        _ => {}
    }
}

fn digest(v: &Value) -> String {
    let node = pact_doc::parse_yaml(&v.to_string(), camino::Utf8Path::new("lifted.json")).unwrap();
    pact_doc::digest(&node)
}

fn schema() -> Schema {
    let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let s = pact_schema::from_doc::schema_from_yaml(&text, &mut d);
    assert!(!d.has_errors(), "{}", d.render());
    s
}

/// Lift every merged deployment of the catalogue at `root` and compare;
/// returns how many were lifted.
fn lifts(root: &std::path::Path) -> usize {
    let schema = schema();
    let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
    let root = camino::Utf8PathBuf::from_path_buf(root.to_path_buf()).unwrap();
    let c = pact_loader::serving::checked(&root, &schema, &models);
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let cat = c.catalogue();
    let prefix = pact_loader::serving::resolved::build::prefix_of(&cat);
    let group = schema.group("deployment").unwrap();
    let ty = Ty::Group(group.name.clone());
    let mut n = 0;
    for m in pact_loader::serving::resolve::merged(&cat) {
        let fields = match pact_loader::serving::resolved::resolve(&cat, &m, None) {
            Ok(rd) => rd.fields,
            Err(_) => pact_loader::serving::resolved::fields::table(&cat, &m, &prefix),
        };
        let mut lifted = Value::Object(Map::new());
        for f in fields.iter().filter(|f| f.origin != "absent-means") {
            let segs: Vec<&str> = f.path.split('.').collect();
            let steps = in_group(&schema, group, &segs)
                .unwrap_or_else(|| panic!("{} ({}): the path does not read back: {}", m.name, m.is_fixture, f.path));
            put(&mut lifted, &steps, f.value.clone());
        }
        let mut original = m.node.to_json();
        keyed_order(&schema, &ty, &[], &mut original);
        keyed_order(&schema, &ty, &[], &mut lifted);
        assert_eq!(
            digest(&lifted),
            digest(&original),
            "{} (fixture: {}) does not lift back:\nlifted:   {lifted}\noriginal: {original}",
            m.name,
            m.is_fixture
        );
        n += 1;
    }
    n
}

#[test]
fn every_deployment_and_fixture_lifts_back() {
    let n = lifts(&example());
    assert!(n >= 10 + 8, "every deployment and package fixture of the worked catalogue: {n}");
    let n = lifts(&tree("serving-resolved"));
    assert_eq!(n, 5);
}

#[test]
fn a_keyed_list_lifts_back_whatever_order_it_was_written_in() {
    let two = edited(
        "serving-resolved",
        "deployments/chat-cpu/deployment.yaml",
        "  answers-from: vote\n",
        "  answers-from: vote\n  chooses-by:\n    - {scorer: queue, weight: 2}\n    - {scorer: load}\n",
    );
    assert_eq!(lifts(std::path::Path::new(&two)), 5);
}

/// Every typed node a renderer reads says what its row of the fields table
/// says: a pool's engine, models, works, each axis of its layout, and each
/// setting it writes.
#[test]
fn the_typed_nodes_say_what_the_fields_table_says() {
    let root = example();
    let mut held = 0;
    for entry in std::fs::read_dir(root.join("deployments")).unwrap().flatten() {
        let run = compile(entry.path());
        if !run.ok() {
            continue;
        }
        let v = run.json();
        let row = |path: &str| -> Option<Value> {
            v["fields"].as_array().unwrap().iter().find(|f| f["path"] == path).map(|f| f["value"].clone())
        };
        let d = v["deployment"].as_str().unwrap().to_string();
        for pool in v["pools"].as_array().unwrap() {
            let p = pool["name"].as_str().unwrap();
            let at = |rest: &str| format!("pools.{p}.{rest}");
            assert_eq!(row(&at("engine")), Some(pool["engine"]["name"].clone()), "{d}: {p}'s engine");
            // A list of names is a set to a node, which holds it sorted.
            let set = |v: &Value| -> Vec<String> {
                let mut out: Vec<String> = v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
                out.sort();
                out
            };
            assert_eq!(row(&at("models")).as_ref().map(set), Some(set(&pool["models"])), "{d}: {p}'s models");
            if let Some(runs) = row(&at("runs")).filter(Value::is_array) {
                assert_eq!(set(&runs), set(&pool["runs"]), "{d}: {p}'s works");
            }
            for (axis, n) in pool["unit"]["parallel"].as_object().unwrap() {
                assert_eq!(row(&at(&format!("unit.parallel.{axis}"))).as_ref(), Some(n), "{d}: {p}'s '{axis}'");
                held += 1;
            }
            for setting in pool["engine"]["settings"].as_array().unwrap() {
                let neutral = setting["neutral"].as_str().unwrap();
                let written = row(&at(&format!("settings.{neutral}"))).unwrap_or_else(|| panic!("{d}: no row for {p}'s setting {neutral}"));
                let text = match &written {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                assert_eq!(setting["value"].as_str(), Some(text.as_str()), "{d}: {p}'s setting {neutral}");
                held += 1;
            }
        }
    }
    assert!(held > 10, "only {held} typed values were held to the table");
}
