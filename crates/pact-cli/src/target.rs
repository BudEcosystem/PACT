//! `pact check --target <table.yaml>`: what a host keeps of every field a
//! workspace writes (`site-docs/reference/cli.md`, "What a host keeps").
//!
//! A host that imports PACT into its own shapes keeps some fields as written,
//! builds others out of its own parts, and has nothing for the rest. It knows
//! which is which; what it cannot know by itself is which fields a particular
//! tree WROTE, and the day PACT gains a field its table has never heard of, a
//! tree that writes it loses it with nothing said. So the host hands PACT its
//! table — one row per `<group>.<field>`, `{outcome: carried | mapped | loss,
//! how}` — and this walks the loaded document through the specification, the
//! way the schema walks it, and says for every field written what the host does
//! with it, and where it is. A written field the table does not mention is a
//! **silent loss**, listed on its own, which is what turns a new field into a
//! failing contract test rather than a quiet drop.
//!
//! The walk goes into a field's value only when its row keeps it (`carried` or
//! `mapped`): a lost or unmentioned field is lost whole, and what is written
//! inside it is not reported a second time.
//!
//! The table is the shape of `pydantic_ai_registry.yaml`: rows under a
//! top-level `fields:` (anything else at the top, a version line, is the
//! host's), or at the top when there is no `fields:`. A row's `how` is its
//! words for what happens; `construct` is read where `how` is not written, so
//! that registry is itself a table. Every other key of a row is the host's and
//! comes back, as written, under `row` on each entry it decides.

use camino::{Utf8Path, Utf8PathBuf};
use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::{Map, Node, Value};
use pact_schema::{Group, Schema, Ty};
use serde_json::{Value as J, json};
use std::collections::{BTreeMap, BTreeSet};

const OUTCOMES: [&str; 3] = ["carried", "mapped", "loss"];

/// One row of a host's table.
struct Row {
    outcome: &'static str,
    how: String,
    /// The row's other keys, the host's own, handed back as written.
    extra: serde_json::Map<String, J>,
}

/// A host's table, read.
pub struct Table {
    path: Utf8PathBuf,
    rows: BTreeMap<String, Row>,
}

impl Table {
    /// Read `path`, saying in `diags` what is wrong with it. `None` when there is
    /// nothing to report against.
    pub fn read(path: &Utf8Path, schema: &Schema, diags: &mut Diagnostics) -> Option<Table> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                diags.push(Diagnostic::error(
                    "target/unreadable",
                    Span::whole_file(path),
                    format!("The table '{path}' could not be read ({e})."),
                    "Name the host's table file, written in YAML.",
                ));
                return None;
            }
        };
        diags.add_source(path, text.clone());
        let node = match pact_doc::parse_yaml(&text, path) {
            Ok(n) => n,
            Err(d) => {
                diags.push(*d);
                return None;
            }
        };
        let Some(top) = node.as_map() else {
            diags.push(Diagnostic::error(
                "target/unreadable",
                node.span.clone(),
                format!("The table '{path}' holds no rows: it is not a set of settings."),
                "Write one row per field: `agent.instructions: {outcome: carried, how: …}`.",
            ));
            return None;
        };
        let rows_at = top
            .get("fields")
            .and_then(|e| e.node.as_map())
            .unwrap_or(top);
        let mut rows = BTreeMap::new();
        for (key, entry) in rows_at {
            if !names_a_field(key, schema) {
                diags.push(Diagnostic::note(
                    "target/a-row-for-nothing",
                    entry.key_span.clone(),
                    format!(
                        "'{key}' in the table names no field PACT has, so no tree can write it \
                         and the row decides nothing."
                    ),
                    "Nothing to do if it is the host's own row. A PACT field is written \
                     `<group>.<field>`, as `agent.instructions` or `port.through`."
                        .to_string(),
                ));
                continue;
            }
            let Some(row) = entry.node.as_map() else {
                diags.push(not_an_outcome(key, &entry.node));
                continue;
            };
            let outcome = row
                .get("outcome")
                .and_then(|o| o.node.as_str())
                .and_then(|o| OUTCOMES.iter().find(|w| **w == o.trim()).copied());
            let Some(outcome) = outcome else {
                diags.push(not_an_outcome(
                    key,
                    row.get("outcome").map_or(&entry.node, |o| &o.node),
                ));
                continue;
            };
            let how = ["how", "construct"]
                .iter()
                .find_map(|k| row.get(*k).and_then(|e| e.node.as_str()))
                .unwrap_or("")
                .trim()
                .to_string();
            let extra = row
                .iter()
                .filter(|(k, _)| !matches!(k.as_str(), "outcome" | "how"))
                .map(|(k, e)| (k.clone(), e.node.to_json()))
                .collect();
            rows.insert(
                key.clone(),
                Row {
                    outcome,
                    how,
                    extra,
                },
            );
        }
        Some(Table {
            path: path.to_owned(),
            rows,
        })
    }
}

fn not_an_outcome(key: &str, at: &Node) -> Diagnostic {
    Diagnostic::error(
        "target/not-an-outcome",
        at.span.clone(),
        format!(
            "The row for '{key}' says nothing a report can use: each row's `outcome:` is one \
             of carried, mapped or loss."
        ),
        format!("Write it as `{key}: {{outcome: carried, how: <what the host does with it>}}`."),
    )
}

/// `<group>.<field>` of the specification, or `<group>.x-<anything>`.
fn names_a_field(key: &str, schema: &Schema) -> bool {
    let Some((group, field)) = key.split_once('.') else {
        return false;
    };
    schema.group(group).is_some_and(|g| {
        field.starts_with("x-")
            || g.fields
                .iter()
                .any(|f| f.name == field || f.aliases.iter().any(|a| a == field))
    })
}

/// One field the author wrote.
struct Written {
    field: String,
    path: String,
    span: Span,
    /// The agents it is about: the one it is written in, or every agent that
    /// reaches the entry it is written in. Empty for the workspace's own.
    agents: Vec<String>,
}

/// The report, as `--json` carries it under `target`.
pub fn report(document: &Node, top: &str, schema: &Schema, table: &Table, root: &Utf8Path) -> J {
    let mut walker = Walker {
        schema,
        reach: Reach::of(document, schema, top),
        table,
        written: Vec::new(),
    };
    if let Some(group) = schema.group(top) {
        walker.walk(document, group, "", &[]);
    }
    let written = walker.written;
    let entry = |w: &Written, row: Option<&Row>| {
        let mut o = serde_json::Map::new();
        o.insert("field".into(), J::String(w.field.clone()));
        o.insert("path".into(), J::String(w.path.clone()));
        o.insert("file".into(), J::String(relative(&w.span.file, root)));
        o.insert("line".into(), json!(w.span.line));
        o.insert("column".into(), json!(w.span.col));
        match row {
            Some(r) => {
                o.insert("how".into(), J::String(r.how.clone()));
                o.insert("row".into(), J::Object(r.extra.clone()));
            }
            None => {
                o.insert("agents".into(), json!(w.agents));
            }
        }
        J::Object(o)
    };
    let empty = || json!({ "carried": [], "mapped": [], "lost": [] });
    let mut agents: BTreeMap<String, J> = BTreeMap::new();
    for key in document
        .get("agents")
        .and_then(Node::as_map)
        .into_iter()
        .flat_map(|m| m.keys())
    {
        agents.insert(key.clone(), empty());
    }
    let mut workspace = empty();
    let mut silent = Vec::new();
    for w in &written {
        let Some(row) = table.rows.get(&w.field) else {
            silent.push(entry(w, None));
            continue;
        };
        let bucket = match row.outcome {
            "carried" => "carried",
            "mapped" => "mapped",
            _ => "lost",
        };
        let one = entry(w, Some(row));
        if w.agents.is_empty() {
            push(&mut workspace, bucket, one);
        } else {
            for a in &w.agents {
                push(
                    agents.entry(a.clone()).or_insert_with(empty),
                    bucket,
                    one.clone(),
                );
            }
        }
    }
    json!({
        "table": table.path.as_str(),
        "agents": agents,
        "workspace": workspace,
        "silent_losses": silent,
    })
}

fn push(bucket: &mut J, list: &str, entry: J) {
    if let Some(items) = bucket.get_mut(list).and_then(J::as_array_mut) {
        items.push(entry);
    }
}

fn relative(file: &Utf8Path, root: &Utf8Path) -> String {
    match file.strip_prefix(root) {
        Ok(rest) if rest.as_str().is_empty() => ".".to_string(),
        Ok(rest) => rest.to_string(),
        Err(_) => file.to_string(),
    }
}

/// The report in words, after the check's own, for a person.
pub fn in_words(report: &J) -> String {
    let count = |b: &J, k: &str| b.get(k).and_then(J::as_array).map_or(0, Vec::len);
    let mut out = format!(
        "Against {}:\n",
        report["table"].as_str().unwrap_or("the table")
    );
    let mut line = |who: &str, b: &J| {
        out.push_str(&format!(
            "  {who}: {} carried, {} mapped, {} lost\n",
            count(b, "carried"),
            count(b, "mapped"),
            count(b, "lost")
        ));
        for lost in b.get("lost").and_then(J::as_array).into_iter().flatten() {
            out.push_str(&format!(
                "    lost: {} ({}){}\n",
                lost["path"].as_str().unwrap_or(""),
                lost["field"].as_str().unwrap_or(""),
                lost["how"]
                    .as_str()
                    .filter(|h| !h.is_empty())
                    .map(|h| format!(" — {h}"))
                    .unwrap_or_default()
            ));
        }
    };
    for (key, bucket) in report["agents"].as_object().into_iter().flatten() {
        line(&format!("agent '{key}'"), bucket);
    }
    line("the workspace", &report["workspace"]);
    let silent = report["silent_losses"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    if silent.is_empty() {
        out.push_str("  Every field written is in the table.\n");
    } else {
        out.push_str(&format!(
            "  {} written field(s) the table does not mention, so nothing says what happens to them:\n",
            silent.len()
        ));
        for s in silent {
            out.push_str(&format!(
                "    {} ({}) at {}:{}\n",
                s["path"].as_str().unwrap_or(""),
                s["field"].as_str().unwrap_or(""),
                s["file"].as_str().unwrap_or(""),
                s["line"]
            ));
        }
    }
    out
}

/// The walk through the document, carrying what every step reads.
struct Walker<'a> {
    schema: &'a Schema,
    reach: Reach,
    table: &'a Table,
    written: Vec<Written>,
}

impl Walker<'_> {
    /// Every field written under `node`, a value of `group`, in document order.
    fn walk(&mut self, node: &Node, group: &Group, at: &str, owners: &[String]) {
        let Some(map) = node.as_map() else { return };
        for (key, entry) in map {
            let path = if at.is_empty() {
                key.clone()
            } else {
                format!("{at}.{key}")
            };
            let field = group
                .fields
                .iter()
                .find(|f| f.name == *key || f.aliases.iter().any(|a| a == key));
            let name = match field {
                Some(f) => format!("{}.{}", group.name, f.name),
                None if key.starts_with("x-") => format!("{}.{key}", group.name),
                // Something the schema refuses: `pact check` has already said so.
                None => continue,
            };
            self.written.push(Written {
                field: name.clone(),
                path: path.clone(),
                span: entry.key_span.clone(),
                agents: owners.to_vec(),
            });
            let keeps = self
                .table
                .rows
                .get(&name)
                .is_some_and(|r| r.outcome != "loss");
            if let (true, Some(f)) = (keeps, field) {
                // At the top of a workspace each entry of a collection belongs
                // to the agents that reach it, and an agent's own entry to it.
                let collection =
                    (at.is_empty() && group.name == "workspace").then_some(key.as_str());
                self.descend(&entry.node, &f.ty, &path, owners, collection);
            }
        }
    }

    fn descend(
        &mut self,
        value: &Node,
        ty: &Ty,
        at: &str,
        owners: &[String],
        collection: Option<&str>,
    ) {
        let schema = self.schema;
        match ty {
            Ty::Group(name) => {
                if let Some(g) = schema.group(name) {
                    self.walk(value, g, at, owners);
                }
            }
            Ty::Moment | Ty::Comparand if value.as_map().is_some() => {
                let name = if matches!(ty, Ty::Moment) {
                    "moment"
                } else {
                    "comparand"
                };
                if let Some(g) = schema.group(name) {
                    self.walk(value, g, at, owners);
                }
            }
            Ty::ListOf(inner) => match &value.value {
                Value::List(items) => {
                    for (i, item) in items.iter().enumerate() {
                        self.descend(item, inner, &format!("{at}[{i}]"), owners, None);
                    }
                }
                _ => self.descend(value, inner, at, owners, None),
            },
            Ty::MapOf(inner) => {
                for (key, entry) in value.as_map().into_iter().flatten() {
                    let whose: Vec<String> = match collection {
                        Some("agents") => vec![key.clone()],
                        Some(c) => self.reach.agents_reaching(c, key),
                        None => owners.to_vec(),
                    };
                    self.descend(&entry.node, inner, &format!("{at}.{key}"), &whose, None);
                }
            }
            _ => {}
        }
    }
}

/// Which agents reach each entry of the workspace's collections.
///
/// An agent reaches what it names — through every field the specification
/// marks `names: <collection>`, followed on into what those entries name in
/// turn (a tool's `connect:` reaches its resource, a policy's rule its
/// question) — and what covers it unnamed: an entry that `applies-to:
/// every-agent`, and a port whose `answers:` is the agent. Another agent is
/// never reached this way; a teammate's fields are its own.
struct Reach {
    by: BTreeMap<(String, String), BTreeSet<String>>,
}

impl Reach {
    fn of(document: &Node, schema: &Schema, top: &str) -> Reach {
        let mut by: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
        let collections: BTreeSet<&str> = schema
            .group(top)
            .into_iter()
            .flat_map(|g| g.fields.iter())
            .filter(|f| matches!(&f.ty, Ty::MapOf(inner) if matches!(**inner, Ty::Group(_))))
            .map(|f| f.name.as_str())
            .filter(|c| *c != "agents")
            .collect();
        let Some(agents) = document.get("agents").and_then(Node::as_map) else {
            return Reach { by };
        };
        for (agent, entry) in agents {
            let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
            let mut todo: Vec<(String, String)> = Vec::new();
            names_in(
                &entry.node,
                schema.group("agent"),
                schema,
                document,
                &collections,
                &mut todo,
            );
            for c in &collections {
                for (key, e) in document.get(c).and_then(Node::as_map).into_iter().flatten() {
                    let every =
                        e.node.get("applies-to").and_then(Node::as_str) == Some("every-agent");
                    let answers = *c == "ports"
                        && e.node.get("answers").and_then(Node::as_str).map(str::trim)
                            == Some(agent.as_str());
                    if every || answers {
                        todo.push(((*c).to_string(), key.clone()));
                    }
                }
            }
            while let Some(next) = todo.pop() {
                if !seen.insert(next.clone()) {
                    continue;
                }
                let (c, key) = &next;
                let group = schema
                    .group(top)
                    .and_then(|g| g.fields.iter().find(|f| f.name == *c))
                    .and_then(|f| match &f.ty {
                        Ty::MapOf(inner) => match &**inner {
                            Ty::Group(name) => schema.group(name),
                            _ => None,
                        },
                        _ => None,
                    });
                if let Some(node) = document.get(c).and_then(|m| m.get(key)) {
                    names_in(node, group, schema, document, &collections, &mut todo);
                }
            }
            for k in seen {
                by.entry(k).or_default().insert(agent.clone());
            }
        }
        Reach { by }
    }

    fn agents_reaching(&self, collection: &str, key: &str) -> Vec<String> {
        self.by
            .get(&(collection.to_string(), key.to_string()))
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default()
    }
}

/// Every `(collection, key)` a value of `group` names, through `names:`.
fn names_in(
    node: &Node,
    group: Option<&Group>,
    schema: &Schema,
    document: &Node,
    collections: &BTreeSet<&str>,
    out: &mut Vec<(String, String)>,
) {
    let (Some(map), Some(group)) = (node.as_map(), group) else {
        return;
    };
    for f in &group.fields {
        let Some(entry) = map.get(&f.name) else {
            continue;
        };
        for target in f.names.iter().filter(|n| collections.contains(n.as_str())) {
            let Some(have) = document.get(target).and_then(Node::as_map) else {
                continue;
            };
            for name in words(&entry.node) {
                // `<tool>/<action>` names the tool.
                let name = name.split('/').next().unwrap_or(name).trim();
                if have.contains_key(name) {
                    out.push((target.clone(), name.to_string()));
                }
            }
        }
        inner(&entry.node, &f.ty, schema, document, collections, out);
    }
}

fn inner(
    node: &Node,
    ty: &Ty,
    schema: &Schema,
    document: &Node,
    collections: &BTreeSet<&str>,
    out: &mut Vec<(String, String)>,
) {
    match ty {
        Ty::Group(name) => names_in(node, schema.group(name), schema, document, collections, out),
        Ty::ListOf(t) => match &node.value {
            Value::List(items) => {
                for item in items {
                    inner(item, t, schema, document, collections, out);
                }
            }
            _ => inner(node, t, schema, document, collections, out),
        },
        Ty::MapOf(t) => {
            for entry in node.as_map().into_iter().flat_map(Map::values) {
                inner(&entry.node, t, schema, document, collections, out);
            }
        }
        _ => {}
    }
}

fn words(node: &Node) -> Vec<&str> {
    match &node.value {
        Value::Str(s) => vec![s.as_str()],
        Value::List(items) => items.iter().filter_map(Node::as_str).collect(),
        _ => Vec::new(),
    }
}
