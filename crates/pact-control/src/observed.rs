//! **Observed state** (docs/102 §8.1, §8.6, §8.7): what a control plane read
//! back from the targets a deployment runs on, at one logical time. The diff
//! is taken against this, never against the previous revision's spec.
//!
//! Owner: the foundation wrote this file complete (types, the strict reader,
//! [`to_json`]); slice S6 owns it afterwards.
//!
//! # The file format (`--observed`)
//!
//! JSON or YAML, decoded strictly: every key is kebab-case, a key this
//! format does not know is refused, and so is a missing one it needs. A file
//! that does not read is one diagnostic,
//! `cli/an-observed-state-that-does-not-read`, naming what is wrong.
//!
//! ```yaml
//! observed-version: 1                 # required; this build reads 1
//! deployment: chat-b-pd               # required
//! taken-at: 1200                      # required; a tick: seconds since an origin the file chose
//! generation-seen: 4                  # the fence generation the reads were taken under
//! fence: {generation: 4, holder: reconciler-a, lease-until: 1260}
//! control-plane: {schema: pact.dev/v1, walker-ir: "2", reconciler: "1"}
//! time-sync: yes
//! units:                              # one per unit, as each target reports it
//!   - {unit: "chat-b-pd#pool/readers/unit", pool: readers, revision: 3f2a9c1b7d4e,
//!      generation: 4, role: leader, mode: native, drained: no, replicas: 2, ready: 2, restarts: 0,
//!      started-at: 1000, rotations: 0}         # started-at: when the substrate started its allocation
//! co-writers: {autoscaler: disabled}  # enabled | disabled
//! splits: {3f2a9c1b7d4e: 1.0}         # revision label -> the share of traffic it is sent, 0 to 1
//! gateway-replicas: {gw-0: 7, gw-1: 6}   # replica -> the configuration generation it acknowledges (null: unknown)
//! fields:                             # field values a target holds, for drift
//!   - {path: replicas.pools.readers.count, value: 3, written-by: autoscaler}
//! running:                            # the revisions units run, as `pact compile` printed them
//!   - {spec: "sha256:…", lock: "sha256:…", short: 3f2a9c1b7d4e, compiled: {…}}
//!   - {spec: "sha256:…", lock: "sha256:…", short: 9b1e0c2d4f6a, file: revisions/9b1e0c2d4f6a.json,
//!      inputs: {"engines/token-engine-b": "sha256:…"}}   # optional: its lock's inputs
//! capacity: {accelerator-80g: {free: 4, total: 16}}
//! leases: [{unit: "chat-b-pd#pool/readers/unit", holder: reconciler-a, until: 1260}]
//! metrics:
//!   - {name: first-reply-within, statistic: percentile, at: p95, over: 5m, value: 0.8, samples: 1200,
//!      revision: 3f2a9c1b7d4e}        # the revision it was measured on; none: the whole deployment
//!   - {name: queue-depth, statistic: mean, over: 1m, value: null, samples: 0}   # null: unknown
//!   - {name: sessions, statistic: count, value: 40}   # optional: the sessions open at taken-at
//! in-flight: {revision: 3f2a9c1b7d4e, plan: "sha256:…", done: [o1, o2], current: o3,
//!             step: 1, started-at: 900, priority: rollout,
//!             builds: [o2]}               # the ops of its stored plan that build units
//! sessions: [{revision: 9b1e0c2d4f6a, pinned: 12, p95-remaining: 4m}]
//! ```
//!
//! A `running` entry carries the revision's compiled form inline
//! (`compiled:`) or names a file of it (`file:`, relative to the observed
//! file), which the command line reads and puts in `compiled`; the reader
//! here never opens a file. A `running` entry may also carry its lock's
//! `inputs:` (as `lock.yaml` writes them), read into [`Observed::locks`]: the
//! diff compares the platform's among them with the target lock's to find a
//! P-class change; without them it cannot, and says nothing of P. Every list
//! is sorted on read (units by id and
//! role, running by `short`, leases by unit and holder, metrics by name,
//! statistic, quantile, window and revision, sessions by revision), so the same state
//! reads the same however it was written.
//!
//! # What is refused as no state a target could be in
//!
//! A count below zero or above [`MOST_UNITS`] units; a generation, a total or
//! a free count above 2^53 (where a JSON number stops being exact); more
//! devices free than there are; a share outside 0 to 1; and a split of a
//! revision that neither `running` nor any unit names.
//!
//! `unit:` is the unit's id, or the label a target carries it as (the first
//! twelve hex digits of the id's hash): [`crate::settle`] puts the id back.
//!
//! # From `pact observe` to `pact plan-change`
//!
//! `pact observe --json` prints this file with what one target holds:
//! `observed-version`, `deployment`, `units`, `co-writers`, `splits`,
//! `gateway-replicas` and `fields`. The caller adds what no target's objects
//! say: `taken-at`, `running` (each revision's `pact compile` output) and
//! `capacity`; and `generation-seen` and `control-plane` where it has them.
//!
//! # The `sessions` metric
//!
//! Optional. A sample named `sessions` is the number of sessions the
//! deployment holds open at `taken-at` — every caller's conversation in
//! flight, whether or not it is pinned to a revision (`sessions:` above
//! counts only the pinned ones). It is read strictly: its statistic is
//! `count` and it names no quantile, or the file does not read. With a
//! `revision:` it counts that revision's sessions, and the deployment's are
//! the sum over revisions; a sample with no `revision:` is the whole
//! deployment's and is read alone ([`sessions`]). A `value: null` is not
//! known. The planner sizes `capacity-at-least` by it
//! (`pact_control::change::capacity`); unwritten, by the floors alone.

use std::collections::BTreeMap;

use pact_diag::{Diagnostic, Span};
use pact_loader::serving::resolved::{CoWriterState, ObservedField, ObservedSlice, ObservedUnit};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json};

use crate::Tick;

/// The version of this file format this build reads and writes.
pub const OBSERVED_VERSION: u32 = 1;

/// The most units one row, or the whole file, may say there are: past it a
/// count is a mistake, and planning from it would take a working day.
pub const MOST_UNITS: i64 = 10_000;

/// The largest whole number every JSON reader holds exactly.
const MOST_EXACT: u64 = 1 << 53;

/// The rule an observed state that does not read is refused under.
pub const DOES_NOT_READ: &str = "cli/an-observed-state-that-does-not-read";

/// The metric that counts the sessions a deployment holds open (see the
/// format's "The `sessions` metric").
pub const SESSIONS: &str = "sessions";

/// The sessions the deployment holds open at `taken-at`, from the
/// `sessions` metric: the sample with no revision when there is one, else
/// the sum of every revision's; `None` when there is none or a value read is
/// not known.
pub fn sessions(o: &Observed) -> Option<f64> {
    let samples: Vec<&MetricSample> = o.metrics.iter().filter(|m| m.name == SESSIONS && m.statistic == "count").collect();
    if let Some(whole) = samples.iter().find(|m| m.revision.is_none()) {
        return whole.value;
    }
    if samples.is_empty() {
        return None;
    }
    let mut by: BTreeMap<&str, f64> = BTreeMap::new();
    for m in samples {
        let v = m.value?;
        let revision = m.revision.as_deref().unwrap_or_default();
        let e = by.entry(revision).or_insert(0.0);
        *e = e.max(v);
    }
    Some(by.values().sum())
}

/// What a control plane read back, at one logical time.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Observed {
    pub deployment: String,
    /// A logical tick; no clock is read.
    pub taken_at: Tick,
    /// The fence generation the reads were taken under.
    pub generation_seen: Option<u64>,
    pub fence: Option<Fence>,
    /// The versions of the running pieces: `schema`, `walker-ir`,
    /// `reconciler`.
    pub control_plane: BTreeMap<String, String>,
    pub time_sync: Option<bool>,
    /// Units, co-writers, splits, gateway replicas and field values.
    pub slice: ObservedSlice,
    /// The revisions units run: their stored compile output.
    pub running: Vec<StoredRevision>,
    /// Device class → free and total devices.
    pub capacity: BTreeMap<String, Capacity>,
    pub leases: Vec<Lease>,
    pub metrics: Vec<MetricSample>,
    pub in_flight: Option<InFlight>,
    pub sessions: Vec<PinnedSessions>,
    /// Each running revision's lock inputs (key → `sha256:`), by its
    /// `short`, when the observer wrote them (`running[].inputs`).
    pub locks: BTreeMap<String, BTreeMap<String, String>>,
}

/// The fence object a writer holds (docs/102 §8.7 rule 9).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fence {
    pub generation: u64,
    pub holder: String,
    pub lease_until: Tick,
}

/// Free and total devices of one class.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Capacity {
    pub free: u64,
    pub total: u64,
}

/// One unit's lease.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lease {
    pub unit: String,
    pub holder: String,
    pub until: Tick,
}

/// One measured value, or one that is not known (`value: None`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MetricSample {
    pub name: String,
    /// A member of the `statistics` kernel: `share`, `mean`, `percentile`,
    /// `rate`, `count`.
    pub statistic: String,
    /// The quantile, for a percentile.
    pub at: Option<String>,
    /// The window it was read over, as written (`5m`).
    pub over: Option<String>,
    pub value: Option<f64>,
    pub samples: u64,
    /// The revision (its short) the value was measured on: the requests it
    /// counts were answered by units of that revision. `None` when the
    /// observer did not say, or measured the whole deployment: a hold of a
    /// change reads only values of the revision it shifts to, and a value
    /// that names none never passes one.
    pub revision: Option<String>,
}

/// A plan under way.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InFlight {
    /// The revision it moves to (its short).
    pub revision: String,
    /// `sha256:` of the plan.
    pub plan_digest: String,
    /// The ops done, by id.
    pub done: Vec<String>,
    pub current: Option<String>,
    /// The step of a ramp the current op is at.
    pub step: Option<u64>,
    pub started_at: Tick,
    /// A member of the priority order of `spec/serving-change.yaml`
    /// `fencing.priority`.
    pub priority: String,
    /// The ids of its ops that build units (`build-pool`, `rebuild`), as
    /// its stored plan says; `None` when the observer did not say. A plan
    /// that has done ops and does not say which built is not planned over:
    /// a build not yet seen could not be told from none.
    pub builds: Option<Vec<String>>,
}

/// Sessions still pinned to a revision.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PinnedSessions {
    pub revision: String,
    pub pinned: u64,
    /// The p95 of what is left of them, as written (`4m`).
    pub p95_remaining: Option<String>,
}

/// One revision a unit runs, as `pact compile` printed it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StoredRevision {
    /// `sha256:` of the deployment.
    pub spec: String,
    /// The lock's digest, when it was locked.
    pub lock: Option<String>,
    /// The revision label (the lock digest's first twelve hex digits).
    pub short: String,
    /// `pact compile`'s JSON of that revision; `null` until the command line
    /// has read `file`.
    pub compiled: Value,
    /// The file `compiled` is in, relative to the observed file, when it was
    /// not written inline.
    pub file: Option<String>,
}

impl StoredRevision {
    /// Every field of the fields table, path → value.
    pub fn fields(&self) -> BTreeMap<String, Value> {
        self.compiled
            .get("fields")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|f| Some((f.get("path")?.as_str()?.to_string(), f.get("value").cloned().unwrap_or(Value::Null))))
            .collect()
    }

    /// Each work's derived answer class, work → class.
    pub fn works_answers(&self) -> BTreeMap<String, String> {
        self.compiled
            .get("works")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|w| Some((w.get("name")?.as_str()?.to_string(), w.get("answers")?.as_str()?.to_string())))
            .collect()
    }

    /// The pools, as printed.
    pub fn pools(&self) -> Vec<Value> {
        self.compiled.get("pools").and_then(Value::as_array).cloned().unwrap_or_default()
    }

    /// The derived edges, as printed.
    pub fn edges(&self) -> Vec<Value> {
        self.compiled.get("edges").and_then(Value::as_array).cloned().unwrap_or_default()
    }
}

// ---------------------------------------------------------------------------
// The file, as decoded.

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct File {
    observed_version: u32,
    deployment: String,
    taken_at: Tick,
    #[serde(default)]
    generation_seen: Option<u64>,
    #[serde(default)]
    fence: Option<FenceFile>,
    #[serde(default)]
    control_plane: BTreeMap<String, String>,
    #[serde(default, deserialize_with = "opt_yes_no")]
    time_sync: Option<bool>,
    #[serde(default)]
    units: Vec<UnitFile>,
    #[serde(default)]
    co_writers: BTreeMap<String, String>,
    #[serde(default)]
    splits: BTreeMap<String, f64>,
    #[serde(default)]
    gateway_replicas: BTreeMap<String, Option<u64>>,
    #[serde(default)]
    fields: Vec<FieldFile>,
    #[serde(default)]
    running: Vec<RunningFile>,
    #[serde(default)]
    capacity: BTreeMap<String, CapacityFile>,
    #[serde(default)]
    leases: Vec<LeaseFile>,
    #[serde(default)]
    metrics: Vec<MetricFile>,
    #[serde(default)]
    in_flight: Option<InFlightFile>,
    #[serde(default)]
    sessions: Vec<SessionsFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct FenceFile {
    generation: u64,
    holder: String,
    lease_until: Tick,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct UnitFile {
    unit: String,
    #[serde(default)]
    pool: Option<String>,
    #[serde(default)]
    revision: Option<String>,
    #[serde(default)]
    generation: Option<u64>,
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default, deserialize_with = "yes_no")]
    drained: bool,
    #[serde(default)]
    replicas: Option<i64>,
    #[serde(default)]
    ready: Option<i64>,
    #[serde(default)]
    restarts: Option<i64>,
    #[serde(default)]
    started_at: Option<Tick>,
    #[serde(default)]
    rotations: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct FieldFile {
    path: String,
    value: Value,
    #[serde(default)]
    written_by: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RunningFile {
    spec: String,
    #[serde(default)]
    lock: Option<String>,
    short: String,
    #[serde(default)]
    compiled: Option<Value>,
    #[serde(default)]
    file: Option<String>,
    #[serde(default)]
    inputs: Option<BTreeMap<String, String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct CapacityFile {
    free: u64,
    total: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct LeaseFile {
    unit: String,
    holder: String,
    until: Tick,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct MetricFile {
    name: String,
    statistic: String,
    #[serde(default)]
    at: Option<String>,
    #[serde(default)]
    over: Option<String>,
    value: Option<f64>,
    #[serde(default)]
    samples: u64,
    #[serde(default)]
    revision: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct InFlightFile {
    revision: String,
    plan: String,
    #[serde(default)]
    done: Vec<String>,
    #[serde(default)]
    current: Option<String>,
    #[serde(default)]
    step: Option<u64>,
    started_at: Tick,
    priority: String,
    #[serde(default)]
    builds: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct SessionsFile {
    revision: String,
    pinned: u64,
    #[serde(default)]
    p95_remaining: Option<String>,
}

/// A yes-or-no as JSON writes it (`true`) or as PACT's YAML keeps it
/// (`yes`): PACT's reader leaves `yes` a word, and the schema reads it as a
/// yes-or-no only where one is wanted, as here.
pub fn yes_no<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either {
        Bool(bool),
        Word(String),
    }
    match Either::deserialize(d)? {
        Either::Bool(b) => Ok(b),
        Either::Word(w) => match w.trim() {
            "yes" | "true" => Ok(true),
            "no" | "false" => Ok(false),
            other => Err(serde::de::Error::custom(format!("'{other}' is neither yes nor no"))),
        },
    }
}

/// [`yes_no`], for a field that may be `null` or left out.
pub fn opt_yes_no<'de, D: Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
    #[derive(Deserialize)]
    struct Wrapped(#[serde(deserialize_with = "yes_no")] bool);
    Ok(Option::<Wrapped>::deserialize(d)?.map(|Wrapped(b)| b))
}

/// A JSON or YAML text as JSON: JSON when it reads as JSON, else YAML read by
/// PACT's own reader. `Err` carries what the YAML reader said.
pub fn as_json(text: &str, file: &str) -> Result<Value, Vec<Diagnostic>> {
    if let Ok(v) = serde_json::from_str::<Value>(text) {
        return Ok(v);
    }
    match pact_doc::parse_yaml(text, camino::Utf8Path::new(file)) {
        Ok(node) => Ok(node.to_json()),
        Err(d) => Err(vec![*d]),
    }
}

fn refused(rule: &'static str, file: &str, what: String, fix: &str) -> Vec<Diagnostic> {
    vec![Diagnostic::error(rule, Span::whole_file(file), what, fix.to_string())]
}

/// What `f` says that no target could: the first of the module's "What is
/// refused" list, in words that follow "The observed state".
fn impossible(f: &File) -> Option<String> {
    let mut units = 0i64;
    for u in &f.units {
        for (key, n) in [("replicas", u.replicas), ("ready", u.ready), ("restarts", u.restarts)] {
            if n.is_some_and(|n| n < 0) {
                return Some(format!("says unit '{}' has `{key}: {}`, a count below zero", u.unit, n.unwrap_or(0)));
            }
        }
        units = units.saturating_add(u.replicas.unwrap_or(1).max(u.ready.unwrap_or(0)));
        if units > MOST_UNITS {
            return Some(format!("reports more than {MOST_UNITS} units, at '{}'", u.unit));
        }
    }
    let generations = f
        .generation_seen
        .iter()
        .map(|g| ("`generation-seen`".to_string(), *g))
        .chain(f.fence.iter().map(|x| ("`fence.generation`".to_string(), x.generation)))
        .chain(f.units.iter().filter_map(|u| Some((format!("the `generation` of unit '{}'", u.unit), u.generation?))));
    let counts = f.capacity.iter().map(|(class, c)| (format!("the `total` of '{class}'"), c.total));
    for (what, n) in generations.chain(counts) {
        if n > MOST_EXACT {
            return Some(format!("gives {what} as {n}, above 2^53"));
        }
    }
    if let Some((class, c)) = f.capacity.iter().find(|(_, c)| c.free > c.total) {
        return Some(format!("says {} of the {} '{class}' devices are free", c.free, c.total));
    }
    for (split, share) in &f.splits {
        if !(0.0..=1.0).contains(share) {
            return Some(format!("sends '{split}' a share of {share}, which is not between 0 and 1"));
        }
        if !f.running.iter().any(|r| &r.short == split) && !f.units.iter().any(|u| u.revision.as_ref() == Some(split)) {
            return Some(format!("splits traffic to '{split}', which is the label of no revision under `running:` and of no unit"));
        }
    }
    None
}

/// Read an observed state from `text`, the contents of `file` (JSON or
/// YAML), strictly. `running` entries that name a `file` are left with
/// `compiled: null` for the caller to fill.
pub fn read(text: &str, file: &str) -> Result<Observed, Vec<Diagnostic>> {
    let fix = "Write what `pact observe --json` prints, and add `taken-at:`, `running:` and `capacity:` \
               (the reference page for `pact plan-change` shows a whole file): kebab-case keys, `observed-version: 1`, \
               and nothing the format does not know.";
    let value = as_json(text, file)?;
    let f: File = serde_json::from_value(value)
        .map_err(|e| refused(DOES_NOT_READ, file, format!("The observed state in '{file}' does not read: {e}."), fix))?;
    if f.observed_version != OBSERVED_VERSION {
        return Err(refused(
            DOES_NOT_READ,
            file,
            format!(
                "The observed state in '{file}' is written in observed-version {}, and this `pact` reads observed-version {OBSERVED_VERSION}.",
                f.observed_version
            ),
            fix,
        ));
    }
    if let Some(what) = impossible(&f) {
        return Err(refused(DOES_NOT_READ, file, format!("The observed state in '{file}' {what}."), "Write what the target reports; leave out what it does not say."));
    }
    let mut co_writers = Vec::new();
    for (name, state) in f.co_writers {
        let state = match state.trim() {
            "enabled" => CoWriterState::Enabled,
            "disabled" => CoWriterState::Disabled,
            other => {
                return Err(refused(
                    DOES_NOT_READ,
                    file,
                    format!("The observed state in '{file}' says co-writer '{name}' is '{other}', which is neither `enabled` nor `disabled`."),
                    fix,
                ));
            }
        };
        co_writers.push((name, state));
    }
    let mut running = Vec::new();
    let mut locks = BTreeMap::new();
    for r in f.running {
        if r.compiled.is_some() == r.file.is_some() {
            return Err(refused(
                DOES_NOT_READ,
                file,
                format!(
                    "The observed state in '{file}' gives running revision '{}' {}; it needs exactly one of `compiled:` and `file:`.",
                    r.short,
                    if r.file.is_some() { "both" } else { "neither" }
                ),
                fix,
            ));
        }
        if let Some(inputs) = r.inputs {
            locks.insert(r.short.clone(), inputs);
        }
        running.push(StoredRevision {
            spec: r.spec,
            lock: r.lock,
            short: r.short,
            compiled: r.compiled.unwrap_or(Value::Null),
            file: r.file,
        });
    }
    running.sort_by(|a, b| (&a.short, &a.spec).cmp(&(&b.short, &b.spec)));

    let mut units: Vec<ObservedUnit> = f
        .units
        .into_iter()
        .map(|u| ObservedUnit {
            unit: u.unit,
            revision: u.revision,
            role: u.role,
            mode: u.mode,
            drained: u.drained,
            replicas: u.replicas,
            pool: u.pool,
            generation: u.generation,
            ready: u.ready,
            restarts: u.restarts,
            started_at: u.started_at,
            rotations: u.rotations,
        })
        .collect();
    units.sort_by(|a, b| (&a.unit, &a.role, &a.revision).cmp(&(&b.unit, &b.role, &b.revision)));
    let mut fields: Vec<ObservedField> = f
        .fields
        .into_iter()
        .map(|x| ObservedField {
            path: x.path,
            value: x.value,
            written_by: x.written_by,
        })
        .collect();
    fields.sort_by(|a, b| a.path.cmp(&b.path));

    let mut leases: Vec<Lease> = f
        .leases
        .into_iter()
        .map(|l| Lease {
            unit: l.unit,
            holder: l.holder,
            until: l.until,
        })
        .collect();
    leases.sort_by(|a, b| (&a.unit, &a.holder, a.until).cmp(&(&b.unit, &b.holder, b.until)));
    let mut metrics: Vec<MetricSample> = f
        .metrics
        .into_iter()
        .map(|m| MetricSample {
            name: m.name,
            statistic: m.statistic,
            at: m.at,
            over: m.over,
            value: m.value,
            samples: m.samples,
            revision: m.revision,
        })
        .collect();
    metrics.sort_by(|a, b| (&a.name, &a.statistic, &a.at, &a.over, &a.revision).cmp(&(&b.name, &b.statistic, &b.at, &b.over, &b.revision)));
    if let Some(m) = metrics.iter().find(|m| m.name == SESSIONS && (m.statistic != "count" || m.at.is_some())) {
        return Err(refused(
            DOES_NOT_READ,
            file,
            format!(
                "The observed state in '{file}' writes the `{SESSIONS}` metric as a {}{}, and it is the count of sessions open at `taken-at`.",
                m.statistic,
                m.at.as_deref().map_or_else(String::new, |a| format!(" at {a}"))
            ),
            "Write `{name: sessions, statistic: count, value: <sessions open>}`, with no `at:`.",
        ));
    }
    let mut sessions: Vec<PinnedSessions> = f
        .sessions
        .into_iter()
        .map(|s| PinnedSessions {
            revision: s.revision,
            pinned: s.pinned,
            p95_remaining: s.p95_remaining,
        })
        .collect();
    sessions.sort_by(|a, b| a.revision.cmp(&b.revision));

    Ok(Observed {
        deployment: f.deployment,
        taken_at: f.taken_at,
        generation_seen: f.generation_seen,
        fence: f.fence.map(|x| Fence {
            generation: x.generation,
            holder: x.holder,
            lease_until: x.lease_until,
        }),
        control_plane: f.control_plane,
        time_sync: f.time_sync,
        slice: ObservedSlice {
            generation: None,
            units,
            co_writers,
            split_shares: f.splits.into_iter().collect(),
            gateway_replicas: f.gateway_replicas.into_iter().collect(),
            fields,
        },
        running,
        capacity: f.capacity.into_iter().map(|(k, c)| (k, Capacity { free: c.free, total: c.total })).collect(),
        leases,
        metrics,
        in_flight: f.in_flight.map(|x| InFlight {
            revision: x.revision,
            plan_digest: x.plan,
            done: x.done,
            current: x.current,
            step: x.step,
            started_at: x.started_at,
            priority: x.priority,
            builds: x.builds.map(|mut b| {
                b.sort();
                b.dedup();
                b
            }),
        }),
        sessions,
        locks,
    })
}

/// The rule an observation too old, or too partial, to plan from is
/// refused under (docs/102 §8.7 rule 8: plans come from observation).
pub const STALE: &str = "serving/a-stale-observation";

/// Whether `o` can be planned from. It cannot — one refusal each — when:
///
/// - its reads were taken under a fence generation older than the fence's
///   (`generation-seen` below `fence.generation`): a newer writer has
///   written since;
/// - a plan is in flight and one of its ops that build units (`builds`: op
///   ids the planner knows build units of the in-flight revision) is done,
///   yet no observed unit runs that revision: the build is not seen yet;
/// - a unit runs a revision whose stored compile output is not in
///   `running` (or was named by `file:` and never read): the diff would
///   have to guess what it runs.
///
/// Mutation, measured in `a_stale_observation_plans_nothing`.
pub fn stale(o: &Observed, builds: &[String]) -> Vec<crate::Refusal> {
    let mut out = Vec::new();
    let refuse = |fact: String, wanted: &str, available: String, action: &str| {
        crate::Refusal::new(STALE, fact, wanted.to_string(), available, action.to_string())
    };
    if let (Some(fence), seen) = (&o.fence, o.generation_seen)
        && seen.is_none_or(|g| g < fence.generation)
    {
        out.push(refuse(
            format!(
                "the observation of '{}' was taken under fence generation {}, and the fence is at generation {}",
                o.deployment,
                seen.map_or_else(|| "none".to_string(), |g| g.to_string()),
                fence.generation
            ),
            "reads taken under the fence's own generation",
            format!("generation {} held by '{}'", fence.generation, fence.holder),
            "Observe again under the current fence before planning.",
        ));
    }
    if let Some(f) = &o.in_flight
        && f.done.iter().any(|d| builds.contains(d))
        && !o.slice.units.iter().any(|u| u.revision.as_deref() == Some(f.revision.as_str()))
    {
        let mut built: Vec<&String> = f.done.iter().filter(|d| builds.contains(d)).collect();
        built.sort();
        out.push(refuse(
            format!(
                "the plan in flight says it built revision {} ({}), and no observed unit runs it",
                f.revision,
                built.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
            ),
            "the units a done build made, observed",
            "no unit at that revision".to_string(),
            "Observe again once the target reports the built units.",
        ));
    }
    let mut seen: Vec<&str> = o.slice.units.iter().filter_map(|u| u.revision.as_deref()).collect();
    seen.sort_unstable();
    seen.dedup();
    for r in seen {
        let stored = o.running.iter().find(|s| s.short == r);
        if stored.is_none_or(|s| s.compiled.is_null() || !s.compiled.is_object()) {
            out.push(refuse(
                format!("a unit runs revision {r}, and its stored compile output is missing"),
                "the stored compile output of every revision a unit runs",
                format!("{} stored revision(s)", o.running.len()),
                "Add the revision's `pact compile` output under `running:`.",
            ));
        }
    }
    out
}

/// The observed slice in the observed-state file's form: `units`,
/// `co-writers`, `splits`, `gateway-replicas` and `fields`, keys in one
/// order and every list sorted.
pub fn slice_json(slice: &ObservedSlice) -> Value {
    let mut units: Vec<&ObservedUnit> = slice.units.iter().collect();
    units.sort_by(|a, b| (&a.unit, &a.role, &a.revision).cmp(&(&b.unit, &b.role, &b.revision)));
    let units: Vec<Value> = units
        .iter()
        .map(|u| {
            obj(vec![
                ("unit", json!(u.unit)),
                ("pool", json!(u.pool)),
                ("revision", json!(u.revision)),
                ("generation", json!(u.generation)),
                ("role", json!(u.role)),
                ("mode", json!(u.mode)),
                ("drained", json!(u.drained)),
                ("replicas", json!(u.replicas)),
                ("ready", json!(u.ready)),
                ("restarts", json!(u.restarts)),
                ("started-at", json!(u.started_at)),
                ("rotations", json!(u.rotations)),
            ])
        })
        .collect();
    let co_writers: Map<String, Value> = slice.co_writers.iter().map(|(n, s)| (n.clone(), json!(s.word()))).collect();
    let splits: Map<String, Value> = slice.split_shares.iter().map(|(n, s)| (n.clone(), json!(s))).collect();
    let gateways: Map<String, Value> = slice.gateway_replicas.iter().map(|(n, g)| (n.clone(), json!(g))).collect();
    let mut fields: Vec<&ObservedField> = slice.fields.iter().collect();
    fields.sort_by(|a, b| a.path.cmp(&b.path));
    let fields: Vec<Value> = fields
        .iter()
        .map(|f| obj(vec![("path", json!(f.path)), ("value", f.value.clone()), ("written-by", json!(f.written_by))]))
        .collect();
    obj(vec![
        ("units", Value::Array(units)),
        ("co-writers", Value::Object(co_writers)),
        ("splits", Value::Object(splits)),
        ("gateway-replicas", Value::Object(gateways)),
        ("fields", Value::Array(fields)),
    ])
}

fn obj(pairs: Vec<(&str, Value)>) -> Value {
    let mut o = Map::new();
    for (k, v) in pairs {
        o.insert(k.to_string(), v);
    }
    Value::Object(o)
}

/// The observed state in the file format [`read`] reads, keys in one order
/// and every list sorted, so `read(to_json(o)) == o`.
pub fn to_json(o: &Observed) -> Value {
    let slice = slice_json(&o.slice);
    let part = |k: &str| slice.get(k).cloned().unwrap_or(Value::Null);
    let running: Vec<Value> = o
        .running
        .iter()
        .map(|r| {
            let mut pairs = vec![("spec", json!(r.spec)), ("lock", json!(r.lock)), ("short", json!(r.short))];
            match (&r.file, &r.compiled) {
                (Some(f), Value::Null) => pairs.push(("file", json!(f))),
                _ => pairs.push(("compiled", r.compiled.clone())),
            }
            if let Some(inputs) = o.locks.get(&r.short) {
                pairs.push(("inputs", json!(inputs)));
            }
            obj(pairs)
        })
        .collect();
    let capacity: Map<String, Value> = o
        .capacity
        .iter()
        .map(|(k, c)| (k.clone(), obj(vec![("free", json!(c.free)), ("total", json!(c.total))])))
        .collect();
    obj(vec![
        ("observed-version", json!(OBSERVED_VERSION)),
        ("deployment", json!(o.deployment)),
        ("taken-at", json!(o.taken_at)),
        ("generation-seen", json!(o.generation_seen)),
        (
            "fence",
            o.fence.as_ref().map_or(Value::Null, |f| {
                obj(vec![("generation", json!(f.generation)), ("holder", json!(f.holder)), ("lease-until", json!(f.lease_until))])
            }),
        ),
        ("control-plane", json!(o.control_plane)),
        ("time-sync", json!(o.time_sync)),
        ("units", part("units")),
        ("co-writers", part("co-writers")),
        ("splits", part("splits")),
        ("gateway-replicas", part("gateway-replicas")),
        ("fields", part("fields")),
        ("running", Value::Array(running)),
        ("capacity", Value::Object(capacity)),
        (
            "leases",
            Value::Array(o.leases.iter().map(|l| obj(vec![("unit", json!(l.unit)), ("holder", json!(l.holder)), ("until", json!(l.until))])).collect()),
        ),
        (
            "metrics",
            Value::Array(
                o.metrics
                    .iter()
                    .map(|m| {
                        obj(vec![
                            ("name", json!(m.name)),
                            ("statistic", json!(m.statistic)),
                            ("at", json!(m.at)),
                            ("over", json!(m.over)),
                            ("value", json!(m.value)),
                            ("samples", json!(m.samples)),
                            ("revision", json!(m.revision)),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "in-flight",
            o.in_flight.as_ref().map_or(Value::Null, |x| {
                obj(vec![
                    ("revision", json!(x.revision)),
                    ("plan", json!(x.plan_digest)),
                    ("done", json!(x.done)),
                    ("current", json!(x.current)),
                    ("step", json!(x.step)),
                    ("started-at", json!(x.started_at)),
                    ("priority", json!(x.priority)),
                    ("builds", json!(x.builds)),
                ])
            }),
        ),
        (
            "sessions",
            Value::Array(
                o.sessions
                    .iter()
                    .map(|s| obj(vec![("revision", json!(s.revision)), ("pinned", json!(s.pinned)), ("p95-remaining", json!(s.p95_remaining))]))
                    .collect(),
            ),
        ),
    ])
}

impl Observed {
    /// What the lock of running revision `short` pins: the entry's `inputs:`,
    /// else what its stored compile output says (`revision.inputs`). `None`
    /// when neither says it: whether a record moved under it is not known.
    pub fn lock_inputs(&self, short: &str) -> Option<BTreeMap<String, String>> {
        if let Some(i) = self.locks.get(short) {
            return Some(i.clone());
        }
        let r = self.running.iter().find(|r| r.short == short)?;
        serde_json::from_value(r.compiled.get("revision")?.get("inputs")?.clone()).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const YAML: &str = "observed-version: 1\n\
deployment: d\n\
taken-at: 1200\n\
generation-seen: 4\n\
fence: {generation: 4, holder: r, lease-until: 1260}\n\
control-plane: {schema: pact.dev/v1, walker-ir: '2', reconciler: '1'}\n\
time-sync: yes\n\
units:\n\
  - {unit: u2, pool: b, revision: abc, generation: 4, drained: yes, replicas: 1, ready: 0, restarts: 2}\n\
  - {unit: u1, pool: a, revision: abc, generation: 4, replicas: 2, ready: 2}\n\
co-writers: {scaler: disabled}\n\
splits: {abc: 1.0}\n\
gateway-replicas: {gw-1: null, gw-0: 7}\n\
fields:\n\
  - {path: z.y, value: 3, written-by: scaler}\n\
  - {path: a.b, value: x}\n\
running:\n\
  - {spec: 'sha256:s', lock: 'sha256:l', short: abc, compiled: {fields: [{path: a.b, value: x}], works: [{name: w, answers: exact}]}}\n\
  - {spec: 'sha256:t', short: abb, file: revisions/abb.json, inputs: {'engines/e': 'sha256:e'}}\n\
capacity: {big: {free: 4, total: 16}}\n\
leases: [{unit: u1, holder: r, until: 1260}]\n\
metrics:\n\
  - {name: q, statistic: mean, over: 1m, value: null, samples: 0}\n\
  - {name: f, statistic: percentile, at: p95, over: 5m, value: 0.8, samples: 1200, revision: abc}\n\
in-flight: {revision: abc, plan: 'sha256:p', done: [o1], current: o2, step: 1, started-at: 900, priority: rollout, builds: [o1]}\n\
sessions: [{revision: abb, pinned: 12, p95-remaining: 4m}]\n";

    /// Mutation, measured: dropping `deny_unknown_fields` from `File` fails
    /// the unknown-key assertion; not sorting units fails the order
    /// assertion; `to_json` writing `plan-digest` for `plan` fails the round
    /// trip; `to_json` leaving out a running entry's
    /// `inputs` (S6) fails the round trip.
    #[test]
    fn an_observed_state_reads_strictly_sorted_and_round_trips() {
        let o = read(YAML, "o.yaml").unwrap_or_else(|d| panic!("{d:?}"));
        assert_eq!(o.slice.units.iter().map(|u| u.unit.as_str()).collect::<Vec<_>>(), ["u1", "u2"]);
        assert_eq!(o.slice.units[1].restarts, Some(2));
        assert_eq!(o.slice.gateway_replicas, vec![("gw-0".to_string(), Some(7)), ("gw-1".to_string(), None)]);
        assert_eq!(o.slice.fields[0].path, "a.b");
        assert_eq!(o.metrics[0].name, "f");
        assert_eq!(o.metrics[1].value, None, "an unknown value is kept unknown");
        assert_eq!(o.running[0].short, "abb");
        assert_eq!(o.running[0].file.as_deref(), Some("revisions/abb.json"));
        assert_eq!(o.running[1].fields().get("a.b"), Some(&json!("x")));
        assert_eq!(o.running[1].works_answers().get("w").map(String::as_str), Some("exact"));
        assert_eq!(o.in_flight.as_ref().map(|f| f.plan_digest.as_str()), Some("sha256:p"));
        assert_eq!(o.in_flight.as_ref().and_then(|f| f.builds.clone()), Some(vec!["o1".to_string()]));
        assert_eq!(o.metrics[0].revision.as_deref(), Some("abc"));
        assert_eq!(o.locks.get("abb").and_then(|i| i.get("engines/e")).map(String::as_str), Some("sha256:e"));
        let again = read(&to_json(&o).to_string(), "o.json").unwrap_or_else(|d| panic!("{d:?}"));
        assert_eq!(again, o);

        let unknown = read(&YAML.replace("time-sync: yes", "time-sync: yes\nclock: 12"), "o.yaml").unwrap_err();
        assert_eq!(unknown[0].rule, DOES_NOT_READ);
        assert!(unknown[0].message.contains("clock"), "{}", unknown[0].message);
    }

    /// Mutation, measured: reading the `sessions` metric whatever its
    /// statistic fails the first assertion; summing a whole-deployment
    /// sample with the per-revision ones fails the third.
    #[test]
    fn the_sessions_metric_reads_strictly_and_counts_the_deployment() {
        let as_mean = YAML.replace("metrics:\n", "metrics:\n- {name: sessions, statistic: mean, value: 4}\n");
        let e = read(&as_mean, "o.yaml").unwrap_err();
        assert!(e[0].message.contains("`sessions` metric as a mean"), "{}", e[0].message);
        let per = |r: Option<&str>, v: Option<f64>| MetricSample {
            name: SESSIONS.into(),
            statistic: "count".into(),
            value: v,
            revision: r.map(str::to_string),
            ..MetricSample::default()
        };
        let mut o = Observed::default();
        assert_eq!(sessions(&o), None, "unwritten: not known");
        o.metrics = vec![per(Some("a"), Some(30.0)), per(Some("b"), Some(12.0))];
        assert_eq!(sessions(&o), Some(42.0), "the sum over revisions");
        o.metrics.push(per(None, Some(40.0)));
        assert_eq!(sessions(&o), Some(40.0), "the whole deployment's, read alone");
        o.metrics = vec![per(Some("a"), Some(30.0)), per(Some("b"), None)];
        assert_eq!(sessions(&o), None, "a value not known makes the sum not known");
        let written = YAML.replace("metrics:\n", "metrics:\n- {name: sessions, statistic: count, value: 40}\n");
        assert_eq!(sessions(&read(&written, "o.yaml").unwrap()), Some(40.0));
    }

    /// Mutation, measured: accepting any version fails the first; accepting
    /// a running entry with both forms fails the second; reading any word as
    /// a co-writer state fails the third.
    #[test]
    fn a_state_of_another_version_or_an_ambiguous_entry_is_refused() {
        assert!(read(&YAML.replace("observed-version: 1", "observed-version: 2"), "o.yaml").is_err());
        assert!(read(&YAML.replace("file: revisions/abb.json", "file: x.json, compiled: {}"), "o.yaml").is_err());
        assert!(read(&YAML.replace("scaler: disabled", "scaler: paused"), "o.yaml").is_err());
        assert!(read("deployment: d\ntaken-at: 1\n", "o.yaml").is_err(), "the version is required");
    }
}
