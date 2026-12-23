//! Every closed kernel is one list, and its growth is counted (docs/102 §4.6,
//! §15 test 42 extended; `spec/kernel.yaml` `kernels:`).
//!
//! A name the gateway, the walker, the checker or the control plane executes
//! belongs to a closed kernel: adding one is a spec release. The hole is a
//! kernel kept twice — once as the schema's `one-of`, once as a `WORDS`
//! constant in Rust, once in `spec/kernel.yaml` — so a word added to one list
//! and not the others is executed by one piece and refused by another. Each
//! row of `kernels:` names the one list it is (`one-list-with:`): a schema
//! `one-of` (`schema <group>.<field>`), a schema group's field names
//! (`schema <group> (field names)`), a section of `spec/serving-fit.yaml`
//! (`spec serving-fit.yaml <section>`), or a Rust constant (`rust <path>`).
//!
//! Held here: for every kernel, `members` ∪ `proposed` is exactly that list;
//! every member names a fixture path that exists; `kernel-growth.added` is
//! the number of members whose `since:` is not `design`.
//!
//! Mutation, measured: adding `split-forward` to the schema's
//! `protocol-entry.dispatch` choices (and to nothing else) fails
//! `each_kernel_is_its_one_list` naming `dispatch`; adding a member to the
//! table alone fails it the same way — the same comparison is run in
//! `a_word_in_one_list_only_is_caught` on a list with one word added, so it
//! cannot pass by comparing nothing. Changing `added: 5` to `added: 4` fails
//! `growth_is_the_members_past_the_design`; naming a fixture that does not
//! exist fails `every_member_names_a_fixture_that_exists`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pact_doc::Node;
use pact_schema::{Schema, Ty};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &str) -> String {
    std::fs::read_to_string(repo().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn yaml(path: &str) -> Node {
    pact_doc::parse_yaml(&read(path), camino::Utf8Path::new(path)).unwrap_or_else(|e| panic!("{path}: {e:?}"))
}

fn schema() -> Schema {
    let mut d = pact_diag::Diagnostics::new();
    let s = pact_schema::from_doc::schema_from_yaml(&read("spec/schema.yaml"), &mut d);
    assert!(!d.has_errors(), "spec/schema.yaml loads clean");
    s
}

fn words(n: Option<&Node>) -> Vec<String> {
    n.and_then(Node::as_list)
        .into_iter()
        .flatten()
        .filter_map(|w| w.as_str().map(|s| s.trim().to_string()))
        .collect()
}

/// One row of `kernels:`.
struct Kernel {
    name: String,
    one_list_with: String,
    /// word → (since, fixture)
    members: BTreeMap<String, (String, String)>,
    proposed: Vec<String>,
}

fn kernels() -> Vec<Kernel> {
    let doc = yaml("spec/kernel.yaml");
    let rows = doc.get("kernels").and_then(Node::as_map).expect("spec/kernel.yaml has `kernels:`");
    rows.iter()
        .map(|(name, e)| {
            let k = &e.node;
            let members = k
                .get("members")
                .and_then(Node::as_map)
                .into_iter()
                .flatten()
                .map(|(w, m)| {
                    let field = |f: &str| m.node.get(f).and_then(Node::as_str).unwrap_or_default().trim().to_string();
                    (w.clone(), (field("since"), field("fixture")))
                })
                .collect();
            Kernel {
                name: name.clone(),
                one_list_with: k.get("one-list-with").and_then(Node::as_str).unwrap_or_default().trim().to_string(),
                members,
                proposed: words(k.get("proposed")),
            }
        })
        .collect()
}

fn choices(ty: &Ty) -> Option<Vec<String>> {
    match ty {
        Ty::OneOf(c) => Some(c.clone()),
        Ty::ListOf(inner) | Ty::MapOf(inner) => choices(inner),
        _ => None,
    }
}

/// The one list `source` names, read from where it is.
fn one_list(source: &str, schema: &Schema) -> Result<BTreeSet<String>, String> {
    let to_set = |v: &[&str]| v.iter().map(|s| (*s).to_string()).collect::<BTreeSet<_>>();
    if let Some(path) = source.strip_prefix("rust ") {
        // Every Rust constant a kernel row may name, from the crates that
        // execute the kernel.
        let pieces: Vec<&str> = pact_render::Piece::ALL.iter().map(|p| p.word()).collect();
        return match path.trim() {
            "pact_control::walker::RouteKind::WORDS" => Ok(to_set(pact_control::walker::RouteKind::WORDS)),
            "pact_control::agent::VERBS" => Ok(to_set(pact_control::agent::VERBS)),
            "pact_control::change::Class::WORDS" => Ok(to_set(pact_control::change::Class::WORDS)),
            "pact_control::change::OpKind::WORDS" => Ok(to_set(pact_control::change::OpKind::WORDS)),
            "pact_control::walker::Member::WORDS" => Ok(to_set(pact_control::walker::Member::WORDS)),
            "pact_render::Piece::ALL" => Ok(to_set(&pieces)),
            // Phase 5: the optimiser IR's closed words (`pact_ir::ir`).
            "pact_ir::ir::Level::WORDS" => Ok(to_set(pact_ir::ir::Level::WORDS)),
            "pact_ir::ir::Interface::WORDS" => Ok(to_set(pact_ir::ir::Interface::WORDS)),
            "pact_ir::ir::EdgeKind::WORDS" => Ok(to_set(pact_ir::ir::EdgeKind::WORDS)),
            "pact_ir::ir::Control::WORDS" => Ok(to_set(pact_ir::ir::Control::WORDS)),
            "pact_ir::ir::ProvenanceKind::WORDS" => Ok(to_set(pact_ir::ir::ProvenanceKind::WORDS)),
            other => Err(format!("no Rust constant this test knows is named `{other}`")),
        };
    }
    if let Some(rest) = source.strip_prefix("spec ") {
        let (file, section) = rest.trim().split_once(' ').ok_or_else(|| format!("`{source}` names no section"))?;
        let doc = yaml(&format!("spec/{file}"));
        let rows = doc.get(section.trim()).and_then(Node::as_list).ok_or_else(|| format!("spec/{file} has no list `{section}`"))?;
        return Ok(rows.iter().filter_map(|r| r.get("name").and_then(Node::as_str)).map(|s| s.trim().to_string()).collect());
    }
    if let Some(rest) = source.strip_prefix("schema ") {
        let rest = rest.trim();
        if let Some(group) = rest.strip_suffix("(field names)") {
            let g = schema.group(group.trim()).ok_or_else(|| format!("the schema has no group `{}`", group.trim()))?;
            return Ok(g.fields.iter().map(|f| f.name.clone()).collect());
        }
        let (group, field) = rest.split_once('.').ok_or_else(|| format!("`{source}` names no field"))?;
        let g = schema.group(group).ok_or_else(|| format!("the schema has no group `{group}`"))?;
        let f = g.fields.iter().find(|f| f.name == field).ok_or_else(|| format!("`{group}` has no field `{field}`"))?;
        return choices(&f.ty).map(|c| c.into_iter().collect()).ok_or_else(|| format!("`{group}.{field}` is not a one-of"));
    }
    Err(format!("`{source}` is none of the forms `rust`, `spec`, `schema`"))
}

/// What differs between a kernel's table and its one list, or `None`.
fn differs(k_members: &BTreeSet<String>, list: &BTreeSet<String>) -> Option<String> {
    let only_table: Vec<&String> = k_members.difference(list).collect();
    let only_list: Vec<&String> = list.difference(k_members).collect();
    (!only_table.is_empty() || !only_list.is_empty()).then(|| format!("only in the table: {only_table:?}; only in the one list: {only_list:?}"))
}

fn table_words(k: &Kernel) -> BTreeSet<String> {
    k.members.keys().cloned().chain(k.proposed.iter().cloned()).collect()
}

#[test]
fn each_kernel_is_its_one_list() {
    let schema = schema();
    let all = kernels();
    assert!(all.len() >= 23, "spec/kernel.yaml lists the closed kernels; it lists {}", all.len());
    let mut wrong = Vec::new();
    for k in &all {
        let overlap: Vec<&String> = k.proposed.iter().filter(|p| k.members.contains_key(*p)).collect();
        if !overlap.is_empty() {
            wrong.push(format!("{}: {overlap:?} are both members and proposed", k.name));
        }
        match one_list(&k.one_list_with, &schema) {
            Ok(list) => {
                if let Some(d) = differs(&table_words(k), &list) {
                    wrong.push(format!("{} (one list: {}): {d}", k.name, k.one_list_with));
                }
            }
            Err(e) => wrong.push(format!("{}: {e}", k.name)),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_word_in_one_list_only_is_caught() {
    let schema = schema();
    let dispatch = kernels().into_iter().find(|k| k.name == "dispatch").expect("a dispatch kernel");
    let mut list = one_list(&dispatch.one_list_with, &schema).expect("the dispatch kernel's list");
    assert!(differs(&table_words(&dispatch), &list).is_none());
    list.insert("split-forward".to_string());
    assert!(differs(&table_words(&dispatch), &list).is_some(), "a word added to the schema alone is caught");
    let mut table = table_words(&dispatch);
    list.remove("split-forward");
    table.insert("split-forward".to_string());
    assert!(differs(&table, &list).is_some(), "a word added to the table alone is caught");
}

#[test]
fn every_member_names_a_fixture_that_exists() {
    let mut missing = Vec::new();
    for k in kernels() {
        for (w, (since, fixture)) in &k.members {
            if since.is_empty() {
                missing.push(format!("{}.{w} says no `since:`", k.name));
            }
            if fixture.is_empty() || !repo().join(fixture).exists() {
                missing.push(format!("{}.{w}: fixture '{fixture}' is not in the repository", k.name));
            }
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

#[test]
fn growth_is_the_members_past_the_design() {
    let doc = yaml("spec/kernel.yaml");
    let added = doc
        .get("kernel-growth")
        .and_then(|g| g.get("added"))
        .and_then(|a| match &a.value {
            pact_doc::Value::Int(n) => Some(*n),
            _ => None,
        })
        .expect("`kernel-growth.added` is a whole number");
    let past: Vec<String> = kernels()
        .iter()
        .flat_map(|k| k.members.iter().filter(|(_, (since, _))| since != "design").map(move |(w, _)| format!("{}.{w}", k.name)))
        .collect();
    assert_eq!(usize::try_from(added).unwrap_or(usize::MAX), past.len(), "the members past the design: {past:?}");
}

/// The walker's own words are the schema's: the dispatch kernel's `Member`
/// and the value-source, minted and producer-failure constants.
#[test]
fn the_walkers_constants_are_the_schemas_lists() {
    let schema = schema();
    let set = |v: &[&str]| v.iter().map(|s| (*s).to_string()).collect::<BTreeSet<_>>();
    assert_eq!(set(pact_control::walker::Member::WORDS), one_list("schema protocol-entry.dispatch", &schema).unwrap());
    assert_eq!(set(pact_control::walker::VALUE_SOURCES), one_list("schema value-source (field names)", &schema).unwrap());
    assert_eq!(set(pact_control::walker::MINTED), one_list("schema value-source.minted", &schema).unwrap());
    assert_eq!(set(pact_control::walker::PRODUCER_FAILURE), one_list("schema failure-call.then", &schema).unwrap());
}

/// The optimiser IR's own words are the schema's where the schema lists them
/// too (phase 5): the rewrite's obligations and the patch targets, and the
/// levels a rewrite may match (the IR's levels but `R` and `O`).
///
/// Mutation, measured: adding `R` to the schema's `rewrite-match.level`
/// alone fails this test.
#[test]
fn the_irs_constants_are_the_schemas_lists() {
    let schema = schema();
    let set = |v: &[&str]| v.iter().map(|s| (*s).to_string()).collect::<BTreeSet<_>>();
    assert_eq!(set(pact_ir::ir::Obligation::WORDS), one_list("schema rewrite.obligation", &schema).unwrap());
    assert_eq!(set(pact_ir::rewrite::Into::WORDS), one_list("schema rewrite-produces.into", &schema).unwrap());
    assert_eq!(set(pact_ir::plan::Prefer::WORDS), one_list("schema serving-promise.prefer", &schema).unwrap());
    let ranked: Vec<&str> = pact_ir::ir::Level::ALL.iter().filter(|l| l.rank().is_some()).map(|l| l.word()).collect();
    assert_eq!(set(&ranked), one_list("schema rewrite-match.level", &schema).unwrap());
}
