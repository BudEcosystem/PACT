//! **Records** of the serving extension (docs/101 §4.8,
//! §4.11e, §8.1 rule 2; docs/102 §4.5, §6.2).
//!
//! Engine and other records, and every open name a deployment writes held
//! against the record of the engine that has to understand it. Capability
//! lookups go through [`super::capability`], under the pool's key.
//!
//! What a merged deployment writes, and the section of the engine's record it
//! is held to (refused where it is written):
//!
//! | Written | Held to | Engine |
//! |---|---|---|
//! | `work.<w>.kind` of every work a pool `can-run` or `runs` | `work-kinds` | the pool's |
//! | `pools.<p>.unit.parallel` axes | `parallel-axes` | the pool's |
//! | `pools.<p>.precision.{weights,kv,activations}` | `precisions` | the pool's |
//! | `pools.<p>.settings` keys (and values, where the token lists `values`) | `settings` | the pool's |
//! | `pools.<p>.speaks.{tool-calls,reasoning}` | `parsers.tool-calls`, `parsers.reasoning` | the pool's |
//! | `replicas.pools.<p>.follows` | `metrics` | the pool's |
//! | `decided.<path>.steered-by` | `metrics` | the pool the path is under (`pools.<p>.…`), else every pool's |
//! | `hand-offs.<h>.carries` | `payloads` | both ends' (a kept store's end is its `home`) |
//! | `hand-offs.<h>.over` | `transports`, and the cluster's `over` | both ends' |
//! | `hand-offs.<h>.packed-as`, `keeps.<k>.packed-as` | `precisions` | both ends' (or the pool a `within:` hand-off stays in); every pool reading the store |
//! | `keeps.<k>.kind` | `keeps` | every pool reading it: the other end of its hand-offs, its `home`, a chooser's `at` |
//! | `changes[].does` | `verbs` | the pool its `writes` names, else every pool |
//! | `hand-offs.<h>.protocol` | `hand-off-protocol` (in use only; a missing entry is the topology checks') | both ends' |
//!
//! Every capability found is then **in use** by its pool, and three more
//! things are held: its `cannot-combine` (and the engine's `cannot-combine`
//! pairs) against everything else the pool uses; its `requires` under the
//! pool's key; and its exposure against the site profile the cluster names.
//!
//! A refusal that rests on a `record-basis: baseline` record arrives as a note
//! under the same rule ([`super::decide_on`]), and so does a name a research
//! package's own line writes and its `requires:` names: what its gate waits
//! for, not a mistake ([`super::research::waiting`], docs/102 §5.4 (2)). One
//! that rests on a token whose `source:` is `unknown` arrives as a warning,
//! `serving/a-capability-nobody-sourced`;
//! a pass that rests on one is reported the same way.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/an-engine-that-cannot` | a name above that the engine (with its installed plugins) does not list, under the pool's key — when a version range is why (the engine's own entry or a plugin's token outside its `versions:`, or a plugin that lists it and is not installed into this build), the message names the range and the build instead of a missing name; a hand-off `over` the cluster lists no way to reach by; a setting value outside the token's `values`; a token in use whose `cannot-combine` names another the pool uses, or an engine `cannot-combine` pair all in use; a `requires` that applies under the key and that nothing lists |
//! | `serving/a-capability-nobody-sourced` (warning) | a decision above rests on a token with `source: unknown` |
//! | `serving/a-token-at-an-exposure-this-site-refuses` | the cluster's `profile:` record lists in `refuses-exposure` the exposure of a token in use (no `exposure:` is `stable`; a plugin's token is `plugin`) |
//! | `serving/a-version-range-that-does-not-read` | a `range:` that does not read as `spec/serving-fit.yaml` `versions:` says; a `build.version` a range is held against that is not a version |
//! | `serving/two-version-ranges-for-one-build` | one `versions:` (or `platforms:`) list of a record or a token holds two entries for one engine, plugin or platform: overlapping, they say one build twice; apart, they contradict each other. Also a plugin's token whose range for an engine admits no build the plugin's own range for that engine admits, so the token is never there |
//! | `serving/a-capability-reference-that-does-not-read` | a `requires[].token` or `cannot-combine` entry that is not `<section>.<name>`; an engine `cannot-combine` entry that is not two references joined by `+`; a `when-layout` that is not `<axis><comparison><whole number>`; a setting's `lossy-below:` that is not `model.<fact>` |
//! | `serving/a-cost-without-provenance` | a token's `costs` figure with no `provenance:` (a `value: unknown` needs none) |
//! | `serving/a-level-that-contains-itself` | a cluster level that contains itself, directly or through the levels it contains |
//! | `serving/a-port-nothing-can-listen-on` | an engine record's `ports.<p>.number` above 65535, or equal to the number of another of its ports: every process of a member listens on them all at once |
//! | `serving/a-setting-written-two-ways` | a setting with both `writes:` and a name of its own (`name:`, `into:`, `in:`, `path:`, `written-as:`, `unit:`, `format:`); a value under `values:` with no line under its `writes:`; a `format:` for a setting in no file; two formats for one file; a file named by no whole path |
//! | `serving/a-health-question-nothing-can-ask` | a line under an engine's `probes:` with no `path:` on a port that speaks http |
//! | `serving/a-limit-below-what-is-taken` | a pool's `takes:`, or a process a render target runs beside an engine, whose `cores-at-most:` or `memory-at-most:` is less than the `cores:` or `memory:` it sets aside |
//! | `serving/an-update-that-could-replace-nothing` | a pool's `updates:` with both counts at 0 |
//! | `serving/a-name-the-host-cannot-hold` | a machine under `clusters/<c>/probed.yaml` whose name is no host name (letters, digits, `-` and `.`, each part starting and ending with a letter or digit) — it is written into file names and commands; a variable under an engine's `env:` or named by a setting `into: env` that is no variable name (a letter or `_`, then letters, digits and `_`) |
//! | `serving/a-setting-named-like-a-flag` | a record's `settings:` key spelt like a flag (a leading `-`), or equal to the `name:` some setting of any record gives as the engine's own spelling |
//! | `serving/a-probed-fact-typed-by-hand` | a cluster's `probed:` written anywhere but `clusters/<c>/probed.yaml`; a device class's `facts:` naming a fact the probe writes — one its `probed.yaml` holds, or one whose name ends in `-version` or `-seen` |
//! | `serving/a-name-for-nothing` | a `route.chooses-by[].scorer` with no record under `records/scorers/`, in a catalogue that has that folder; a cluster `profile:` naming no `records/profiles/` record; a render target's `substrate:` naming no `records/substrates/` record; a version range's `engine:` naming no engine record, or `plugin:` no `records/engine-plugins/` record; an artefact's `compiled-for.engine` naming no engine record, or its `found-at:` starting with no storage place (`<place>:<path>`) any cluster declares |

use std::collections::{BTreeMap, BTreeSet};

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::{Map, Node};

use super::capability::{self, Found, Key};
use super::{Basis, Catalogue, Merged, at, decide_on, span_of, text_of, words};

const CANNOT: &str = "serving/an-engine-that-cannot";
const UNSOURCED: &str = "serving/a-capability-nobody-sourced";
const EXPOSURE: &str = "serving/a-token-at-an-exposure-this-site-refuses";
const RANGE: &str = "serving/a-version-range-that-does-not-read";
const TWO_RANGES: &str = "serving/two-version-ranges-for-one-build";
const REFERENCE: &str = "serving/a-capability-reference-that-does-not-read";
const COST: &str = "serving/a-cost-without-provenance";
const NOTHING: &str = "serving/a-name-for-nothing";
const BY_HAND: &str = "serving/a-probed-fact-typed-by-hand";
const FLAG_KEY: &str = "serving/a-setting-named-like-a-flag";
const PORT: &str = "serving/a-port-nothing-can-listen-on";
const TWO_WAYS: &str = "serving/a-setting-written-two-ways";
const UNASKABLE: &str = "serving/a-health-question-nothing-can-ask";
const LIMIT: &str = "serving/a-limit-below-what-is-taken";
const NO_ROOM: &str = "serving/an-update-that-could-replace-nothing";
const HOST_NAME: &str = "serving/a-name-the-host-cannot-hold";
const CYCLE: &str = "serving/a-level-that-contains-itself";

/// The endings of a fact only a probe can know: what is installed on the
/// machines (`driver-version`, `firmware-version`) and what it found there
/// (`devices-seen`). A device class is described by the people who run the
/// site; these are read off the machines (docs/101 §4.11c, "nobody writes a
/// driver version by hand").
const PROBED_ENDINGS: &[&str] = &["-version", "-seen"];

/// Whether the engine record `name` is of `kind: research` — checked, and
/// never bound (docs/101 §4.8). An engine with no record, or none of that
/// kind, is not.
pub fn engine_is_research(cat: &Catalogue, name: &str) -> bool {
    match cat
        .engine(name)
        .and_then(|e| e.get("kind"))
        .and_then(Node::as_str)
        .map(str::trim)
    {
        Some("research") => true,
        Some("released" | "service") | None => false,
        Some(_) => false,
    }
}

/// Every rule of this module, over one merged catalogue.
pub fn check(cat: &Catalogue, resolved: &[Merged], diags: &mut Diagnostics) {
    let mut out = Out::default();
    let records = every_record(cat);
    check_ranges(cat, &records, &mut out);
    check_range_pairs(cat, &records, &mut out);
    check_references(cat, &records, &mut out);
    check_costs(cat, &records, &mut out);
    check_names(cat, &records, &mut out);
    check_probed(cat, &mut out);
    check_levels(cat, &mut out);
    check_setting_keys(&records, &mut out);
    check_ports(cat, &mut out);
    check_written(&records, &mut out);
    check_probes(cat, &mut out);
    check_beside_limits(cat, &mut out);
    check_combined_names(cat, &records, &mut out);
    check_host_names(cat, &records, &mut out);
    for deployment in resolved {
        check_deployment(cat, deployment, &mut out);
    }
    for d in out.diags {
        diags.push(d);
    }
}

/// Diagnostics, each said once: a package line merged into several
/// deployments is refused once, where it is written.
#[derive(Default)]
struct Out {
    diags: Vec<Diagnostic>,
    seen: BTreeSet<(String, String, usize, usize, String)>,
}

impl Out {
    fn push(&mut self, d: Diagnostic) {
        let id = (
            d.rule.to_string(),
            d.span.file.to_string(),
            d.span.line,
            d.span.col,
            d.message.clone(),
        );
        if self.seen.insert(id) {
            self.diags.push(d);
        }
    }

    /// A refusal decided on a token: a baseline record's is a note, an
    /// unsourced token's is a warning under its own rule.
    fn decide(&mut self, basis: Basis, d: Diagnostic, unsourced_name: &str) {
        if basis == Basis::Unsourced {
            let message = format!(
                "{} '{unsourced_name}' has `source: unknown`, so this is reported, not enforced.",
                d.message.trim_end()
            );
            self.push(Diagnostic::warning(UNSOURCED, d.span, message, d.fix));
        } else {
            self.push(decide_on(basis, d));
        }
    }
}

// ---------------------------------------------------------------------------
// The records themselves
// ---------------------------------------------------------------------------

/// One record of the catalogue: an engine's, or one under `records/`.
struct Record<'a> {
    /// What it is, for messages: `the engine record 'token-engine'`, `the
    /// plugin record 'lookahead'`.
    path: String,
    is_engine: bool,
    node: &'a Node,
    /// Where its capabilities are: the record itself for an engine, `tokens:`
    /// for any other.
    tokens: Option<&'a Node>,
}

fn every_record<'a>(cat: &Catalogue<'a>) -> Vec<Record<'a>> {
    let mut out = Vec::new();
    for (name, entry) in cat.engines().into_iter().flatten() {
        out.push(Record {
            path: format!("the engine record '{name}'"),
            is_engine: true,
            node: &entry.node,
            tokens: Some(&entry.node),
        });
    }
    if let Some(subjects) = cat.root.get("records").and_then(Node::as_map) {
        for (subject, records) in subjects {
            for (name, entry) in records.node.as_map().into_iter().flatten() {
                out.push(Record {
                    path: format!("the {} record '{name}'", subject_phrase(subject)),
                    is_engine: false,
                    node: &entry.node,
                    tokens: entry.node.get("tokens"),
                });
            }
        }
    }
    out
}

/// What the records of one subject folder under `records/` are, in a word or
/// two (docs/102 §4.5). The folder is the subject; a record has no kind.
fn subject_phrase(subject: &str) -> &'static str {
    match subject {
        "engine-plugins" => "plugin",
        "substrates" => "substrate",
        "gateways" => "gateway",
        "scorers" => "scorer",
        "transports" => "transport",
        "render-targets" => "render target",
        "artefacts" => "file",
        "stores" => "store",
        "profiles" => "site profile",
        _ => "catalogue",
    }
}

/// Every token a record lists: `(reference, entry key's span, token)`, the
/// reference written `<section>.<name>`.
fn tokens_of<'a>(cat: &Catalogue, record: &Record<'a>) -> Vec<(String, Span, &'a Node)> {
    let mut out = Vec::new();
    let Some(holder) = record.tokens else {
        return out;
    };
    for section in capability::sections(cat.schema) {
        let Some(node) = at(holder, &section) else {
            continue;
        };
        if capability::reference(cat.schema, &section).is_some() {
            if node.as_map().is_some() {
                let span = span_of(holder, &section).unwrap_or_else(|| node.span.clone());
                out.push((section.clone(), span, node));
            }
            continue;
        }
        for (name, entry) in node.as_map().into_iter().flatten() {
            if entry.node.as_map().is_some() {
                out.push((
                    format!("{section}.{name}"),
                    entry.key_span.clone(),
                    &entry.node,
                ));
            }
        }
    }
    out
}

fn check_ranges(cat: &Catalogue, records: &[Record], out: &mut Out) {
    let mut held_against: BTreeSet<(&'static str, String)> = BTreeSet::new();
    for record in records {
        let mut fields: Vec<&Node> = Vec::new();
        fields.extend(record.node.get("platforms"));
        fields.extend(record.node.get("versions"));
        let tokens = tokens_of(cat, record);
        fields.extend(tokens.iter().filter_map(|(_, _, t)| t.get("versions")));
        for range in fields.into_iter().flat_map(|f| capability::ranges(Some(f))) {
            if let Some((kind, name)) = capability::subject_of(range)
                && kind != "platform"
            {
                held_against.insert((kind, name.to_string()));
            }
            let Some(written) = range.get("range").and_then(text_of) else {
                continue;
            };
            if let Some(why) = capability::why_range_does_not_read(&written) {
                let span = span_of(range, "range").unwrap_or_else(|| range.span.clone());
                out.push(Diagnostic::error(
                    RANGE,
                    span,
                    format!(
                        "'{written}' in {} does not read as a range of versions — {why} — so \
                         nothing can say which builds it covers.",
                        record.path
                    ),
                    "Write each part as one of `>=`, `<=`, `>`, `<`, `==` and a version of whole \
                     numbers joined by dots, with the parts joined by commas — `>=1.0` or \
                     `>=1.0,<1.2`.",
                ));
            }
        }
    }
    for (kind, name) in held_against {
        let record = match kind {
            "engine" => cat.engine(&name),
            "plugin" => cat.records("engine-plugins", &name),
            _ => None,
        };
        let Some(record) = record else { continue };
        let Some(version) = at(record, "build.version") else {
            continue;
        };
        let Some(written) = text_of(version) else {
            continue;
        };
        if capability::Version::read(&written).is_none() {
            let span = span_of(record, "build.version").unwrap_or_else(|| version.span.clone());
            out.push(Diagnostic::error(
                RANGE,
                span,
                format!(
                    "The build of '{name}' is '{written}', which does not read as a version, and \
                     a range of versions is held against it."
                ),
                "Write the build's version as whole numbers joined by dots — `1.0.2` — and keep \
                 anything else about the build in `digest:`.",
            ));
        }
    }
}

/// What a version-range entry is of, in words: `the engine 'token-engine'`.
fn subject_words(range: &Node) -> Option<String> {
    let (kind, name) = capability::subject_of(range)?;
    Some(format!("the {kind} '{name}'"))
}

/// `serving/two-version-ranges-for-one-build`: two entries of one list for
/// one subject, and a plugin token's range that misses its plugin's.
fn check_range_pairs(cat: &Catalogue, records: &[Record], out: &mut Out) {
    let read = |n: &Node| n.get("range").and_then(text_of).and_then(|t| capability::read_range(&t).map(|r| (t, r)));
    for record in records {
        let mut lists: Vec<(String, &Node)> = Vec::new();
        for field in ["platforms", "versions"] {
            if let Some(list) = record.node.get(field) {
                lists.push((format!("`{field}:`"), list));
            }
        }
        let tokens = tokens_of(cat, record);
        for (reference, _, token) in &tokens {
            if let Some(list) = token.get("versions") {
                lists.push((format!("`versions:` of '{reference}'"), list));
            }
        }
        for (which, list) in &lists {
            let mut by_subject: BTreeMap<(&str, &str), Vec<&Node>> = BTreeMap::new();
            for range in capability::ranges(Some(list)) {
                if let Some(subject) = capability::subject_of(range) {
                    by_subject.entry(subject).or_default().push(range);
                }
            }
            for entries in by_subject.values() {
                let Some((first_text, first)) = entries.first().and_then(|n| read(n)) else {
                    continue;
                };
                let Some(subject) = subject_words(entries[0]) else {
                    continue;
                };
                for later in &entries[1..] {
                    // A range that does not read is refused for that, alone.
                    let Some((text, range)) = read(later) else {
                        continue;
                    };
                    let (message, fix) = if first.meets(&range) {
                        (
                            format!(
                                "{} lists two ranges for {subject} in its {which}, `{first_text}` \
                                 and `{text}`, and they overlap: a build in both is said twice, \
                                 and nobody reading the list can tell whether it means either \
                                 range or both.",
                                capitalised(&record.path)
                            ),
                            match first.joined(&range) {
                                Some(one) => format!(
                                    "Write one entry for {subject} — `range: \"{one}\"` admits \
                                     every build either does — and delete the other."
                                ),
                                None => format!(
                                    "Delete both entries for {subject}: together they admit \
                                     every build, and a range that admits everything says \
                                     nothing."
                                ),
                            },
                        )
                    } else {
                        (
                            format!(
                                "{} lists two ranges for {subject} in its {which}, `{first_text}` \
                                 and `{text}`, and no build is in both: read as both it admits \
                                 nothing, read as either it says two things one `source:` \
                                 cannot back.",
                                capitalised(&record.path)
                            ),
                            format!(
                                "Keep the one range for {subject} that the `source:` documents, \
                                 and delete the other."
                            ),
                        )
                    };
                    let span = span_of(later, "range").unwrap_or_else(|| later.span.clone());
                    let first_at = span_of(entries[0], "range").unwrap_or_else(|| entries[0].span.clone());
                    out.push(
                        Diagnostic::error(TWO_RANGES, span, message, fix)
                            .with_related(first_at, "the other range"),
                    );
                }
            }
        }
        // A plugin's token whose range for an engine misses the plugin's own.
        if record.is_engine {
            continue;
        }
        let installs: Vec<&Node> = capability::ranges(record.node.get("versions"));
        for (reference, _, token) in &tokens {
            for range in capability::ranges(token.get("versions")) {
                let Some(subject) = capability::subject_of(range) else {
                    continue;
                };
                if subject.0 != "engine" {
                    continue;
                }
                let theirs: Vec<(String, capability::Range)> = installs
                    .iter()
                    .filter(|r| capability::subject_of(r) == Some(subject))
                    .filter_map(|r| read(r))
                    .collect();
                let Some((text, mine)) = read(range) else {
                    continue;
                };
                if theirs.is_empty() || theirs.iter().any(|(_, r)| r.meets(&mine)) {
                    continue;
                }
                let plugin_ranges: Vec<String> = theirs.iter().map(|(t, _)| format!("`{t}`")).collect();
                let name = subject.1;
                out.push(Diagnostic::error(
                    TWO_RANGES,
                    span_of(range, "range").unwrap_or_else(|| range.span.clone()),
                    format!(
                        "'{reference}' in {} holds only for the engine '{name}' `{text}`, and the \
                         plugin is installed only into '{name}' {}: no build is in both, so the \
                         token is never there.",
                        record.path,
                        plugin_ranges.join(" or ")
                    ),
                    format!(
                        "Write the token's range for '{name}' inside {} — or delete it and let \
                         the plugin's own range hold.",
                        plugin_ranges.join(" or ")
                    ),
                ));
            }
        }
    }
}

fn check_references(cat: &Catalogue, records: &[Record], out: &mut Out) {
    let sections = capability::sections(cat.schema).join("`, `");
    let bad_reference = |out: &mut Out, node: &Node, written: &str, path: &str| {
        out.push(Diagnostic::error(
            REFERENCE,
            node.span.clone(),
            format!(
                "'{written}' in {path} does not name a capability: a capability is written \
                 `<section>.<name>`, with a section an engine record has."
            ),
            format!(
                "Write it as `<section>.<name>` — `transports.rdma`, `parallel-axes.pp` — where \
                 the section is one of `{sections}`."
            ),
        ));
    };
    for record in records {
        for (_, _, token) in tokens_of(cat, record) {
            for need in token
                .get("requires")
                .and_then(Node::as_list)
                .unwrap_or_default()
            {
                if let Some(t) = need.get("token")
                    && let Some(written) = text_of(t)
                    && capability::reference(cat.schema, &written).is_none()
                {
                    bad_reference(out, t, &written, &record.path);
                }
                if let Some(c) = need.get("when-layout")
                    && let Some(written) = text_of(c)
                    && capability::read_layout_condition(&written).is_none()
                {
                    out.push(Diagnostic::error(
                        REFERENCE,
                        c.span.clone(),
                        format!(
                            "'{written}' in {} does not read as a condition on how a pool \
                             splits its work.",
                            record.path
                        ),
                        "Write one way of splitting, a comparison and a whole number — `tp>1` \
                         or `pp>=2`.",
                    ));
                }
            }
            for item in list_items(token.get("cannot-combine")) {
                if let Some(written) = text_of(item)
                    && capability::reference(cat.schema, &written).is_none()
                {
                    bad_reference(out, item, &written, &record.path);
                }
            }
            if let Some(below) = token.get("lossy-below")
                && let Some(written) = text_of(below)
                && written
                    .strip_prefix("model.")
                    .is_none_or(|fact| fact.is_empty() || fact.contains(char::is_whitespace))
            {
                out.push(Diagnostic::error(
                    REFERENCE,
                    below.span.clone(),
                    format!(
                        "'{written}' in {} does not name a fact of the model: `lossy-below:` is \
                         written `model.<fact>`, the fact of the model row the value may not fall \
                         below.",
                        record.path
                    ),
                    "Write it as `model.<fact>` — `model.steps` — with the fact the model rows \
                     record under `facts:`."
                        .to_string(),
                ));
            }
        }
        if record.is_engine {
            for item in list_items(record.node.get("cannot-combine")) {
                let Some(written) = text_of(item) else {
                    continue;
                };
                if capability::read_pair(cat.schema, &written).is_none() {
                    out.push(Diagnostic::error(
                        REFERENCE,
                        item.span.clone(),
                        format!(
                            "'{written}' in {} is not two or more capabilities joined by `+`, \
                             so it names nothing that may not be used together.",
                            record.path
                        ),
                        format!(
                            "Write two or more `<section>.<name>` joined by `+` — \
                             `parallel-axes.pp + keeps.kv` — with sections among `{sections}`."
                        ),
                    ));
                }
            }
        }
    }
}

fn list_items(node: Option<&Node>) -> Vec<&Node> {
    match node {
        Some(n) => match n.as_list() {
            Some(items) => items.iter().collect(),
            None => vec![n],
        },
        None => Vec::new(),
    }
}

fn check_costs(cat: &Catalogue, records: &[Record], out: &mut Out) {
    for record in records {
        for (reference, _, token) in tokens_of(cat, record) {
            let Some(costs) = token.get("costs").and_then(Node::as_map) else {
                continue;
            };
            for (cost, entry) in costs {
                let value = entry.node.get("value").and_then(text_of);
                let unknown = value.as_deref() == Some("unknown");
                if entry.node.as_map().is_none()
                    || unknown
                    || entry.node.get("provenance").is_some()
                {
                    continue;
                }
                out.push(Diagnostic::error(
                    COST,
                    entry.key_span.clone(),
                    format!(
                        "The cost '{cost}' of '{reference}' in {} gives a figure and no \
                         `provenance:`, so nobody can check where it came from.",
                        record.path
                    ),
                    "Add `provenance: {source: …}` naming where the figure was read or \
                     measured, or write `value: unknown` if nobody can say.",
                ));
            }
        }
    }
}

/// A cluster's levels nest: each contains smaller ones, down to `node`. A
/// level that reaches itself through what it contains has no size, and every
/// check that asks which level holds machines would walk it for ever.
fn check_levels(cat: &Catalogue, out: &mut Out) {
    for (cluster, entry) in cat.clusters().into_iter().flatten() {
        let Some(levels) = entry.node.get("levels").and_then(Node::as_map) else {
            continue;
        };
        for (level, line) in levels {
            let mut seen = BTreeSet::new();
            let mut todo: Vec<String> = words(line.node.get("contains"));
            let mut cycles = false;
            while let Some(at) = todo.pop() {
                if at == *level {
                    cycles = true;
                    break;
                }
                if seen.insert(at.clone()) {
                    todo.extend(words(levels.get(&at).and_then(|e| e.node.get("contains"))));
                }
            }
            if !cycles {
                continue;
            }
            out.push(Diagnostic::error(
                CYCLE,
                line.key_span.clone(),
                format!(
                    "The level '{level}' of the cluster '{cluster}' contains itself, through the \
                     levels it contains. Each level holds smaller ones, down to one machine \
                     ('node'), so a level inside itself has no size."
                ),
                format!(
                    "List under `{level}.contains` only the levels one '{level}' is made of — \
                     `rack: {{contains: [node]}}` — and never '{level}' or a level that holds it."
                ),
            ));
        }
    }
}

/// A pool writes settings in neutral names, and the record maps each to the
/// engine's own spelling with `name:` (docs/101 §4.11e, test 30). A key
/// spelt like a flag, or equal to an engine's own spelling, would let a pool
/// write the flag itself and pass.
fn check_setting_keys(records: &[Record], out: &mut Out) {
    fn settings<'a>(r: &Record<'a>) -> Option<&'a Map> {
        r.tokens.and_then(|t| t.get("settings")).and_then(Node::as_map)
    }
    let spellings: BTreeSet<String> = records
        .iter()
        .flat_map(|r| settings(r).into_iter().flatten())
        .filter_map(|(_, e)| e.node.get("name").and_then(text_of))
        .collect();
    for record in records {
        for (key, entry) in settings(record).into_iter().flatten() {
            let flag = key.trim_start().starts_with('-');
            if !flag && !spellings.contains(key.trim()) {
                continue;
            }
            out.push(Diagnostic::error(
                FLAG_KEY,
                entry.key_span.clone(),
                format!(
                    "{} lists the setting '{key}', which is {}. A setting is listed by a neutral \
                     name a pool writes on any engine, and `name:` gives the engine's own \
                     spelling, so a pool never writes a flag.",
                    capitalised(&record.path),
                    if flag {
                        "spelt like an engine's flag"
                    } else {
                        "an engine's own spelling of a setting"
                    }
                ),
                format!(
                    "Key it by what it means — `batch.max-running:` — and write `name: {}` under \
                     it.",
                    key.trim()
                ),
            ));
        }
    }
}

/// A port number is one of 65535, and no two ports of one engine share one.
fn check_ports(cat: &Catalogue, out: &mut Out) {
    for (engine, entry) in cat.engines().into_iter().flatten() {
        let mut taken: BTreeMap<i64, &str> = BTreeMap::new();
        for (port, line) in entry.node.get("ports").and_then(Node::as_map).into_iter().flatten() {
            let Some(number) = line.node.get("number").and_then(text_of).and_then(|n| n.parse::<i64>().ok()) else {
                continue;
            };
            let span = span_of(&line.node, "number").unwrap_or_else(|| line.key_span.clone());
            if number > 65_535 {
                out.push(Diagnostic::error(
                    PORT,
                    span,
                    format!("The engine record '{engine}' gives its port '{port}' the number {number}, and the highest port a machine has is 65535."),
                    format!("Write the number the engine listens on for '{port}', from 1 to 65535."),
                ));
            } else if let Some(other) = taken.insert(number, port) {
                out.push(Diagnostic::error(
                    PORT,
                    span,
                    format!(
                        "The engine record '{engine}' gives its ports '{other}' and '{port}' the same number, {number}, and one process cannot listen on it twice."
                    ),
                    format!(
                        "Give '{port}' its own number; where the engine serves both on one port, keep one entry and list both under its `serves:`."
                    ),
                ));
            }
        }
    }
}

/// Whether `name` is a host's name: parts joined by dots, each of letters,
/// digits and `-`, starting and ending with a letter or a digit.
pub fn is_host_name(name: &str) -> bool {
    name.len() <= 253
        && name.split('.').all(|part| {
            let b = part.as_bytes();
            !b.is_empty()
                && b.len() <= 63
                && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-')
                && b[0] != b'-'
                && b[b.len() - 1] != b'-'
        })
}

/// Whether `name` is an environment variable's name.
pub fn is_variable_name(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty() && !b[0].is_ascii_digit() && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

/// A machine's name becomes part of a file's name and of a command, and a
/// variable's name a line of a script and of a service unit.
fn check_host_names(cat: &Catalogue, records: &[Record], out: &mut Out) {
    for (cluster, entry) in cat.clusters().into_iter().flatten() {
        let machines = at(&entry.node, "probed.machines").and_then(Node::as_map);
        for (machine, line) in machines.into_iter().flatten() {
            if is_host_name(machine) {
                continue;
            }
            out.push(Diagnostic::error(
                HOST_NAME,
                line.key_span.clone(),
                format!("The cluster '{cluster}' has a machine called {machine:?}, which is no host name: what starts on a machine is written into files and commands by its name."),
                "Name it as the machine names itself — letters, digits, `-` and `.`, as in `node-7.rack-2`.",
            ));
        }
    }
    for record in records {
        let env = record.node.get("env").and_then(Node::as_map).filter(|_| record.is_engine);
        for (name, line) in env.into_iter().flatten().filter(|(n, _)| !is_variable_name(n)) {
            out.push(variable(&record.path, name, line.key_span.clone()));
        }
        let settings = record.tokens.and_then(|t| t.get("settings")).and_then(Node::as_map);
        for (_, line) in settings.into_iter().flatten() {
            if line.node.get("into").and_then(text_of).as_deref() != Some("env") {
                continue;
            }
            if let Some(name) = line.node.get("name").and_then(text_of).filter(|n| !is_variable_name(n)) {
                let span = span_of(&line.node, "name").unwrap_or_else(|| line.key_span.clone());
                out.push(variable(&record.path, &name, span));
            }
        }
    }
}

fn variable(record: &str, name: &str, span: Span) -> Diagnostic {
    Diagnostic::error(
        HOST_NAME,
        span,
        format!("{} sets a variable called {name:?}, which is no variable's name: a start script and a service unit write it as it is.", capitalised(record)),
        "Write it with letters, digits and `_`, not starting with a digit — `HOST_IP`.",
    )
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// What a probe finds is written by the probe, into `clusters/<c>/probed.yaml`,
/// and never typed into the cluster record (docs/101 §4.11c).
fn check_probed(cat: &Catalogue, out: &mut Out) {
    for (cluster, entry) in cat.clusters().into_iter().flatten() {
        let probed = entry.node.get("probed");
        if let Some(probed) = probed {
            let file = probed.span.file.as_str().replace('\\', "/");
            let own = format!("clusters/{cluster}/probed.yaml");
            if !file.ends_with(&own) {
                let span = entry
                    .node
                    .as_map()
                    .and_then(|m| m.get("probed"))
                    .map_or_else(|| probed.span.clone(), |e| e.key_span.clone());
                out.push(Diagnostic::error(
                    BY_HAND,
                    span,
                    format!(
                        "The cluster '{cluster}' has its probe's findings written by hand in its \
                         own record. What a probe finds on the machines is written by the probe, \
                         into `{own}`, so nobody types a fact the machines may no longer show."
                    ),
                    format!(
                        "Take `probed:` out of this file; the probe writes `{own}` beside it."
                    ),
                ));
            }
        }
        let found: BTreeSet<String> = probed
            .and_then(|p| p.get("facts"))
            .and_then(Node::as_map)
            .into_iter()
            .flatten()
            .map(|(k, _)| k.clone())
            .collect();
        for (class, device) in entry
            .node
            .get("devices")
            .and_then(Node::as_map)
            .into_iter()
            .flatten()
        {
            let Some(facts) = device.node.get("facts").and_then(Node::as_map) else {
                continue;
            };
            for (fact, line) in facts {
                let by_probe = found.contains(fact)
                    || PROBED_ENDINGS.iter().any(|end| fact.ends_with(end));
                if !by_probe {
                    continue;
                }
                out.push(Diagnostic::error(
                    BY_HAND,
                    line.key_span.clone(),
                    format!(
                        "The device class '{class}' of the cluster '{cluster}' has '{fact}' typed \
                         by hand. What is installed on the machines and what a probe found there \
                         is read off the machines, into `clusters/{cluster}/probed.yaml`; a class \
                         says what kind of device it is."
                    ),
                    format!(
                        "Take `{fact}` out of `devices.{class}.facts`; the probe writes it under \
                         `facts:` in `clusters/{cluster}/probed.yaml`."
                    ),
                ));
            }
        }
    }
}

fn check_names(cat: &Catalogue, records: &[Record], out: &mut Out) {
    let engines: Vec<&str> = cat
        .engines()
        .into_iter()
        .flatten()
        .map(|(n, _)| n.as_str())
        .collect();
    let plugins: Vec<&str> = cat
        .subject("engine-plugins")
        .into_iter()
        .flatten()
        .map(|(n, _)| n.as_str())
        .collect();
    let profiles: Vec<&str> = cat
        .subject("profiles")
        .into_iter()
        .flatten()
        .map(|(n, _)| n.as_str())
        .collect();
    for (cluster, entry) in cat.clusters().into_iter().flatten() {
        let Some(profile) = entry.node.get("profile").and_then(text_of) else {
            continue;
        };
        if cat.records("profiles", &profile).is_none() {
            let span = span_of(&entry.node, "profile").unwrap_or_else(|| entry.node.span.clone());
            out.push(Diagnostic::error(
                NOTHING,
                span,
                format!(
                    "The cluster '{cluster}' runs under the site profile '{profile}', and there \
                     is no record of that name under `records/profiles/`."
                ),
                format!(
                    "Add `records/profiles/{profile}.yaml` saying what the site refuses, write \
                     the name of one that exists{}, or leave `profile:` out.",
                    listed(&profiles)
                ),
            ));
        }
    }
    let substrates: Vec<&str> = cat
        .subject("substrates")
        .into_iter()
        .flatten()
        .map(|(n, _)| n.as_str())
        .collect();
    for (target, entry) in cat.subject("render-targets").into_iter().flatten() {
        let Some(substrate) = entry.node.get("substrate").and_then(text_of) else {
            continue;
        };
        if cat.records("substrates", &substrate).is_none() {
            let span = span_of(&entry.node, "substrate").unwrap_or_else(|| entry.node.span.clone());
            out.push(Diagnostic::error(
                NOTHING,
                span,
                format!(
                    "The render target '{target}' starts its members on the substrate \
                     '{substrate}', and there is no record of that name under \
                     `records/substrates/`: every slot it takes from the substrate would be \
                     missing when it renders."
                ),
                format!(
                    "Add `records/substrates/{substrate}.yaml`, or make `substrate:` in \
                     records/render-targets/{target}.yaml name one that exists{}.",
                    listed(&substrates)
                ),
            ));
        }
    }
    let places: BTreeSet<&str> = cat
        .clusters()
        .into_iter()
        .flatten()
        .filter_map(|(_, c)| c.node.get("storage").and_then(Node::as_map))
        .flat_map(|m| m.keys().map(String::as_str))
        .collect();
    let mut ranges: Vec<(&Record, &Node)> = Vec::new();
    for record in records {
        for field in ["platforms", "versions"] {
            for r in capability::ranges(record.node.get(field)) {
                ranges.push((record, r));
            }
        }
        for (_, _, token) in tokens_of(cat, record) {
            for r in capability::ranges(token.get("versions")) {
                ranges.push((record, r));
            }
        }
        if let Some(engine) = at(record.node, "compiled-for.engine").and_then(text_of)
            && !engines.contains(&engine.as_str())
        {
            let span = span_of(record.node, "compiled-for.engine")
                .unwrap_or_else(|| record.node.span.clone());
            out.push(nothing_named(
                span,
                &record.path,
                "engine",
                &engine,
                "engines/",
                &engines,
            ));
        }
        if let Some(found) = record.node.get("found-at").and_then(text_of) {
            let place = found.split_once(':').map(|(p, _)| p.trim()).unwrap_or_default();
            if !places.contains(place) {
                let known: Vec<&str> = places.iter().copied().collect();
                out.push(Diagnostic::error(
                    NOTHING,
                    span_of(record.node, "found-at").unwrap_or_else(|| record.node.span.clone()),
                    format!(
                        "{} says it is found at '{found}', and {}, so nothing would find it.",
                        capitalised(&record.path),
                        if place.is_empty() {
                            "that names no storage place before a `:`".to_string()
                        } else {
                            format!("no cluster of this catalogue declares a place named '{place}' under `storage:`")
                        }
                    ),
                    format!(
                        "Write it as one of the clusters' `storage:` places and a path{}, or declare the place in the cluster that holds it.",
                        listed(&known)
                    ),
                ));
            }
        }
    }
    for (record, range) in ranges {
        let (kind, folder, known) = match capability::subject_of(range) {
            Some(("engine", _)) => ("engine", "engines/", &engines),
            Some(("plugin", _)) => ("plugin", "records/engine-plugins/", &plugins),
            _ => continue,
        };
        let Some(name) = range.get(kind).and_then(text_of) else {
            continue;
        };
        if !known.contains(&name.as_str()) {
            let span = span_of(range, kind).unwrap_or_else(|| range.span.clone());
            out.push(nothing_named(
                span,
                &record.path,
                kind,
                &name,
                folder,
                known,
            ));
        }
    }
}

fn nothing_named(
    span: Span,
    path: &str,
    kind: &str,
    name: &str,
    folder: &str,
    known: &[&str],
) -> Diagnostic {
    Diagnostic::error(
        NOTHING,
        span,
        format!(
            "In {path}, the {kind} '{name}' is named, and this catalogue has no record of \
             that name under `{folder}`, so what is said of it fits nothing."
        ),
        format!(
            "Write the name of a record under `{folder}`{}, or add one for '{name}'.",
            listed(known)
        ),
    )
}

/// `` (`a`, `b` or `c`)`` for a fix line, or nothing when there is nothing to
/// list.
fn listed(names: &[&str]) -> String {
    if names.is_empty() {
        return String::new();
    }
    format!(" ({})", joined(names))
}

/// `` `a`, `b` or `c` ``, at most eight of them.
fn joined(names: &[&str]) -> String {
    let shown: Vec<String> = names.iter().take(8).map(|n| format!("`{n}`")).collect();
    match shown.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        _ if names.len() > 8 => format!("{}, …", shown.join(", ")),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

// ---------------------------------------------------------------------------
// A deployment's names, held to its engines
// ---------------------------------------------------------------------------

/// Where a name was written, for the refusal's first words.
#[derive(Debug, Clone)]
enum Site {
    Work(String),
    Axis,
    Precision(&'static str),
    Setting,
    Parser(&'static str),
    Follows,
    Steers,
    Carries(String),
    Over(String),
    Keep(String),
    Packed(String),
    Verb,
    Protocol,
}

/// One name a deployment writes, held to one pool's engine.
struct Use<'a> {
    pool: String,
    engine: String,
    key: Key,
    section: &'static str,
    name: String,
    span: Span,
    site: Site,
    found: Option<Found<'a>>,
}

impl Use<'_> {
    /// The capability as a reference — `parallel-axes.pp`,
    /// `hand-off-protocol.kv/connector-b`.
    fn reference(&self) -> String {
        let name = self.found.map_or(self.name.as_str(), |f| f.name);
        format!("{}.{name}", self.section)
    }

    /// Who lists it, for a message: `'token-engine'` or `the plugin 'p' installed into 'token-engine'`.
    fn lister(&self) -> String {
        match self.found.and_then(|f| f.plugin) {
            Some(p) => format!("the plugin '{p}' installed into '{}'", self.engine),
            None => format!("'{}'", self.engine),
        }
    }
}

/// The plain name of what a section lists.
fn noun(section: &str) -> &'static str {
    match section {
        "work-kinds" => "work kind",
        "parallel-axes" => "way of splitting work",
        "payloads" => "payload",
        "transports" => "transport",
        "keeps" => "kind of kept state",
        "precisions" => "number format",
        "settings" => "setting",
        "verbs" => "change",
        "parsers.tool-calls" => "reader for tool calls",
        "parsers.reasoning" => "reader for reasoning",
        "metrics" => "signal",
        "hand-off-protocol" => "way of handing over",
        "stage-contract" => "stage contract",
        _ => "capability",
    }
}

/// What a level of exposure means, for a refusal.
fn exposure_phrase(level: &str) -> &'static str {
    match level {
        "stable" => "part of a stable release",
        "dev-flag" => "behind a developer flag",
        "plugin" => "added by a plugin",
        "internal-hook" => "a hook into the engine's internals, bound to one exact build",
        "deprecated" => "deprecated",
        _ => "at an exposure the specification does not name",
    }
}

fn pools_phrase(pools: &[String]) -> String {
    let quoted: Vec<String> = pools.iter().map(|p| format!("'{p}'")).collect();
    match quoted.as_slice() {
        [one] => format!("the pool {one}"),
        [rest @ .., last] => format!("the pools {} and {last}", rest.join(", ")),
        [] => "no pool".to_string(),
    }
}

fn check_deployment(cat: &Catalogue, d: &Merged, out: &mut Out) {
    let uses = uses_of(cat, d);
    refuse_unlisted(cat, d.is_fixture, &uses, out);
    report_unsourced(&uses, out);
    refuse_exposure(cat, d, &uses, out);
    refuse_combinations(cat, d, &uses, out);
    check_pools(d, out);
    refuse_needs(cat, &uses, out);
    refuse_setting_values(d, &uses, out);
    refuse_cluster_over(cat, d, out);
    refuse_unrecorded_scorers(cat, d, out);
}

/// A catalogue that describes its scorers (`records/scorers/`) describes
/// every scorer a route chooses by: a name with no record would be a scorer
/// nothing says exists (docs/102 §4.5, §6.2). A catalogue with no scorer
/// records says nothing about scorers, and its routes' scorers are not held.
fn refuse_unrecorded_scorers(cat: &Catalogue, d: &Merged, out: &mut Out) {
    let Some(known) = cat.subject("scorers") else {
        return;
    };
    for chooser in at(&d.node, "route.chooses-by").and_then(Node::as_list).unwrap_or_default() {
        let Some(scorer) = chooser.get("scorer").and_then(text_of) else {
            continue;
        };
        if known.contains_key(&scorer) {
            continue;
        }
        let names: Vec<&str> = known.keys().map(String::as_str).collect();
        out.push(Diagnostic::error(
            NOTHING,
            span_of(chooser, "scorer").unwrap_or_else(|| chooser.span.clone()),
            format!(
                "The route chooses by the scorer '{scorer}', and there is no record of that name \
                 under `records/scorers/`."
            ),
            format!(
                "Name a scorer the catalogue records{}, or add `records/scorers/{scorer}.yaml` \
                 saying what it does.",
                listed(&names)
            ),
        ));
    }
}

/// Every name the deployment writes, held to the pools whose engines must
/// understand it.
fn uses_of<'a>(cat: &Catalogue<'a>, d: &Merged) -> Vec<Use<'a>> {
    let node = &d.node;
    let pools = node.get("pools").and_then(Node::as_map);
    let keeps = node.get("keeps").and_then(Node::as_map);
    let mut keys: BTreeMap<String, Key> = BTreeMap::new();
    for (pool, entry) in pools.into_iter().flatten() {
        let key = Key::of_pool(&entry.node);
        if cat.engine(&key.engine).is_some() {
            keys.insert(pool.clone(), key);
        }
    }
    let mut uses = Vec::new();
    let mut add = |pool: &str,
                   connector: Option<&str>,
                   section: &'static str,
                   name: String,
                   span: Span,
                   site: Site| {
        let Some(key) = keys.get(pool) else { return };
        let key = key.clone().with_connector(connector);
        let found = capability::found_under(cat, &key, section, &name);
        uses.push(Use {
            pool: pool.to_string(),
            engine: key.engine.clone(),
            key,
            section,
            name,
            span,
            site,
            found,
        });
    };

    for (pool, entry) in pools.into_iter().flatten() {
        let p = &entry.node;
        let mut works: Vec<String> = words(p.get("can-run"));
        for w in words(p.get("runs")) {
            if !works.contains(&w) {
                works.push(w);
            }
        }
        for w in works {
            let path = format!("work.{w}.kind");
            if let (Some(kind), Some(span)) =
                (at(node, &path).and_then(text_of), span_of(node, &path))
            {
                add(pool, None, "work-kinds", kind, span, Site::Work(w));
            }
        }
        for (axis, e) in at(p, "unit.parallel")
            .and_then(Node::as_map)
            .into_iter()
            .flatten()
        {
            add(
                pool,
                None,
                "parallel-axes",
                axis.clone(),
                e.key_span.clone(),
                Site::Axis,
            );
        }
        for (field, what) in [
            ("weights", "weights"),
            ("kv", "kept state"),
            ("activations", "activations"),
        ] {
            let path = format!("precision.{field}");
            if let (Some(v), Some(span)) = (at(p, &path).and_then(text_of), span_of(p, &path)) {
                add(pool, None, "precisions", v, span, Site::Precision(what));
            }
        }
        for (setting, e) in p
            .get("settings")
            .and_then(Node::as_map)
            .into_iter()
            .flatten()
        {
            add(
                pool,
                None,
                "settings",
                setting.clone(),
                e.key_span.clone(),
                Site::Setting,
            );
        }
        for (field, section, what) in [
            ("tool-calls", "parsers.tool-calls", "tool calls"),
            ("reasoning", "parsers.reasoning", "reasoning"),
        ] {
            let path = format!("speaks.{field}");
            if let (Some(v), Some(span)) = (at(p, &path).and_then(text_of), span_of(p, &path)) {
                add(pool, None, section, v, span, Site::Parser(what));
            }
        }
    }

    for (pool, e) in at(node, "replicas.pools")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
    {
        if let (Some(signal), Some(span)) = (
            e.node.get("follows").and_then(text_of),
            span_of(&e.node, "follows"),
        ) {
            add(pool, None, "metrics", signal, span, Site::Follows);
        }
    }

    // The signals a tuned value is steered by are the engine's metrics too:
    // the pool's whose value it is (`pools.<p>.…`), else every pool's.
    for (path, e) in node.get("decided").and_then(Node::as_map).into_iter().flatten() {
        let mut parts = path.split('.');
        let owner = match (parts.next(), parts.next()) {
            (Some("pools"), Some(p)) if pools.is_some_and(|m| m.contains_key(p)) => vec![p.to_string()],
            _ => pools.into_iter().flatten().map(|(p, _)| p.clone()).collect(),
        };
        for item in list_items(e.node.get("steered-by")) {
            let Some(signal) = text_of(item) else { continue };
            for pool in &owner {
                add(pool, None, "metrics", signal.clone(), item.span.clone(), Site::Steers);
            }
        }
    }

    // A hand-off's end, as the pool whose engine handles it.
    let pool_of = |end: &str| -> Option<String> {
        if pools.is_some_and(|m| m.contains_key(end)) {
            return Some(end.to_string());
        }
        let home = keeps?.get(end)?.node.get("home").and_then(text_of)?;
        pools?.contains_key(&home).then_some(home)
    };
    let mut readers: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (h, e) in node
        .get("hand-offs")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
    {
        let hand_off = &e.node;
        let from = hand_off.get("from").and_then(text_of);
        let to = hand_off.get("to").and_then(text_of);
        for (end, other) in [(&from, &to), (&to, &from)] {
            if let (Some(end), Some(other)) = (end, other)
                && keeps.is_some_and(|k| k.contains_key(end))
                && pools.is_some_and(|m| m.contains_key(other))
            {
                readers.entry(end.clone()).or_default().push(other.clone());
            }
        }
        let protocol = hand_off.get("protocol").and_then(text_of);
        let connector = protocol
            .as_deref()
            .and_then(|p| p.split_once('/'))
            .map(|(_, c)| c.to_string());
        let mut ends: Vec<String> = [&from, &to]
            .into_iter()
            .flatten()
            .filter_map(|e| pool_of(e))
            .collect();
        ends.dedup();
        // The codec it travels in is a number format both ends (or the one
        // pool it stays within) list.
        if let (Some(codec), Some(span)) = (
            hand_off.get("packed-as").and_then(text_of),
            span_of(hand_off, "packed-as"),
        ) {
            let mut packers = ends.clone();
            if let Some(within) = hand_off.get("within").and_then(text_of).and_then(|w| pool_of(&w))
                && !packers.contains(&within)
            {
                packers.push(within);
            }
            for pool in &packers {
                add(pool, None, "precisions", codec.clone(), span.clone(), Site::Packed(h.clone()));
            }
        }
        for pool in &ends {
            if let (Some(payload), Some(span)) = (
                hand_off.get("carries").and_then(text_of),
                span_of(hand_off, "carries"),
            ) {
                add(
                    pool,
                    connector.as_deref(),
                    "payloads",
                    payload,
                    span,
                    Site::Carries(h.clone()),
                );
            }
            for item in list_items(hand_off.get("over")) {
                if let Some(t) = text_of(item) {
                    add(
                        pool,
                        connector.as_deref(),
                        "transports",
                        t,
                        item.span.clone(),
                        Site::Over(h.clone()),
                    );
                }
            }
            if let (Some(p), Some(span)) = (&protocol, span_of(hand_off, "protocol")) {
                add(
                    pool,
                    connector.as_deref(),
                    "hand-off-protocol",
                    p.clone(),
                    span,
                    Site::Protocol,
                );
            }
        }
    }
    for chooser in at(node, "route.chooses-by")
        .and_then(Node::as_list)
        .unwrap_or_default()
    {
        if let (Some(keep), Some(pool)) = (
            chooser.get("keeps").and_then(text_of),
            chooser.get("at").and_then(text_of),
        ) {
            readers.entry(keep).or_default().push(pool);
        }
    }
    for (k, e) in keeps.into_iter().flatten() {
        let mut reading = readers.remove(k).unwrap_or_default();
        if let Some(home) = e.node.get("home").and_then(text_of) {
            reading.push(home);
        }
        reading.sort();
        reading.dedup();
        if let (Some(codec), Some(span)) = (
            e.node.get("packed-as").and_then(text_of),
            span_of(&e.node, "packed-as"),
        ) {
            for pool in &reading {
                add(pool, None, "precisions", codec.clone(), span.clone(), Site::Packed(k.clone()));
            }
        }
        if let (Some(kind), Some(span)) = (
            e.node.get("kind").and_then(text_of),
            span_of(&e.node, "kind"),
        ) {
            for pool in reading {
                add(
                    &pool,
                    None,
                    "keeps",
                    kind.clone(),
                    span.clone(),
                    Site::Keep(k.clone()),
                );
            }
        }
    }

    for change in node
        .get("changes")
        .and_then(Node::as_list)
        .unwrap_or_default()
    {
        let (Some(verb), Some(span)) = (
            change.get("does").and_then(text_of),
            span_of(change, "does"),
        ) else {
            continue;
        };
        let writes = change.get("writes").and_then(text_of).unwrap_or_default();
        let segments: Vec<&str> = writes.split('.').collect();
        let named = match segments.as_slice() {
            ["pools", p, ..] | ["replicas", "pools", p, ..] => Some(p.to_string()),
            _ => None,
        }
        .filter(|p| pools.is_some_and(|m| m.contains_key(p)));
        let touched: Vec<String> = match named {
            Some(p) => vec![p],
            None => pools
                .into_iter()
                .flatten()
                .map(|(p, _)| p.clone())
                .collect(),
        };
        for pool in touched {
            add(&pool, None, "verbs", verb.clone(), span.clone(), Site::Verb);
        }
    }
    uses
}

/// Where a name was written (file, line, column), what section it is held to,
/// the engine, and the name.
type SiteId<'u> = (String, usize, usize, &'u str, &'u str, String);

/// One site, one engine: the pools there, and the first use.
fn by_site<'u, 'a>(
    uses: &'u [Use<'a>],
    keep: impl Fn(&Use) -> bool,
) -> Vec<(Vec<String>, &'u Use<'a>)> {
    let mut groups: BTreeMap<SiteId<'u>, (Vec<String>, &Use)> = BTreeMap::new();
    for u in uses.iter().filter(|u| keep(u)) {
        let id = (
            u.span.file.to_string(),
            u.span.line,
            u.span.col,
            u.section,
            u.engine.as_str(),
            u.name.clone(),
        );
        let group = groups.entry(id).or_insert_with(|| (Vec::new(), u));
        if !group.0.contains(&u.pool) {
            group.0.push(u.pool.clone());
        }
    }
    groups.into_values().collect()
}

fn refuse_unlisted(cat: &Catalogue, fixture: bool, uses: &[Use], out: &mut Out) {
    for (pools, u) in by_site(uses, |u| {
        u.found.is_none() && !matches!(u.site, Site::Protocol)
    }) {
        let noun = noun(u.section);
        let name = &u.name;
        let lead = match &u.site {
            Site::Work(w) => format!("The work '{w}' is of kind '{name}'"),
            Site::Axis => format!("The pool splits its work by '{name}'"),
            Site::Precision(what) => format!("The pool holds its {what} in '{name}'"),
            Site::Setting => format!("The pool sets '{name}'"),
            Site::Parser(what) => format!("The pool reads {what} with '{name}'"),
            Site::Follows => format!("The replicas follow the signal '{name}'"),
            Site::Steers => format!("A tuned value is steered by the signal '{name}'"),
            Site::Carries(h) => format!("The hand-off '{h}' carries '{name}'"),
            Site::Over(h) => format!("The hand-off '{h}' travels over '{name}'"),
            Site::Keep(k) => format!("The kept store '{k}' keeps '{name}'"),
            Site::Packed(what) => format!("'{what}' is packed as '{name}'"),
            Site::Verb => format!("The change does '{name}'"),
            Site::Protocol => continue,
        };
        let basis = cat.engine(&u.engine).map_or(Basis::Exact, Basis::of_record);
        // A research package's own line naming what it waits for is a note
        // (docs/102 §5.4 (2), plan D8); every other refusal stays one.
        let token = format!("{}.{name}", u.section);
        if let Some(why) = capability::excluded(cat, &u.key, u.section, name) {
            let d = decide_on(basis, out_of_range(&lead, u, &pools, noun, &why));
            if let Some(d) = super::research::waiting_in(cat, fixture, &u.span, &token, d) {
                out.push(d);
            }
            continue;
        }
        let plugins = if capability::installed(cat, &u.key).is_empty() {
            ""
        } else {
            " (nor does any plugin installed into it)"
        };
        let mut message = format!(
            "{lead}, and '{}', the engine of {}, lists no {noun} of that name{plugins}.",
            u.engine,
            pools_phrase(&pools)
        );
        let available = capability::available(cat, &u.key, u.section);
        let neutral = (u.section == "settings")
            .then(|| neutral_name_for(cat, &u.key, name))
            .flatten();
        let fix = match neutral {
            Some(neutral) => {
                message = format!(
                    "{} '{name}' is the engine's own name for its setting '{neutral}'.",
                    message.trim_end()
                );
                format!(
                    "Write the neutral name `{neutral}`: the record of '{}' maps it to `{name}`, \
                     and a pool never writes an engine's own name, so it can move to another \
                     engine unchanged.",
                    u.engine
                )
            }
            // A flag is never a setting's key: the fix is a neutral name.
            None if u.section == "settings" && name.trim_start().starts_with('-') => format!(
                "Write the setting by a neutral name '{}' lists under `settings:`{} — or, if it \
                 lists none for this, add one (`batch.max-running:`) with `name: {name}` and the \
                 `source:` that documents it.",
                u.engine,
                listed(&available)
            ),
            None if available.is_empty() => format!(
                "'{}' lists no {noun} at all, so add '{name}' under `{}:` in its record with the \
                 `source:` that documents it, or use an engine that lists it.",
                u.engine, u.section
            ),
            None => format!(
                "Write a {noun} '{}' lists under `{}:`{}, or add '{name}' there with the \
                 `source:` that documents it.",
                u.engine,
                u.section,
                listed(&available)
            ),
        };
        let d = decide_on(basis, Diagnostic::error(CANNOT, u.span.clone(), message, fix));
        if let Some(d) = super::research::waiting_in(cat, fixture, &u.span, &token, d) {
            out.push(d);
        }
    }
}

/// A name a version range shuts out, said as exactly that: which range, of
/// what, and the build it does not admit — not as a name nobody lists.
fn out_of_range(
    lead: &str,
    u: &Use,
    pools: &[String],
    noun: &str,
    why: &capability::Excluded,
) -> Diagnostic {
    let engine = &u.engine;
    let whose = match why.plugin {
        Some(plugin) => format!("the plugin '{plugin}'"),
        None => format!("'{engine}' itself"),
    };
    let ranges: Vec<String> = why.ranges.iter().map(|r| format!("`{r}`")).collect();
    let ranges = ranges.join(" or ");
    let subject = format!("the {} '{}'", why.kind, why.subject);
    let held = if why.installs {
        format!("{whose} lists that {noun}, and is installed only into {subject} {ranges}")
    } else {
        format!("{whose} lists that {noun} only for {subject} {ranges}")
    };
    let build = if why.kind == "platform" {
        format!("version '{}'", why.build)
    } else {
        format!("build '{}'", why.build)
    };
    let message = format!(
        "{lead}, and {held}. {} is at {build}, which that range does not admit, so '{engine}', \
         the engine of {}, cannot use it here.",
        capitalised(&subject),
        pools_phrase(pools),
    );
    let fix = format!(
        "Run {subject} at a {} inside {ranges} — or, if {whose} has been shown to work on {build}, \
         widen the range to admit it, with the `source:` that says so.",
        if why.kind == "platform" { "version" } else { "build" },
    );
    Diagnostic::error(CANNOT, u.span.clone(), message, fix)
        .with_related(why.at.span.clone(), "the range")
}

/// The neutral setting whose record maps it to the engine's own `name:`
/// `written` — `batch.max-running` for `--max-running`.
fn neutral_name_for(cat: &Catalogue, key: &Key, written: &str) -> Option<String> {
    capability::available(cat, key, "settings")
        .into_iter()
        .find(|neutral| {
            capability::found_under(cat, key, "settings", neutral)
                .and_then(|f| f.token.node.get("name"))
                .and_then(text_of)
                .is_some_and(|own| own == written)
        })
        .map(str::to_string)
}

fn report_unsourced(uses: &[Use], out: &mut Out) {
    for (pools, u) in by_site(uses, |u| {
        u.found.is_some_and(|f| f.token.basis == Basis::Unsourced)
    }) {
        out.push(Diagnostic::warning(
            UNSOURCED,
            u.span.clone(),
            format!(
                "'{}' is listed by {} with `source: unknown`, so nothing says it can do this for \
                 {}: the check passes on it and relies on nothing.",
                u.reference(),
                u.lister(),
                pools_phrase(&pools)
            ),
            format!(
                "Write where '{}' is documented in its `source:` — a manual page, a file and \
                 line — so it can be relied on.",
                u.reference()
            ),
        ));
    }
}

fn refuse_exposure(cat: &Catalogue, d: &Merged, uses: &[Use], out: &mut Out) {
    let Some(cluster) = d.node.get("cluster").and_then(text_of) else {
        return;
    };
    let Some(profile) = cat
        .cluster(&cluster)
        .and_then(|c| c.get("profile"))
        .and_then(text_of)
    else {
        return;
    };
    let Some(record) = cat.records("profiles", &profile) else {
        return;
    };
    let refused = words(record.get("refuses-exposure"));
    for (pools, u) in by_site(uses, |u| u.found.is_some()) {
        let Some(found) = u.found else { continue };
        let level = found.token.exposure.unwrap_or("stable");
        if !refused.iter().any(|r| r == level) {
            continue;
        }
        let d = Diagnostic::error(
            EXPOSURE,
            u.span.clone(),
            format!(
                "'{}', listed by {} for {}, is {} (exposure '{level}'), and the cluster \
                 '{cluster}' runs under the site profile '{profile}', which refuses '{level}'.",
                u.reference(),
                u.lister(),
                pools_phrase(&pools),
                exposure_phrase(level)
            ),
            format!(
                "Use a {} the site allows, or — if the site has decided to run it — take \
                 '{level}' out of `refuses-exposure:` in `records/profiles/{profile}`.",
                noun(u.section)
            ),
        );
        out.decide(found.token.basis, d, &u.reference());
    }
}

/// A reference that names one value of a setting, `settings.<name>=<value>`,
/// in two: the reference and the value.
fn valued(r: &(String, String)) -> ((String, String), Option<&str>) {
    match r.1.split_once('=') {
        Some((name, value)) if r.0 == "settings" => ((r.0.clone(), name.trim().to_string()), Some(value.trim())),
        _ => (r.clone(), None),
    }
}

/// The value pool `pool` of `d` gives setting `name`.
fn set_to(d: &Merged, pool: &str, name: &str) -> Option<String> {
    d.node.get("pools")?.get(pool)?.get("settings")?.get(name).and_then(text_of)
}

/// Every name under `cannot-combine:` is one some record lists: a name
/// spelt wrong would never clash with anything, and say nothing.
fn check_combined_names(cat: &Catalogue, records: &[Record], out: &mut Out) {
    let listed: Vec<String> = records.iter().flat_map(|r| tokens_of(cat, r)).map(|(reference, _, _)| reference).collect();
    let known = |r: &(String, String)| {
        listed.iter().filter_map(|l| capability::reference(cat.schema, l)).any(|l| capability::names_entry(r, &l.0, &l.1))
    };
    for record in records {
        let own = if record.is_engine { list_items(record.node.get("cannot-combine")) } else { Vec::new() };
        let mut held: Vec<(&Node, Vec<(String, String)>)> =
            own.into_iter().filter_map(|n| Some((n, capability::read_pair(cat.schema, &text_of(n)?)?))).collect();
        for (_, _, token) in tokens_of(cat, record) {
            held.extend(list_items(token.get("cannot-combine")).into_iter().filter_map(|n| Some((n, vec![capability::reference(cat.schema, &text_of(n)?)?]))));
        }
        for (node, names) in held {
            for r in names.iter().map(|r| valued(r).0).filter(|r| !known(r)) {
                let written = if r.1.is_empty() { r.0.clone() } else { format!("{}.{}", r.0, r.1) };
                out.push(Diagnostic::error(
                    NOTHING,
                    node.span.clone(),
                    format!(
                        "{} says '{written}' may not be combined with something, and no engine or \
                         plugin record lists '{written}', so the line would never refuse anything.",
                        capitalised(&record.path)
                    ),
                    format!("Write the name as a record lists it under `{}:`, or take the line out.", r.0),
                ));
            }
        }
    }
}

/// How a setting reaches the engine is said one way: by its name (`name:`,
/// with `into:` and the rest), or by the arguments each value is written as
/// (`writes:`). A file is written in one format, at a whole path.
fn check_written(records: &[Record], out: &mut Out) {
    for record in records {
        let mut formats: BTreeMap<String, (String, String)> = BTreeMap::new();
        for (setting, entry) in record.tokens.and_then(|t| t.get("settings")).and_then(Node::as_map).into_iter().flatten() {
            let token = &entry.node;
            let mut refuse = |at: &Node, says: String, fix: String| {
                out.push(Diagnostic::error(TWO_WAYS, at.span.clone(), format!("{} {says}", capitalised(&record.path)), fix));
            };
            if let Some(writes) = token.get("writes") {
                if let Some(both) = ["name", "into", "in", "path", "written-as", "unit", "format"].into_iter().find(|k| token.get(k).is_some()) {
                    refuse(
                        writes,
                        format!("says the arguments each value of '{setting}' is written as, and `{both}:` as well: the value would be written twice, or one of them never read."),
                        format!("Keep `writes:` and take `{both}:` out, or the other way round."),
                    );
                }
                for value in words(token.get("values")) {
                    if writes.get(&value).is_none() {
                        refuse(
                            writes,
                            format!("lets '{setting}' be '{value}' and gives no arguments for it under `writes:`, so choosing it would change nothing in the launch."),
                            format!("Add `{value}:` under `writes:` — `[]` for a value the engine takes by being told nothing — or take it out of `values:`."),
                        );
                    }
                }
            }
            let file = token.get("into").and_then(text_of).as_deref() == Some("file");
            if let Some(format) = token.get("format")
                && !file
            {
                refuse(format, format!("gives '{setting}' a file format, and it is written into no file."), "Write `into: file` with `in:` naming the file, or take `format:` out.".to_string());
            }
            if !file {
                continue;
            }
            let path = token.get("in").and_then(text_of).unwrap_or_default();
            let plain = |c: char| c.is_ascii_alphanumeric() || "._-/".contains(c);
            if !path.starts_with('/') || path.ends_with('/') || !path.chars().all(plain) || path.split('/').any(|p| p == "..") {
                refuse(
                    token.get("in").unwrap_or(token),
                    format!("writes '{setting}' into the file '{path}', which is no whole path, so no target could put it where the engine reads it."),
                    "Write `in:` as the whole path the engine reads — `/etc/engine/config.yaml` — and give the engine that path in its `launch:`.".to_string(),
                );
            }
            let format = token.get("format").and_then(text_of).unwrap_or_else(|| "yaml".to_string());
            match formats.get(&path) {
                Some((first, by)) if *first != format => refuse(
                    token.get("format").unwrap_or(token),
                    format!("writes '{by}' into '{path}' as {first} and '{setting}' as {format}: one file has one format."),
                    format!("Give both `format: {first}`."),
                ),
                Some(_) => {}
                None => {
                    formats.insert(path, (format, setting.clone()));
                }
            }
        }
    }
}

/// A health question is asked at an address, or of a port that answers one
/// without: gRPC's own health call, or a port that is only opened.
fn check_probes(cat: &Catalogue, out: &mut Out) {
    for (engine, entry) in cat.engines().into_iter().flatten() {
        for (probe, asked) in entry.node.get("probes").and_then(Node::as_map).into_iter().flatten() {
            if asked.node.as_map().is_none() || asked.node.get("path").is_some() {
                continue;
            }
            let port = asked.node.get("port").and_then(text_of).unwrap_or_default();
            let Some(declared) = at(&entry.node, &format!("ports.{port}")) else {
                continue;
            };
            let speaks = declared.get("protocol").and_then(text_of).unwrap_or_else(|| "http".to_string());
            if speaks != "http" {
                continue;
            }
            out.push(Diagnostic::error(
                UNASKABLE,
                asked.key_span.clone(),
                format!("The engine record '{engine}' asks '{probe}' on its port '{port}', which speaks http, and names no address to ask."),
                format!("Add `path:` to `probes.{probe}` — `/health` — or, for a port that speaks `grpc` or `tcp`, say so under `ports.{port}`."),
            ));
        }
    }
}

/// A limit under `share` (`cores-at-most:`, `memory-at-most:`) is at least
/// what is set aside there: nothing starts a process that may not use what it
/// was given.
fn check_limits(share: &Node, whose: &str, out: &mut Out) {
    let read = |what: &str, t: &str| match what {
        "cores" => t.trim().parse::<f64>().ok(),
        _ => crate::hardware::bytes(t).map(|b| b as f64),
    };
    for (what, most) in [("cores", "cores-at-most"), ("memory", "memory-at-most")] {
        let (Some(taken), Some(limit)) = (share.get(what), share.get(most)) else { continue };
        let (Some(t), Some(l)) = (text_of(taken), text_of(limit)) else { continue };
        if let (Some(a), Some(b)) = (read(what, &t), read(what, &l))
            && b < a
        {
            out.push(Diagnostic::error(
                LIMIT,
                limit.span.clone(),
                format!("{whose} sets aside {t} (`{what}:`) and may use at most {l} (`{most}:`), which is less, so nothing would start it."),
                format!("Write `{most}: {t}` or more, or lower `{what}:`."),
            ));
        }
    }
}

/// [`check_limits`] over the processes render targets run beside an engine.
fn check_beside_limits(cat: &Catalogue, out: &mut Out) {
    for (target, entry) in cat.subject("render-targets").into_iter().flatten() {
        for (engine, process) in entry.node.get("beside").and_then(Node::as_map).into_iter().flatten() {
            check_limits(&process.node, &format!("The process beside '{engine}' in records/render-targets/{target}.yaml"), out);
        }
    }
}

/// What a pool says of its members' limits and of replacing them can be done.
fn check_pools(d: &Merged, out: &mut Out) {
    for (pool, entry) in d.node.get("pools").and_then(Node::as_map).into_iter().flatten() {
        if let Some(takes) = entry.node.get("takes") {
            check_limits(takes, &format!("Pool '{pool}' of deployment '{}'", d.name), out);
        }
        let Some(updates) = entry.node.get("updates") else { continue };
        let none = |k: &str| updates.get(k).and_then(text_of).as_deref() == Some("0");
        if none("extra-at-most") && none("missing-at-most") {
            out.push(Diagnostic::error(
                NO_ROOM,
                updates.span.clone(),
                format!("Pool '{pool}' of deployment '{}' lets no member be extra and none be missing while they are replaced, so none could ever be replaced.", d.name),
                "Write `extra-at-most: 1` where devices are free for one more member, or `missing-at-most: 1` where they are not.".to_string(),
            ));
        }
    }
}

fn refuse_combinations(cat: &Catalogue, d: &Merged, uses: &[Use], out: &mut Out) {
    let mut by_pool: BTreeMap<&str, Vec<&Use>> = BTreeMap::new();
    for u in uses.iter().filter(|u| u.found.is_some()) {
        by_pool.entry(u.pool.as_str()).or_default().push(u);
    }
    for (pool, in_use) in by_pool {
        let matches = |r: &(String, String)| -> Option<&Use> {
            let (name, value) = valued(r);
            in_use.iter().copied().find(|v| {
                v.found
                    .is_some_and(|f| capability::names_entry(&name, v.section, f.name))
                    && value.is_none_or(|x| set_to(d, pool, &v.name).as_deref() == Some(x))
            })
        };
        let mut said: BTreeSet<(String, String)> = BTreeSet::new();
        for u in &in_use {
            let Some(found) = u.found else { continue };
            for item in list_items(found.token.node.get("cannot-combine")) {
                let Some(r) = text_of(item).and_then(|t| capability::reference(cat.schema, &t))
                else {
                    continue;
                };
                let Some(v) = matches(&r) else { continue };
                if v.reference() == u.reference() {
                    continue;
                }
                let mut pair = [u.reference(), v.reference()];
                pair.sort();
                if !said.insert((pair[0].clone(), pair[1].clone())) {
                    continue;
                }
                let d = Diagnostic::error(
                    CANNOT,
                    u.span.clone(),
                    format!(
                        "The pool '{pool}' uses '{}' here and '{}' as well, and {} says under \
                         `cannot-combine:` of '{}' that the two may not be used together.",
                        u.reference(),
                        v.reference(),
                        u.lister(),
                        u.reference()
                    ),
                    format!(
                        "Use one of the two in '{pool}': drop '{}', or change the line that uses \
                         '{}'.",
                        v.reference(),
                        u.reference()
                    ),
                )
                .with_related(v.span.clone(), format!("'{}' is used here", v.reference()));
                out.decide(found.token.basis, d, &u.reference());
            }
        }
        let Some(first) = in_use.first() else {
            continue;
        };
        let Some(record) = cat.engine(&first.engine) else {
            continue;
        };
        for item in list_items(record.get("cannot-combine")) {
            let Some(pair) = text_of(item).and_then(|t| capability::read_pair(cat.schema, &t))
            else {
                continue;
            };
            let Some(used): Option<Vec<&Use>> = pair.iter().map(&matches).collect() else {
                continue;
            };
            let Some(last) = used.last() else { continue };
            let names: Vec<String> = used
                .iter()
                .map(|u| format!("'{}'", u.reference()))
                .collect();
            let mut d = Diagnostic::error(
                CANNOT,
                last.span.clone(),
                format!(
                    "The pool '{pool}' uses {}, and '{}' lists them under `cannot-combine:` as \
                     capabilities that may not be used together.",
                    names.join(" and "),
                    first.engine
                ),
                format!(
                    "Use at most all but one of {} in '{pool}'.",
                    names.join(", ")
                ),
            );
            for u in &used[..used.len() - 1] {
                d = d.with_related(u.span.clone(), format!("'{}' is used here", u.reference()));
            }
            out.push(decide_on(Basis::of_record(record), d));
        }
    }
}

fn refuse_needs(cat: &Catalogue, uses: &[Use], out: &mut Out) {
    for u in uses {
        let Some(found) = u.found else { continue };
        for unmet in capability::unmet_needs(cat, &u.key, &found.token) {
            let when = if unmet.when.is_empty() {
                String::new()
            } else {
                format!(" when {}", unmet.when.join(" on "))
            };
            let d = Diagnostic::error(
                CANNOT,
                u.span.clone(),
                format!(
                    "The pool '{}' uses '{}', which needs '{}'{when}, and neither '{}' nor any \
                     plugin installed into it lists '{}' for this pool.",
                    u.pool,
                    u.reference(),
                    unmet.reference,
                    u.engine,
                    unmet.reference
                ),
                format!(
                    "Install a plugin that adds '{}', add it to the record of '{}' with the \
                     `source:` that documents it, or change the pool so the need does not apply.",
                    unmet.reference, u.engine
                ),
            );
            out.decide(found.token.basis, d, &u.reference());
        }
    }
}

fn refuse_setting_values(d: &Merged, uses: &[Use], out: &mut Out) {
    let pools: Option<&Map> = d.node.get("pools").and_then(Node::as_map);
    for u in uses.iter().filter(|u| u.section == "settings") {
        let Some(found) = u.found else { continue };
        let mut values = words(found.token.node.get("values"));
        // A value with no arguments of its own would start the engine as if
        // the setting were not there.
        if values.is_empty()
            && let Some(writes) = found.token.node.get("writes").and_then(Node::as_map)
        {
            values = writes.keys().cloned().collect();
        }
        if values.is_empty() {
            continue;
        }
        let Some(written) = pools
            .and_then(|m| m.get(&u.pool))
            .and_then(|p| p.node.get("settings"))
            .and_then(Node::as_map)
            .and_then(|s| s.get(&u.name))
        else {
            continue;
        };
        let Some(value) = text_of(&written.node) else {
            continue;
        };
        if values.contains(&value) {
            continue;
        }
        let shown: Vec<&str> = values.iter().map(String::as_str).collect();
        let diag = Diagnostic::error(
            CANNOT,
            written.node.span.clone(),
            format!(
                "The pool '{}' sets '{}' to '{value}', and {} takes only {} for it.",
                u.pool,
                u.name,
                u.lister(),
                joined(&shown)
            ),
            format!("Write {} instead.", joined(&shown)),
        );
        out.decide(found.token.basis, diag, &u.reference());
    }
}

fn refuse_cluster_over(cat: &Catalogue, d: &Merged, out: &mut Out) {
    let Some(name) = d.node.get("cluster").and_then(text_of) else {
        return;
    };
    let Some(cluster) = cat.cluster(&name) else {
        return;
    };
    let over = words(cluster.get("over"));
    for (h, e) in d
        .node
        .get("hand-offs")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
    {
        for item in list_items(e.node.get("over")) {
            let Some(t) = text_of(item) else { continue };
            if over.contains(&t) {
                continue;
            }
            let shown: Vec<&str> = over.iter().map(String::as_str).collect();
            out.push(Diagnostic::error(
                CANNOT,
                item.span.clone(),
                format!(
                    "The hand-off '{h}' travels over '{t}', and the cluster '{name}' lists no way \
                     its machines reach each other by that name."
                ),
                format!(
                    "Write a way the cluster lists under `over:`{}, or add '{t}' to the cluster's \
                     `over:` if its machines are wired for it.",
                    listed(&shown)
                ),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_engine_of_kind_research_is_research() {
        let root = pact_doc::parse_yaml(
            "engines:\n  paper: {kind: research}\n  shipped: {kind: released}\n  hosted: {kind: service}\n  unsaid: {description: x}\n",
            camino::Utf8Path::new("catalog.yaml"),
        )
        .unwrap();
        let schema = pact_schema::Schema::new();
        let cat = Catalogue::new(&root, &schema);
        assert!(engine_is_research(&cat, "paper"));
        for name in ["shipped", "hosted", "unsaid", "missing"] {
            assert!(!engine_is_research(&cat, name), "{name}");
        }
    }

    #[test]
    fn every_subject_folder_has_a_plain_name() {
        let mut diags = pact_diag::Diagnostics::new();
        let schema = pact_schema::from_doc::schema_from_yaml(
            include_str!("../../../../spec/schema.yaml"),
            &mut diags,
        );
        let records = schema.group("records").unwrap();
        for field in &records.fields {
            assert_ne!(subject_phrase(&field.name), "catalogue", "{}", field.name);
        }
    }
}
