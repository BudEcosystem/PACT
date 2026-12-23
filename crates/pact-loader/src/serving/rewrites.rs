//! **Rewrite records** (docs/102 §7.5; plan §4.3).
//!
//! Owner: slice S3 (phases 5-6): what a rewrite record must say to be
//! admitted — a match narrower than its operation, one-atom conditions, and a
//! patch of literals and bound names onto a target the schema knows.
//!
//! A rewrite (`rewrites/<name>.yaml`) holds a match, the names it binds, the
//! conditions under which it applies, and what it produces: always a spec
//! patch. Nothing in it is worked out. A bound name is a **reference** into
//! the match ([`reference`]), and a patch value `bind:<name>` is replaced by
//! the value bound, as it is ([`bound_name`]). `pact_ir::rewrite` reads the
//! records through [`check_one`], so the matcher never sees a record this
//! module refuses.
//!
//! # Facts
//!
//! A fact is read where it is recorded, as packages read them
//! (`super::packages`), for the pool the match runs on ([`read_fact`]):
//! `model.<x>` from the row of each model the pool serves (`facts.<x>`, else
//! the row's own `<x>`), `engine.<x>` from the pool's engine record,
//! `device.<x>` from the cluster's class of each device the pool asks for,
//! `cluster.<x>` from the deployment's cluster record, `deployment.<x>` from
//! the merged deployment, `observed.<x>` from the matched node's observed
//! attribute (the IR's, read by `pact_ir::rewrite`, never a record), and
//! anything else from the pool itself (`unit.parallel.ep`). A fact the record does not hold is **missing** (the
//! record is the whole truth of what it describes: `present: no` holds); one
//! that cannot be read at all — no pool, no row, readings that disagree — is
//! **unknown**, and an unknown value never satisfies a condition.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/a-rewrite-that-matches-everything` | `matches` names an operation and nothing narrower: no `kind`, no `attrs`, no `pool-has` |
//! | `serving/a-rewrite-condition-that-is-not-one-atom` | `applies-when` is empty; an atom compares nothing, or neither a fact nor a measured value; a fact atom carries `statistic`, `at` or `over`; a measured value has no `over`, a percentile no `at`, another statistic an `at`; a measured value is held `present: no` (unknown never holds); a value is an expression or a `fact:` that reads nothing; a measured value is held against a literal that is not a number |
//! | `serving/an-ir-only-rewrite` | `produces` or its `patch` is missing, or writes no field (an empty map, or maps of nothing but empty maps): nothing could roll the change back or explain it |
//! | `serving/a-bind-that-is-not-a-name` | a bound name is not one of the eleven references; a patch key or value carries `bind:` other than as `bind:<a name the rewrite binds>` |
//! | `serving/a-name-for-nothing` | `matches.node` or `decomposes` is no row of `spec/kernel.yaml` and no `plugin:<record>/<name>` an engine-plugin record lists; a fact path reads from nothing; `produces.record` or a `record.` reference names no record; a fixture names no deployment or package fixture |
//! | `serving/a-rewrite-patch-outside-its-target` | a deployment patch writes a field no deployment has; a binding patch writes anything but `binds[].served-as` (with the `agent` and `model` naming the line); a workspace patch writes a host-only field |

use std::collections::{BTreeMap, BTreeSet};

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::{Node, Value};
use pact_schema::{Schema, Ty};

use super::{Catalogue, Merged, at, span_of, text_of, words};

/// A match that narrows nothing beyond its operation.
pub const MATCHES_EVERYTHING: &str = "serving/a-rewrite-that-matches-everything";
/// A condition that is not one comparison of one value.
pub const NOT_ONE_ATOM: &str = "serving/a-rewrite-condition-that-is-not-one-atom";
/// A rewrite that produces no spec patch.
pub const IR_ONLY: &str = "serving/an-ir-only-rewrite";
/// A bound name that is not a reference, or a `bind:` that is not a name.
pub const NOT_A_NAME: &str = "serving/a-bind-that-is-not-a-name";
/// A name the catalogue (or the kernel) holds nothing under.
pub const NAMES_NOTHING: &str = "serving/a-name-for-nothing";
/// A patch that writes outside what its target may be written.
pub const OUTSIDE_TARGET: &str = "serving/a-rewrite-patch-outside-its-target";

/// What a patch value or key is when it is a bound name: `bind:<name>`.
pub const BIND: &str = "bind:";
/// What a comparison value is when it names a fact: `fact:<path>`.
pub const FACT: &str = "fact:";

/// The four comparisons of a condition, in the schema's order.
pub const COMPARISONS: [&str; 4] = ["more-than", "less-than", "is", "present"];

/// The heads of a fact path read from somewhere other than the pool itself.
pub const FACT_HEADS: [&str; 5] = ["model", "engine", "device", "cluster", "deployment"];

/// The head of a fact that is an observed attribute of the matched node
/// (L5 and L6 from a profile, O from an observed state), read by the matcher
/// from the node itself, never from a record.
pub const OBSERVED: &str = "observed";

/// One reference a rewrite may bind a name to (the schema's `rewrite.binds`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reference {
    /// `matched.node`: the matched node's id.
    Node,
    /// `matched.pool`: the name of the pool the match runs on.
    Pool,
    /// `matched.work`: the name of the work matched (or the one work its pool runs).
    Work,
    /// `matched.deployment`: the deployment's name.
    Deployment,
    /// `matched.agent`: the agent an L0 match is (an agent's node), or whose
    /// loop the matched stage is a step of.
    Agent,
    /// `matched.model`: the model that agent is bound to call.
    Model,
    /// `matched.path`: an L0 match's path in its workspace
    /// (`loops.<loop>.steps.<stage>`), as a binding's `served-as.loop`
    /// holds it — never the IR's id.
    Path,
    /// `matched.workspace-digest`: the digest of the workspace an L0 match
    /// is in, as a binding's `served-as.workspace-digest` holds it.
    WorkspaceDigest,
    /// `fact.<path>`: a fact, read as [`read_fact`] reads it.
    Fact(String),
    /// `observed.<attr>`: an observed attribute of the matched node.
    Observed(String),
    /// `record.<subject>/<name>.<path>`: a field of one record.
    Record { subject: String, name: String, path: String },
}

/// The reference `text` is, or `None` when it is none of the eleven. A path
/// holds letters, digits, `.`, `-` and `_` only (a record's `/` is its own):
/// an operator, a space or a bracket makes it an expression, never a name.
pub fn reference(text: &str) -> Option<Reference> {
    let t = text.trim();
    match t {
        "matched.node" => return Some(Reference::Node),
        "matched.pool" => return Some(Reference::Pool),
        "matched.work" => return Some(Reference::Work),
        "matched.deployment" => return Some(Reference::Deployment),
        "matched.agent" => return Some(Reference::Agent),
        "matched.model" => return Some(Reference::Model),
        "matched.path" => return Some(Reference::Path),
        "matched.workspace-digest" => return Some(Reference::WorkspaceDigest),
        _ => {}
    }
    if let Some(path) = t.strip_prefix("fact.") {
        return is_path(path).then(|| Reference::Fact(path.to_string()));
    }
    if let Some(attr) = t.strip_prefix("observed.") {
        return is_path(attr).then(|| Reference::Observed(attr.to_string()));
    }
    let rest = t.strip_prefix("record.")?;
    let (subject, rest) = rest.split_once('/')?;
    let (name, path) = rest.split_once('.')?;
    (is_word(subject) && is_word(name) && is_path(path)).then(|| Reference::Record {
        subject: subject.to_string(),
        name: name.to_string(),
        path: path.to_string(),
    })
}

/// A name a rewrite binds, or a word of a path: letters, digits, `-`, `_`.
pub fn is_word(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A dotted path of words, with no empty segment.
pub fn is_path(text: &str) -> bool {
    !text.is_empty() && text.split('.').all(is_word)
}

/// The name `text` binds when it is exactly `bind:<name>`.
pub fn bound_name(text: &str) -> Option<&str> {
    text.strip_prefix(BIND).filter(|n| is_word(n))
}

/// Whether a fact path reads from somewhere: one of [`FACT_HEADS`] with a
/// path after it, an observed attribute of the matched node
/// (`observed.<attr>`, as `binds:` reads it), or a field of a pool
/// (`unit.parallel.ep`).
pub fn fact_reads(schema: &Schema, path: &str) -> bool {
    if !is_path(path) {
        return false;
    }
    let (head, rest) = path.split_once('.').unwrap_or((path, ""));
    if FACT_HEADS.contains(&head) || head == OBSERVED {
        return !rest.is_empty();
    }
    schema.group("pool").is_some_and(|g| g.fields.iter().any(|f| f.name == head || f.aliases.iter().any(|a| a == head)))
}

/// What reading a fact found.
#[derive(Debug, Clone, PartialEq)]
pub enum Read {
    /// The value, as written (every reading of it agreed).
    Value(serde_json::Value),
    /// The record it is read from holds no such fact.
    Missing(String),
    /// It could not be read: nothing to read it from, or readings disagree.
    Unknown(String),
}

/// The deployment `name` of a merged catalogue: a deployment, or a package
/// fixture written `<package>@<version>/<fixture>`.
pub fn deployment_named<'a>(cat: &Catalogue<'a>, name: &str) -> Option<&'a Node> {
    if let Some(d) = cat.deployment(name) {
        return Some(d);
    }
    let (package, rest) = name.split_once('@')?;
    let (version, fixture) = rest.split_once('/')?;
    cat.packages(package, version)?.get("fixtures")?.get(fixture)
}

/// Read `path` for `pool` of `deployment` (see the module notes).
pub fn read_fact(cat: &Catalogue, deployment: &Node, pool: Option<&str>, path: &str) -> Read {
    let (head, rest) = path.split_once('.').unwrap_or((path, ""));
    let found = |n: &Node, at_path: &str| at(n, at_path).filter(|v| !matches!(v.value, Value::Null)).map(Node::to_json);
    let of_record = |n: &Node| found(n, &format!("facts.{rest}")).or_else(|| found(n, rest));
    if head == "deployment" {
        return found(deployment, rest).map_or_else(|| Read::Missing(format!("the deployment writes no '{rest}'")), Read::Value);
    }
    if head == "cluster" {
        let Some(c) = deployment.get("cluster").and_then(text_of).and_then(|c| cat.cluster(&c)) else {
            return Read::Unknown("the deployment names no cluster the catalogue holds".to_string());
        };
        return of_record(c).map_or_else(|| Read::Missing(format!("the cluster records no '{rest}'")), Read::Value);
    }
    let Some(pool) = pool else {
        return Read::Unknown(format!("'{path}' is a fact of a pool, and the match runs on none"));
    };
    let Some(p) = deployment.get("pools").and_then(|ps| ps.get(pool)) else {
        return Read::Unknown(format!("the deployment has no pool '{pool}'"));
    };
    let mut readings: Vec<Read> = Vec::new();
    match head {
        "model" => {
            let models = words(p.get("models"));
            if models.is_empty() {
                return Read::Unknown(format!("'{pool}' names no model to read '{path}' from"));
            }
            for m in models {
                readings.push(match cat.model(&m) {
                    Some(row) => of_record(row).map_or_else(|| Read::Missing(format!("the row of '{m}' records no '{rest}'")), Read::Value),
                    None => Read::Unknown(format!("the catalogue has no row for '{m}'")),
                });
            }
        }
        "engine" => {
            let record = p.get("engine").and_then(text_of).and_then(|e| cat.engine(&e));
            readings.push(match record {
                Some(r) => of_record(r).map_or_else(|| Read::Missing(format!("the engine of '{pool}' records no '{rest}'")), Read::Value),
                None => Read::Unknown(format!("'{pool}' names no engine the catalogue has a record of")),
            });
        }
        "device" => {
            let cluster = deployment.get("cluster").and_then(text_of).and_then(|c| cat.cluster(&c));
            let classes: Vec<String> = p
                .get("runs-on")
                .and_then(|r| r.get("devices"))
                .and_then(Node::as_list)
                .into_iter()
                .flatten()
                .filter_map(|d| d.get("class").and_then(text_of))
                .collect();
            let (Some(cluster), false) = (cluster, classes.is_empty()) else {
                return Read::Unknown(format!("'{pool}' asks for no class of device on a cluster the catalogue holds"));
            };
            for c in classes {
                readings.push(match cluster.get("devices").and_then(|d| d.get(&c)) {
                    Some(device) => of_record(device).map_or_else(|| Read::Missing(format!("the device class '{c}' records no '{rest}'")), Read::Value),
                    None => Read::Unknown(format!("the cluster has no device class '{c}'")),
                });
            }
        }
        _ => readings.push(found(p, path).map_or_else(|| Read::Missing(format!("'{pool}' writes no '{path}'")), Read::Value)),
    }
    agree(readings)
}

/// One reading of several: unknown when any is, missing when every one is,
/// the value when every one is that value; readings that disagree are
/// unknown.
fn agree(readings: Vec<Read>) -> Read {
    let mut values: Vec<serde_json::Value> = Vec::new();
    let mut missing: Option<String> = None;
    for r in readings {
        match r {
            Read::Unknown(why) => return Read::Unknown(why),
            Read::Missing(why) => missing = Some(why),
            Read::Value(v) => values.push(v),
        }
    }
    match (missing, values.first()) {
        (Some(why), None) => Read::Missing(why),
        (Some(why), Some(_)) => Read::Unknown(format!("some readings hold it and some do not: {why}")),
        (None, Some(first)) if values.iter().all(|v| v == first) => Read::Value(first.clone()),
        (None, Some(_)) => Read::Unknown("its readings disagree".to_string()),
        (None, None) => Read::Unknown("there is nothing to read it from".to_string()),
    }
}

/// The operations of `spec/kernel.yaml`, by name.
pub fn kernel_ops() -> BTreeSet<String> {
    pact_doc::parse_yaml(super::verbs::SPEC_KERNEL, camino::Utf8Path::new("spec/kernel.yaml"))
        .ok()
        .and_then(|doc| doc.get("ops").and_then(Node::as_map).map(|m| m.keys().cloned().collect()))
        .unwrap_or_default()
}

/// Whether `op` names an operation: a row of `spec/kernel.yaml`, or
/// `plugin:<record>/<name>` where the engine-plugin record lists the name in
/// a section of its `tokens:` (as `<name>` or `<section>.<name>`). The reason
/// when it does not.
pub fn op_names_something(cat: &Catalogue, ops: &BTreeSet<String>, op: &str) -> Result<(), String> {
    let op = op.trim();
    let Some(rest) = op.strip_prefix("plugin:") else {
        return if ops.contains(op) {
            Ok(())
        } else {
            Err(format!("'{op}' is no operation of the kernel (`spec/kernel.yaml` `ops:`)"))
        };
    };
    let Some((record, token)) = rest.split_once('/').filter(|(r, t)| !r.is_empty() && !t.is_empty()) else {
        return Err(format!("'{op}' is not written `plugin:<record>/<name>`"));
    };
    let Some(plugin) = cat.records("engine-plugins", record) else {
        return Err(format!("there is no engine-plugin record '{record}' under `records/engine-plugins/`"));
    };
    let listed = plugin.get("tokens").and_then(Node::as_map).into_iter().flatten().any(|(section, e)| {
        e.node.get(token).is_some() || token.strip_prefix(section.as_str()).and_then(|t| t.strip_prefix('.')).is_some_and(|t| e.node.get(t).is_some())
    });
    if listed { Ok(()) } else { Err(format!("the engine-plugin record '{record}' lists no '{token}' under `tokens:`")) }
}

/// Every rule of this module, over every rewrite of the catalogue.
pub fn check(cat: &Catalogue, _merged: &[Merged], diags: &mut Diagnostics) {
    let Some(rewrites) = cat.root.get("rewrites").and_then(Node::as_map) else {
        return;
    };
    for (name, entry) in rewrites {
        check_one(cat, name, &entry.node, diags);
    }
}

/// Every rule of this module, over one rewrite record (`pact_ir::rewrite`
/// reads records through it).
pub fn check_one(cat: &Catalogue, name: &str, r: &Node, diags: &mut Diagnostics) {
    if r.as_map().is_none() {
        return;
    }
    let ops = kernel_ops();
    let binds: BTreeMap<String, String> = r
        .get("binds")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
        .map(|(k, e)| (k.clone(), text_of(&e.node).unwrap_or_default()))
        .collect();
    matches(cat, &ops, name, r, diags);
    conditions(cat, name, r, diags);
    bound_names(cat, name, r, &binds, diags);
    produces(cat, name, r, &binds, diags);
    if let Some(op) = r.get("decomposes").and_then(text_of)
        && let Err(why) = op_names_something(cat, &ops, &op)
    {
        diags.push(Diagnostic::error(
            NAMES_NOTHING,
            place(r, "decomposes"),
            format!("Rewrite '{name}' says it breaks down '{op}', and {why}."),
            "Name a row of `spec/kernel.yaml` `ops:`, or `plugin:<record>/<name>` for a name an engine-plugin record lists.",
        ));
    }
    for (i, fixture) in r.get("fixtures").and_then(Node::as_list).into_iter().flatten().enumerate() {
        for side in ["before", "after"] {
            let Some(d) = fixture.get(side).and_then(text_of) else { continue };
            if deployment_named(cat, &d).is_none() {
                diags.push(Diagnostic::error(
                    NAMES_NOTHING,
                    place(r, &format!("fixtures.{i}.{side}")),
                    format!("Rewrite '{name}' checks itself on '{d}' ({side}), and the catalogue has no such deployment or package fixture."),
                    "Name a folder under `deployments/`, or `<package>@<version>/<fixture>` of a package's `fixtures/`.",
                ));
            }
        }
    }
}

fn place(r: &Node, path: &str) -> Span {
    span_of(r, path).unwrap_or_else(|| r.span.clone())
}

fn matches(cat: &Catalogue, ops: &BTreeSet<String>, name: &str, r: &Node, diags: &mut Diagnostics) {
    let Some(m) = r.get("matches") else { return };
    if let Some(op) = m.get("node").and_then(text_of)
        && let Err(why) = op_names_something(cat, ops, &op)
    {
        diags.push(Diagnostic::error(
            NAMES_NOTHING,
            place(r, "matches.node"),
            format!("Rewrite '{name}' matches nodes of '{op}', and {why}."),
            "Name a row of `spec/kernel.yaml` `ops:` (`flow.ask`), or `plugin:<record>/<name>` for a name an engine-plugin record lists.",
        ));
    }
    let non_empty = |key: &str| m.get(key).and_then(Node::as_map).is_some_and(|x| !x.is_empty());
    let kind = m.get("kind").and_then(text_of).is_some_and(|k| !k.is_empty());
    if !kind && !non_empty("attrs") && !non_empty("pool-has") {
        diags.push(Diagnostic::error(
            MATCHES_EVERYTHING,
            place(r, "matches"),
            format!(
                "Rewrite '{name}' matches every node of its operation: its match names no kind, no attribute \
                 and no fact of the pool, so it would be proposed for everything that operation is."
            ),
            "Narrow `matches:` with `kind:` (`decode`), `attrs:` (`{forks: yes}`) or `pool-has:` (`{model.routed-experts: present}`).",
        ));
    }
    for (fact, _) in m.get("pool-has").and_then(Node::as_map).into_iter().flatten() {
        if !fact_reads(cat.schema, fact) {
            diags.push(Diagnostic::error(
                NAMES_NOTHING,
                place(r, &format!("matches.pool-has.{fact}")),
                format!("Rewrite '{name}' asks the pool for '{fact}', which is no fact a pool can be read for."),
                fact_fix(),
            ));
        }
    }
}

fn fact_fix() -> &'static str {
    "Write `model.<fact>`, `engine.<fact>`, `device.<fact>`, `cluster.<fact>`, `deployment.<path>`, or a field of the pool (`unit.parallel.ep`)."
}

/// Characters that make a value an expression rather than a literal or a name.
fn has_operator(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '*' | '+' | '(' | ')' | '^' | '=' | '<' | '>' | '[' | ']' | '{' | '}'))
        || text.contains("bind:")
        || text.contains("let:")
}

fn is_number(text: &str) -> bool {
    text.trim().parse::<f64>().is_ok()
}

fn conditions(cat: &Catalogue, name: &str, r: &Node, diags: &mut Diagnostics) {
    let Some(list) = r.get("applies-when").and_then(Node::as_list) else { return };
    let refuse = |diags: &mut Diagnostics, span: Span, what: String, fix: &str| {
        diags.push(Diagnostic::error(NOT_ONE_ATOM, span, format!("Rewrite '{name}': {what}"), fix));
    };
    if list.is_empty() {
        refuse(
            diags,
            place(r, "applies-when"),
            "`applies-when:` holds no condition, so the rewrite would apply wherever it matches, whatever the load.".to_string(),
            "Write at least one condition — `- {fact: model.routed-experts, more-than: 8}`.",
        );
    }
    for (i, atom) in list.iter().enumerate() {
        let at_path = format!("applies-when.{i}");
        let span = place(r, &at_path);
        let n = i + 1;
        let fact = atom.get("fact").and_then(text_of);
        let metric = atom.get("metric").and_then(text_of);
        let compared: Vec<&str> = COMPARISONS.iter().copied().filter(|c| atom.get(c).is_some()).collect();
        if fact.is_none() && metric.is_none() {
            refuse(diags, span.clone(), format!("condition {n} compares neither a fact nor a measured value."), "Write `fact: <path>` or `metric: <name>` in it.");
            continue;
        }
        if compared.is_empty() {
            refuse(
                diags,
                span.clone(),
                format!("condition {n} compares its value with nothing."),
                "Write one of `more-than:`, `less-than:`, `is:` or `present:` in it.",
            );
        }
        if let Some(f) = &fact {
            for extra in ["statistic", "at", "over"] {
                if atom.get(extra).is_some() {
                    refuse(
                        diags,
                        place(r, &format!("{at_path}.{extra}")),
                        format!("condition {n} reads the fact '{f}', which is one value, and says `{extra}:`, which only a measured value has."),
                        "Leave `statistic:`, `at:` and `over:` out of a condition over a fact.",
                    );
                }
            }
            if !fact_reads(cat.schema, f) {
                diags.push(Diagnostic::error(
                    NAMES_NOTHING,
                    place(r, &format!("{at_path}.fact")),
                    format!("Rewrite '{name}': condition {n} reads '{f}', which is no fact a pool or its records hold."),
                    fact_fix(),
                ));
            }
        }
        if let Some(m) = &metric {
            if !is_path(m) {
                refuse(diags, place(r, &format!("{at_path}.metric")), format!("condition {n} names the measured value '{m}', which is not a name."), "Name the measured value as the observed state names it — `batch-size`.");
            }
            let statistic = atom.get("statistic").and_then(text_of);
            if atom.get("over").is_none() {
                refuse(
                    diags,
                    span.clone(),
                    format!("condition {n} reads '{m}' over no stated length of time, so any window would do and none can be said to be its value."),
                    "Write `over:` — `over: 1h`.",
                );
            }
            match (statistic.as_deref(), atom.get("at").is_some()) {
                (Some("percentile"), false) => refuse(diags, span.clone(), format!("condition {n} reads a percentile of '{m}' and does not say which."), "Write `at:` — `at: p50`."),
                (Some(s), true) if s != "percentile" => refuse(
                    diags,
                    place(r, &format!("{at_path}.at")),
                    format!("condition {n} reads the {s} of '{m}' and names a percentile with `at:`, which only a percentile has."),
                    "Leave `at:` out, or write `statistic: percentile`.",
                ),
                _ => {}
            }
            if atom.get("present").is_some_and(|p| matches!(p.value, Value::Bool(false)) || text_of(p).as_deref() == Some("no")) {
                refuse(
                    diags,
                    place(r, &format!("{at_path}.present")),
                    format!("condition {n} holds when '{m}' is not measured; a value that is not measured is unknown, and unknown never holds, so it never could."),
                    "Hold a measured value against a figure, or write `present: yes`.",
                );
            }
        }
        for c in ["more-than", "less-than", "is"] {
            let Some(v) = atom.get(c).and_then(text_of) else { continue };
            let vspan = place(r, &format!("{at_path}.{c}"));
            if let Some(path) = v.strip_prefix(FACT) {
                if !fact_reads(cat.schema, path) {
                    refuse(diags, vspan, format!("condition {n} compares with '{v}', which is no fact that reads: a value is a literal or `fact:<path>`, never worked out."), fact_fix());
                }
            } else if has_operator(&v) {
                refuse(
                    diags,
                    vspan,
                    format!("condition {n} compares with '{v}', which is an expression: a value is a literal or `fact:<path>`, never worked out."),
                    "Write the figure itself, or `fact:<path>` naming a fact of the same kind.",
                );
            } else if metric.is_some() && c != "is" && !is_number(&v) {
                refuse(
                    diags,
                    vspan,
                    format!("condition {n} holds a measured value against '{v}', which is not a number."),
                    "Write a number — `more-than: 128`.",
                );
            }
        }
    }
}

fn bound_names(cat: &Catalogue, name: &str, r: &Node, binds: &BTreeMap<String, String>, diags: &mut Diagnostics) {
    for (bound, value) in binds {
        let span = place(r, &format!("binds.{bound}"));
        if !is_word(bound) {
            diags.push(Diagnostic::error(
                NOT_A_NAME,
                span.clone(),
                format!("Rewrite '{name}' binds '{bound}', which is not a name: a bound name is letters, digits, `-` and `_`."),
                "Name it with one word — `experts`.",
            ));
        }
        match reference(value) {
            None => diags.push(Diagnostic::error(
                NOT_A_NAME,
                span,
                format!(
                    "Rewrite '{name}' binds '{bound}' to '{value}', which is no reference into the match: a bound name \
                     is a name, never worked out from others."
                ),
                "Bind it to `matched.node`, `matched.pool`, `matched.work`, `matched.deployment`, `matched.agent`, \
                 `matched.model`, `matched.path`, `matched.workspace-digest`, `fact.<path>`, `observed.<name>` or \
                 `record.<subject>/<name>.<path>`.",
            )),
            Some(Reference::Fact(path)) if !fact_reads(cat.schema, &path) => diags.push(Diagnostic::error(
                NAMES_NOTHING,
                span,
                format!("Rewrite '{name}' binds '{bound}' to the fact '{path}', which no pool or record holds."),
                fact_fix(),
            )),
            Some(Reference::Record { subject, name: record, .. }) if cat.records(&subject, &record).is_none() => diags.push(Diagnostic::error(
                NAMES_NOTHING,
                span,
                format!("Rewrite '{name}' binds '{bound}' to a field of '{subject}/{record}', and there is no such record."),
                "Name a record under `records/<subject>/`.",
            )),
            _ => {}
        }
    }
}

/// Whether a patch writes at least one field: a map with a key whose value
/// is anything but an empty map (RFC 7386: an empty map merges nothing).
/// `{pools: {p: {}}}` writes nothing, and is an IR-only rewrite.
fn writes_a_leaf(patch: &Node) -> bool {
    match patch.as_map() {
        None => false,
        Some(m) => m.values().any(|e| match e.node.as_map() {
            Some(_) => writes_a_leaf(&e.node),
            None => true,
        }),
    }
}

fn produces(cat: &Catalogue, name: &str, r: &Node, binds: &BTreeMap<String, String>, diags: &mut Diagnostics) {
    let p = r.get("produces");
    let patch = p.and_then(|p| p.get("patch"));
    if !patch.is_some_and(writes_a_leaf) {
        diags.push(Diagnostic::error(
            IR_ONLY,
            place(r, "produces"),
            format!(
                "Rewrite '{name}' produces no spec patch, so what it changes would live only in the optimiser's graph: \
                 nothing could roll it back or explain it."
            ),
            "Write `produces: {into: deployment, patch: {…}}` — the change, as the target writes itself.",
        ));
        return;
    }
    let (Some(p), Some(patch)) = (p, patch) else { return };
    let mut leaves: Vec<(String, String)> = Vec::new();
    bind_texts(patch, "produces.patch", &mut leaves);
    for (path, text) in leaves {
        let ok = bound_name(&text).is_some_and(|n| binds.contains_key(n));
        if !ok {
            diags.push(Diagnostic::error(
                NOT_A_NAME,
                place(r, &path),
                format!(
                    "Rewrite '{name}' writes '{text}' in its patch: a patch holds literals and `bind:<name>` of a name \
                     it binds ({}), and nothing in it is worked out.",
                    if binds.is_empty() { "it binds none".to_string() } else { binds.keys().cloned().collect::<Vec<_>>().join(", ") }
                ),
                "Bind the value under `binds:` and write `bind:<name>` alone, or write the literal.",
            ));
        }
    }
    let into = p.get("into").and_then(text_of).unwrap_or_default();
    match into.as_str() {
        "deployment" => {
            let mut outside = Vec::new();
            known_fields(cat.schema, "deployment", patch, "", &mut outside);
            for path in outside {
                diags.push(Diagnostic::error(
                    OUTSIDE_TARGET,
                    place(r, "produces.patch"),
                    format!("Rewrite '{name}' patches a deployment's '{path}', which is no field a deployment has."),
                    "Write the patch as a deployment writes itself — `pools: {bind:pool: {settings: {…}}}`.",
                ));
            }
        }
        "record" => {
            let target = p.get("record").and_then(text_of).unwrap_or_default();
            let exists = target.split_once('/').is_some_and(|(s, n)| cat.records(s, n).is_some());
            if !target.is_empty() && !exists {
                diags.push(Diagnostic::error(
                    NAMES_NOTHING,
                    place(r, "produces.record"),
                    format!("Rewrite '{name}' patches the record '{target}', and the catalogue holds no such record."),
                    "Write `record: <subject>/<name>` naming a file under `records/<subject>/`.",
                ));
            }
        }
        "binding" => {
            for path in binding_outside(patch) {
                diags.push(Diagnostic::error(
                    OUTSIDE_TARGET,
                    place(r, "produces.patch"),
                    format!(
                        "Rewrite '{name}' patches a binding's '{path}': a rewrite may write only an agent line's \
                         `served-as` (the opt-in its owner merges), named by its `agent` and `model`."
                    ),
                    "Write `binds: [{agent: <a>, model: <m>, served-as: {…}}]` and nothing else.",
                ));
            }
        }
        "workspace" => {
            let mut host = Vec::new();
            host_only_fields(cat.schema, "workspace", patch, "", &mut host);
            for path in host {
                diags.push(Diagnostic::error(
                    OUTSIDE_TARGET,
                    place(r, "produces.patch"),
                    format!("Rewrite '{name}' patches a workspace's '{path}', which only a host's catalogue may hold."),
                    "Patch the catalogue (`into: deployment`, `record` or `binding`) for what a host writes.",
                ));
            }
        }
        _ => {}
    }
}

/// Every key and text value of `node` that carries `bind:`, with its path.
fn bind_texts(node: &Node, path: &str, out: &mut Vec<(String, String)>) {
    match &node.value {
        Value::Str(s) if s.contains(BIND) => out.push((path.to_string(), s.trim().to_string())),
        Value::Map(m) => {
            for (k, e) in m {
                let here = format!("{path}.{k}");
                if k.contains(BIND) {
                    out.push((path.to_string(), k.trim().to_string()));
                }
                bind_texts(&e.node, &here, out);
            }
        }
        Value::List(items) => {
            for (i, item) in items.iter().enumerate() {
                bind_texts(item, &format!("{path}.{i}"), out);
            }
        }
        _ => {}
    }
}

/// The field `key` of `group`, by name or alias.
fn field_of<'s>(schema: &'s Schema, group: &str, key: &str) -> Option<&'s pact_schema::Field> {
    schema.group(group)?.fields.iter().find(|f| f.name == key || f.aliases.iter().any(|a| a == key))
}

/// Walk `node` as a value of `ty`, calling `visit` on every field reached.
fn walk_ty<'s>(schema: &'s Schema, ty: &'s Ty, node: &Node, path: &str, unknown: &mut Vec<String>, visit: &mut dyn FnMut(&'s pact_schema::Field, &str)) {
    match ty {
        Ty::Group(g) => walk_group(schema, g, node, path, unknown, visit),
        Ty::MapOf(inner) => {
            for (k, e) in node.as_map().into_iter().flatten() {
                walk_ty(schema, inner, &e.node, &join(path, k), unknown, visit);
            }
        }
        Ty::ListOf(inner) => {
            for (i, item) in node.as_list().into_iter().flatten().enumerate() {
                walk_ty(schema, inner, item, &join(path, &i.to_string()), unknown, visit);
            }
        }
        _ => {}
    }
}

fn walk_group<'s>(schema: &'s Schema, group: &str, node: &Node, path: &str, unknown: &mut Vec<String>, visit: &mut dyn FnMut(&'s pact_schema::Field, &str)) {
    for (k, e) in node.as_map().into_iter().flatten() {
        let here = join(path, k);
        match field_of(schema, group, k) {
            Some(f) => {
                visit(f, &here);
                walk_ty(schema, &f.ty, &e.node, &here, unknown, visit);
            }
            None => unknown.push(here),
        }
    }
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() { key.to_string() } else { format!("{path}.{key}") }
}

/// Every path of `patch` that is no field of `group` (a key of a map whose
/// keys an author chooses — a pool's name, or `bind:<name>` — is free).
fn known_fields(schema: &Schema, group: &str, patch: &Node, path: &str, outside: &mut Vec<String>) {
    walk_group(schema, group, patch, path, outside, &mut |_, _| {});
}

/// Every path of `patch` that writes a host-only field of `group`.
fn host_only_fields(schema: &Schema, group: &str, patch: &Node, path: &str, host: &mut Vec<String>) {
    let mut unknown = Vec::new();
    walk_group(schema, group, patch, path, &mut unknown, &mut |f, at| {
        if f.host_only {
            host.push(at.to_string());
        }
    });
}

/// Every path of a binding patch outside `binds[].{agent, model, served-as}`,
/// and every agent line that does not write `served-as`.
fn binding_outside(patch: &Node) -> Vec<String> {
    let mut out = Vec::new();
    for (k, e) in patch.as_map().into_iter().flatten() {
        if k != "binds" {
            out.push(k.clone());
            continue;
        }
        let Some(lines) = e.node.as_list() else {
            out.push("binds".to_string());
            continue;
        };
        for (i, line) in lines.iter().enumerate() {
            let keys: Vec<&String> = line.as_map().map(|m| m.keys().collect()).unwrap_or_default();
            for key in &keys {
                if !matches!(key.as_str(), "agent" | "model" | "served-as") {
                    out.push(format!("binds.{i}.{key}"));
                }
            }
            if !keys.iter().any(|k| k.as_str() == "served-as") {
                out.push(format!("binds.{i}"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: letting `*` through [`is_word`] makes `fact.x*2`
    /// a reference and fails this test; so does reading `record.a.b` (no
    /// `/`) as a record.
    #[test]
    fn a_reference_is_one_of_seven_names_and_never_an_expression() {
        assert_eq!(reference("matched.pool"), Some(Reference::Pool));
        assert_eq!(reference("matched.agent"), Some(Reference::Agent));
        assert_eq!(reference("matched.model"), Some(Reference::Model));
        assert_eq!(reference("matched.path"), Some(Reference::Path));
        assert_eq!(reference("matched.workspace-digest"), Some(Reference::WorkspaceDigest));
        assert_eq!(reference("fact.model.routed-experts"), Some(Reference::Fact("model.routed-experts".into())));
        assert_eq!(reference("observed.batch-sizes.seen"), Some(Reference::Observed("batch-sizes.seen".into())));
        assert_eq!(
            reference("record.artefacts/compile-cache.compiled-for.engine"),
            Some(Reference::Record { subject: "artefacts".into(), name: "compile-cache".into(), path: "compiled-for.engine".into() })
        );
        for bad in ["fact.x*2", "fact.x + 1", "matched.pools", "record.a.b", "fact.", "2", "matched.node.id", "observed.(x)"] {
            assert_eq!(reference(bad), None, "{bad}");
        }
        assert_eq!(bound_name("bind:width"), Some("width"));
        assert_eq!(bound_name("bind:x*2"), None);
        assert_eq!(bound_name("2*bind:x"), None);
    }

    /// Mutation, measured: making [`agree`] keep the first reading when two
    /// disagree fails the third assertion.
    #[test]
    fn readings_that_disagree_are_unknown() {
        let v = |s: &str| Read::Value(serde_json::json!(s));
        assert_eq!(agree(vec![v("8"), v("8")]), v("8"));
        assert!(matches!(agree(vec![Read::Missing("m".into())]), Read::Missing(_)));
        assert!(matches!(agree(vec![v("8"), v("16")]), Read::Unknown(_)));
        assert!(matches!(agree(vec![v("8"), Read::Missing("m".into())]), Read::Unknown(_)));
    }
}
