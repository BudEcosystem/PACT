//! **The runtime's own tools, and how a locked room is sized and what it may
//! reach** (P20).
//!
//! `resource-kind: host-tool` names one of the tools the runtime itself ships
//! — `web-search`, `web-fetch`, `planner`, `await` — and `settings:` says how
//! the runtime sets it up, in its own words. A tool `connect:`s to it and
//! writes no `actions:`: the runtime supplies them, and an action written here
//! would be a promise about a tool PACT has never seen. `resource-kind:
//! sandbox` gains `size:`, `idle-timeout:` and `network:`.
//!
//! Each of these lines means something on one kind and nothing on another, and
//! the schema holds a line to its type, never to the `resource-kind:` beside
//! it, so a `capability:` on an MCP server, or a `network:` on a host tool,
//! would load and be read by nothing. Held here:
//!
//! | Rule | Fires when |
//! |---|---|
//! | `loader/a-line-of-another-kind` | `capability:` or `settings:` on a resource that is not a `host-tool`, or `size:`, `idle-timeout:` or `network:` on one that is not a `sandbox` |
//! | `loader/actions-the-runtime-supplies` | a tool whose `connect:` names a `host-tool` writes `actions:` |
//! | `loader/not-a-length-of-time-or-never` | `idle-timeout:` is neither a length of time nor `never` |
//! | `loader/not-an-amount-of-memory` | `size.memory:` is not a figure and a unit (`512MB`, `2GB`, `4GiB`) |
//! | `loader/a-room-with-no-processor` | `size.cpus:` is not more than nothing |
//! | `loader/a-filter-with-nothing-in-it` | `network: {mode: filtered}` with nothing under `allow:` or `block:` |
//! | `loader/a-list-only-a-filter-reads` | `allow:` or `block:` beside a `mode:` that is not `filtered` |
//!
//! And [`reaching_outside`] is what the egress boundary reads: a `web-search`
//! or `web-fetch` host tool, and a sandbox whose network is not `off`, talk to
//! something outside the box with no address written anywhere.

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::{Map, Node};
use pact_schema::Ty;

const HOST_TOOL: &str = "host-tool";
const SANDBOX: &str = "sandbox";
/// The capabilities that reach the web.
const ON_THE_WEB: [&str; 2] = ["web-search", "web-fetch"];
const OFF: &str = "off";
const OPEN: &str = "open";
const FILTERED: &str = "filtered";
/// The units `size.memory:` is counted in, as a runtime writes them.
const MEMORY_UNITS: [&str; 16] = [
    "b", "kb", "mb", "gb", "tb", "k", "m", "g", "t", "ki", "mi", "gi", "ti", "kib", "mib", "gib",
];

/// Lines that belong to one kind of resource, with the kind.
const OF_A_KIND: [(&str, &str); 5] = [
    ("capability", HOST_TOOL),
    ("settings", HOST_TOOL),
    ("size", SANDBOX),
    ("idle-timeout", SANDBOX),
    ("network", SANDBOX),
];

fn kind_of(resource: &Node) -> &str {
    resource
        .get("resource-kind")
        .and_then(Node::as_str)
        .map_or("", str::trim)
}

fn resources(document: &Node) -> impl Iterator<Item = (&String, &pact_doc::Entry)> {
    document
        .get("resources")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
}

/// Every check above, over the loaded document.
pub fn check(document: &Node, diags: &mut Diagnostics) {
    for (name, entry) in resources(document) {
        let Some(map) = entry.node.as_map() else {
            continue;
        };
        let kind = kind_of(&entry.node);
        for (line, belongs) in OF_A_KIND {
            if kind != belongs
                && let Some(written) = map.get(line)
            {
                diags.push(Diagnostic::error(
                    "loader/a-line-of-another-kind",
                    written.key_span.clone(),
                    format!(
                        "'{name}' writes `{line}:`, which only a `resource-kind: {belongs}` reads, \
                         and it is {}.",
                        if kind.is_empty() {
                            "no kind at all".to_string()
                        } else {
                            format!("a `{kind}`")
                        }
                    ),
                    format!("Delete the `{line}:` line, or make it `resource-kind: {belongs}`."),
                ));
            }
        }
        if kind == SANDBOX {
            idle_timeout(name, map, diags);
            size(name, map, diags);
            network(name, map, diags);
        }
    }
    actions_the_runtime_supplies(document, diags);
}

fn idle_timeout(name: &str, map: &Map, diags: &mut Diagnostics) {
    let Some(entry) = map.get("idle-timeout") else {
        return;
    };
    let written = entry.node.as_str().map(str::trim).unwrap_or("");
    let a_length = pact_schema::coerce::check(&entry.node, &Ty::Duration)
        .is_some_and(|c| matches!(c, pact_schema::coerce::Coerced::Duration(ms) if ms > 0));
    if written == "never" || a_length {
        return;
    }
    diags.push(Diagnostic::error(
        "loader/not-a-length-of-time-or-never",
        entry.node.span.clone(),
        format!(
            "'{name}' says it is taken down after `{}` unused, which is neither a length of time \
             nor `never`.",
            written
        ),
        "Write a length of time, like `idle-timeout: 20m`, or `idle-timeout: never`.".to_string(),
    ));
}

fn size(name: &str, map: &Map, diags: &mut Diagnostics) {
    let Some(size) = map.get("size").map(|e| &e.node) else {
        return;
    };
    if let Some(memory) = size.get("memory")
        && !is_an_amount_of_memory(&text_of(memory))
    {
        diags.push(Diagnostic::error(
            "loader/not-an-amount-of-memory",
            memory.span.clone(),
            format!(
                "'{name}' says its room holds `{}` of memory, which is not a figure and a unit.",
                text_of(memory)
            ),
            "Write a figure and a unit, like `memory: 2GB`, `memory: 512MB` or `memory: 4GiB`."
                .to_string(),
        ));
    }
    if let Some(cpus) = size.get("cpus")
        && let Some(pact_schema::coerce::Coerced::Number(n)) =
            pact_schema::coerce::check(cpus, &Ty::Number)
        && n <= 0.0
    {
        diags.push(Diagnostic::error(
            "loader/a-room-with-no-processor",
            cpus.span.clone(),
            format!("'{name}' gives its room {n} processors, and a room with none runs nothing."),
            "Write how many it has, more than nothing — `cpus: 2`, or `cpus: 0.5` for half of one."
                .to_string(),
        ));
    }
}

fn text_of(node: &Node) -> String {
    match &node.value {
        pact_doc::Value::Str(s) => s.trim().to_string(),
        pact_doc::Value::Int(i) => i.to_string(),
        pact_doc::Value::Float(f) => f.to_string(),
        _ => String::new(),
    }
}

/// A figure and one of [`MEMORY_UNITS`], with a space between them or none.
pub fn is_an_amount_of_memory(written: &str) -> bool {
    let w = written.trim().to_ascii_lowercase();
    let figure: String = w
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let unit = w[figure.len()..].trim();
    figure.parse::<f64>().is_ok_and(|f| f > 0.0) && MEMORY_UNITS.contains(&unit)
}

/// `network:` read long: its mode, and the two lists.
fn network_of(network: &Node) -> (String, Option<&pact_doc::Entry>, Option<&pact_doc::Entry>) {
    match network.as_map() {
        Some(m) => (
            m.get("mode")
                .and_then(|e| e.node.as_str())
                .map_or(String::new(), |s| s.trim().to_string()),
            m.get("allow"),
            m.get("block"),
        ),
        None => (text_of(network), None, None),
    }
}

fn network(name: &str, map: &Map, diags: &mut Diagnostics) {
    let Some(entry) = map.get("network") else {
        return;
    };
    let (mode, allow, block) = network_of(&entry.node);
    let listed = |e: Option<&pact_doc::Entry>| {
        e.map(|e| crate::workflows::list(&e.node))
            .unwrap_or_default()
            .iter()
            .any(|n| n.as_str().is_some_and(|s| !s.trim().is_empty()))
    };
    if mode == FILTERED && !listed(allow) && !listed(block) {
        diags.push(Diagnostic::error(
            "loader/a-filter-with-nothing-in-it",
            entry.node.span.clone(),
            format!(
                "'{name}' filters its network and lists nothing under `allow:` or `block:`, so \
                 nothing says what the filter lets through."
            ),
            "List the hosts its programs may reach — `allow: [api.example.com]` — or write \
             `network: off` or `network: open`."
                .to_string(),
        ));
    }
    if mode == OFF || mode == OPEN {
        for (line, e) in [("allow", allow), ("block", block)] {
            if let Some(e) = e {
                diags.push(Diagnostic::error(
                    "loader/a-list-only-a-filter-reads",
                    e.key_span.clone(),
                    format!(
                        "'{name}' writes `{line}:` beside `mode: {mode}`, and only a `filtered` \
                         network reads it."
                    ),
                    format!("Delete `{line}:`, or make it `mode: {FILTERED}`."),
                ));
            }
        }
    }
}

/// A tool that reaches a `host-tool` writes none of the actions the runtime
/// supplies.
fn actions_the_runtime_supplies(document: &Node, diags: &mut Diagnostics) {
    let hosted: Vec<&str> = resources(document)
        .filter(|(_, e)| kind_of(&e.node) == HOST_TOOL)
        .map(|(n, _)| n.as_str())
        .collect();
    for (tool, entry) in document
        .get("tools")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
    {
        let Some(connect) = entry
            .node
            .get("connect")
            .and_then(Node::as_str)
            .map(str::trim)
        else {
            continue;
        };
        if !hosted.contains(&connect) {
            continue;
        }
        let Some(actions) = entry.node.as_map().and_then(|m| m.get("actions")) else {
            continue;
        };
        diags.push(Diagnostic::error(
            "loader/actions-the-runtime-supplies",
            actions.key_span.clone(),
            format!(
                "'{tool}' connects to '{connect}', one of the runtime's own tools, and writes \
                 `actions:` — but the runtime supplies that tool's actions, and these would be a \
                 promise about a tool this workspace has never seen."
            ),
            format!("Delete the `actions:` block from `tools/{tool}.yaml`."),
        ));
    }
}

/// Every resource that talks to something outside the box with no address
/// written: `(name, where, what it reaches)`, for the egress boundary.
pub fn reaching_outside(document: &Node) -> Vec<(String, Span, String)> {
    let mut out = Vec::new();
    for (name, entry) in resources(document) {
        let kind = kind_of(&entry.node);
        if kind == HOST_TOOL
            && let Some(cap) = entry.node.get("capability")
            && let Some(word) = cap.as_str().map(str::trim)
            && ON_THE_WEB.contains(&word)
        {
            out.push((
                name.clone(),
                cap.span.clone(),
                format!("the web, through `capability: {word}`"),
            ));
        }
        if kind == SANDBOX
            && let Some(net) = entry.node.get("network")
        {
            let (mode, _, _) = network_of(net);
            if mode == OPEN || mode == FILTERED {
                out.push((
                    name.clone(),
                    net.span.clone(),
                    format!("the network, through `network: {mode}`"),
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_of_memory_is_a_figure_and_a_unit() {
        for ok in ["2GB", "512MB", "4GiB", "2 GB", "0.5Gi", "1024m"] {
            assert!(is_an_amount_of_memory(ok), "{ok}");
        }
        for bad in ["", "2", "GB", "lots", "-2GB", "0GB", "2 parsecs"] {
            assert!(!is_an_amount_of_memory(bad), "{bad}");
        }
    }
}
