//! **Serving: the host's half of the catalogue** (docs/101, docs/102).
//!
//! A host's catalogue is a folder whose top file is `catalog.yaml`. Beside the
//! model rows every catalogue has, it holds how the host serves them:
//!
//! ```text
//! <catalogue>/
//! ├── catalog.yaml                         version, models (+ served-by.deployment)
//! ├── engines/<engine>.yaml                what each engine can do
//! ├── clusters/<cluster>/cluster.yaml      the machines (+ probed.yaml)
//! ├── records/<subject>/<name>.yaml        plugins, scorers, transports, stores, profiles, …
//! ├── packages/<name>/<version>/package.yaml   (+ fixtures/<fixture>/deployment.yaml)
//! ├── rewrites/<name>.yaml
//! ├── measurements/<deployment>.yaml
//! └── deployments/<name>/deployment.yaml
//! ```
//!
//! Every field of that half is `host-only:` in `spec/schema.yaml`, so the
//! schema refuses it anywhere else (`schema/a-machine-in-the-tree`). What the
//! schema cannot say — a name checked against an engine's record, an edge the
//! route needs and nothing carries, a unit that does not fit its devices — is
//! said here, by one module per facet, in this order:
//!
//! | Module | What it checks |
//! |---|---|
//! | [`rows`] | catalogue rows and their `served-by:` lines; the workspace-side rules |
//! | [`records`] | engine and other records; capability names against them |
//! | [`time`] | `decided:` paths and bind times |
//! | [`topology`] | which pool runs which work; derived hand-offs; kept state; live writes |
//! | [`route`] | the route graph |
//! | [`load`] | admission, promises and the planned load |
//! | [`fit`] | layouts, replicas, shares, memory and placement |
//! | [`answers`] | answer classes |
//! | [`packages`] | packages, fill-ins and relation atoms |
//! | [`resolved`], [`lock`], [`launch`] | the resolved deployment, the revision lock, launch references |
//! | [`demand`] | demand derived from a trace; a kept cache against the gap between turns (S1) |
//! | [`protocols`] | the stage contract and hand-off protocol maps (S2) |
//! | [`verbs`], [`ladder`], [`adapters`] | the verb kernel, the start-up ladder, adapters (S3) |
//! | [`exposure`] | how a model is reached and priced (S4) |
//! | [`profiles`] | site profiles beyond Kubernetes (S5) |
//! | [`revision`] | a revision's plan, checked statically (S7) |
//! | [`writers`], [`decisions`] | one writer per field; control laws and replica behaviour (S8) |
//! | [`bindings`] | the eval gate's host records (S9) |
//! | [`rewrites`] | rewrite records: a match, one-atom conditions, a patch (phases 5-6, S3) |
//! | [`pushdown`] | `let`, `warmup`, `stops-when`; a served loop's binding (S6) |
//! | [`research`] | research packages and engines: why one is research, when it may be bound (S7) |
//! | [`callers`] | caller classes: `served-first` from a feel, `mirrors-to` (S9) |
//!
//! Three shared pieces sit beside them: [`resolve`] merges packages into the
//! deployments that use them before the schema sees anything (as `based-on:`
//! is merged in `derive.rs`), [`capability`] answers "does this engine list
//! that name", and [`edges`] works out the hand-offs a deployment needs.
//!
//! Nothing here branches on an engine's name. What an engine can do is read
//! from its record; the closed words a check acts on are read from the schema
//! ([`cadence_order`], [`quantities`]).

pub mod adapters;
pub mod answers;
pub mod bindings;
pub mod callers;
pub mod capability;
pub mod decisions;
pub mod demand;
pub mod edges;
pub mod exposure;
pub mod fit;
pub mod ladder;
pub mod launch;
pub mod load;
pub mod lock;
pub mod packages;
pub mod profiles;
pub mod protocols;
pub mod pushdown;
pub mod records;
pub mod research;
pub mod resolve;
pub mod resolved;
pub mod revision;
pub mod rewrites;
pub mod route;
pub mod rows;
pub mod time;
pub mod topology;
pub mod verbs;
pub mod writers;

use std::collections::BTreeMap;

use pact_diag::{Diagnostic, Diagnostics, Severity, Span};
use pact_doc::{Map, Node, Value};
use pact_schema::{Schema, Ty};

/// A host's catalogue, loaded and checked: what [`checked`] returns.
///
/// `authored` is the catalogue as its files say it, with the files named
/// after a kind read as entries and nothing merged — what the revision lock
/// digests a deployment from. `merged` is the same catalogue with every
/// deployment merged with the packages it `uses:` — what the schema, the
/// serving rules, the resolved deployment and every renderer read. `schema`
/// is the specification in host mode, knowing the catalogue's own models.
/// `diags` holds every problem, sorted.
#[derive(Debug)]
pub struct Checked {
    /// The folder the catalogue was loaded from, as it was named.
    pub root: camino::Utf8PathBuf,
    pub authored: Node,
    pub merged: Node,
    pub schema: Schema,
    pub diags: Diagnostics,
}

impl Checked {
    /// The view the serving rules and the compiler read.
    pub fn catalogue(&self) -> Catalogue<'_> {
        Catalogue::new(&self.merged, &self.schema)
    }
}

/// Load the catalogue at `root` and check it: the library half of
/// `pact check <catalogue>`, so the compiler and the renderers' tests load a
/// catalogue exactly as the command line does.
///
/// `schema` is the specification, read and found sound by the caller;
/// `builtin_models` is the text of the model catalogue PACT ships
/// (`models/catalog.yaml`), whose ids a deployment may also name. Nothing here
/// touches anything but the files under `root`.
pub fn checked(root: &camino::Utf8Path, schema: &Schema, builtin_models: &str) -> Checked {
    let mut diags = Diagnostics::new();
    let node = crate::Loader::new(root).load(root, &mut diags);
    diags.sort();
    let node = node.unwrap_or_else(|| Node::null(Span::whole_file(root.join("catalog.yaml"))));
    check_loaded(root, node, diags, schema, builtin_models)
}

/// [`checked`], for a catalogue already loaded into `node` with the problems
/// loading found in `diags`.
///
/// In order: the files named after a kind inside its collections are given
/// back their names (that is `authored`); every deployment that `uses:`
/// packages is merged with them, before the schema sees anything (as
/// `based-on:` is for a workspace); the schema holds the whole catalogue in
/// host mode, the one place a `host-only:` line may be written; the rows'
/// figures are read; and the serving rules run over the merged deployments.
pub fn check_loaded(
    root: &camino::Utf8Path,
    mut node: Node,
    mut diags: Diagnostics,
    schema: &Schema,
    builtin_models: &str,
) -> Checked {
    crate::kindfiles::read_as_catalogue_entries(&mut node, schema);
    let authored = node.clone();
    resolve::merge_all(&mut node, schema, &mut diags);
    let schema = schema
        .clone()
        .knowing("models", models_known(&node, builtin_models))
        .hosting();
    if schema.group("catalog").is_some() {
        schema.validate(&node, "catalog", &mut diags);
    }
    crate::hardware::check_catalogue(&node, &mut diags);
    check(&node, &schema, &mut diags);
    diags.sort();
    Checked {
        root: root.to_path_buf(),
        authored,
        merged: node,
        schema,
        diags,
    }
}

/// The `pact:models` namespace of a host's catalogue: the ids and aliases of
/// the model catalogue PACT ships (`builtin_models`, its text), and the
/// catalogue's own rows.
pub fn models_known(root: &Node, builtin_models: &str) -> pact_schema::Known {
    fn ids(rows: Option<&Map>, into: &mut std::collections::BTreeSet<String>) {
        for (name, entry) in rows.into_iter().flatten() {
            into.insert(name.clone());
            into.extend(words(entry.node.get("also-known-as")));
        }
    }
    let mut names = std::collections::BTreeSet::new();
    if let Ok(doc) = pact_doc::parse_yaml(builtin_models, camino::Utf8Path::new("models/catalog.yaml")) {
        ids(doc.get("models").and_then(Node::as_map), &mut names);
    }
    ids(root.get("models").and_then(Node::as_map), &mut names);
    pact_schema::Known {
        label: "the model catalogue".to_string(),
        add: "add a `{}:` row under `models:` in this catalogue's `catalog.yaml`".to_string(),
        names,
    }
}

/// A read-only view of a host's catalogue, after [`resolve::merge_all`].
///
/// Every accessor answers `None` for a section the catalogue does not have, so
/// a check never has to know which sections are optional.
#[derive(Clone, Copy)]
pub struct Catalogue<'a> {
    /// The whole catalogue document — what `catalog.yaml` and its folders load
    /// to.
    pub root: &'a Node,
    /// The specification it was validated against, in host mode.
    pub schema: &'a Schema,
}

impl<'a> Catalogue<'a> {
    pub fn new(root: &'a Node, schema: &'a Schema) -> Self {
        Self { root, schema }
    }

    fn section(&self, key: &str) -> Option<&'a Map> {
        self.root.get(key).and_then(Node::as_map)
    }

    /// The model rows, keyed by model name.
    pub fn models(&self) -> Option<&'a Map> {
        self.section("models")
    }

    pub fn model(&self, name: &str) -> Option<&'a Node> {
        self.models()?.get(name).map(|e| &e.node)
    }

    /// The deployments, keyed by folder name, each already merged with the
    /// packages it `uses:`.
    pub fn deployments(&self) -> Option<&'a Map> {
        self.section("deployments")
    }

    pub fn deployment(&self, name: &str) -> Option<&'a Node> {
        self.deployments()?.get(name).map(|e| &e.node)
    }

    /// The engine records, keyed by file name.
    pub fn engines(&self) -> Option<&'a Map> {
        self.section("engines")
    }

    pub fn engine(&self, name: &str) -> Option<&'a Node> {
        self.engines()?.get(name).map(|e| &e.node)
    }

    /// The cluster records, keyed by folder name.
    pub fn clusters(&self) -> Option<&'a Map> {
        self.section("clusters")
    }

    pub fn cluster(&self, name: &str) -> Option<&'a Node> {
        self.clusters()?.get(name).map(|e| &e.node)
    }

    /// Every package, keyed by name and then by version.
    pub fn all_packages(&self) -> Option<&'a Map> {
        self.section("packages")
    }

    /// One published version of one package.
    pub fn packages(&self, name: &str, version: &str) -> Option<&'a Node> {
        self.all_packages()?
            .get(name)?
            .node
            .get(version.trim())
    }

    /// The records of one subject — `engine-plugins`, `scorers`, `stores`,
    /// `profiles` and the rest — keyed by file name.
    pub fn subject(&self, subject: &str) -> Option<&'a Map> {
        self.root.get("records")?.get(subject)?.as_map()
    }

    /// One record of one subject.
    pub fn records(&self, subject: &str, name: &str) -> Option<&'a Node> {
        self.subject(subject)?.get(name).map(|e| &e.node)
    }

    /// The measurements, keyed by the deployment they were taken of.
    pub fn measurements(&self) -> Option<&'a Map> {
        self.section("measurements")
    }

    pub fn measurement(&self, deployment: &str) -> Option<&'a Node> {
        self.measurements()?.get(deployment).map(|e| &e.node)
    }

    /// The bindings the resolver recorded (`bindings/<name>.yaml`), keyed by
    /// file name.
    pub fn bindings(&self) -> Option<&'a Map> {
        self.section("bindings")
    }

    pub fn binding(&self, name: &str) -> Option<&'a Node> {
        self.bindings()?.get(name).map(|e| &e.node)
    }

    /// The eval gate's verdicts (`verdicts/<name>.yaml`), keyed by file name.
    pub fn verdicts(&self) -> Option<&'a Map> {
        self.section("verdicts")
    }

    pub fn verdict(&self, name: &str) -> Option<&'a Node> {
        self.verdicts()?.get(name).map(|e| &e.node)
    }
}

/// Where one line of a merged deployment came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// Written in the deployment's own file.
    Deployment,
    /// Written by a package the deployment `uses:`.
    Package { name: String, version: String },
}

/// One deployment as the checks read it: packages merged in, `uses:` kept.
///
/// `name` is the deployment's folder name; for a package fixture it is
/// `<package>@<version>/<fixture>`. `origin` maps each leaf path the merge
/// wrote (dotted, as [`at`] reads it) to where it came from; a path missing
/// from it was written by the deployment itself.
#[derive(Debug, Clone)]
pub struct Merged {
    pub name: String,
    pub node: Node,
    pub origin: BTreeMap<String, Origin>,
    pub is_fixture: bool,
}

impl Merged {
    /// Where the line at `path` came from.
    pub fn origin_of(&self, path: &str) -> Origin {
        self.origin.get(path).cloned().unwrap_or(Origin::Deployment)
    }
}

/// How far a record is known to be true of the build it describes, or of one
/// token in it (docs/101 §4.11e, docs/102 §4.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// Written for exactly this build.
    Exact,
    /// Carried over from a build next to it.
    Inherited,
    /// Written for a build nobody has characterised: it decides nothing.
    Baseline,
    /// A token whose `source:` is `unknown`.
    Unsourced,
}

impl Basis {
    /// The basis a record says it has. A record that says nothing is taken at
    /// its word, as `exact`.
    pub fn of_record(record: &Node) -> Basis {
        match record.get("record-basis").and_then(Node::as_str).map(str::trim) {
            Some("baseline") => Basis::Baseline,
            Some("inherited") => Basis::Inherited,
            _ => Basis::Exact,
        }
    }
}

/// The sentence a baseline record's refusal ends with.
pub const NOT_ENFORCED: &str = "(the engine's record is a baseline nobody has characterised, so \
                                this is reported, not enforced)";

/// A diagnostic decided on a record of `basis`.
///
/// A baseline record decides nothing (docs/101 §4.11e): what it would have
/// refused arrives as a note under the same rule, so the author sees it and
/// nothing fails. Every other basis decides as written.
pub fn decide_on(basis: Basis, mut d: Diagnostic) -> Diagnostic {
    if basis == Basis::Baseline {
        d.severity = Severity::Note;
        let message = d.message.trim_end().to_string();
        d.message = format!("{message} {NOT_ENFORCED}");
    }
    d
}

/// The node at a dotted path — `pools.readers.unit.parallel.tp`.
///
/// A key may itself hold dots (`settings: {memory.device-fraction: …}`), so a
/// segment that names nothing is joined with the next and tried again. A
/// segment that is a whole number indexes a list.
pub fn at<'a>(node: &'a Node, path: &str) -> Option<&'a Node> {
    let segments: Vec<&str> = path.split('.').filter(|s| !s.is_empty()).collect();
    walk(node, &segments).map(|(n, _)| n)
}

/// The span of the line at a dotted path: the key, for a value in a set of
/// settings, so a refusal points at what the author typed.
pub fn span_of(node: &Node, path: &str) -> Option<Span> {
    let segments: Vec<&str> = path.split('.').filter(|s| !s.is_empty()).collect();
    walk(node, &segments).map(|(_, span)| span)
}

fn walk<'a>(node: &'a Node, segments: &[&str]) -> Option<(&'a Node, Span)> {
    if segments.is_empty() {
        return Some((node, node.span.clone()));
    }
    match &node.value {
        Value::Map(map) => {
            for take in 1..=segments.len() {
                let key = segments[..take].join(".");
                if let Some(entry) = map.get(key.as_str()) {
                    let rest = &segments[take..];
                    if rest.is_empty() {
                        return Some((&entry.node, entry.key_span.clone()));
                    }
                    if let Some(found) = walk(&entry.node, rest) {
                        return Some(found);
                    }
                }
            }
            None
        }
        Value::List(items) => {
            let index: usize = segments[0].parse().ok()?;
            walk(items.get(index)?, &segments[1..])
        }
        _ => None,
    }
}

/// A scalar as the author wrote it: text as text, a number or a yes/no in its
/// plain spelling. `None` for a list or a set of settings.
pub fn text_of(node: &Node) -> Option<String> {
    match &node.value {
        Value::Str(s) => Some(s.trim().to_string()),
        Value::Int(i) => Some(i.to_string()),
        Value::Float(f) => Some(f.to_string()),
        Value::Bool(b) => Some(if *b { "yes" } else { "no" }.to_string()),
        _ => None,
    }
}

/// The words of a field that is a list of text, or one word written alone
/// (a list field accepts a single value).
pub fn words(node: Option<&Node>) -> Vec<String> {
    match node.map(|n| &n.value) {
        Some(Value::List(items)) => items.iter().filter_map(text_of).collect(),
        Some(_) => node.and_then(text_of).into_iter().collect(),
        None => Vec::new(),
    }
}

/// The closed words of `<group>.<field>`, in the order the schema writes them.
fn choices_of(schema: &Schema, group: &str, field: &str) -> Vec<String> {
    fn of(ty: &Ty) -> Vec<String> {
        match ty {
            Ty::OneOf(words) => words.clone(),
            Ty::ListOf(inner) => of(inner),
            _ => Vec::new(),
        }
    }
    schema
        .group(group)
        .and_then(|g| g.fields.iter().find(|f| f.name == field))
        .map(|f| of(&f.ty))
        .unwrap_or_default()
}

/// The cadences, coarse to fine — `session` first, `layer` last (docs/102
/// §4.3). Read from the `&cadence` list in `spec/schema.yaml`, which
/// `work.hands-on-every` carries and every other cadence field aliases, so a
/// cadence added there is ordered here by existing.
pub fn cadence_order(schema: &Schema) -> Vec<String> {
    choices_of(schema, "work", "hands-on-every")
}

/// The sixteen quantities a request is sized in (docs/101 §4.12c), in the
/// order of the `&quantities` list in `spec/schema.yaml`, which
/// `work-kind-token.sized-by` carries.
pub fn quantities(schema: &Schema) -> Vec<String> {
    choices_of(schema, "work-kind-token", "sized-by")
}

/// Every serving rule, run over a host's catalogue that has been merged
/// ([`resolve::merge_all`]) and validated in host mode.
///
/// One mistake, one message: a package line merged into every deployment
/// that uses it would otherwise be refused once per deployment, with the same
/// words at the same place. A diagnostic equal to one already said — rule,
/// place and message — is dropped.
pub fn check(root: &Node, schema: &Schema, diags: &mut Diagnostics) {
    let cat = Catalogue::new(root, schema);
    let resolved = resolve::merged(&cat);
    let mut said = Diagnostics::new();
    rows::check(&cat, &resolved, &mut said);
    records::check(&cat, &resolved, &mut said);
    time::check(&cat, &resolved, &mut said);
    topology::check(&cat, &resolved, &mut said);
    route::check(&cat, &resolved, &mut said);
    load::check(&cat, &resolved, &mut said);
    fit::check(&cat, &resolved, &mut said);
    answers::check(&cat, &resolved, &mut said);
    packages::check(&cat, &resolved, &mut said);
    resolved::check(&cat, &resolved, &mut said);
    lock::check(&cat, &resolved, &mut said);
    launch::check(&cat, &resolved, &mut said);
    // Phases 3-4, one file per slice, in this order.
    demand::check(&cat, &resolved, &mut said);
    protocols::check(&cat, &resolved, &mut said);
    verbs::check(&cat, &resolved, &mut said);
    ladder::check(&cat, &resolved, &mut said);
    adapters::check(&cat, &resolved, &mut said);
    exposure::check(&cat, &resolved, &mut said);
    profiles::check(&cat, &resolved, &mut said);
    revision::check(&cat, &resolved, &mut said);
    writers::check(&cat, &resolved, &mut said);
    decisions::check(&cat, &resolved, &mut said);
    bindings::check(&cat, &resolved, &mut said);
    // Phases 5-6, one file per slice, in this order.
    rewrites::check(&cat, &resolved, &mut said);
    pushdown::check(&cat, &resolved, &mut said);
    research::check(&cat, &resolved, &mut said);
    callers::check(&cat, &resolved, &mut said);
    once(&said, diags);
    unresolved_uses_say_nothing_missing(&cat, diags);
}

/// A deployment whose `uses:` names a package or a version the catalogue
/// does not hold merged nothing from it, so the fields that package would
/// have written are missing. The `uses:` line is refused for what it is
/// (`schema/no-such-name`, `serving/a-name-for-nothing`); a missing field of
/// that deployment is not refused as well, which would send the author to
/// write what the package was meant to.
fn unresolved_uses_say_nothing_missing(cat: &Catalogue, diags: &mut Diagnostics) {
    let mut folders: Vec<String> = Vec::new();
    for (_, entry) in cat.deployments().into_iter().flatten() {
        let unresolved = entry
            .node
            .get("uses")
            .and_then(Node::as_list)
            .into_iter()
            .flatten()
            .any(|line| {
                let name = line.get("package").and_then(text_of);
                let version = line.get("version").and_then(text_of);
                match (name, version) {
                    (Some(n), Some(v)) => cat.packages(&n, &v).is_none(),
                    _ => true,
                }
            });
        if !unresolved {
            continue;
        }
        let file = entry.node.span.file.as_str();
        let folder = if file.ends_with(".yaml") {
            file.rsplit_once('/').map_or(file, |(dir, _)| dir)
        } else {
            file
        };
        folders.push(folder.to_string());
    }
    if folders.is_empty() {
        return;
    }
    diags.retain(|d| {
        d.rule != "schema/missing-field"
            || !folders.iter().any(|f| d.span.file.as_str().starts_with(f.as_str()))
    });
}

/// Pass on each diagnostic of `said` to `diags` once: one equal to one
/// already passed on — rule, place and message — is dropped.
pub(crate) fn once(said: &Diagnostics, diags: &mut Diagnostics) {
    let mut seen = std::collections::BTreeSet::new();
    for d in said.items() {
        let id = (
            d.rule.to_string(),
            d.span.file.to_string(),
            d.span.line,
            d.span.col,
            d.message.clone(),
        );
        if seen.insert(id) {
            diags.push(d.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(text: &str) -> Node {
        pact_doc::parse_yaml(text, camino::Utf8Path::new("d.yaml")).unwrap()
    }

    #[test]
    fn a_path_finds_a_key_that_holds_dots() {
        let d = doc("pools:\n  readers:\n    settings:\n      memory.device-fraction: \"0.9\"\n");
        let found = at(&d, "pools.readers.settings.memory.device-fraction").unwrap();
        assert_eq!(found.as_str(), Some("0.9"));
        assert!(at(&d, "pools.writers").is_none());
        assert_eq!(span_of(&d, "pools.readers").unwrap().line, 2);
    }

    #[test]
    fn a_baseline_record_reports_and_does_not_refuse() {
        let d = Diagnostic::error("serving/x", Span::whole_file("e.yaml"), "It is wrong.", "Fix it.");
        let kept = decide_on(Basis::Exact, d.clone());
        assert_eq!(kept.severity, Severity::Error);
        let noted = decide_on(Basis::Baseline, d);
        assert_eq!(noted.severity, Severity::Note);
        assert_eq!(noted.rule, "serving/x");
        assert!(noted.message.ends_with(NOT_ENFORCED));
    }
}
