//! Every operation a serving field says it is, is a row of `spec/kernel.yaml`,
//! and there is no second kernel table (docs/102 §4.1 and §15, test 42).
//!
//! The hole. Serving brings operations of its own — a pool of identical
//! members, a unit across devices, a hand-off of state, a fit of memory terms.
//! The easy way to add them is a table of their own beside the serving groups:
//! "serving ops", kept in the serving module or a second YAML file. Then the
//! kernel would be two lists, the runtime that keeps one implementation per
//! operation would read one of them, and docs/97's count of what PACT's seven
//! primitives can do would be wrong without anything failing. docs/102 §4.1
//! says it in one line: the serving operations join `spec/kernel.yaml`, each
//! under one of the seven, and there is no second table.
//!
//! Measured before this file: the serving fields carried no `kernel-op:` at
//! all, so nothing tied them to the kernel either way.
//!
//! Mutation, measured: a `spec/serving-kernel.yaml` holding `actor.pool:` with
//! a `primitive:` under it, or a Rust file under `crates/*/src` quoting three
//! operation names, fails `there_is_one_kernel_table`; the same check is run
//! here on such a text, so it cannot pass by looking at nothing. A serving
//! field whose `kernel-op:` is changed to `actor.pool-of-engines` fails
//! `every_operation_a_serving_field_names_is_a_kernel_row`.
//!
//! Phases 5-6 (slice S1): the optimiser IR's nodes take their ops from the
//! same table. `every_op_the_ir_names_is_a_kernel_row` holds every op
//! `spec/serving-ir.yaml` names, and every op of every node `pact ir` builds
//! for the worked catalogue, to the rows of `spec/kernel.yaml` (or to a
//! plugin op, `plugin:<record>/<name>`, which no table lists). Mutation,
//! measured: `pact_ir`'s `build/lower.rs` naming the route node's op after
//! its field (`route`) in place of the `kernel-op:` the schema's route
//! fields name fails the node assertion.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pact_diag::Diagnostics;
use pact_doc::Node;
use pact_schema::from_doc::schema_from_yaml;
use pact_schema::{Schema, Ty};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &str) -> String {
    std::fs::read_to_string(repo().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn schema_of(text: &str) -> Schema {
    let mut diags = Diagnostics::new();
    let schema = schema_from_yaml(text, &mut diags);
    assert!(!diags.has_errors(), "spec/schema.yaml loads clean");
    schema
}

/// The operations of `spec/kernel.yaml`.
fn kernel_rows() -> BTreeSet<String> {
    let doc = pact_doc::parse_yaml(&read("spec/kernel.yaml"), camino::Utf8Path::new("spec/kernel.yaml"))
        .expect("spec/kernel.yaml parses");
    doc.get("ops")
        .and_then(Node::as_map)
        .expect("spec/kernel.yaml states `ops:`")
        .iter()
        .map(|(name, _)| name.clone())
        .collect()
}

/// The groups a type leads into.
fn groups_in(ty: &Ty, out: &mut Vec<String>) {
    match ty {
        Ty::Group(g) => out.push(g.clone()),
        Ty::ListOf(inner) | Ty::MapOf(inner) => groups_in(inner, out),
        _ => {}
    }
}

/// Every group reachable from `roots`, walking only fields `walk` admits.
fn closure(schema: &Schema, roots: Vec<String>, walk: &dyn Fn(&pact_schema::Field) -> bool) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut todo = roots;
    while let Some(g) = todo.pop() {
        if !seen.insert(g.clone()) {
            continue;
        }
        if let Some(group) = schema.group(&g) {
            for f in group.fields.iter().filter(|f| walk(f)) {
                groups_in(&f.ty, &mut todo);
            }
        }
    }
    seen
}

/// The serving fields, as `<group>.<field>`: every field of a group that only
/// a host's catalogue reaches (through a `host-only:` field), and the serving
/// fields added to groups an agent's tree also has (docs/101 §4).
fn serving_fields(schema: &Schema) -> BTreeSet<String> {
    let mut host_roots = Vec::new();
    for g in schema.groups() {
        for f in g.fields.iter().filter(|f| f.host_only) {
            groups_in(&f.ty, &mut host_roots);
        }
    }
    let host = closure(schema, host_roots, &|_| true);
    let mut other_roots = Vec::new();
    for g in schema.groups().filter(|g| !host.contains(&g.name)) {
        for f in g.fields.iter().filter(|f| !f.host_only) {
            groups_in(&f.ty, &mut other_roots);
        }
    }
    let other = closure(schema, other_roots, &|f| !f.host_only);
    let mut fields: BTreeSet<String> = BTreeSet::new();
    for g in schema.groups() {
        let whole = (host.contains(&g.name) && !other.contains(&g.name))
            || ["model-part", "quantity-prices"].contains(&g.name.as_str());
        for f in &g.fields {
            if whole || f.host_only {
                fields.insert(format!("{}.{}", g.name, f.name));
            }
        }
    }
    for added in ["model.parts", "model.checkpoint-precision", "model.facts", "model-cost.per"] {
        fields.insert(added.to_string());
    }
    fields
}

#[test]
fn every_operation_a_serving_field_names_is_a_kernel_row() {
    let schema = schema_of(&read("spec/schema.yaml"));
    let rows = kernel_rows();
    let serving = serving_fields(&schema);
    assert!(serving.len() > 300, "the serving groups are found ({} fields)", serving.len());
    assert!(serving.contains("deployment.pools") && serving.contains("setting-token.bound-at"));
    assert!(!serving.contains("agent.model"), "an agent's field is not a serving field");

    let mut named: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for g in schema.groups() {
        for f in &g.fields {
            let path = format!("{}.{}", g.name, f.name);
            if serving.contains(&path) {
                for op in &f.kernel_ops {
                    named.entry(op.clone()).or_default().push(path.clone());
                }
            }
        }
    }
    assert!(named.len() >= 30, "serving fields name {} operations", named.len());
    let missing: Vec<String> = named
        .iter()
        .filter(|(op, _)| !rows.contains(*op))
        .map(|(op, at)| format!("{} say they are `{op}`, which is no row of spec/kernel.yaml", at.join(", ")))
        .collect();
    assert!(missing.is_empty(), "{}", missing.join("\n"));

    // The same check fails on a field claiming an operation the kernel lacks.
    let mutated = read("spec/schema.yaml").replacen("kernel-op: actor.pool\n", "kernel-op: actor.pool-of-engines\n", 1);
    assert_ne!(mutated, read("spec/schema.yaml"), "`deployment.pools` is `actor.pool`");
    let schema = schema_of(&mutated);
    let claims = schema
        .group("deployment")
        .and_then(|g| g.fields.iter().find(|f| f.name == "pools"))
        .map(|f| f.kernel_ops.clone())
        .unwrap_or_default();
    assert!(claims.iter().any(|op| !rows.contains(op)), "{claims:?}");
}

/// Whether a file's text is a table of kernel operations: YAML with an
/// operation as a key and a `primitive:` under it, or source that quotes
/// three or more operation names.
fn is_a_kernel_table(text: &str, rows: &BTreeSet<String>) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    let as_keys = lines.windows(2).any(|w| {
        let key = w[0].trim().trim_end_matches(':');
        w[0].trim_end().ends_with(':') && rows.contains(key) && w[1].trim_start().starts_with("primitive:")
    });
    let quoted = rows.iter().filter(|op| text.contains(&format!("\"{op}\""))).count();
    as_keys || quoted >= 3
}

fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if name != "target" && !name.starts_with('.') {
                files_under(&p, out);
            }
        } else if [".yaml", ".yml", ".rs", ".json", ".toml"].iter().any(|x| name.ends_with(x)) {
            out.push(p);
        }
    }
}

#[test]
fn there_is_one_kernel_table() {
    let rows = kernel_rows();
    let mut files = Vec::new();
    files_under(&repo().join("spec"), &mut files);
    // Shipping code only: a test may name operations to hold them to the table.
    let crates = repo().join("crates");
    for c in std::fs::read_dir(&crates).unwrap().flatten() {
        files_under(&c.path().join("src"), &mut files);
    }
    let kernel = repo().join("spec/kernel.yaml");
    let tables: Vec<String> = files
        .iter()
        .filter(|p| **p != kernel)
        .filter(|p| std::fs::read_to_string(p).is_ok_and(|t| is_a_kernel_table(&t, &rows)))
        .map(|p| p.strip_prefix(repo()).unwrap_or(p).display().to_string())
        .collect();
    assert!(
        tables.is_empty(),
        "spec/kernel.yaml is the one kernel table, and these hold another: {tables:?}"
    );
    assert!(is_a_kernel_table(&read("spec/kernel.yaml"), &rows), "the detector sees the real table");

    // The mutation docs/102 test 42 names: a sibling serving table.
    let sibling = "ops:\n  actor.pool:\n    primitive: Actor\n    meaning: a pool\n";
    assert!(is_a_kernel_table(sibling, &rows));
    let in_code = "const OPS: [&str; 3] = [\"actor.pool\", \"actor.unit\", \"store.tier\"];";
    assert!(is_a_kernel_table(in_code, &rows));
    // The schema names operations as values of `kernel-op:`, which is the
    // other half of the table, not a second one.
    assert!(!is_a_kernel_table(&read("spec/schema.yaml"), &rows));
}

/// Every op the optimiser IR's table names, and every op of every node the
/// IR of a worked deployment holds, is a kernel row or a plugin op.
#[test]
fn every_op_the_ir_names_is_a_kernel_row() {
    let rows = kernel_rows();
    let table = pact_doc::parse_yaml(&read("spec/serving-ir.yaml"), camino::Utf8Path::new("spec/serving-ir.yaml"))
        .expect("spec/serving-ir.yaml parses")
        .to_json();
    let mut named = 0;
    for section in ["spec-to-ir", "agent-ops"] {
        for row in table[section].as_array().expect("a list of rows") {
            if let Some(op) = row.get("op").and_then(|o| o.as_str()) {
                assert!(rows.contains(op), "spec/serving-ir.yaml `{section}` names `{op}`, which is no row of spec/kernel.yaml");
                named += 1;
            }
        }
    }
    assert!(named >= 10, "{named}");

    let mut dirs: Vec<PathBuf> = std::fs::read_dir(repo().join("examples/serving/deployments")).unwrap().flatten().map(|e| e.path()).collect();
    dirs.sort();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for d in dirs {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_pact")).arg("ir").arg(&d).arg("--json").current_dir(repo()).output().unwrap();
        assert!(out.status.success(), "{}: {}", d.display(), String::from_utf8_lossy(&out.stderr));
        let ir: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        for n in ir["nodes"].as_array().unwrap() {
            let op = n["op"].as_str().unwrap();
            assert!(
                pact_ir::ir::plugin_op(op).is_some() || rows.contains(op),
                "{}: the node {} is `{op}`, which is no row of spec/kernel.yaml",
                d.display(),
                n["id"]
            );
            seen.insert(op.to_string());
        }
    }
    assert!(seen.len() >= 8, "the IR's nodes use the table's ops: {seen:?}");
}
