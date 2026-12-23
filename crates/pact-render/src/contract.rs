//! **The renderer contract** (docs/102 §6.3, plan §5.1).
//!
//! A renderer turns the slice of one resolved deployment it is given into the
//! objects one target reads, and phase-tagged ops that would apply them. It
//! never applies anything; it writes only through its record's slots
//! ([`crate::write::Writer`]); and what it cannot carry it says — unrendered,
//! carried by a thin piece of `pact`, or refused — so that no field is left to
//! the target's default without a word.

use std::collections::BTreeSet;

use pact_diag::{Diagnostic, Span};
use serde_json::{Map, Value, json};

pub use pact_loader::serving::lock::{CompilerId, Lock};
pub use pact_loader::serving::resolved::{CoWriterState, ObservedSlice, ObservedUnit, ResolvedDeployment};

use crate::record::TargetRecord;
use crate::write::Writer;

/// How a target carries a deployment (docs/102 §6.3, "modes are a declared
/// output").
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mode {
    /// The target's own objects carry the deployment.
    Native,
    /// One object per stage, with what passes between stages carried by
    /// `pact`'s walker.
    Staged,
    /// The target starts the engines; `pact`'s pieces beside them carry the
    /// rest.
    Sidecar,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Native, Mode::Staged, Mode::Sidecar];

    pub fn word(self) -> &'static str {
        match self {
            Mode::Native => "native",
            Mode::Staged => "staged",
            Mode::Sidecar => "sidecar",
        }
    }

    pub fn from_word(word: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.word() == word.trim())
    }
}

/// When an op runs, in this order (docs/102 §8.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Phase {
    /// Create workload objects and configuration.
    Build,
    /// Wait for a readiness condition.
    Verify,
    /// Send traffic: gateways, routes, endpoints.
    Shift,
    /// Take the old revision away (computed from an observed diff, later).
    Retire,
}

impl Phase {
    pub fn word(self) -> &'static str {
        match self {
            Phase::Build => "build",
            Phase::Verify => "verify",
            Phase::Shift => "shift",
            Phase::Retire => "retire",
        }
    }
}

/// The thin pieces of `pact` that may carry what a target cannot. Closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Piece {
    Walker,
    EngineAgent,
    Controller,
    Gateway,
    Observer,
}

impl Piece {
    pub const ALL: [Piece; 5] = [Piece::Walker, Piece::EngineAgent, Piece::Controller, Piece::Gateway, Piece::Observer];

    pub fn word(self) -> &'static str {
        match self {
            Piece::Walker => "walker",
            Piece::EngineAgent => "engine-agent",
            Piece::Controller => "controller",
            Piece::Gateway => "gateway",
            Piece::Observer => "observer",
        }
    }

    pub fn from_word(word: &str) -> Option<Piece> {
        Piece::ALL.into_iter().find(|p| p.word() == word.trim())
    }
}

/// Whether a target sends traffic or runs workloads. Gateway targets are
/// rendered first, so the pod labels they need reach the workload targets
/// (plan §5.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TargetKind {
    Gateway,
    Workload,
}

/// What an object holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    /// A document a target reads as structured data; written as YAML.
    Manifest(Value),
    /// Text written as it stands — a job script, a unit file.
    Text { media_type: String, text: String },
}

/// One target object.
#[derive(Debug, Clone, PartialEq)]
pub struct Object {
    /// `<deployment>#<target>/<kind>/<name>`.
    pub id: String,
    /// The render-target record's name.
    pub target: String,
    /// The target's own name for the kind of object.
    pub kind: String,
    pub name: String,
    /// A relative file name, for `pact render --to`.
    pub file: String,
    pub body: Body,
}

/// A condition a `verify` op waits on: a path in the object and the value it
/// must hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Condition {
    pub path: String,
    pub value: String,
}

/// One op on one object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Op {
    /// `<object id>@<phase>`.
    pub id: String,
    pub object: String,
    pub phase: Phase,
    /// The unit ids it would restart over a running revision.
    pub disturbs: Vec<String>,
    pub condition: Option<Condition>,
}

/// Why a target cannot carry something, as data. Every refusal is also a
/// diagnostic ([`Refusal::to_diagnostic`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub rule: &'static str,
    /// What of the deployment it is about — never empty.
    pub fact: String,
    pub wanted: String,
    pub available: String,
    /// What the author can do.
    pub action: String,
    /// The field it is about, when one.
    pub path: Option<String>,
    /// `file:line:col` (or a file), catalogue-relative.
    pub at: Option<String>,
}

impl Refusal {
    pub fn new(rule: &'static str, fact: impl Into<String>, wanted: impl Into<String>, available: impl Into<String>, action: impl Into<String>) -> Self {
        Refusal {
            rule,
            fact: fact.into(),
            wanted: wanted.into(),
            available: available.into(),
            action: action.into(),
            path: None,
            at: None,
        }
    }

    #[must_use]
    pub fn on(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }

    #[must_use]
    pub fn at(mut self, at: impl Into<String>) -> Self {
        self.at = Some(at.into());
        self
    }

    /// The sentence a reader is shown.
    pub fn message(&self) -> String {
        let mut m = self.fact.trim_end_matches('.').to_string();
        if !self.wanted.is_empty() {
            m.push_str(&format!(": it needs {}", self.wanted.trim_end_matches('.')));
        }
        if !self.available.is_empty() {
            m.push_str(&format!(", and {}", self.available.trim_end_matches('.')));
        }
        m.push('.');
        m
    }

    /// The refusal as a PACT diagnostic, its span the field's line when it has
    /// one. `root` is put in front of the catalogue-relative file.
    pub fn to_diagnostic(&self, root: &str) -> Diagnostic {
        let span = self.at.as_deref().map_or_else(
            || Span::whole_file(format!("{root}catalog.yaml")),
            |at| {
                let mut parts = at.rsplitn(3, ':');
                let (col, line, file) = (parts.next(), parts.next(), parts.next());
                match (file, line.and_then(|l| l.parse().ok()), col.and_then(|c| c.parse().ok())) {
                    (Some(file), Some(line), Some(col)) => Span::new(format!("{root}{file}"), line, col, 0, 0),
                    _ => Span::whole_file(format!("{root}{at}")),
                }
            },
        );
        Diagnostic::error(self.rule, span, self.message(), self.action.clone())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "rule": self.rule,
            "fact": self.fact,
            "wanted": self.wanted,
            "available": self.available,
            "action": self.action,
            "path": self.path,
            "at": self.at.as_deref().map(pact_loader::serving::resolved::json::file_of),
        })
    }
}

/// A field a target leaves out, with why.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Unrendered {
    pub path: String,
    pub why: String,
}

/// A field a thin piece of `pact` carries for a target, with why.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Carried {
    pub path: String,
    pub by: Piece,
    pub why: String,
}

/// A target's own controller a render turned off.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct CoWriter {
    pub name: String,
    pub touches: Vec<String>,
    /// `omitted`, or `set <slot> to <value>`.
    pub how: String,
}

/// A label a gateway target needs on the pods of one pool.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct PodLabel {
    pub pool: String,
    pub key: String,
    pub value: String,
    /// Only on the pods that answer calls: the first machine of a member
    /// whose engine serves from its leader, every pod otherwise.
    pub serving: bool,
}

/// What one target's render came to.
#[derive(Debug, Clone, PartialEq)]
pub struct Rendered {
    /// The render-target record's name.
    pub target: String,
    pub renderer: String,
    pub mode: Mode,
    /// The refusals of every mode tried before `mode`, in order.
    pub why_not: Vec<(Mode, Vec<Refusal>)>,
    /// What the chosen mode loses against the first.
    pub loses: Vec<String>,
    pub objects: Vec<Object>,
    pub ops: Vec<Op>,
    /// The fields it read into its objects, sorted.
    pub reads: Vec<String>,
    pub unrendered: Vec<Unrendered>,
    pub carried: Vec<Carried>,
    pub refusals: Vec<Refusal>,
    pub disabled_co_writers: Vec<CoWriter>,
    pub wanted_pod_labels: Vec<PodLabel>,
    /// The record (or substrate) slots it wrote through, `<record>:<slot>`,
    /// sorted.
    pub slots_used: Vec<String>,
    /// Per object id, every concrete path a slot wrote (for the
    /// describe-honesty test).
    pub written: Vec<(String, Vec<String>)>,
}

impl Rendered {
    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("target".into(), json!(self.target));
        o.insert("renderer".into(), json!(self.renderer));
        o.insert("mode".into(), json!(self.mode.word()));
        o.insert(
            "why-not".into(),
            Value::Array(
                self.why_not
                    .iter()
                    .map(|(m, rs)| json!({"mode": m.word(), "refusals": rs.iter().map(Refusal::to_json).collect::<Vec<_>>()}))
                    .collect(),
            ),
        );
        o.insert("loses".into(), json!(self.loses));
        o.insert(
            "objects".into(),
            Value::Array(
                self.objects
                    .iter()
                    .map(|ob| {
                        let body = match &ob.body {
                            Body::Manifest(v) => json!({"manifest": v}),
                            Body::Text { media_type, text } => json!({"text": {"media-type": media_type, "text": text}}),
                        };
                        let mut x = Map::new();
                        x.insert("id".into(), json!(ob.id));
                        x.insert("kind".into(), json!(ob.kind));
                        x.insert("name".into(), json!(ob.name));
                        x.insert("file".into(), json!(ob.file));
                        x.insert("body".into(), body);
                        Value::Object(x)
                    })
                    .collect(),
            ),
        );
        o.insert(
            "ops".into(),
            Value::Array(
                self.ops
                    .iter()
                    .map(|op| {
                        let mut x = Map::new();
                        x.insert("id".into(), json!(op.id));
                        x.insert("object".into(), json!(op.object));
                        x.insert("phase".into(), json!(op.phase.word()));
                        x.insert("disturbs".into(), json!(op.disturbs));
                        x.insert(
                            "condition".into(),
                            op.condition.as_ref().map_or(Value::Null, |c| json!({"path": c.path, "value": c.value})),
                        );
                        Value::Object(x)
                    })
                    .collect(),
            ),
        );
        o.insert("reads".into(), json!(self.reads));
        o.insert(
            "unrendered".into(),
            Value::Array(self.unrendered.iter().map(|u| json!({"path": u.path, "why": u.why})).collect()),
        );
        o.insert(
            "carried-by".into(),
            Value::Array(self.carried.iter().map(|c| json!({"path": c.path, "by": c.by.word(), "why": c.why})).collect()),
        );
        o.insert("refusals".into(), Value::Array(self.refusals.iter().map(Refusal::to_json).collect()));
        o.insert(
            "disabled-co-writers".into(),
            Value::Array(
                self.disabled_co_writers
                    .iter()
                    .map(|c| json!({"name": c.name, "touches": c.touches, "how": c.how}))
                    .collect(),
            ),
        );
        o.insert(
            "wanted-pod-labels".into(),
            Value::Array(
                self.wanted_pod_labels
                    .iter()
                    .map(|l| json!({"pool": l.pool, "key": l.key, "value": l.value, "serving": l.serving}))
                    .collect(),
            ),
        );
        o.insert("slots-used".into(), json!(self.slots_used));
        Value::Object(o)
    }
}

/// What `describe()` says a renderer uses of its record: every slot, mode and
/// co-writer, each of which the record must list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Description {
    pub slots: Vec<String>,
    pub objects: Vec<String>,
    pub modes: Vec<Mode>,
    pub co_writers: Vec<String>,
}

/// What a renderer is given: the whole resolved deployment, which fields were
/// assigned to it, and what the targets rendered before it asked of it.
pub struct Slice<'a> {
    pub resolved: &'a ResolvedDeployment,
    /// The render-target record's name.
    pub target: &'a str,
    pub record: &'a TargetRecord,
    /// The substrate record the target names (`substrate:`), when it does.
    pub substrate: Option<&'a TargetRecord>,
    pub mode: Mode,
    /// The fields of the fields table assigned to this target.
    pub assigned: BTreeSet<String>,
    /// The fields (not consumed by the compiler) that no target of the set
    /// was given: what a workload target may say a piece carries, without
    /// speaking for a field another target of the set reads.
    pub unassigned: BTreeSet<String>,
    /// Labels gateway targets need on the pods of each pool.
    pub wanted_pod_labels: Vec<PodLabel>,
    /// The thin pieces the site runs.
    pub profile: Vec<Piece>,
}

impl Slice<'_> {
    /// Whether this target starts `pool`: the pool runs inside the
    /// deployment's cluster and its engine was given to this target, so two
    /// workload targets of one set never start one pool twice.
    /// Whether something outside `pact` moves the counts (`replicas.counted-by:
    /// outside`): then no count is written, so that applying the render again
    /// never undoes one.
    pub fn counted_outside(&self) -> bool {
        self.resolved.field("replicas.counted-by").is_some_and(|f| f.value.as_str() == Some("outside"))
    }

    pub fn starts(&self, pool: &pact_loader::serving::resolved::PoolNode) -> bool {
        !pool.outside && self.assigned.contains(&format!("pools.{}.engine", pool.name))
    }
}

/// One built-in renderer.
pub trait Renderer: Sync {
    /// Equals a record's `renderer:`.
    fn id(&self) -> &'static str;
    /// In the compiler digest: bumped whenever its output changes.
    fn version(&self) -> u32;
    /// Gateway targets render before workload targets.
    fn kind(&self) -> TargetKind {
        TargetKind::Workload
    }
    /// In fallback order: the most native first.
    fn modes(&self) -> &'static [Mode];
    /// The record has every slot, object, mode and co-writer this renderer
    /// uses; otherwise what is missing, as refusals.
    fn describe(&self, record: &TargetRecord) -> Result<Description, Vec<Refusal>>;
    /// Write `slice` through `w`, in `mode`.
    fn render(&self, slice: &Slice, lock: &Lock, mode: Mode, w: &mut Writer);
    /// Read objects of this target (rendered, or as the target returns them)
    /// back into the observed slice.
    fn observe(&self, objects: &[Object], record: &TargetRecord) -> ObservedSlice;
}

/// One target to render: its record, the renderer that reads it, and the
/// mode asked for, if any.
pub struct Request<'a> {
    /// The render-target record's name.
    pub target: String,
    pub renderer: &'a dyn Renderer,
    pub record: TargetRecord,
    /// The substrate record the target names, read from the catalogue.
    pub substrate: Option<TargetRecord>,
    pub mode: Option<Mode>,
}

/// What a render of a set of targets came to.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderSet {
    pub deployment: String,
    /// The lock digest the objects are labelled with.
    pub revision: String,
    /// In the order the targets were asked for.
    pub targets: Vec<Rendered>,
}

/// The version of the shape [`RenderSet::to_json`] writes (docs/102 §17.17).
/// It goes up when a key is taken away, renamed or means something else; a new
/// key leaves it as it is, so a reader skips the keys it does not know.
pub const RENDER_FORMAT: u32 = 1;

impl RenderSet {
    /// Whether any target refused.
    pub fn refused(&self) -> bool {
        self.targets.iter().any(|t| !t.refusals.is_empty())
    }

    /// Every refusal as a diagnostic, `root` put in front of each file.
    pub fn diagnostics(&self, root: &str) -> Vec<Diagnostic> {
        self.targets
            .iter()
            .flat_map(|t| t.refusals.iter().map(|r| r.to_diagnostic(root)))
            .collect()
    }

    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("format".into(), json!(RENDER_FORMAT));
        o.insert("deployment".into(), json!(self.deployment));
        o.insert("revision".into(), json!(self.revision));
        o.insert("targets".into(), Value::Array(self.targets.iter().map(Rendered::to_json).collect()));
        Value::Object(o)
    }
}
