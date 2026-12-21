//! **The PACT language** (`docs/99-THE-PACT-LANGUAGE.md` §4): one `.pact` file
//! that says what a workspace folder says.
//!
//! This crate is a second way of WRITING a workspace and nothing else. It has
//! no rules of its own about what a workspace may contain: [`read`] turns text
//! into the same spanned [`pact_doc::Node`] the YAML reader produces, and every
//! check `pact check` makes is made on that document afterwards — by the same
//! code, pointing at the line of the `.pact` file the author wrote.
//!
//! # The shape of a file
//!
//! A file is a list of **blocks**: a header at the left margin and an indented
//! body. A body line is one of three things.
//!
//! - A **setting**, `key: value`, with anything YAML allows beneath it. It is
//!   handed to the YAML reader as it stands, so every field of the
//!   specification is writable and nothing here has to know its name.
//! - A **sentence**, starting with one of a short list of words — `uses
//!   zendesk, payments`, `asks finance-desk: …`, `when the work touches
//!   finance`. Each stands for a fixed field or two (see [`read`]).
//! - A **text block**, a field's name alone on a line with text indented
//!   beneath it, for writing that runs to several lines.
//!
//! # The two directions agree by construction
//!
//! [`write()`] prints any document as a `.pact` file, and reading what it
//! printed gives the document back. That is not held by a table of fields. The
//! printer writes each block, reads its own text back, and compares; a block
//! that does not come back identical is written again more plainly, ending at
//! settings with every string quoted — a form that can say anything. So a
//! field this crate has never heard of round-trips on the day it is added to
//! `spec/schema.yaml`.
//!
//! # Two forms: a workspace, and a host's catalogue
//!
//! A file is a workspace's unless it says otherwise. A file that starts a
//! `catalogue` block is a host's catalogue (docs/101 §2): the folder with
//! `catalog.yaml` at the top, its engines, clusters, deployments, packages
//! and records. Its blocks are filed where the catalogue's folders put them
//! ([`CATALOGUE`]): `deployment chat-a` is `deployments/chat-a/`, `package
//! pd-split 2` is `packages/pd-split/2/`, `record scorers prefix-match` is
//! `records/scorers/prefix-match.yaml`. In a workspace, `deployment` keeps
//! the meaning it always had — an entry of `models: {deployments: …}`, which
//! the specification refuses as a machine in the tree — and the other
//! catalogue words are refused, since a workspace names no machine.

mod emit;
pub mod read;
pub mod write;

pub use read::{Parsed, read, read_in, says_it_is_a_catalogue};
pub use write::{Written, write, write_catalogue};

/// The file extension a PACT-language file has.
pub const EXTENSION: &str = "pact";

/// Every collection of a workspace, as `(header word, workspace field)`.
///
/// `agent refund-desk` is one entry of `agents:`. Written down here, and held
/// against `spec/schema.yaml` by `every_collection_has_a_header_word` in
/// `crates/pact-cli/tests`, so a collection added to the specification cannot
/// be left without a way to write it as a block — it would still be writable
/// as a setting of the workspace, which is why a missing row is a test failure
/// and not a parse failure.
pub const COLLECTIONS: &[(&str, &str)] = &[
    ("agent", "agents"),
    ("workflow", "workflows"),
    ("shape", "shapes"),
    ("remembers", "remembers"),
    ("detector", "detectors"),
    ("owner", "owners"),
    ("tool", "tools"),
    ("resource", "resources"),
    ("knowledge", "knowledge"),
    ("skill", "skills"),
    ("program", "programs"),
    ("value", "values"),
    ("policy", "policies"),
    ("question", "questions"),
    ("port", "ports"),
    ("loop", "loops"),
    ("context-policy", "context-policies"),
    ("bundle", "bundles"),
    ("interceptor", "interceptors"),
    ("watch", "watch"),
    ("topic", "topics"),
    ("event", "events"),
    ("reaction", "reactions"),
    ("plugin", "plugins"),
];

/// The workspace fields that are one document each, written as a header with
/// no name: `redaction`, then its settings.
pub const SINGLES: &[&str] = &["release", "redaction", "evals", "learning", "models"];

/// Collections that live inside one of the [`SINGLES`], as `(header word,
/// single, field)`: `deployment chat-pd` is one entry of `models:
/// {deployments: …}`.
///
/// A deployment is the host's (docs/101 §2, §9), and a workspace never names a
/// machine. The block is read into the document all the same, exactly where
/// the YAML form would put it, so the refusal is the specification's own —
/// `host-only: yes` on `catalog.deployments`, `schema/a-machine-in-the-tree` —
/// and not a second rule written here.
pub const HOSTED: &[(&str, &str, &str)] = &[("deployment", "models", "deployments")];

/// The word that starts the block of a host's catalogue's own settings
/// (`catalog.yaml`): its `version:`, its model rows, and the rest. A file with
/// such a block is read as a catalogue ([`Form::Catalogue`]).
pub const CATALOGUE_WORD: &str = "catalogue";

/// How one entry of a catalogue's collection is filed in the folder form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filed {
    /// `<collection>/<name>.yaml` — an engine.
    File,
    /// `<collection>/<name>/<stem>.yaml`, a folder of its own whose other
    /// files are fields — a deployment (`deployment.yaml`), a cluster
    /// (`cluster.yaml`, `probed.yaml`).
    Folder(&'static str),
    /// `<collection>/<name>/<version>/<stem>.yaml` — a package, named and
    /// versioned on its header line: `package pd-split 2`.
    Versioned(&'static str),
    /// `<collection>/<subject>/<name>.yaml` — a record, by the folder its
    /// subject is: `record scorers prefix-match`.
    BySubject,
}

/// The collections of a host's catalogue written as blocks, as `(header word,
/// catalogue field, how an entry is filed)`. Every other field of the
/// catalogue (`version`, the model rows, measurements, rewrites) is a setting
/// of the `catalogue` block. Held against the `catalog` group of
/// `spec/schema.yaml` by `a_catalogue_written_as_one_pact_file` in
/// `crates/pact-cli/tests`.
pub const CATALOGUE: &[(&str, &str, Filed)] = &[
    ("deployment", "deployments", Filed::Folder("deployment")),
    ("engine", "engines", Filed::File),
    ("cluster", "clusters", Filed::Folder("cluster")),
    ("package", "packages", Filed::Versioned("package")),
    ("record", "records", Filed::BySubject),
];

/// The catalogue's collections that are written as settings of the
/// `catalogue` block, and filed as `<field>/<name>.yaml` in the folder form
/// (`measurements/<deployment>.yaml`). `models:` (the rows) stays in
/// `catalog.yaml`, as do the plain settings. `bindings` and `verdicts` are
/// the eval gate's host records (phases 3-4, docs/102 §6.11).
pub const CATALOGUE_FOLDERS: &[&str] = &["measurements", "rewrites", "bindings", "verdicts"];

/// The catalogue's collections that stay in `catalog.yaml` in the folder
/// form, as settings of the `catalogue` block: its model rows and their
/// benchmarks.
pub const CATALOGUE_ROWS: &[&str] = &["models", "benchmarks"];

/// Fields of a catalogue entry that live in a file of their own in the folder
/// form, as `(collection, field, file)`. A field written by hand in the
/// entry's own file is refused where these hold (`probed:` is the probe's,
/// `lock:` is `pact check --lock`'s), so the folder a `.pact` file is built
/// into puts each where the checker looks for it.
pub const OWN_FILES: &[(&str, &str, &str)] = &[
    ("clusters", "probed", "probed.yaml"),
    ("deployments", "lock", "lock.yaml"),
];

/// Which document a `.pact` file describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// A workspace: agents, tools, workflows and the rest.
    Workspace,
    /// A host's catalogue: engines, clusters, deployments, packages, records.
    Catalogue,
}

/// The catalogue collection a header word starts a block of, and how it is
/// filed.
pub fn catalogue_collection(word: &str) -> Option<(&'static str, Filed)> {
    CATALOGUE
        .iter()
        .find(|(w, _, _)| *w == word)
        .map(|(_, field, filed)| (*field, *filed))
}

/// The header word a catalogue's collection is written with.
pub fn catalogue_word_for(collection: &str) -> Option<&'static str> {
    CATALOGUE
        .iter()
        .find(|(_, c, _)| *c == collection)
        .map(|(w, _, _)| *w)
}

/// Where a header word's block is filed when it lives inside a single:
/// `(single, field)`.
pub fn hosted_in(word: &str) -> Option<(&'static str, &'static str)> {
    HOSTED
        .iter()
        .find(|(w, _, _)| *w == word)
        .map(|(_, single, field)| (*single, *field))
}

/// The field a header word stands for.
pub fn collection_of(word: &str) -> Option<&'static str> {
    COLLECTIONS.iter().find(|(w, _)| *w == word).map(|(_, c)| *c)
}

/// The header word a workspace field is written with.
pub fn word_for(collection: &str) -> Option<&'static str> {
    COLLECTIONS
        .iter()
        .find(|(_, c)| *c == collection)
        .map(|(w, _)| *w)
}

/// Where a binding starts (`crates/pact-loader/src/bindings.rs`). A path that
/// starts with none of these, in a statement, is a step's answer.
pub(crate) const BINDING_ROOTS: &[&str] = &[
    "input",
    "steps",
    "item",
    "latest-update",
    "remembers",
    "run-inputs",
    "values",
    "used",
];

/// A binding as a statement says it, as the document holds it: `review.verdict`
/// is `steps.review.verdict`, and a path that starts with one of the words a
/// binding starts with is left as written.
pub(crate) fn bound(said: &str) -> String {
    let root = said.split('.').next().unwrap_or(said);
    if said.is_empty() || said.starts_with('"') || BINDING_ROOTS.contains(&root) {
        said.to_string()
    } else {
        format!("steps.{said}")
    }
}

/// The other way: `steps.review.verdict` is said `review.verdict` — unless the
/// step is named like one of the words a binding starts with, where taking
/// `steps.` off would change what the path means.
pub(crate) fn unbound(held: &str) -> &str {
    match held.strip_prefix("steps.") {
        Some(rest) if !rest.is_empty() && bound(rest) == held => rest,
        _ => held,
    }
}

/// A name made from a sentence: lower-case words joined by `-`.
///
/// `when the work touches finance` is the reaction
/// `the-work-touches-finance` unless it says `called` something else.
pub fn slug(sentence: &str) -> String {
    let mut out = String::new();
    for c in sentence.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_is_read_by_its_name_and_everything_else_as_written() {
        for (said, held) in [
            ("review.verdict", "steps.review.verdict"),
            ("input.documents", "input.documents"),
            ("item.id", "item.id"),
            ("remembers.frontier", "remembers.frontier"),
            ("values.limit", "values.limit"),
            ("steps.input.x", "steps.input.x"),
        ] {
            assert_eq!(bound(said), held);
            assert_eq!(bound(unbound(held)), held, "{held} does not come back");
        }
        assert_eq!(unbound("steps.review.verdict"), "review.verdict");
        // A step called `input` keeps its `steps.`: without it the path would
        // read the workflow's input.
        assert_eq!(unbound("steps.input.x"), "steps.input.x");
    }

    #[test]
    fn a_slug_is_the_words_of_the_sentence() {
        assert_eq!(slug("the work touches finance"), "the-work-touches-finance");
        assert_eq!(
            slug("the agent is about to call invoices/send"),
            "the-agent-is-about-to-call-invoices-send"
        );
        assert_eq!(slug("  It's 5 o'clock!  "), "it-s-5-o-clock");
    }

    #[test]
    fn every_header_word_is_written_once() {
        let mut words: Vec<&str> = COLLECTIONS.iter().map(|(w, _)| *w).collect();
        words.extend(SINGLES);
        words.extend(HOSTED.iter().map(|(w, _, _)| *w));
        words.extend(["workspace", "when", CATALOGUE_WORD]);
        // `deployment` is one word in both forms: the host's block in a
        // catalogue, and the entry a workspace is refused for writing.
        words.extend(
            CATALOGUE
                .iter()
                .map(|(w, _, _)| *w)
                .filter(|w| hosted_in(w).is_none()),
        );
        let n = words.len();
        words.sort_unstable();
        words.dedup();
        assert_eq!(n, words.len(), "two headers share a word");
    }

    #[test]
    fn the_word_a_catalogue_writes_a_deployment_with_is_the_one_a_workspace_is_refused_for() {
        assert_eq!(catalogue_collection("deployment").map(|(c, _)| c), Some("deployments"));
        assert_eq!(hosted_in("deployment"), Some(("models", "deployments")));
        assert_eq!(catalogue_word_for("records"), Some("record"));
        assert_eq!(catalogue_collection("agent"), None);
    }
}
