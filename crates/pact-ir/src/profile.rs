//! **The profile** (docs/102 §7.1 rows L5–L6; D10; plan §3.4, §4.7): what a
//! profiler observed of a deployment's pools — the model's compute shape
//! (L5), the graphs an engine captured, the batch sizes it saw and its
//! kernels (L6). L5 and L6 are observed, never authored: no schema field
//! describes a kernel or a graph, and a kernel's name is opaque (never
//! branched on).
//!
//! Owner: the foundation wrote this file complete (types, the strict reader,
//! [`Profile::to_json`]); slice S7 owns it afterwards and added
//! [`Profile::file`] (what an observed node's provenance names) and
//! [`PoolProfile::largest_size`]. The IR's L5 and L6 nodes are built from it
//! by `build::compute`.
//!
//! # The file format (`--profile`)
//!
//! JSON or YAML, decoded strictly: every key is kebab-case, a key this
//! format does not know is refused, and so is a missing one it needs. A file
//! that does not read is one diagnostic, [`DOES_NOT_READ`], naming what is
//! wrong.
//!
//! ```yaml
//! profile-version: 1                 # required; this build reads 1
//! deployment: chat-a                 # required
//! taken-at: 1200                     # a tick
//! source: {harness: profiler-a, sample-size: 12000}    # required: what observed it
//! pools:
//!   writers:
//!     engine: token-engine-a         # required; held to the pool's engine
//!     build: "2.1.0"
//!     keyed-to: {compile.graphs: full, compile.capture-sizes: "1,2,4,8"}   # the settings as running, neutral names
//!     model: {layers: 32, blocks: {attention: 32, ffn: 32}, experts: {routed: 64, active: 8}}   # L5
//!     graphs: {captured: yes, mode: full, sizes: [1, 2, 4, 8]}                                   # L6
//!     batch-sizes: {samples: 12000, p50: 6, p95: 14, p99: 22, seen: [1, 2, 4, 6, 8, 12, 16, 24]} # L6
//!     kernels: [{name: k-a, share: 0.42}]                                                        # L6
//! ```
//!
//! Every list is sorted on read (graph sizes and seen batch sizes ascending,
//! once each; kernels by name), so the same profile reads the same however
//! it was written. A kernel's `share` is between 0 and 1.

use std::collections::BTreeMap;

use pact_control::Tick;
use pact_diag::{Diagnostic, Span};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

/// The version of this file format this build reads and writes.
pub const PROFILE_VERSION: u32 = 1;

/// The rule a profile that does not read is refused under.
pub const DOES_NOT_READ: &str = "cli/a-profile-that-does-not-read";

/// What observed the profile.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileSource {
    pub harness: String,
    pub sample_size: u64,
}

/// The routed experts of a model, as observed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Experts {
    pub routed: u64,
    pub active: u64,
}

/// L5: the model's compute shape, as an engine ran it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelShape {
    pub layers: Option<u64>,
    /// Block kind (`attention`, `ffn`, …) → how many.
    pub blocks: BTreeMap<String, u64>,
    pub experts: Option<Experts>,
}

/// L6: the graphs an engine captured.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Graphs {
    pub captured: bool,
    pub mode: Option<String>,
    /// Ascending, once each.
    pub sizes: Vec<u64>,
}

/// L6: the batch sizes an engine ran at.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BatchSizes {
    pub samples: u64,
    pub p50: Option<f64>,
    pub p95: Option<f64>,
    pub p99: Option<f64>,
    /// Ascending, once each.
    pub seen: Vec<u64>,
}

/// L6: one kernel and its share of the time. The name is opaque.
#[derive(Debug, Clone, PartialEq)]
pub struct KernelShare {
    pub name: String,
    pub share: f64,
}

/// What was observed of one pool.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PoolProfile {
    pub engine: String,
    pub build: Option<String>,
    /// The settings as running, by neutral name → value as written.
    pub keyed_to: BTreeMap<String, String>,
    pub model: Option<ModelShape>,
    pub graphs: Option<Graphs>,
    pub batch_sizes: Option<BatchSizes>,
    /// Sorted by name.
    pub kernels: Vec<KernelShare>,
}

impl PoolProfile {
    /// The largest batch size a graph was captured for, when graphs were
    /// captured at named sizes.
    pub fn largest_size(&self) -> Option<u64> {
        self.graphs.as_ref().and_then(|g| g.sizes.last().copied())
    }
}

/// One profile of one deployment.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Profile {
    /// The file it was read from, as given to [`read`]: what a refusal of it
    /// points at. Never in an IR node (that names [`Profile::name`]), and not
    /// written by [`Profile::to_json`] (added by slice S7).
    pub file: String,
    pub deployment: String,
    pub taken_at: Option<Tick>,
    pub source: ProfileSource,
    /// Pool name → what was observed of it.
    pub pools: BTreeMap<String, PoolProfile>,
}

impl Profile {
    /// What an observed node's provenance names it by: `profile:` and the
    /// `sha256:` of what it says ([`Profile::to_json`]) — never the file it
    /// was read from, so the same profile read from two folders builds the
    /// same IR.
    pub fn name(&self) -> String {
        format!("profile:{}", pact_loader::serving::resolved::json::digest_of(&self.to_json()))
    }

    /// The file this build writes, keys in the order above, read back equal
    /// by [`read`].
    pub fn to_json(&self) -> Value {
        let pools: serde_json::Map<String, Value> = self
            .pools
            .iter()
            .map(|(name, p)| {
                let mut o = serde_json::Map::new();
                o.insert("engine".into(), json!(p.engine));
                if let Some(b) = &p.build {
                    o.insert("build".into(), json!(b));
                }
                o.insert("keyed-to".into(), json!(p.keyed_to));
                if let Some(m) = &p.model {
                    let mut mo = serde_json::Map::new();
                    if let Some(l) = m.layers {
                        mo.insert("layers".into(), json!(l));
                    }
                    mo.insert("blocks".into(), json!(m.blocks));
                    if let Some(e) = m.experts {
                        mo.insert("experts".into(), json!({"routed": e.routed, "active": e.active}));
                    }
                    o.insert("model".into(), Value::Object(mo));
                }
                if let Some(g) = &p.graphs {
                    o.insert("graphs".into(), json!({"captured": g.captured, "mode": g.mode, "sizes": g.sizes}));
                }
                if let Some(b) = &p.batch_sizes {
                    o.insert(
                        "batch-sizes".into(),
                        json!({"samples": b.samples, "p50": b.p50, "p95": b.p95, "p99": b.p99, "seen": b.seen}),
                    );
                }
                o.insert("kernels".into(), Value::Array(p.kernels.iter().map(|k| json!({"name": k.name, "share": k.share})).collect()));
                (name.clone(), Value::Object(o))
            })
            .collect();
        json!({
            "profile-version": PROFILE_VERSION,
            "deployment": self.deployment,
            "taken-at": self.taken_at,
            "source": {"harness": self.source.harness, "sample-size": self.source.sample_size},
            "pools": pools,
        })
    }
}

// ---------------------------------------------------------------------------
// The file, as decoded.

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct File {
    profile_version: u32,
    deployment: String,
    #[serde(default)]
    taken_at: Option<Tick>,
    source: SourceFile,
    #[serde(default)]
    pools: BTreeMap<String, PoolFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct SourceFile {
    harness: String,
    sample_size: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct PoolFile {
    engine: String,
    #[serde(default, deserialize_with = "opt_scalar")]
    build: Option<String>,
    #[serde(default, deserialize_with = "scalar_map")]
    keyed_to: BTreeMap<String, String>,
    #[serde(default)]
    model: Option<ModelFile>,
    #[serde(default)]
    graphs: Option<GraphsFile>,
    #[serde(default)]
    batch_sizes: Option<BatchFile>,
    #[serde(default)]
    kernels: Vec<KernelFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct ModelFile {
    #[serde(default)]
    layers: Option<u64>,
    #[serde(default)]
    blocks: BTreeMap<String, u64>,
    #[serde(default)]
    experts: Option<ExpertsFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct ExpertsFile {
    routed: u64,
    active: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct GraphsFile {
    #[serde(deserialize_with = "pact_control::observed::yes_no")]
    captured: bool,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    sizes: Vec<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct BatchFile {
    samples: u64,
    #[serde(default)]
    p50: Option<f64>,
    #[serde(default)]
    p95: Option<f64>,
    #[serde(default)]
    p99: Option<f64>,
    #[serde(default)]
    seen: Vec<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct KernelFile {
    name: String,
    share: f64,
}

/// A scalar written as text, a number or a yes/no, as text.
fn scalar_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(if *b { "yes" } else { "no" }.to_string()),
        _ => None,
    }
}

fn opt_scalar<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    match Option::<Value>::deserialize(d)? {
        None | Some(Value::Null) => Ok(None),
        Some(v) => scalar_text(&v).map(Some).ok_or_else(|| serde::de::Error::custom("expected one value, not a list or a map")),
    }
}

fn scalar_map<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<String, String>, D::Error> {
    let m = BTreeMap::<String, Value>::deserialize(d)?;
    m.into_iter()
        .map(|(k, v)| {
            scalar_text(&v)
                .map(|t| (k.clone(), t))
                .ok_or_else(|| serde::de::Error::custom(format!("`{k}` is not one value")))
        })
        .collect()
}

fn refused(file: &str, what: String) -> Vec<Diagnostic> {
    vec![Diagnostic::error(
        DOES_NOT_READ,
        Span::whole_file(file),
        what,
        "Write it in the profile format `pact_ir::profile` describes: kebab-case keys, `profile-version: 1`, \
         `deployment:`, `source:` with `harness` and `sample-size`, and under `pools:` each pool's `engine` and \
         what was observed of it, and nothing it does not know."
            .to_string(),
    )]
}

fn sorted_once(mut v: Vec<u64>) -> Vec<u64> {
    v.sort_unstable();
    v.dedup();
    v
}

/// Read a profile from `text`, the contents of `file` (JSON or YAML),
/// strictly.
pub fn read(text: &str, file: &str) -> Result<Profile, Vec<Diagnostic>> {
    // A file that is not JSON or YAML does not read either: one diagnostic,
    // under this format's rule, saying what the parser found.
    let value = pact_control::observed::as_json(text, file).map_err(|ds| {
        let why = ds.first().map(|d| d.message.trim_end_matches('.').to_string()).unwrap_or_default();
        refused(file, format!("The profile in '{file}' is not JSON or YAML: {why}."))
    })?;
    let f: File = serde_json::from_value(value).map_err(|e| refused(file, format!("The profile in '{file}' does not read: {e}.")))?;
    if f.profile_version != PROFILE_VERSION {
        return Err(refused(
            file,
            format!(
                "The profile in '{file}' is written in profile-version {}, and this `pact` reads profile-version {PROFILE_VERSION}.",
                f.profile_version
            ),
        ));
    }
    let mut pools = BTreeMap::new();
    for (name, p) in f.pools {
        let mut kernels = Vec::new();
        for k in p.kernels {
            if !(0.0..=1.0).contains(&k.share) {
                return Err(refused(
                    file,
                    format!("The profile in '{file}' gives pool '{name}' a kernel '{}' with a share of {}, which is not between 0 and 1.", k.name, k.share),
                ));
            }
            kernels.push(KernelShare { name: k.name.trim().to_string(), share: k.share });
        }
        kernels.sort_by(|a, b| a.name.cmp(&b.name));
        pools.insert(
            name,
            PoolProfile {
                engine: p.engine.trim().to_string(),
                build: p.build,
                keyed_to: p.keyed_to,
                model: p.model.map(|m| ModelShape {
                    layers: m.layers,
                    blocks: m.blocks,
                    experts: m.experts.map(|e| Experts { routed: e.routed, active: e.active }),
                }),
                graphs: p.graphs.map(|g| Graphs { captured: g.captured, mode: g.mode, sizes: sorted_once(g.sizes) }),
                batch_sizes: p.batch_sizes.map(|b| BatchSizes { samples: b.samples, p50: b.p50, p95: b.p95, p99: b.p99, seen: sorted_once(b.seen) }),
                kernels,
            },
        );
    }
    Ok(Profile {
        file: file.to_string(),
        deployment: f.deployment.trim().to_string(),
        taken_at: f.taken_at,
        source: ProfileSource { harness: f.source.harness.trim().to_string(), sample_size: f.source.sample_size },
        pools,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const YAML: &str = "profile-version: 1\ndeployment: chat-a\ntaken-at: 1200\nsource: {harness: profiler-a, sample-size: 12000}\npools:\n  writers:\n    engine: token-engine-a\n    build: \"2.1.0\"\n    keyed-to: {compile.graphs: full, compile.capture-sizes: \"1,2,4,8\"}\n    model: {layers: 32, blocks: {attention: 32, ffn: 32}, experts: {routed: 64, active: 8}}\n    graphs: {captured: yes, mode: full, sizes: [8, 1, 2, 4, 2]}\n    batch-sizes: {samples: 12000, p50: 6, p95: 14, p99: 22, seen: [24, 1, 2, 4, 6, 8, 12, 16]}\n    kernels: [{name: k-b, share: 0.1}, {name: k-a, share: 0.42}]\n";

    /// Mutation, measured: dropping `deny_unknown_fields` from `PoolFile`,
    /// not sorting the graph sizes, or accepting a kernel share above 1 each
    /// fails this test.
    #[test]
    fn a_profile_reads_strictly_and_sorted() {
        let p = read(YAML, "p.yaml").unwrap_or_else(|d| panic!("{d:?}"));
        let w = &p.pools["writers"];
        assert_eq!(w.graphs.as_ref().map(|g| g.sizes.clone()), Some(vec![1, 2, 4, 8]));
        assert_eq!(w.graphs.as_ref().map(|g| g.captured), Some(true));
        assert_eq!(w.batch_sizes.as_ref().map(|b| b.seen.first().copied()), Some(Some(1)));
        assert_eq!(w.kernels.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(), vec!["k-a", "k-b"]);
        assert_eq!(w.keyed_to.get("compile.capture-sizes").map(String::as_str), Some("1,2,4,8"));
        assert_eq!(w.model.as_ref().and_then(|m| m.experts), Some(Experts { routed: 64, active: 8 }));
        assert_eq!(p.file, "p.yaml");
        let back = read(&p.to_json().to_string(), "p.yaml").unwrap_or_else(|d| panic!("{d:?}"));
        assert_eq!(back, p, "what it writes reads back equal");
        let unknown = read(&YAML.replace("engine: token-engine-a", "engine: token-engine-a\n    vendor: x"), "p.yaml").unwrap_err();
        assert_eq!(unknown[0].rule, DOES_NOT_READ);
        assert!(read(&YAML.replace("share: 0.1", "share: 1.5"), "p.yaml").is_err());
        assert!(read(&YAML.replace("profile-version: 1", "profile-version: 2"), "p.yaml").is_err());
        assert!(read(&YAML.replace("source: {harness: profiler-a, sample-size: 12000}\n", ""), "p.yaml").is_err());
        let garbled = read("{ this is not: [a profile", "p.yaml").unwrap_err();
        assert_eq!((garbled.len(), garbled[0].rule), (1, DOES_NOT_READ), "a file that is not YAML is one refusal under this rule");
    }
}
