//! **`deployments/<d>/expects.yaml`, written by `pact demand --into`**
//! (docs/101 §4.9, §5.1): the load a deployment is planned for, read from a
//! workspace and its trace, never authored — and the one figure neither
//! holds, the volume, left to the host.
//!
//! The file is the deployment's `expects:` (the loader reads it as that
//! field, as it reads `lock.yaml`), and holds:
//!
//! - a header naming the workspace, its digest and how many runs were read;
//! - `arrivals:` exactly as the host wrote it in the `expects.yaml` it
//!   replaces, or a comment saying it is the host's to write — never a figure
//!   made up here;
//! - `requests:`, one shape of share 1, its `text-tokens` in and out, the
//!   `images` and `audio-seconds` a step sends, and `reuse:`, each a spread
//!   of measured values;
//! - `turns:`, `per-session` as the measured range and `gap` as the p95.
//!
//! What the demand did not measure is left out, so the file says nothing it
//! does not know.

use std::fmt::Write as _;

use pact_doc::{Node, Value};

use super::{Demand, Spread, spread};

/// [`yaml`] with no digest in the header.
pub fn expects_yaml(demand: &Demand, host_arrivals: Option<&Node>) -> String {
    yaml(demand, None, host_arrivals)
}

/// `expects.yaml` for `demand`, read from the workspace with `digest`,
/// keeping `host_arrivals` as written.
pub fn yaml(demand: &Demand, digest: Option<&str>, host_arrivals: Option<&Node>) -> String {
    let runs = demand.turns.as_ref().map_or(0, |t| t.per_session.samples);
    let from = match digest {
        Some(d) => format!("{}@{d}", demand.workspace),
        None => demand.workspace.clone(),
    };
    let mut out = String::new();
    let _ = writeln!(out, "# Written by `pact demand` from {from} and {runs} run{}.", if runs == 1 { "" } else { "s" });
    if let Some(agent) = &demand.agent {
        if demand.model == super::derive::UNPINNED {
            let _ = writeln!(out, "# The demand of the agent '{agent}', on the model PACT picks for it by `needs:`.");
        } else {
            let _ = writeln!(out, "# The demand of the agent '{agent}' on the model '{}'.", demand.model);
        }
    }
    out.push_str("# `requests:` and `turns:` are read from the trace and written again on every run;\n");
    out.push_str("# `arrivals:` is the host's, and is kept as it was written.\n");
    match host_arrivals {
        Some(a) => {
            let _ = writeln!(out, "arrivals: {}", flow(a));
        }
        None => out.push_str(
            "# arrivals: the host's to write — how often requests arrive is in neither the tree nor the trace.\n",
        ),
    }
    if let Some(shape) = demand.requests.first() {
        out.push_str("requests:\n");
        let _ = writeln!(out, "  - share: {}", spread::figure(shape.share));
        out.push_str("    in:\n");
        let _ = writeln!(out, "      text-tokens: {}", distribution(&shape.input));
        if let Some(images) = &shape.images {
            let _ = writeln!(out, "      images: {}", distribution(images));
        }
        if let Some(audio) = &shape.audio_seconds {
            let _ = writeln!(out, "      audio-seconds: {}", distribution(audio));
        }
        out.push_str("    out:\n");
        let _ = writeln!(out, "      text-tokens: {}", distribution(&shape.output));
        if let Some(reuse) = &demand.reuse {
            out.push_str("    reuse:\n");
            let _ = writeln!(out, "      shared-prefix-tokens: {}", distribution(reuse));
        }
    }
    if let Some(turns) = &demand.turns {
        out.push_str("turns:\n");
        let s = &turns.per_session;
        let per = if s.at_least == s.at_most {
            spread::figure(s.at_least)
        } else {
            format!("{}-{}", spread::figure(s.at_least), spread::figure(s.at_most))
        };
        let _ = writeln!(out, "  per-session: \"{per}\"");
        if turns.gap_seconds.samples > 0 {
            let _ = writeln!(out, "  gap: {}", spread::seconds(turns.gap_seconds.p95));
        }
    }
    out
}

/// A spread as a distribution, in flow style.
fn distribution(s: &Spread) -> String {
    format!(
        "{{at-least: {}, typical: {}, p95: {}, at-most: {}}}",
        spread::figure(s.at_least),
        spread::figure(s.typical),
        spread::figure(s.p95),
        spread::figure(s.at_most)
    )
}

/// A node in flow style, its keys in the order they were written.
fn flow(node: &Node) -> String {
    match &node.value {
        Value::Map(m) => {
            let parts: Vec<String> = m.iter().map(|(k, e)| format!("{}: {}", scalar(k), flow(&e.node))).collect();
            format!("{{{}}}", parts.join(", "))
        }
        Value::List(items) => format!("[{}]", items.iter().map(flow).collect::<Vec<_>>().join(", ")),
        _ => pact_loader::serving::text_of(node).map_or_else(|| "null".to_string(), |t| scalar(&t)),
    }
}

/// A word bare, or quoted when YAML would read it as something else.
fn scalar(text: &str) -> String {
    let plain = !text.is_empty()
        && text.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ' | '/'))
        && !text.starts_with(' ')
        && !text.ends_with(' ');
    if plain { text.to_string() } else { serde_json::Value::String(text.to_string()).to_string() }
}
