//! **Capability lookup** of the serving extension
//! (docs/102 §4.5, §6.2).
//!
//! One question, asked by every check that holds an open name against an
//! engine: does the engine list `token` in its section `section`
//! (`work-kinds`, `parallel-axes`, `payloads`, …), under the conditions the
//! pool runs it in, and how far can the answer be relied on?
//!
//! # The answer, and what it rests on
//!
//! A capability is resolved under the **key** of docs/102 §4.5 —
//! `(engine@build, platform-plugin@version, device-class, connector@version,
//! parallel-layout)` — held in [`Key`]:
//!
//! - **engine@build**: the engine record named, at its own `build.version`.
//! - **platform-plugin@version**: [`Key::platform`], a platform name and the
//!   version it runs at. Nothing in a phase-1 deployment or cluster names one,
//!   so [`Key::of_pool`] leaves it out, and a `platform:` range is then not
//!   decided (it admits).
//! - **device-class**: the first `runs-on.devices[].class` of the pool.
//! - **connector@version**: the connector part of a hand-off's
//!   `protocol: <payload>/<connector>`. Its version is the protocol entry's own
//!   `versions:`, held against the engine's build like any token's.
//! - **parallel-layout**: the pool's `unit.parallel`, axis → size. An axis the
//!   pool does not write counts as 1.
//!
//! The engine's capability is its own record's section **and** the same
//! section under `tokens:` of every `records/engine-plugins/*` record whose
//! `versions:` names the engine with a range that admits its build ([`installed`]).
//! The engine's own entry wins over a plugin's; plugins are read in name order.
//!
//! A token is there only where its own `versions:` hold ([`token_holds`]):
//! a range of this engine is held against the build, a range of a plugin
//! against that plugin's build (and a plugin that is not installed fails it),
//! a range of a platform against [`Key::platform`] when the key has one. A
//! range of another engine, or one that does not read, decides nothing.
//!
//! A token's `requires:` are evaluated by [`unmet_needs`], each under its
//! `when-layout` (`tp>1`) and `when-device-class` against the key; a condition
//! the key cannot decide (no device class) does not make the need apply.
//!
//! [`Token::basis`] says how far a found token can be relied on:
//! [`Basis::Unsourced`] when its `source:` is `unknown`, else the basis of the
//! record it came from ([`Basis::of_record`]: `baseline` decides nothing). A
//! plugin's token carries `exposure: plugin` unless it writes another.
//!
//! # References
//!
//! `requires[].token`, `cannot-combine` and an engine's `cannot-combine` pairs
//! name capabilities as `<section>.<name>` — `transports.rdma`,
//! `parsers.tool-calls.json-calls`, `settings.memory.device-fraction` (a
//! setting's own name may hold dots). [`reference`] reads one against the
//! `engine` group of the schema, so a section added there is read here by
//! existing. A reference into a map whose entries are keyed
//! `<payload>/<connector>` — `hand-off-protocol.kv` — matches any `kv/<…>`
//! entry, or exactly `kv/<connector>` when the key names a connector.
//!
//! # Versions
//!
//! [`read_range`] and [`Version::read`] read `range:` exactly as the
//! `versions:` rows of `spec/serving-fit.yaml` say; a unit test holds them to
//! every row.
//!
//! A name that is not there because a range shuts it out is not a missing
//! name: [`excluded`] says which range, of what, and the build it does not
//! admit, so the refusal can say exactly that. [`Range::meets`] and
//! [`Range::joined`] compare two ranges of one build, for the records rule
//! that refuses two `versions:` entries for one engine, plugin or platform.
//!
//! | Rule | Fires when |
//! |---|---|
//! | (none here) | the rules that use these answers live in [`super::records`] |

use std::cmp::Ordering;
use std::collections::BTreeMap;

use pact_doc::{Node, Value};
use pact_schema::{Schema, Ty};

use super::{Basis, Catalogue, at, text_of};

/// One capability an engine (or a plugin installed into it) lists.
#[derive(Debug, Clone, Copy)]
pub struct Token<'a> {
    /// The token's own entry — `{source, versions, exposure, …}`. For a
    /// `metrics:` entry, the engine's own name for the signal.
    pub node: &'a Node,
    /// How far it can be relied on: the record's basis, or
    /// [`Basis::Unsourced`] for a token whose `source:` is `unknown`.
    pub basis: Basis,
    /// Its `exposure:`, where it says one (`stable` when it does not; `plugin`
    /// for a plugin's token that says none).
    pub exposure: Option<&'a str>,
}

/// The answer to one lookup.
#[derive(Debug, Clone, Copy)]
pub enum Lookup<'a> {
    /// The engine lists the name.
    Listed(Token<'a>),
    /// The engine has a record and the name is not in it.
    NotListed,
    /// There is no record for the engine, so nothing can be decided.
    NoRecord,
}

/// A found token, with where it was found.
#[derive(Debug, Clone, Copy)]
pub struct Found<'a> {
    pub token: Token<'a>,
    /// The entry's name as the record writes it — `kv/connector-a` for a
    /// lookup of `kv` in `hand-off-protocol`.
    pub name: &'a str,
    /// The `records/engine-plugins/` record that adds it, when it is not the
    /// engine's own.
    pub plugin: Option<&'a str>,
}

/// The conditions a capability is resolved under (docs/102 §4.5). See the
/// module documentation for where each part comes from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Key {
    /// The engine record's name; its build is the record's `build.version`.
    pub engine: String,
    /// A platform and the version it runs at, when known.
    pub platform: Option<(String, String)>,
    /// The device class the pool runs on, when it names one.
    pub device_class: Option<String>,
    /// The connector of a hand-off (`connector-a` of `kv/connector-a`).
    pub connector: Option<String>,
    /// The pool's ways of splitting, axis → size.
    pub layout: BTreeMap<String, i64>,
}

impl Key {
    /// The key of an engine alone: its build, nothing else known.
    pub fn engine(name: &str) -> Key {
        Key {
            engine: name.trim().to_string(),
            ..Key::default()
        }
    }

    /// The key of a deployment's pool: its `engine:`, the first
    /// `runs-on.devices[].class`, and its `unit.parallel` layout.
    pub fn of_pool(pool: &Node) -> Key {
        let mut key = Key::engine(
            pool.get("engine")
                .and_then(text_of)
                .as_deref()
                .unwrap_or(""),
        );
        key.device_class = at(pool, "runs-on.devices")
            .and_then(Node::as_list)
            .into_iter()
            .flatten()
            .find_map(|d| d.get("class").and_then(text_of));
        if let Some(parallel) = at(pool, "unit.parallel").and_then(Node::as_map) {
            for (axis, entry) in parallel {
                if let Value::Int(size) = entry.node.value {
                    key.layout.insert(axis.clone(), size);
                }
            }
        }
        key
    }

    /// The same key, for a hand-off over `connector`.
    #[must_use]
    pub fn with_connector(mut self, connector: Option<&str>) -> Key {
        self.connector = connector.map(|c| c.trim().to_string());
        self
    }
}

/// Whether the engine `engine` lists `token` under `section`, knowing only the
/// engine and its build ([`Key::engine`]).
pub fn lookup<'a>(cat: &Catalogue<'a>, engine: &str, section: &str, token: &str) -> Lookup<'a> {
    lookup_under(cat, &Key::engine(engine), section, token)
}

/// Whether the key's engine, with the plugins installed into it, lists `token`
/// under `section`, under the conditions of `key`.
pub fn lookup_under<'a>(cat: &Catalogue<'a>, key: &Key, section: &str, token: &str) -> Lookup<'a> {
    if cat.engine(&key.engine).is_none() {
        return Lookup::NoRecord;
    }
    match found_under(cat, key, section, token) {
        Some(found) => Lookup::Listed(found.token),
        None => Lookup::NotListed,
    }
}

/// [`lookup_under`], with the entry's name and the plugin it came from.
/// `None` when nothing lists it, or there is no record for the engine.
pub fn found_under<'a>(
    cat: &Catalogue<'a>,
    key: &Key,
    section: &str,
    token: &str,
) -> Option<Found<'a>> {
    let record = cat.engine(&key.engine)?;
    let token = token.trim();
    if let Some((name, node)) = entry(cat.schema, at(record, section), section, token, key)
        && token_holds(cat, key, node)
    {
        return Some(Found {
            token: Token {
                node,
                basis: basis_of(record, node),
                exposure: exposure_of(node),
            },
            name,
            plugin: None,
        });
    }
    for (plugin, plugin_record) in installed(cat, key) {
        let tokens = plugin_record.get("tokens");
        let section_node = tokens.and_then(|t| at(t, section));
        if let Some((name, node)) = entry(cat.schema, section_node, section, token, key)
            && token_holds(cat, key, node)
        {
            return Some(Found {
                token: Token {
                    node,
                    basis: basis_of(plugin_record, node),
                    exposure: exposure_of(node).or(Some("plugin")),
                },
                name,
                plugin: Some(plugin),
            });
        }
    }
    None
}

/// Every name the key's engine and its installed plugins list under
/// `section`, in the order written, for a refusal's fix line.
pub fn available<'a>(cat: &Catalogue<'a>, key: &Key, section: &str) -> Vec<&'a str> {
    let mut names: Vec<&'a str> = Vec::new();
    let mut add = |section_node: Option<&'a Node>| {
        if let Some(map) = section_node.and_then(Node::as_map) {
            for (name, entry) in map {
                if token_holds(cat, key, &entry.node) && !names.contains(&name.as_str()) {
                    names.push(name.as_str());
                }
            }
        }
    };
    if let Some(record) = cat.engine(&key.engine) {
        add(at(record, section));
    }
    for (_, plugin) in installed(cat, key) {
        add(plugin.get("tokens").and_then(|t| at(t, section)));
    }
    names
}

/// The `records/engine-plugins/` records installed into the key's engine:
/// those whose `versions:` name the engine with a range that admits its
/// build, and whose `platforms:` (when the key has a platform they name) admit
/// it. A range or build that does not read decides nothing, so it admits.
pub fn installed<'a>(cat: &Catalogue<'a>, key: &Key) -> Vec<(&'a str, &'a Node)> {
    let Some(plugins) = cat.subject("engine-plugins") else {
        return Vec::new();
    };
    let build = build_of(cat.engine(&key.engine));
    let mut out: Vec<(&'a str, &'a Node)> = plugins
        .iter()
        .filter(|(_, entry)| {
            let record = &entry.node;
            let mine: Vec<&Node> = ranges(record.get("versions"))
                .into_iter()
                .filter(|r| subject_of(r) == Some(("engine", key.engine.as_str())))
                .collect();
            if mine.is_empty() || !any_admits(&mine, build.as_ref()) {
                return false;
            }
            match &key.platform {
                Some((platform, version)) => {
                    let theirs: Vec<&Node> = ranges(record.get("platforms"))
                        .into_iter()
                        .filter(|r| subject_of(r) == Some(("platform", platform.as_str())))
                        .collect();
                    theirs.is_empty() || any_admits(&theirs, Version::read(version).as_ref())
                }
                None => true,
            }
        })
        .map(|(name, entry)| (name.as_str(), &entry.node))
        .collect();
    out.sort_by(|a, b| a.0.cmp(b.0));
    out
}

/// Whether a token's own `versions:` hold under the key (see the module
/// documentation). A token that writes none holds wherever it is listed.
pub fn token_holds(cat: &Catalogue, key: &Key, token: &Node) -> bool {
    let mut by_subject: BTreeMap<(&str, String), Vec<&Node>> = BTreeMap::new();
    for range in ranges(token.get("versions")) {
        if let Some((kind, name)) = subject_of(range) {
            by_subject
                .entry((kind, name.to_string()))
                .or_default()
                .push(range);
        }
    }
    by_subject.iter().all(|((kind, name), ranges)| match *kind {
        "engine" if *name == key.engine => any_admits(ranges, build_of(cat.engine(name)).as_ref()),
        "engine" => true,
        "platform" => match &key.platform {
            Some((platform, version)) if platform == name => {
                any_admits(ranges, Version::read(version).as_ref())
            }
            _ => true,
        },
        "plugin" => installed(cat, key)
            .iter()
            .find(|(p, _)| *p == name.as_str())
            .is_some_and(|(_, record)| any_admits(ranges, build_of(Some(record)).as_ref())),
        _ => true,
    })
}

/// A name the key's engine would list but for a version range: which range,
/// of what, and the build it does not admit ([`excluded`]).
#[derive(Debug, Clone)]
pub struct Excluded<'a> {
    /// The `records/engine-plugins/` record that would add the name, when it
    /// is not the engine's own.
    pub plugin: Option<&'a str>,
    /// What the range is of: `("engine", "token-engine")`, `("plugin",
    /// "lookahead")`, `("platform", …)`.
    pub kind: &'static str,
    pub subject: &'a str,
    /// Every range written for that subject on the entry, as written.
    pub ranges: Vec<String>,
    /// The build (or platform version) they were held against, as written.
    pub build: String,
    /// The first of those range entries, for where to point.
    pub at: &'a Node,
    /// Whether the range is the plugin record's own — the plugin is not
    /// installed — rather than the token's.
    pub installs: bool,
}

/// Why the key's engine does not list `token` under `section`, when a version
/// range is why: the engine's own entry, or an installed plugin's, whose
/// `versions:` do not admit the build ([`token_holds`] fails), or a plugin
/// that lists it and whose own `versions:` for this engine (or `platforms:`
/// for the key's platform) do not admit it ([`installed`] leaves it out). The
/// engine's own entry first, then plugins in name order. `None` when no
/// entry lists the name at all, or one that lists it holds.
pub fn excluded<'a>(
    cat: &Catalogue<'a>,
    key: &Key,
    section: &str,
    token: &str,
) -> Option<Excluded<'a>> {
    let record = cat.engine(&key.engine)?;
    let token = token.trim();
    if let Some((_, node)) = entry(cat.schema, at(record, section), section, token, key)
        && let Some(mut out) = failing_range(cat, key, node)
    {
        out.plugin = None;
        return Some(out);
    }
    let installed_now = installed(cat, key);
    let build = build_text(Some(record));
    for (name, plugin_entry) in cat.subject("engine-plugins").into_iter().flatten() {
        let plugin_record = &plugin_entry.node;
        let section_node = plugin_record.get("tokens").and_then(|t| at(t, section));
        let Some((_, node)) = entry(cat.schema, section_node, section, token, key) else {
            continue;
        };
        if installed_now.iter().any(|(p, _)| *p == name.as_str()) {
            if let Some(mut out) = failing_range(cat, key, node) {
                out.plugin = Some(name.as_str());
                return Some(out);
            }
            continue;
        }
        let mine: Vec<&Node> = ranges(plugin_record.get("versions"))
            .into_iter()
            .filter(|r| subject_of(r) == Some(("engine", key.engine.as_str())))
            .collect();
        if let Some(first) = mine.first()
            && !any_admits(&mine, build_of(Some(record)).as_ref())
        {
            return Some(Excluded {
                plugin: Some(name.as_str()),
                kind: "engine",
                subject: subject_of(first).map_or("", |(_, s)| s),
                ranges: written_ranges(&mine),
                build: build.clone().unwrap_or_default(),
                at: first,
                installs: true,
            });
        }
        if let Some((platform, version)) = &key.platform {
            let theirs: Vec<&Node> = ranges(plugin_record.get("platforms"))
                .into_iter()
                .filter(|r| subject_of(r) == Some(("platform", platform.as_str())))
                .collect();
            if let Some(first) = theirs.first()
                && !any_admits(&theirs, Version::read(version).as_ref())
            {
                return Some(Excluded {
                    plugin: Some(name.as_str()),
                    kind: "platform",
                    subject: subject_of(first).map_or("", |(_, s)| s),
                    ranges: written_ranges(&theirs),
                    build: version.clone(),
                    at: first,
                    installs: true,
                });
            }
        }
    }
    None
}

/// The first subject of a token's `versions:` that does not hold under the
/// key, as [`token_holds`] decides it, in subject order.
fn failing_range<'a>(cat: &Catalogue<'a>, key: &Key, token: &'a Node) -> Option<Excluded<'a>> {
    let mut by_subject: BTreeMap<(&str, &'a str), Vec<&'a Node>> = BTreeMap::new();
    for range in ranges(token.get("versions")) {
        if let Some((kind, name)) = subject_of(range) {
            by_subject.entry((kind, name)).or_default().push(range);
        }
    }
    for ((kind, name), written) in by_subject {
        let (admits, build) = match kind {
            "engine" if name == key.engine => {
                let record = cat.engine(name);
                (any_admits(&written, build_of(record).as_ref()), build_text(record))
            }
            "platform" => match &key.platform {
                Some((platform, version)) if platform == name => (
                    any_admits(&written, Version::read(version).as_ref()),
                    Some(version.clone()),
                ),
                _ => (true, None),
            },
            "plugin" => match installed(cat, key).into_iter().find(|(p, _)| *p == name) {
                Some((_, record)) => (
                    any_admits(&written, build_of(Some(record)).as_ref()),
                    build_text(Some(record)),
                ),
                // A plugin that is not installed fails the token; the plugin
                // is what is missing, and is said where it is used.
                None => (true, None),
            },
            _ => (true, None),
        };
        if !admits {
            let kind = ["engine", "platform", "plugin"]
                .into_iter()
                .find(|k| *k == kind)
                .unwrap_or("engine");
            return Some(Excluded {
                plugin: None,
                kind,
                subject: name,
                ranges: written_ranges(&written),
                build: build.unwrap_or_default(),
                at: written[0],
                installs: false,
            });
        }
    }
    None
}

/// The `range:` of each entry, as written.
fn written_ranges(entries: &[&Node]) -> Vec<String> {
    entries
        .iter()
        .filter_map(|r| r.get("range").and_then(text_of))
        .collect()
}

/// A record's `build.version`, as written.
fn build_text(record: Option<&Node>) -> Option<String> {
    record.and_then(|r| at(r, "build.version")).and_then(text_of)
}

/// One need of a token that applies under the key and that nothing under the
/// key lists.
#[derive(Debug, Clone)]
pub struct Unmet<'a> {
    /// The `requires:` entry.
    pub need: &'a Node,
    /// What it needs, as written — `transports.rdma`.
    pub reference: String,
    /// The conditions that made it apply, as written — `tp>1`, `gpu-80g`.
    pub when: Vec<String>,
}

/// The needs of `token` that apply under `key` (each `when-layout` and
/// `when-device-class` holds) and that the key's engine and plugins do not
/// list. A need whose reference or condition does not read, or whose condition
/// the key cannot decide, is left out: the first is refused where it is
/// written, the second is not known to apply.
pub fn unmet_needs<'a>(cat: &Catalogue<'a>, key: &Key, token: &Token<'a>) -> Vec<Unmet<'a>> {
    let mut out = Vec::new();
    for need in token
        .node
        .get("requires")
        .and_then(Node::as_list)
        .unwrap_or_default()
    {
        let Some(written) = need.get("token").and_then(text_of) else {
            continue;
        };
        let Some((section, name)) = reference(cat.schema, &written) else {
            continue;
        };
        let mut when = Vec::new();
        if let Some(condition) = need.get("when-layout").and_then(text_of) {
            match read_layout_condition(&condition) {
                Some((axis, op, size)) => {
                    let has = key.layout.get(&axis).copied().unwrap_or(1);
                    if !op.holds(has.cmp(&size)) {
                        continue;
                    }
                }
                None => continue,
            }
            when.push(condition);
        }
        if let Some(class) = need.get("when-device-class").and_then(text_of) {
            if key.device_class.as_deref() != Some(class.as_str()) {
                continue;
            }
            when.push(class);
        }
        if let Lookup::NotListed = lookup_under(cat, key, &section, &name) {
            out.push(Unmet {
                need,
                reference: written,
                when,
            });
        }
    }
    out
}

/// A capability reference `<section>.<name>` read against the `engine` group
/// of the schema: `(section, name)`, where `section` may itself be dotted
/// (`parsers.tool-calls`) and `name` is empty for a section that is one token
/// (`stage-contract`). `None` when the first words name no section.
pub fn reference(schema: &Schema, text: &str) -> Option<(String, String)> {
    let text = text.trim();
    let engine = schema.group("engine")?;
    let (first, rest) = text.split_once('.').unwrap_or((text, ""));
    let field = engine.fields.iter().find(|f| f.name == first)?;
    match &field.ty {
        Ty::MapOf(inner) if is_token_map(schema, inner) => {
            (!rest.is_empty()).then(|| (first.to_string(), rest.to_string()))
        }
        Ty::Group(g) if is_token_group(schema, g) => {
            rest.is_empty().then(|| (first.to_string(), String::new()))
        }
        Ty::Group(g) => {
            let (second, name) = rest.split_once('.')?;
            let sub = schema.group(g)?.fields.iter().find(|f| f.name == second)?;
            match &sub.ty {
                Ty::MapOf(inner) if is_token_map(schema, inner) && !name.is_empty() => {
                    Some((format!("{first}.{second}"), name.to_string()))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Every section a reference may start with, in the order the `engine` group
/// writes them: `work-kinds`, …, `parsers.tool-calls`, `parsers.reasoning`,
/// `metrics`.
pub fn sections(schema: &Schema) -> Vec<String> {
    let Some(engine) = schema.group("engine") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for field in &engine.fields {
        match &field.ty {
            Ty::MapOf(inner) if is_token_map(schema, inner) => out.push(field.name.clone()),
            Ty::Group(g) if is_token_group(schema, g) => out.push(field.name.clone()),
            Ty::Group(g) => {
                for sub in schema
                    .group(g)
                    .map(|g| g.fields.as_slice())
                    .unwrap_or_default()
                {
                    if matches!(&sub.ty, Ty::MapOf(inner) if is_token_map(schema, inner)) {
                        out.push(format!("{}.{}", field.name, sub.name));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// A group shaped like a token: it says how exposed it is.
fn is_token_group(schema: &Schema, group: &str) -> bool {
    schema
        .group(group)
        .is_some_and(|g| g.fields.iter().any(|f| f.name == "exposure"))
}

/// The value type of a section that is a map of capabilities: tokens, or the
/// engine's own names (`metrics`).
fn is_token_map(schema: &Schema, inner: &Ty) -> bool {
    match inner {
        Ty::Text => true,
        Ty::Group(g) => is_token_group(schema, g),
        _ => false,
    }
}

/// An engine's `cannot-combine` entry: two or more references joined by `+`.
pub fn read_pair(schema: &Schema, text: &str) -> Option<Vec<(String, String)>> {
    let parts: Vec<_> = text
        .split('+')
        .map(|part| reference(schema, part))
        .collect::<Option<_>>()?;
    (parts.len() >= 2).then_some(parts)
}

/// Whether a reference `(section, name)` names the entry `listed` of that
/// section: the same name, or `kv` for `kv/<connector>`.
pub fn names_entry(reference: &(String, String), section: &str, listed: &str) -> bool {
    reference.0 == section
        && (reference.1 == listed
            || listed
                .split_once('/')
                .is_some_and(|(payload, _)| !reference.1.contains('/') && payload == reference.1))
}

/// The entry `token` of a section: the section itself for a one-token section,
/// the entry of that name, or — for a name with no `/` — an entry keyed
/// `<token>/<connector>` (the key's connector when it has one).
fn entry<'a>(
    schema: &Schema,
    section_node: Option<&'a Node>,
    section: &str,
    token: &str,
    key: &Key,
) -> Option<(&'a str, &'a Node)> {
    let section_node = section_node?;
    if section_is_one_token(schema, section) {
        return Some(("", section_node));
    }
    let map = section_node.as_map()?;
    if let Some((name, entry)) = map.get_key_value(token) {
        return Some((name.as_str(), &entry.node));
    }
    if token.contains('/') {
        return None;
    }
    map.iter()
        .find(|(name, _)| match name.split_once('/') {
            Some((payload, connector)) => {
                payload == token && key.connector.as_deref().is_none_or(|c| c == connector)
            }
            None => false,
        })
        .map(|(name, entry)| (name.as_str(), &entry.node))
}

fn section_is_one_token(schema: &Schema, section: &str) -> bool {
    schema
        .group("engine")
        .and_then(|g| g.fields.iter().find(|f| f.name == section))
        .is_some_and(|f| matches!(&f.ty, Ty::Group(g) if is_token_group(schema, g)))
}

fn basis_of(record: &Node, token: &Node) -> Basis {
    let unsourced = token
        .get("source")
        .and_then(Node::as_str)
        .is_some_and(|s| s.trim() == "unknown");
    if unsourced {
        Basis::Unsourced
    } else {
        Basis::of_record(record)
    }
}

fn exposure_of(token: &Node) -> Option<&str> {
    token.get("exposure").and_then(Node::as_str).map(str::trim)
}

/// The version-range entries of a `versions:` or `platforms:` field: a list of
/// them, or one written alone.
pub fn ranges(field: Option<&Node>) -> Vec<&Node> {
    match field.map(|f| &f.value) {
        Some(Value::List(items)) => items.iter().filter(|i| i.as_map().is_some()).collect(),
        Some(Value::Map(_)) => field.into_iter().collect(),
        _ => Vec::new(),
    }
}

/// What one version-range entry is of: `("engine", name)`, `("platform", …)`
/// or `("plugin", …)`.
pub fn subject_of(range: &Node) -> Option<(&'static str, &str)> {
    ["engine", "platform", "plugin"]
        .into_iter()
        .find_map(|kind| {
            range
                .get(kind)
                .and_then(Node::as_str)
                .map(|name| (kind, name.trim()))
        })
}

/// A record's `build.version`, read as a version.
fn build_of(record: Option<&Node>) -> Option<Version> {
    record
        .and_then(|r| at(r, "build.version"))
        .and_then(text_of)
        .and_then(|v| Version::read(&v))
}

/// Whether any of the ranges admits `version`. A range that does not read, or
/// a version that is not known, decides nothing, so it admits.
fn any_admits(ranges: &[&Node], version: Option<&Version>) -> bool {
    let Some(version) = version else {
        return true;
    };
    ranges.iter().any(|r| {
        r.get("range")
            .and_then(text_of)
            .and_then(|t| read_range(&t))
            .is_none_or(|range| range.admits(version))
    })
}

/// A version: whole numbers joined by dots. Compared number by number from the
/// left, a missing number counting as 0.
#[derive(Debug, Clone)]
pub struct Version(Vec<u64>);

impl Version {
    /// `None` unless every part between dots is a whole number.
    pub fn read(text: &str) -> Option<Version> {
        text.split('.')
            .map(|part| {
                (!part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| part.parse::<u64>().ok())
                    .flatten()
            })
            .collect::<Option<Vec<_>>>()
            .map(Version)
    }

    fn compare(&self, other: &Version) -> Ordering {
        let n = self.0.len().max(other.0.len());
        (0..n)
            .map(|i| {
                let a = self.0.get(i).copied().unwrap_or(0);
                let b = other.0.get(i).copied().unwrap_or(0);
                a.cmp(&b)
            })
            .find(|o| o.is_ne())
            .unwrap_or(Ordering::Equal)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let parts: Vec<String> = self.0.iter().map(u64::to_string).collect();
        write!(f, "{}", parts.join("."))
    }
}

/// A comparison: `>=`, `<=`, `>`, `<`, `==`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    AtLeast,
    AtMost,
    Above,
    Below,
    Exactly,
}

impl Op {
    /// The comparison a text starts with, and what follows it. The two-letter
    /// comparisons are tried first, so `>=` is never read as `>`.
    fn split(text: &str) -> Option<(Op, &str)> {
        [
            (">=", Op::AtLeast),
            ("<=", Op::AtMost),
            ("==", Op::Exactly),
            (">", Op::Above),
            ("<", Op::Below),
        ]
        .into_iter()
        .find_map(|(written, op)| text.strip_prefix(written).map(|rest| (op, rest)))
    }

    /// Whether `has` compared with the bound as `ordering` passes.
    pub fn holds(self, ordering: Ordering) -> bool {
        match self {
            Op::AtLeast => ordering.is_ge(),
            Op::AtMost => ordering.is_le(),
            Op::Above => ordering.is_gt(),
            Op::Below => ordering.is_lt(),
            Op::Exactly => ordering.is_eq(),
        }
    }

    fn written(self) -> &'static str {
        match self {
            Op::AtLeast => ">=",
            Op::AtMost => "<=",
            Op::Above => ">",
            Op::Below => "<",
            Op::Exactly => "==",
        }
    }
}

/// A range of versions: every part must admit a version.
#[derive(Debug, Clone)]
pub struct Range(Vec<(Op, Version)>);

impl Range {
    pub fn admits(&self, version: &Version) -> bool {
        self.0
            .iter()
            .all(|(op, bound)| op.holds(version.compare(bound)))
    }

    /// The parts as a runtime holds them — `[">= 0.21", "< 0.23"]`, the
    /// `reads:` of a `spec/serving-fit.yaml` row.
    pub fn reads(&self) -> Vec<String> {
        self.0
            .iter()
            .map(|(op, version)| format!("{} {version}", op.written()))
            .collect()
    }

    /// Whether some version is in both ranges.
    pub fn meets(&self, other: &Range) -> bool {
        let both: Vec<(Op, Version)> = self.0.iter().chain(&other.0).cloned().collect();
        !admits_none(&both)
    }

    /// The one range that admits what either admits, written as `range:` is
    /// — `>=1.0,<2.0` — for two ranges that [`meet`](Range::meets). `None`
    /// when together they admit every version, which no range says.
    pub fn joined(&self, other: &Range) -> Option<String> {
        let (a_low, a_high) = interval(&self.0);
        let (b_low, b_high) = interval(&other.0);
        let low = looser(a_low, b_low, Ordering::Less);
        let high = looser(a_high, b_high, Ordering::Greater);
        let zero = Version(vec![0]);
        let low = low.filter(|(v, strict)| *strict || !v.compare(&zero).is_eq());
        match (&low, &high) {
            (None, None) => None,
            (Some((l, false)), Some((h, false))) if l.compare(h).is_eq() => Some(format!("=={l}")),
            _ => {
                let mut parts = Vec::new();
                if let Some((v, strict)) = &low {
                    parts.push(format!("{}{v}", if *strict { ">" } else { ">=" }));
                }
                if let Some((v, strict)) = &high {
                    parts.push(format!("{}{v}", if *strict { "<" } else { "<=" }));
                }
                Some(parts.join(","))
            }
        }
    }
}

/// One end of the versions a range admits: the version, and whether it is
/// itself left out (`>` or `<`). `None` when that end is open.
type Bound = Option<(Version, bool)>;

/// The smallest and largest version a range's parts admit: the tightest lower
/// and upper bounds, an exact part both.
fn interval(parts: &[(Op, Version)]) -> (Bound, Bound) {
    let mut low: Bound = None;
    let mut high: Bound = None;
    for (op, v) in parts {
        let (lower, upper) = match op {
            Op::AtLeast => (Some(false), None),
            Op::Above => (Some(true), None),
            Op::AtMost => (None, Some(false)),
            Op::Below => (None, Some(true)),
            Op::Exactly => (Some(false), Some(false)),
        };
        if let Some(strict) = lower {
            low = Some(tighter(low, v, strict, Ordering::Greater));
        }
        if let Some(strict) = upper {
            high = Some(tighter(high, v, strict, Ordering::Less));
        }
    }
    (low, high)
}

/// The tighter of a bound and `v`: the one further in (`keep` is the order the
/// kept bound has to `v`), and on a tie, the one that leaves `v` out.
fn tighter(slot: Bound, v: &Version, strict: bool, keep: Ordering) -> (Version, bool) {
    match slot {
        Some((at, s)) => match at.compare(v) {
            o if o == keep => (at, s),
            Ordering::Equal => (at, s || strict),
            _ => (v.clone(), strict),
        },
        None => (v.clone(), strict),
    }
}

/// The looser of two bounds of one end: open if either is, else the one
/// further out (`out` is the order the kept bound has to the other), and on a
/// tie, the one that lets the version in.
fn looser(a: Bound, b: Bound, out: Ordering) -> Bound {
    let ((av, as_), (bv, bs)) = (a?, b?);
    Some(match av.compare(&bv) {
        o if o == out => (av, as_),
        Ordering::Equal => (av, as_ && bs),
        _ => (bv, bs),
    })
}

/// Whether no version is in a range: its lower bound above its upper, or on
/// it with either left out. An open lower end is 0, which no version is below.
fn admits_none(parts: &[(Op, Version)]) -> bool {
    let (low, high) = interval(parts);
    let (l, ls) = low.unwrap_or((Version(vec![0]), false));
    high.is_some_and(|(h, hs)| {
        let order = l.compare(&h);
        order.is_gt() || (order.is_eq() && (ls || hs))
    })
}

/// `range:` as `spec/serving-fit.yaml` `versions:` reads it; `None` when it
/// does not read, or reads and says nothing ([`says_nothing`]).
pub fn read_range(text: &str) -> Option<Range> {
    let range = read_parts(text)?;
    says_nothing(&range).is_none().then_some(range)
}

fn read_parts(text: &str) -> Option<Range> {
    text.split(',')
        .map(|part| {
            let (op, version) = Op::split(part.trim())?;
            Some((op, Version::read(version)?))
        })
        .collect::<Option<Vec<_>>>()
        .map(Range)
}

/// Why a range that reads says nothing, if it does: one no version is in, or
/// one every version is in.
fn says_nothing(range: &Range) -> Option<&'static str> {
    let zero = Version(vec![0]);
    // Every version is at least 0: a range of nothing but such lower bounds
    // admits all of them.
    if range
        .0
        .iter()
        .all(|(op, v)| *op == Op::AtLeast && v.compare(&zero).is_eq())
    {
        return Some("a range that admits everything says nothing: leave `versions` out");
    }
    if admits_none(&range.0) {
        return Some("a range that admits no version says nothing: no build is ever in it");
    }
    None
}

/// Why `text` does not read as a range, in words, for a refusal.
pub fn why_range_does_not_read(text: &str) -> Option<&'static str> {
    match read_parts(text) {
        None => Some("it does not read as a range of versions"),
        Some(range) => says_nothing(&range),
    }
}

/// A `when-layout:` condition — `tp>1` — as `(axis, comparison, size)`.
pub fn read_layout_condition(text: &str) -> Option<(String, Op, i64)> {
    let text = text.trim();
    let at = text.find(['<', '>', '='])?;
    let axis = text[..at].trim();
    let (op, size) = Op::split(&text[at..])?;
    let ok = !axis.is_empty()
        && axis
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    let size = size.trim();
    (ok && !size.is_empty() && size.bytes().all(|b| b.is_ascii_digit()))
        .then(|| size.parse().ok().map(|n| (axis.to_string(), op, n)))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIT: &str = include_str!("../../../../spec/serving-fit.yaml");
    const SPEC: &str = include_str!("../../../../spec/schema.yaml");

    fn doc(text: &str) -> Node {
        pact_doc::parse_yaml(text, camino::Utf8Path::new("catalog.yaml")).unwrap()
    }

    fn schema() -> Schema {
        let mut diags = pact_diag::Diagnostics::new();
        let schema = pact_schema::from_doc::schema_from_yaml(SPEC, &mut diags);
        assert!(!diags.has_errors(), "{}", diags.render());
        schema
    }

    fn texts(row: &Node, key: &str) -> Vec<String> {
        row.get(key)
            .and_then(Node::as_list)
            .unwrap_or_default()
            .iter()
            .filter_map(text_of)
            .collect()
    }

    #[test]
    fn every_version_range_in_the_shared_table_reads_as_it_says() {
        let table =
            pact_doc::parse_yaml(FIT, camino::Utf8Path::new("spec/serving-fit.yaml")).unwrap();
        let rows = table.get("versions").and_then(Node::as_list).unwrap();
        assert!(rows.len() >= 10, "the table holds the readings");
        for row in rows {
            let written = row.get("written").and_then(Node::as_str).unwrap();
            if let Some(because) = row.get("because").and_then(text_of) {
                assert!(
                    read_range(written).is_none(),
                    "{written:?} must not read: {because}"
                );
                continue;
            }
            let range = read_range(written).unwrap_or_else(|| panic!("{written:?} must read"));
            assert_eq!(range.reads(), texts(row, "reads"), "{written:?}");
            for v in texts(row, "admits") {
                assert!(
                    range.admits(&Version::read(&v).unwrap()),
                    "{written:?} admits {v}"
                );
            }
            for v in texts(row, "not-admit") {
                assert!(
                    !range.admits(&Version::read(&v).unwrap()),
                    "{written:?} refuses {v}"
                );
            }
        }
    }

    #[test]
    fn a_layout_condition_reads_one_axis_one_comparison_one_size() {
        assert_eq!(
            read_layout_condition("tp>1"),
            Some(("tp".into(), Op::Above, 1))
        );
        assert_eq!(
            read_layout_condition("pp >= 2"),
            Some(("pp".into(), Op::AtLeast, 2))
        );
        for bad in ["tp", ">1", "tp>", "tp>one", "tp=>1", "tp>1,pp>1"] {
            assert_eq!(read_layout_condition(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_name_is_listed_not_listed_or_there_is_no_record() {
        let root = doc(
            "engines:\n  e:\n    record-basis: baseline\n    work-kinds:\n      read-input: {source: the manual}\n      guess: {source: unknown}\n",
        );
        let schema = Schema::new();
        let cat = Catalogue::new(&root, &schema);
        assert!(matches!(
            lookup(&cat, "e", "work-kinds", "read-input"),
            Lookup::Listed(Token {
                basis: Basis::Baseline,
                ..
            })
        ));
        assert!(matches!(
            lookup(&cat, "e", "work-kinds", "guess"),
            Lookup::Listed(Token {
                basis: Basis::Unsourced,
                ..
            })
        ));
        assert!(matches!(
            lookup(&cat, "e", "work-kinds", "write"),
            Lookup::NotListed
        ));
        assert!(matches!(
            lookup(&cat, "f", "work-kinds", "read-input"),
            Lookup::NoRecord
        ));
    }

    const PLUGGED: &str = "\
engines:
  e:
    build: {version: \"1.0\"}
    settings:
      own: {source: the manual}
      later: {source: the manual, versions: [{engine: e, range: \">=1.1\"}]}
      with-p: {source: the manual, versions: [{plugin: p, range: \">=0.3\"}]}
    hand-off-protocol:
      kv/connector-a: {dispatch: sequential-forward, source: the manual}
      kv/connector-b: {dispatch: sequential-forward, source: the manual}
    parallel-axes:
      tp: {source: the manual}
      pp:
        source: the manual
        requires:
          - {token: settings.depth, when-layout: \"tp>1\"}
          - {token: settings.own, when-layout: \"tp>1\"}
          - {token: settings.cards, when-device-class: big}
records:
  engine-plugins:
    p:
      description: adds a setting
      build: {version: \"0.3\"}
      versions: [{engine: e, range: \">=1.0\"}]
      tokens:
        settings:
          added: {source: the plugin's readme}
          staged: {source: the plugin's readme, exposure: dev-flag}
    q:
      description: fits a later build
      versions: [{engine: e, range: \">=1.1\"}]
      tokens:
        settings:
          too-new: {source: its readme}
    r:
      description: fits another engine
      versions: {engine: other, range: \">=0\"}
      tokens:
        settings:
          elsewhere: {source: its readme}
";

    #[test]
    fn a_plugin_adds_to_the_engine_only_inside_its_range() {
        let root = doc(PLUGGED);
        let schema = schema();
        let cat = Catalogue::new(&root, &schema);
        let names: Vec<_> = installed(&cat, &Key::engine("e"))
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        assert_eq!(names, ["p"]);
        let found = found_under(&cat, &Key::engine("e"), "settings", "added").unwrap();
        assert_eq!(found.plugin, Some("p"));
        assert_eq!(
            found.token.exposure,
            Some("plugin"),
            "a plugin's token is at exposure plugin"
        );
        let staged = found_under(&cat, &Key::engine("e"), "settings", "staged").unwrap();
        assert_eq!(
            staged.token.exposure,
            Some("dev-flag"),
            "unless it says otherwise"
        );
        assert!(matches!(
            lookup(&cat, "e", "settings", "too-new"),
            Lookup::NotListed
        ));
        assert!(matches!(
            lookup(&cat, "e", "settings", "elsewhere"),
            Lookup::NotListed
        ));
        assert!(matches!(
            lookup(&cat, "e", "settings", "own"),
            Lookup::Listed(Token { exposure: None, .. })
        ));
    }

    #[test]
    fn a_token_is_there_only_inside_its_own_versions() {
        let root = doc(PLUGGED);
        let schema = schema();
        let cat = Catalogue::new(&root, &schema);
        assert!(matches!(
            lookup(&cat, "e", "settings", "later"),
            Lookup::NotListed
        ));
        assert!(matches!(
            lookup(&cat, "e", "settings", "with-p"),
            Lookup::Listed(_)
        ));
        let older = PLUGGED.replace("build: {version: \"0.3\"}", "build: {version: \"0.2\"}");
        let root = doc(&older);
        let cat = Catalogue::new(&root, &schema);
        assert!(matches!(
            lookup(&cat, "e", "settings", "with-p"),
            Lookup::NotListed
        ));
    }

    #[test]
    fn a_need_applies_only_under_its_condition() {
        let root = doc(PLUGGED);
        let schema = schema();
        let cat = Catalogue::new(&root, &schema);
        let mut key = Key::engine("e");
        key.layout.insert("pp".into(), 2);
        let Some(pp) = found_under(&cat, &key, "parallel-axes", "pp") else {
            panic!("pp is listed")
        };
        assert!(
            unmet_needs(&cat, &key, &pp.token).is_empty(),
            "tp is 1, no class known"
        );
        key.layout.insert("tp".into(), 2);
        let unmet: Vec<_> = unmet_needs(&cat, &key, &pp.token)
            .into_iter()
            .map(|u| u.reference)
            .collect();
        assert_eq!(unmet, ["settings.depth"], "settings.own is listed");
        key.device_class = Some("big".into());
        assert_eq!(unmet_needs(&cat, &key, &pp.token).len(), 2);
    }

    #[test]
    fn a_reference_to_a_payload_matches_any_of_its_connectors() {
        let root = doc(PLUGGED);
        let schema = schema();
        let cat = Catalogue::new(&root, &schema);
        let any = found_under(&cat, &Key::engine("e"), "hand-off-protocol", "kv").unwrap();
        assert_eq!(any.name, "kv/connector-a");
        let key = Key::engine("e").with_connector(Some("connector-b"));
        assert_eq!(
            found_under(&cat, &key, "hand-off-protocol", "kv")
                .unwrap()
                .name,
            "kv/connector-b"
        );
        let key = Key::engine("e").with_connector(Some("connector-c"));
        assert!(found_under(&cat, &key, "hand-off-protocol", "kv").is_none());
        let r = reference(&schema, "hand-off-protocol.kv").unwrap();
        assert!(names_entry(&r, "hand-off-protocol", "kv/connector-b"));
        assert!(!names_entry(&r, "hand-off-protocol", "kvx/connector-b"));
    }

    #[test]
    fn a_reference_reads_against_the_engine_group() {
        let schema = schema();
        let r = |t: &str| reference(&schema, t);
        assert_eq!(
            r("transports.rdma"),
            Some(("transports".into(), "rdma".into()))
        );
        assert_eq!(
            r("settings.memory.device-fraction"),
            Some(("settings".into(), "memory.device-fraction".into()))
        );
        assert_eq!(
            r("parsers.tool-calls.json-calls"),
            Some(("parsers.tool-calls".into(), "json-calls".into()))
        );
        assert_eq!(
            r("stage-contract"),
            Some(("stage-contract".into(), String::new()))
        );
        assert_eq!(
            r("metrics.queue-depth"),
            Some(("metrics".into(), "queue-depth".into()))
        );
        for bad in [
            "parallel.pp",
            "transports",
            "build.version",
            "memory.terms.weights",
            "parsers.tool-calls",
            "kind.x",
        ] {
            assert_eq!(r(bad), None, "{bad}");
        }
        assert_eq!(
            read_pair(&schema, "parallel-axes.pp + keeps.kv").map(|p| p.len()),
            Some(2)
        );
        assert_eq!(read_pair(&schema, "parallel-axes.pp"), None);
    }
}
