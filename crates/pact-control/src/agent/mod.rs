//! **The engine agent's verb kernel** (docs/102 §6.4; docs/101 §4.11f-g):
//! which verbs exist, how a record's verb is realised as one call of a
//! closed set of shapes, what an engine reports at start (`describe`) and
//! how it is confirmed against the resolved pool, and which rung of the
//! start-up ladder comes next.
//!
//! Owner: slice S3. The foundation wrote the types and the stubs; S3 fills
//! the bodies and may add private submodules, and public ones only below
//! the marker at the end of this file.
//!
//! # The describe format (`describe-version: 1`)
//!
//! What an engine reports when it starts, JSON or YAML, decoded strictly
//! ([`read_describe`]):
//!
//! ```json
//! {"describe-version": 1, "engine": "token-engine-a", "build": "2.1.0",
//!  "platform": {"name": "platform-a", "version": "12.4"},
//!  "tokens": {"work-kinds": ["read-prompt", "write-answer"], "payloads": ["kv"]},
//!  "verbs": ["drain", "replace"],
//!  "ports": {"api": 8000}}
//! ```

use std::collections::BTreeMap;

use pact_diag::{Diagnostic, Span};
use pact_loader::serving::Catalogue;
use pact_loader::serving::resolved::{PoolNode, ResolvedDeployment};
use serde::Deserialize;

use crate::Refusal;
use crate::walker::FieldSet;

/// The verb kernel: every verb an engine agent can be asked to make,
/// `spec/kernel.yaml` `kernels.verbs` (its members, then its proposed
/// words, in that file's order). A verb a record lists outside this list is
/// refused (S3); a new one is a spec release, counted.
pub const VERBS: &[&str] = &[
    "drain",
    "replace-role",
    "resize",
    "rebalance-experts",
    "rebalance-pools",
    "replace",
    "resize-batch",
    "resize-unit",
    "scale",
    "describe",
    "resume",
    "kv.export",
    "kv.import",
    "kv.events",
    "weights.update",
    "memory.release",
    "memory.resume",
    "adapters.load",
    "adapters.unload",
    "step.hook",
    "metrics",
];

/// The rule a describe output that does not read is refused under.
pub const DESCRIBE_DOES_NOT_READ: &str = "cli/a-describe-that-does-not-read";

/// What an engine reports when it starts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Describe {
    pub engine: String,
    pub build: String,
    /// `(name, version)`.
    pub platform: Option<(String, String)>,
    /// Section (`work-kinds`, `payloads`, …) → the names it has, sorted.
    pub tokens: BTreeMap<String, Vec<String>>,
    /// Sorted.
    pub verbs: Vec<String>,
    /// `(name, number)`, sorted by name.
    pub ports: Vec<(String, i64)>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct DescribeFile {
    describe_version: u32,
    engine: String,
    build: String,
    #[serde(default)]
    platform: Option<PlatformFile>,
    #[serde(default)]
    tokens: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    verbs: Vec<String>,
    #[serde(default)]
    ports: BTreeMap<String, i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct PlatformFile {
    name: String,
    version: String,
}

/// Read an engine's describe output from `text` (JSON or YAML), strictly.
pub fn read_describe(text: &str, file: &str) -> Result<Describe, Vec<Diagnostic>> {
    let fix = "Write it in the describe format `pact_control::agent` describes: `describe-version: 1`, \
               `engine`, `build`, and nothing it does not know.";
    let value = crate::observed::as_json(text, file)?;
    let f: DescribeFile = serde_json::from_value(value).map_err(|e| {
        vec![Diagnostic::error(DESCRIBE_DOES_NOT_READ, Span::whole_file(file), format!("The describe output in '{file}' does not read: {e}."), fix.to_string())]
    })?;
    if f.describe_version != 1 {
        return Err(vec![Diagnostic::error(
            DESCRIBE_DOES_NOT_READ,
            Span::whole_file(file),
            format!("The describe output in '{file}' is describe-version {}, and this `pact` reads 1.", f.describe_version),
            fix.to_string(),
        )]);
    }
    let mut verbs = f.verbs;
    verbs.sort();
    Ok(Describe {
        engine: f.engine,
        build: f.build,
        platform: f.platform.map(|p| (p.name, p.version)),
        tokens: f
            .tokens
            .into_iter()
            .map(|(k, mut v)| {
                v.sort();
                (k, v)
            })
            .collect(),
        verbs,
        ports: f.ports.into_iter().collect(),
    })
}

/// Whether what an engine reported at start holds every token the pool was
/// resolved under (docs/102 §6.4): its build, platform, tokens, verbs and
/// ports. `Err` names each one missing.
///
/// The verbs a deployment's changes name are not on the pool:
/// [`start::confirm_in`] holds them too ([`start::confirm_verbs`] with
/// [`start::verbs_named`]).
pub fn confirm(pool: &PoolNode, describe: &Describe) -> Result<(), Vec<Refusal>> {
    start::confirm(pool, describe)
}

/// One call of the closed set of call shapes (`spec/kernel.yaml`
/// `kernels.call-shapes`), or [`CallShape::Unsupported`]: no shape, so the
/// change falls back to a unit replacement.
#[derive(Debug, Clone, PartialEq)]
pub enum CallShape {
    Http {
        method: String,
        path: String,
        body: Vec<FieldSet>,
    },
    HttpThenPoll {
        method: String,
        path: String,
        body: Vec<FieldSet>,
        status_pointer: String,
        until_value: String,
    },
    FileReplaceThenReload {
        file: String,
        reload_path: String,
    },
    Signal(String),
    Restart,
    Unsupported,
}

impl CallShape {
    /// The call-shape kernel's words, in `spec/kernel.yaml`'s order
    /// (`Unsupported` is the absence of one and is not a word).
    pub const WORDS: &'static [&'static str] = &["http", "http-then-poll", "file-replace-then-reload", "signal", "restart"];

    pub fn word(&self) -> &'static str {
        match self {
            CallShape::Http { .. } => "http",
            CallShape::HttpThenPoll { .. } => "http-then-poll",
            CallShape::FileReplaceThenReload { .. } => "file-replace-then-reload",
            CallShape::Signal(_) => "signal",
            CallShape::Restart => "restart",
            CallShape::Unsupported => "unsupported",
        }
    }
}

/// One verb of one pool, realised: the call, and what holds around it.
#[derive(Debug, Clone, PartialEq)]
pub struct VerbCall {
    pub verb: String,
    pub shape: CallShape,
    /// Sorted.
    pub needs_first: Vec<String>,
    /// `abort-safe`, `completes` or `poison-unit`.
    pub if_pre_empted: String,
    /// `resume`, `hold` or `nothing`.
    pub on_lease_expiry: String,
    /// `unknown` reads as `false`.
    pub reversible: bool,
}

/// The call that makes `verb` on `pool` of `rd`, from the pool's engine
/// record (and the plugins installed under its key). A verb whose record
/// gives no call is [`CallShape::Unsupported`], and the caller falls back to
/// a unit replacement (class U). `Err` when the pool or its engine does not
/// list the verb.
// The signature the plan fixed (§3.5): a refusal is the render crate's
// data, not boxed, so every slice handles it the same way.
#[allow(clippy::result_large_err)]
pub fn realise(rd: &ResolvedDeployment, pool: &str, verb: &str, cat: &Catalogue) -> Result<VerbCall, Refusal> {
    call::realise(rd, pool, verb, cat)
}

/// The index of the next rung of `rd`'s `if-it-will-not-start:` to try,
/// after `tried` rungs, when `failed` (a start check, or
/// `boot-failed:<name>`) failed; `None` when no rung is left that names it.
/// After the rungs naming `failed`, the stock rung is tried whatever failed.
pub fn next_rung(rd: &ResolvedDeployment, failed: &str, tried: usize) -> Option<usize> {
    rungs::next_rung(rd, failed, tried)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: dropping `deny_unknown_fields` fails the unknown
    /// key; not sorting the verbs fails the order.
    #[test]
    fn a_describe_output_reads_strictly() {
        let d = read_describe(
            r#"{"describe-version": 1, "engine": "e", "build": "1", "platform": {"name": "p", "version": "2"}, "tokens": {"payloads": ["kv"]}, "verbs": ["replace", "drain"], "ports": {"api": 8000}}"#,
            "d.json",
        )
        .unwrap_or_else(|d| panic!("{d:?}"));
        assert_eq!(d.verbs, ["drain", "replace"]);
        assert_eq!(d.ports, vec![("api".to_string(), 8000)]);
        assert_eq!(d.platform, Some(("p".to_string(), "2".to_string())));
        let bad = read_describe(r#"{"describe-version": 1, "engine": "e", "build": "1", "flags": []}"#, "d.json").unwrap_err();
        assert_eq!(bad[0].rule, DESCRIBE_DOES_NOT_READ);
        assert!(read_describe("describe-version: 2\nengine: e\nbuild: '1'\n", "d.yaml").is_err());
    }

    #[test]
    fn the_verb_kernel_has_each_verb_once() {
        let mut v = VERBS.to_vec();
        v.sort_unstable();
        v.dedup();
        assert_eq!(v.len(), VERBS.len());
        assert_eq!(CallShape::Restart.word(), "restart");
        assert!(CallShape::WORDS.iter().all(|w| *w != "unsupported"));
    }
}

// ---- S3 submodules ----
pub mod call;
pub mod rungs;
pub mod start;
pub use call::{LeaseOutcome, Outcome, after_pre_emption, on_lease_expiry};
