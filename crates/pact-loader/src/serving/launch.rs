//! **Launch references** in the records (docs/102 §4.5, §15 test 31).
//!
//! An engine record says how the engine is started — `launch.leader`,
//! `launch.workers` and `env:` — and a render-target record says how a target
//! hands a launch variable to the process (`supplies:`). None of it may
//! compute: every value is plain text, written as it stands, or a
//! **reference** the compiler fills in, from the closed roots of
//! `spec/serving-fit.yaml` `references:`:
//!
//! | Root | What it may name |
//! |---|---|
//! | `var:<name>` | a launch variable of the closed kernel, `spec/serving-fit.yaml` `launch-variables:` |
//! | `model.<fact>` | `name`, or a fact the row of every model a pool of the engine loads records under `facts:` |
//! | `settings.<name>` | a neutral setting the engine lists under `settings:` |
//! | `port:<name>` | a port the engine declares under `ports:` |
//! | `storage:<name>` | a place the cluster of every deployment that runs the engine declares under `storage:` |
//! | `parallel.<axis>` | an axis the engine lists under `parallel-axes:` |
//! | `secret:<secret>/<key>` | a value the site keeps, for a variable under `env:` alone |
//! | `tier.<fact>` | `holds` or `store` of the tier being turned on, in the `arguments:` of a tier alone |
//! | `adapter.<fact>` | `name`, `model` or a fact of the adapter's row, in `launch.loads-adapter` alone |
//! | `speaks.template` | the chat template a pool names, in `parsers.template` alone |
//! | `stop.seconds` | how long a pool gives a member to finish its calls, in `before-stop` alone |
//!
//! Both lists are read from `spec/serving-fit.yaml`, never typed here. A value
//! is a reference when it is written whole (`var:rank`, not
//! `--rank=var:rank`). A value written like a reference — a word and a colon
//! and a name (`env:HOME`), or a near miss of a dotted root (`models.name`) —
//! whose root is none of the above is refused rather than passed on as text:
//! the renderer would write it as it stands and the engine would read the
//! words, not the value.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/a-launch-variable-outside-the-kernel` | a reference written where nothing fills it in (`tier.holds` outside a tier's `arguments:`, a `secret:` outside `env:`); a `var:` naming no launch variable of the kernel; a value written as a reference whose root is not one of `references:`; a `supplies:` entry of a record keyed by no launch variable |
//! | `serving/a-name-for-nothing` | a `settings.`, `port:` or `parallel.` reference the engine does not declare; a `launch.runs-only` entry keyed by no kind of work the engine lists; a `model.<fact>` that a row of a model a pool of the engine loads does not record; a `storage:` place the cluster of a deployment that runs the engine does not declare |
//! | `serving/launch-arithmetic-in-a-record` | `$((` anywhere in an engine record or a record under `records/`: a launch is references, never arithmetic — what the layout fixes the compiler computes (`var:world-size`), and the rest the target supplies |
//!
//! A refusal decided on a baseline engine record arrives as a note under the
//! same rule ([`decide_on`]).

use std::collections::BTreeSet;

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::{Node, Value};

use super::lock::serving_fit;
use super::{Basis, Catalogue, Merged, at, decide_on, text_of, words};

const OUTSIDE: &str = "serving/a-launch-variable-outside-the-kernel";
const NOTHING: &str = "serving/a-name-for-nothing";
const ARITHMETIC: &str = "serving/launch-arithmetic-in-a-record";

/// What a launch never holds.
const ARITHMETIC_MARK: &str = "$((";

/// The closed lists of `spec/serving-fit.yaml`: the launch variables, by name,
/// and the reference roots, as written (`var:`, `model.`, …).
struct Kernel {
    variables: Vec<String>,
    roots: Vec<String>,
}

impl Kernel {
    fn read() -> Kernel {
        let table = serving_fit();
        let column = |section: &str, key: &str| -> Vec<String> {
            table
                .as_ref()
                .and_then(|t| t.get(section))
                .and_then(Node::as_list)
                .unwrap_or_default()
                .iter()
                .filter_map(|row| row.get(key).and_then(text_of))
                .collect()
        };
        Kernel {
            variables: column("launch-variables", "name"),
            roots: column("references", "root"),
        }
    }

    /// The root a value is written under, and the name after it.
    fn root_of<'v>(&self, value: &'v str) -> Option<(&str, &'v str)> {
        self.roots.iter().find_map(|root| {
            value
                .strip_prefix(root.as_str())
                .map(|rest| (root.as_str(), rest))
        })
    }

    /// The roots, as a message lists them.
    fn roots_listed(&self) -> String {
        let quoted: Vec<String> = self.roots.iter().map(|r| format!("`{r}`")).collect();
        quoted.join(", ")
    }

    /// Whether a value that is no reference is written like one: a word, a
    /// colon and a name with no room for anything else (`env:HOME`), or a
    /// dotted name whose first word is a root's word give or take a final `s`
    /// (`models.name`, `setting.x`).
    fn looks_like_a_reference(&self, value: &str) -> Option<String> {
        let name_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
        if let Some((word, name)) = value.split_once(':') {
            let word_ok = !word.is_empty()
                && word.starts_with(|c: char| c.is_ascii_lowercase())
                && word.chars().all(|c| c.is_ascii_lowercase() || c == '-');
            let name_ok =
                name.starts_with(|c: char| c.is_ascii_alphabetic()) && name.chars().all(name_char);
            if word_ok && name_ok {
                return Some(format!("{word}:"));
            }
        }
        if let Some((word, name)) = value.split_once('.')
            && !name.is_empty()
            && name.chars().all(name_char)
        {
            let near = self
                .roots
                .iter()
                .filter_map(|r| r.strip_suffix('.'))
                .any(|root| {
                    word != root
                        && (word.strip_suffix('s') == Some(root)
                            || root.strip_suffix('s') == Some(word))
                });
            if near {
                return Some(format!("{word}."));
            }
        }
        None
    }
}

/// Every launch-reference rule, over the catalogue's records and the
/// deployments that use them.
pub fn check(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    let kernel = Kernel::read();
    // One mistake, one message: a reference held once per pool that uses
    // the engine says the same words at the same place.
    let mut said: BTreeSet<(String, String, usize, usize, String)> = BTreeSet::new();
    let mut push = |d: Diagnostic| {
        let id = (
            d.rule.to_string(),
            d.span.file.to_string(),
            d.span.line,
            d.span.col,
            d.message.clone(),
        );
        if said.insert(id) {
            diags.push(d);
        }
    };
    for (name, entry) in cat.engines().into_iter().flatten() {
        let record = &entry.node;
        let basis = Basis::of_record(record);
        let what = format!("the engine record '{name}'");
        arithmetic(record, &what, basis, &mut push);
        for (place, value) in launch_values(record) {
            engine_value(&kernel, record, &what, &place, value, &mut push);
        }
        runs_only_kinds(record, &what, &mut push);
    }
    for (subject, records) in cat
        .root
        .get("records")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
    {
        for (name, entry) in records.node.as_map().into_iter().flatten() {
            let record = &entry.node;
            let what = format!("the record '{name}' under `records/{subject}/`");
            arithmetic(record, &what, Basis::of_record(record), &mut push);
            supplied(&kernel, record, &what, &mut push);
            beside(&kernel, record, &what, &mut push);
        }
    }
    for deployment in merged {
        deployment_facts(cat, &kernel, deployment, &mut push);
    }
}

/// Every value of an engine's launch: `(where, value)`, with `where` the
/// field as an author would find it (`launch.leader`, `env.PORT`).
fn launch_values<'a>(record: &'a Node) -> Vec<(String, &'a Node)> {
    let mut out = Vec::new();
    for role in ["leader", "workers"] {
        for item in record
            .get("launch")
            .and_then(|l| l.get(role))
            .and_then(Node::as_list)
            .unwrap_or_default()
        {
            out.push((format!("launch.{role}"), item));
        }
    }
    for (key, entry) in record
        .get("env")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
    {
        out.push((format!("env.{key}"), &entry.node));
    }
    for (kind, entry) in record
        .get("launch")
        .and_then(|l| l.get("runs-only"))
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
    {
        for item in entry.node.as_list().unwrap_or_default() {
            out.push((format!("launch.runs-only.{kind}"), item));
        }
    }
    let mut list = |place: String, node: Option<&'a Node>| {
        for item in node.and_then(Node::as_list).unwrap_or_default() {
            out.push((place.clone(), item));
        }
    };
    list("launch.loads-adapter".to_string(), at(record, "launch.loads-adapter"));
    list("parsers.template".to_string(), at(record, "parsers.template"));
    list("before-stop".to_string(), record.get("before-stop"));
    for (setting, token) in entries(record.get("settings")) {
        list(format!("settings.{setting}.also-writes"), token.get("also-writes"));
        for (value, arguments) in entries(token.get("writes")) {
            list(format!("settings.{setting}.writes.{value}"), Some(arguments));
        }
    }
    for section in ["parsers.tool-calls", "parsers.reasoning", "precisions"] {
        for (name, token) in entries(at(record, section)) {
            list(format!("{section}.{name}.arguments"), token.get("arguments"));
        }
    }
    for (kind, token) in entries(record.get("keeps")) {
        for (medium, way) in entries(token.get("tiers")) {
            list(format!("keeps.{kind}.tiers.{medium}.arguments"), way.get("arguments"));
        }
    }
    out
}

fn entries(node: Option<&Node>) -> impl Iterator<Item = (&String, &Node)> {
    node.and_then(Node::as_map).into_iter().flatten().map(|(k, e)| (k, &e.node))
}

/// Where each reference of one place alone is filled in, and the names it may
/// have there; `None` for a root filled in everywhere.
fn only_in(root: &str, name: &str, place: &str) -> Option<(bool, &'static str)> {
    Some(match root {
        "secret:" => (
            place.starts_with("env.") && name.split_once('/').is_some_and(|(s, k)| !s.is_empty() && !k.is_empty()),
            "a variable under `env:`, as `secret:<secret>/<key>`",
        ),
        "tier." => (
            place.starts_with("keeps.") && ["holds", "store"].contains(&name),
            "the `arguments:` of a tier (`keeps.<kind>.tiers.<medium>`), as `tier.holds` or `tier.store`",
        ),
        "adapter." => (place == "launch.loads-adapter" && !name.is_empty(), "`launch.loads-adapter`, as `adapter.name`, `adapter.model` or a fact of the adapter's row"),
        "speaks." => (place == "parsers.template" && name == "template", "`parsers.template`, as `speaks.template`"),
        "stop." => (place == "before-stop" && name == "seconds", "`before-stop`, as `stop.seconds`"),
        _ => return None,
    })
}

/// A `launch.runs-only` entry keyed by a kind of work the engine does not
/// list: nothing would ever start a member with it.
fn runs_only_kinds(record: &Node, what: &str, push: &mut impl FnMut(Diagnostic)) {
    let listed: Vec<String> = record
        .get("work-kinds")
        .and_then(Node::as_map)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    for (kind, entry) in record
        .get("launch")
        .and_then(|l| l.get("runs-only"))
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
    {
        if listed.iter().any(|l| l == kind) {
            continue;
        }
        let fix = match nearest(kind, &listed) {
            Some(near) => format!("Write `{near}:` — or list `{kind}` under `work-kinds:` in the record."),
            None => format!("List `{kind}` under `work-kinds:` in the record, or remove the entry."),
        };
        push(decide_on(
            Basis::of_record(record),
            Diagnostic::error(
                NOTHING,
                entry.key_span.clone(),
                format!(
                    "`launch.runs-only.{kind}` of {what} says how a member runs only '{kind}' work, \
                     and the record lists no kind of work '{kind}' under `work-kinds:`, so no pool \
                     would ever be started with it."
                ),
                fix,
            ),
        ));
    }
}

/// One value of an engine's launch, held to the kernel and to what the
/// engine itself declares.
fn engine_value(
    kernel: &Kernel,
    record: &Node,
    what: &str,
    place: &str,
    value: &Node,
    push: &mut impl FnMut(Diagnostic),
) {
    let Some(written) = text_of(value) else {
        return;
    };
    let basis = Basis::of_record(record);
    let Some((root, name)) = kernel.root_of(&written) else {
        if let Some(root) = kernel.looks_like_a_reference(&written) {
            push(decide_on(
                basis,
                unknown_root(kernel, &written, &root, what, place, value.span.clone()),
            ));
        }
        return;
    };
    if let Some((filled, belongs)) = only_in(root, name, place) {
        if !filled {
            push(decide_on(
                basis,
                Diagnostic::error(
                    OUTSIDE,
                    value.span.clone(),
                    format!(
                        "'{written}' in `{place}` of {what} is a reference nothing fills in \
                         there, so the engine would read the words as they stand."
                    ),
                    format!("A `{root}` reference belongs in {belongs}: write it there, or write the value as plain text here."),
                ),
            ));
        }
        return;
    }
    let declared = |field: &str| -> Vec<String> {
        record
            .get(field)
            .and_then(Node::as_map)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    };
    let (listed, field, noun) = match root {
        "var:" => {
            if !kernel.variables.iter().any(|v| v == name) {
                push(decide_on(
                    basis,
                    outside_the_kernel(kernel, &written, name, what, place, value.span.clone()),
                ));
            }
            return;
        }
        "settings." => (declared("settings"), "settings", "setting"),
        "port:" => (declared("ports"), "ports", "port"),
        "parallel." => (declared("parallel-axes"), "parallel-axes", "parallel axis"),
        // Held per deployment, against the rows and clusters it uses.
        _ => return,
    };
    if listed.iter().any(|l| l == name) {
        return;
    }
    let fix = match nearest(name, &listed) {
        Some(near) => {
            format!("Write `{root}{near}` — or declare `{name}` under `{field}:` in the record.")
        }
        None => format!(
            "Declare `{name}` under `{field}:` in the record, or write the value as plain text."
        ),
    };
    push(decide_on(
        basis,
        Diagnostic::error(
            NOTHING,
            value.span.clone(),
            format!(
                "'{written}' in `{place}` of {what} refers to the {noun} '{name}', and the record \
                 declares no {noun} of that name under `{field}:`, so nothing would fill it in: \
                 the engine would read the words as they stand."
            ),
            fix,
        ),
    ));
}

fn outside_the_kernel(
    kernel: &Kernel,
    written: &str,
    name: &str,
    what: &str,
    place: &str,
    at: Span,
) -> Diagnostic {
    let near = nearest(name, &kernel.variables).unwrap_or_else(|| "rank".to_string());
    Diagnostic::error(
        OUTSIDE,
        at,
        format!(
            "'{written}' in `{place}` of {what} names no launch variable: the kernel is {} \
             (`spec/serving-fit.yaml` `launch-variables:`), and a target supplies only those.",
            kernel.variables.join(", ")
        ),
        format!(
            "Write one of the kernel's variables — `var:{near}` — or, for a figure the layout \
             fixes, the static one the compiler works out (`var:world-size`)."
        ),
    )
}

fn unknown_root(
    kernel: &Kernel,
    written: &str,
    root: &str,
    what: &str,
    place: &str,
    at: Span,
) -> Diagnostic {
    Diagnostic::error(
        OUTSIDE,
        at,
        format!(
            "'{written}' in `{place}` of {what} is written as a reference, and `{root}` is no root \
             a launch may refer to: the roots are {} (`spec/serving-fit.yaml` `references:`). \
             Nothing would fill it in, and the engine would read the words as they stand.",
            kernel.roots_listed()
        ),
        format!(
            "Write it under one of {} — `var:rank`, `port:api` — or, if the engine is to read \
             these very words, write them in a form that is no reference.",
            kernel.roots_listed()
        ),
    )
}

/// `$((` in any text of a record.
fn arithmetic(record: &Node, what: &str, basis: Basis, push: &mut impl FnMut(Diagnostic)) {
    let mut found: Vec<(String, Span)> = Vec::new();
    texts(record, &mut found);
    for (text, at) in found {
        if !text.contains(ARITHMETIC_MARK) {
            continue;
        }
        push(decide_on(
            basis,
            Diagnostic::error(
                ARITHMETIC,
                at,
                format!(
                    "'{text}' in {what} computes with `$((`: a launch is references, never \
                     arithmetic. What the unit's layout fixes the compiler works out, and what \
                     only the running process knows the target supplies; a sum in a record is \
                     checked by nothing and differs from target to target."
                ),
                "Replace the arithmetic with the launch variable it computes — `var:world-size` \
                 for machines times devices, `var:dp-start-rank` for a machine's first \
                 data-parallel rank — and let each target fill it in."
                    .to_string(),
            ),
        ));
    }
}

/// Every text leaf under `node`, with its span, in the order written.
fn texts(node: &Node, out: &mut Vec<(String, Span)>) {
    match &node.value {
        Value::Str(s) => out.push((s.clone(), node.span.clone())),
        Value::List(items) => items.iter().for_each(|i| texts(i, out)),
        Value::Map(map) => {
            for (_, entry) in map {
                texts(&entry.node, out);
            }
        }
        _ => {}
    }
}

/// A record's `supplies:`: each key a launch variable of the kernel, each
/// value plain text the target reads, never a reference of a root nobody
/// fills.
fn supplied(kernel: &Kernel, record: &Node, what: &str, push: &mut impl FnMut(Diagnostic)) {
    let basis = Basis::of_record(record);
    for (variable, entry) in record
        .get("supplies")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
    {
        if !kernel.variables.iter().any(|v| v == variable) {
            let near = nearest(variable, &kernel.variables).unwrap_or_else(|| "rank".to_string());
            push(decide_on(
                basis,
                Diagnostic::error(
                    OUTSIDE,
                    entry.key_span.clone(),
                    format!(
                        "{} supplies '{variable}', which is no launch variable: the kernel is {} \
                         (`spec/serving-fit.yaml` `launch-variables:`), and no launch can ask \
                         for anything else.",
                        capitalised(what),
                        kernel.variables.join(", ")
                    ),
                    format!("Key it by the variable it supplies — `{near}:`."),
                ),
            ));
        }
        let Some(value) = entry.node.get("as") else {
            continue;
        };
        let Some(written) = text_of(value) else {
            continue;
        };
        if kernel.root_of(&written).is_none()
            && let Some(root) = kernel.looks_like_a_reference(&written)
        {
            push(decide_on(
                basis,
                unknown_root(
                    kernel,
                    &written,
                    &root,
                    what,
                    &format!("supplies.{variable}.as"),
                    value.span.clone(),
                ),
            ));
        }
    }
}

/// The arguments and variables of a render target's processes beside an engine
/// (`beside:`): references of the same roots, filled in from the engine each
/// is beside, which this record does not name — so a name is held to the
/// kernel alone here, and to the engine when a deployment is rendered.
fn beside(kernel: &Kernel, record: &Node, what: &str, push: &mut impl FnMut(Diagnostic)) {
    let basis = Basis::of_record(record);
    for (engine, companion) in entries(record.get("beside")) {
        let mut values: Vec<(String, &Node)> = Vec::new();
        for item in companion.get("arguments").and_then(Node::as_list).unwrap_or_default() {
            values.push((format!("beside.{engine}.arguments"), item));
        }
        for (kind, arguments) in entries(companion.get("runs-only")) {
            for item in arguments.as_list().unwrap_or_default() {
                values.push((format!("beside.{engine}.runs-only.{kind}"), item));
            }
        }
        for (name, value) in entries(companion.get("env")) {
            values.push((format!("env.{name}"), value));
        }
        for (place, value) in values {
            let Some(written) = text_of(value) else {
                continue;
            };
            let outside = match kernel.root_of(&written) {
                None => kernel.looks_like_a_reference(&written),
                Some(("var:", name)) if !kernel.variables.iter().any(|v| v == name) => {
                    push(decide_on(basis, outside_the_kernel(kernel, &written, name, what, &place, value.span.clone())));
                    None
                }
                Some((root, name)) => only_in(root, name, &place).filter(|(filled, _)| !filled).map(|_| root.to_string()),
            };
            if let Some(root) = outside {
                push(decide_on(basis, unknown_root(kernel, &written, &root, what, &place, value.span.clone())));
            }
        }
    }
}

/// The references whose names a deployment decides: `model.<fact>` against
/// the rows the pools of the engine load, `storage:<name>` against the
/// deployment's cluster.
fn deployment_facts(
    cat: &Catalogue,
    kernel: &Kernel,
    deployment: &Merged,
    push: &mut impl FnMut(Diagnostic),
) {
    let d = &deployment.node;
    let cluster_name = d.get("cluster").and_then(text_of);
    let cluster = cluster_name.as_deref().and_then(|c| cat.cluster(c));
    for (pool, entry) in d.get("pools").and_then(Node::as_map).into_iter().flatten() {
        let Some(engine) = entry.node.get("engine").and_then(text_of) else {
            continue;
        };
        let Some(record) = cat.engine(&engine) else {
            continue;
        };
        let basis = Basis::of_record(record);
        let what = format!("the engine record '{engine}'");
        for (place, value) in launch_values(record) {
            let Some(written) = text_of(value) else {
                continue;
            };
            match kernel.root_of(&written) {
                Some(("model.", fact)) if fact != "name" => {
                    for model in words(entry.node.get("models")) {
                        let Some(row) = cat.model(&model) else {
                            continue;
                        };
                        let facts = row.get("facts").and_then(Node::as_map);
                        if facts.is_some_and(|f| f.contains_key(fact)) {
                            continue;
                        }
                        push(decide_on(
                            basis,
                            Diagnostic::error(
                                NOTHING,
                                value.span.clone(),
                                format!(
                                    "'{written}' in `{place}` of {what} refers to the fact \
                                     '{fact}' of the model, and the row of '{model}', which pool \
                                     '{pool}' of the deployment '{}' loads, records no '{fact}' \
                                     under `facts:`, so nothing would fill it in.",
                                    deployment.name
                                ),
                                format!(
                                    "Add `facts: {{{fact}: <its value>}}` to the row '{model}' in \
                                     catalog.yaml, or write `model.name` or plain text."
                                ),
                            ),
                        ));
                    }
                }
                Some(("storage:", place_name)) => {
                    let (Some(cluster_name), Some(cluster)) = (&cluster_name, cluster) else {
                        continue;
                    };
                    let places: Vec<String> = cluster
                        .get("storage")
                        .and_then(Node::as_map)
                        .map(|m| m.keys().cloned().collect())
                        .unwrap_or_default();
                    if places.iter().any(|p| p == place_name) {
                        continue;
                    }
                    let fix = match nearest(place_name, &places) {
                        Some(near) => format!(
                            "Write `storage:{near}` — or declare `{place_name}` under `storage:` \
                             in clusters/{cluster_name}/cluster.yaml."
                        ),
                        None => format!(
                            "Declare `{place_name}: {{kind: shared-filesystem, at: <where>}}` under \
                             `storage:` in clusters/{cluster_name}/cluster.yaml."
                        ),
                    };
                    push(decide_on(
                        basis,
                        Diagnostic::error(
                            NOTHING,
                            value.span.clone(),
                            format!(
                                "'{written}' in `{place}` of {what} refers to the storage place \
                                 '{place_name}', and the cluster '{cluster_name}', where pool \
                                 '{pool}' of the deployment '{}' runs, declares no such place \
                                 under `storage:`, so nothing would fill it in.",
                                deployment.name
                            ),
                            fix,
                        ),
                    ));
                }
                _ => {}
            }
        }
    }
}

/// The listed name nearest `name` by edits, when one is within two.
fn nearest(name: &str, listed: &[String]) -> Option<String> {
    listed
        .iter()
        .map(|l| (distance(name, l), l))
        .filter(|(d, _)| *d <= 2)
        .min_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)))
        .map(|(_, l)| l.clone())
}

/// The number of single-letter edits between two words.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(prev + usize::from(ca != *cb));
            prev = here;
        }
    }
    row[b.len()]
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kernel_and_the_roots_are_read_from_the_shared_table() {
        let k = Kernel::read();
        assert!(k.variables.iter().any(|v| v == "rank"));
        assert!(k.variables.iter().any(|v| v == "world-size"));
        assert_eq!(
            k.roots,
            ["var:", "model.", "settings.", "port:", "storage:", "parallel.", "secret:", "tier.", "adapter.", "speaks.", "stop."]
        );
    }

    #[test]
    fn a_value_written_like_a_reference_is_told_from_plain_text() {
        let k = Kernel::read();
        assert_eq!(
            k.looks_like_a_reference("env:HOME").as_deref(),
            Some("env:")
        );
        assert_eq!(
            k.looks_like_a_reference("models.name").as_deref(),
            Some("models.")
        );
        assert_eq!(
            k.looks_like_a_reference("setting.batch").as_deref(),
            Some("setting.")
        );
        for plain in [
            "serve",
            "--port",
            "0.0.0.0",
            "registry.example/engine:1.0",
            "http://leader:8000",
            "$(POD_INDEX)",
            "localhost:8000",
            "true",
        ] {
            assert_eq!(k.looks_like_a_reference(plain), None, "{plain}");
        }
    }

    #[test]
    fn the_nearest_name_is_within_two_edits() {
        let listed = vec![
            "rank".to_string(),
            "node-rank".to_string(),
            "nodes".to_string(),
        ];
        assert_eq!(nearest("rnak", &listed).as_deref(), Some("rank"));
        assert_eq!(nearest("node", &listed).as_deref(), Some("nodes"));
        assert_eq!(nearest("leader", &listed), None);
    }
}
