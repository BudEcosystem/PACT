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
