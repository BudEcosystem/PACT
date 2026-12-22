//! **The optimiser IR's types** (docs/102 §7.1–§7.3; plan §2.3, §3.4).
//!
//! Owner: the foundation wrote this file complete. Slice S1 may add helpers
//! below the marker at its end, and nothing above it changes without a
//! request.
//!
//! - **Levels** [`Level`] `L0`–`L6` in lowering order (L0 highest), plus `R`
//!   and `O` beside it. Each level's [`Status`] is data
//!   (`spec/serving-ir.yaml` `levels:`, read by [`levels`]).
//! - **One node vocabulary** [`Node`]: a stable `id` (the resolved
//!   deployment's id where one exists, never a list position) and a content
//!   signature `sig` (`sha256:` over the node's JSON without `id`, `sig`,
//!   `provenance` and `legality`, [`Node::signature`]); an `op` that is a row
//!   of `spec/kernel.yaml` or `plugin:<record>/<name>` ([`plugin_op`]).
//! - **One hyperedge vocabulary** [`Hyperedge`]: kinds [`EdgeKind`], control
//!   words [`Control`], pins as a map of role → node ids.
//! - **One lowering relation** [`Lowering`] (`realised-by`): strictly downward
//!   in [`Level::rank`] order, acyclic; the reverse trace is derived on read
//!   ([`Ir::realising`]).
//! - **Choice nodes** [`Choice`] with [`Alternative`]s; the chosen index has
//!   one writer (a `decided:` entry, or a binding's `served-as`).
//! - **Costs** [`DemandVector`] of [`Figure`]s, each with one of five
//!   [`FigureProvenance`]s (D4: `measured`, `calibrated`, `recorded`,
//!   `predicted`, `unknown`).
//! - **Legality** per node per render target [`Legality`].
//! - **Versions** [`Versions`] and a consumer's [`Reads`]; [`admit`] refuses
//!   an IR a consumer does not read.
//! - **The artefact** [`Ir`]: keyed by [`Key`] `{spec, lock}`; [`Ir::digest`]
//!   is `sha256:` over the canonical [`Ir::to_json`] without `digest`.
//!
//! Every output has keys in one declared order and every list sorted by a
//! stated key (nodes, hyperedges, lowerings and choices by id); no hash or
//! filesystem order reaches it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use pact_loader::serving::resolved::json::digest_of;
use serde_json::{Map, Value, json};

use crate::Refusal;

/// The version of the IR this build writes and reads.
pub const IR_VERSION: u32 = 1;

// ---------------------------------------------------------------------------
// Rule ids (plan §3.4, §5). Each is said by the module named beside it.

/// A lowering whose relation cycles (S1, `invariants/structure.rs`).
pub const A_LOWERING_THAT_CYCLES: &str = "ir/a-lowering-that-cycles";
/// A lowering to a level that is not strictly below its source (S1).
pub const A_LOWERING_THAT_GOES_UP: &str = "ir/a-lowering-that-goes-up";
/// A choice node none of whose alternatives is legal (S1).
pub const A_CHOICE_WITH_NO_LEGAL_ALTERNATIVE: &str = "ir/a-choice-with-no-legal-alternative";
/// V16: the IR lifted back is not the spec (S1).
pub const A_LIFT_THAT_IS_NOT_THE_SPEC: &str = "ir/a-lift-that-is-not-the-spec";
/// V17: a route edge finer than `request` across two pools (S1).
pub const A_ROUTE_EDGE_FINER_THAN_REQUEST_ACROSS_POOLS: &str = "ir/a-route-edge-finer-than-request-across-pools";
/// V18: a may-edge with no completion (S1).
pub const A_MAY_EDGE_WITH_NO_COMPLETION: &str = "ir/a-may-edge-with-no-completion";
/// V19: two ports that do not meet and no enforcer between (S1).
pub const PORTS_THAT_DO_NOT_MEET: &str = "ir/ports-that-do-not-meet";
/// V14: an origin label lost across a lowering (S6, `invariants/conservation.rs`).
pub const AN_ORIGIN_LABEL_LOST_IN_LOWERING: &str = "ir/an-origin-label-lost-in-lowering";
/// V15: a meter lost across a lowering (S6).
pub const A_METER_LOST_IN_LOWERING: &str = "ir/a-meter-lost-in-lowering";
/// An L0 reference whose workspace digest moved (S2).
pub const A_REFERENCE_WHOSE_WORKSPACE_MOVED: &str = "ir/a-reference-whose-workspace-moved";
/// An IR version, namespace or namespace version a consumer does not read
/// ([`admit`], written here).
pub const AN_IR_THIS_CONSUMER_DOES_NOT_READ: &str = "ir/an-ir-this-consumer-does-not-read";
/// A cached IR whose bytes are not its key's rebuild (S1, `pact ir --into`).
pub const A_CACHED_IR_THAT_IS_NOT_ITS_KEY: &str = "ir/a-cached-ir-that-is-not-its-key";
/// `accept` given a proposal with no base (S4).
pub const AN_ACCEPT_WITHOUT_A_BASE: &str = "ir/an-accept-without-a-base";
/// A profile taken of another engine or build than the pool runs (S7).
pub const A_PROFILE_OF_ANOTHER_ENGINE: &str = "ir/a-profile-of-another-engine";
/// A lowering whose `from` or a `to` is nothing the IR holds.
pub const A_LOWERING_OF_NOTHING: &str = "ir/a-lowering-of-nothing";
/// A lowering whose `skipped` is not exactly the levels strictly between its
/// `from` and the nearest of its `to`.
pub const A_SKIP_THAT_IS_NOT_THE_LEVELS_BETWEEN: &str = "ir/a-skip-that-is-not-the-levels-between";
/// A node above L6 that nothing realises and that says no reason why
/// (`leaf`).
pub const A_NODE_NOTHING_REALISES: &str = "ir/a-node-nothing-realises";
/// A hyperedge that pins no node.
pub const A_HYPEREDGE_THAT_PINS_NOTHING: &str = "ir/a-hyperedge-that-pins-nothing";

// ---------------------------------------------------------------------------
// Closed words. Each enum with `WORDS` is one list with a kernel of
// `spec/kernel.yaml` (held by `every_closed_kernel_is_one_list_and_counted`).

/// The IR's levels (`kernels.ir-levels`), in lowering order, then `R` and `O`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    L0,
    L1,
    L2,
    L3,
    L4,
    L5,
    L6,
    R,
    O,
}

impl Level {
    pub const ALL: [Level; 9] = [Level::L0, Level::L1, Level::L2, Level::L3, Level::L4, Level::L5, Level::L6, Level::R, Level::O];
    pub const WORDS: &'static [&'static str] = &["L0", "L1", "L2", "L3", "L4", "L5", "L6", "R", "O"];

    pub fn word(self) -> &'static str {
        match self {
            Level::L0 => "L0",
            Level::L1 => "L1",
            Level::L2 => "L2",
            Level::L3 => "L3",
            Level::L4 => "L4",
            Level::L5 => "L5",
            Level::L6 => "L6",
            Level::R => "R",
            Level::O => "O",
        }
    }

    pub fn from_word(word: &str) -> Option<Level> {
        Level::ALL.into_iter().find(|l| l.word() == word.trim())
    }

    /// The level's place in lowering order, `0` for L0 to `6` for L6; `None`
    /// for `R` and `O`, which are beside the order and never lowered into.
    pub fn rank(self) -> Option<u8> {
        match self {
            Level::L0 => Some(0),
            Level::L1 => Some(1),
            Level::L2 => Some(2),
            Level::L3 => Some(3),
            Level::L4 => Some(4),
            Level::L5 => Some(5),
            Level::L6 => Some(6),
            Level::R | Level::O => None,
        }
    }

    /// Whether a lowering from `self` to `to` goes strictly down: both in the
    /// lowering order and `to` below.
    pub fn lowers_to(self, to: Level) -> bool {
        matches!((self.rank(), to.rank()), (Some(a), Some(b)) if b > a)
    }

    /// The status of this level's nodes, as `spec/serving-ir.yaml` `levels:`
    /// says.
    pub fn status(self) -> Option<Status> {
        levels().into_iter().find(|r| r.level == self).map(|r| r.status)
    }
}

/// What a level's nodes are (`spec/serving-ir.yaml` `levels:`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Status {
    Referenced,
    Derived,
    Declared,
    Constrained,
    Observed,
    Probed,
}

impl Status {
    pub const ALL: [Status; 6] = [Status::Referenced, Status::Derived, Status::Declared, Status::Constrained, Status::Observed, Status::Probed];
    pub const WORDS: &'static [&'static str] = &["referenced", "derived", "declared", "constrained", "observed", "probed"];

    pub fn word(self) -> &'static str {
        match self {
            Status::Referenced => "referenced",
            Status::Derived => "derived",
            Status::Declared => "declared",
            Status::Constrained => "constrained",
            Status::Observed => "observed",
            Status::Probed => "probed",
        }
    }

    pub fn from_word(word: &str) -> Option<Status> {
        Status::ALL.into_iter().find(|s| s.word() == word.trim())
    }
}

/// The IR interfaces (`kernels.interfaces`): columns of the op table
/// (`spec/kernel.yaml` `ir-interfaces:`, read by [`interfaces_of`]), never a
/// registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Interface {
    Placeable,
    HasPorts,
    HoldsState,
    Scalable,
    Changeable,
    Routable,
    Renderable,
    Observable,
}

impl Interface {
    pub const ALL: [Interface; 8] = [
        Interface::Placeable,
        Interface::HasPorts,
        Interface::HoldsState,
        Interface::Scalable,
        Interface::Changeable,
        Interface::Routable,
        Interface::Renderable,
        Interface::Observable,
    ];
    pub const WORDS: &'static [&'static str] =
        &["placeable", "has-ports", "holds-state", "scalable", "changeable", "routable", "renderable", "observable"];

    pub fn word(self) -> &'static str {
        match self {
            Interface::Placeable => "placeable",
            Interface::HasPorts => "has-ports",
            Interface::HoldsState => "holds-state",
            Interface::Scalable => "scalable",
            Interface::Changeable => "changeable",
            Interface::Routable => "routable",
            Interface::Renderable => "renderable",
            Interface::Observable => "observable",
        }
    }

    pub fn from_word(word: &str) -> Option<Interface> {
        Interface::ALL.into_iter().find(|i| i.word() == word.trim())
    }
}

/// The control words of a `control` hyperedge (`kernels.controls`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Control {
    Sequence,
    Condition,
    Fork,
    Join,
    Loop,
}

impl Control {
    pub const ALL: [Control; 5] = [Control::Sequence, Control::Condition, Control::Fork, Control::Join, Control::Loop];
    pub const WORDS: &'static [&'static str] = &["sequence", "condition", "fork", "join", "loop"];

    pub fn word(self) -> &'static str {
        match self {
            Control::Sequence => "sequence",
            Control::Condition => "condition",
            Control::Fork => "fork",
            Control::Join => "join",
            Control::Loop => "loop",
        }
    }

    pub fn from_word(word: &str) -> Option<Control> {
        Control::ALL.into_iter().find(|c| c.word() == word.trim())
    }
}

/// The hyperedge kinds (`kernels.hyperedge-kinds`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EdgeKind {
    /// A derived hand-off; `family: cut | keep | unit`.
    Dataflow,
    /// Route or agent control flow; with a [`Control`] word.
    Control,
    Collective,
    /// One device, one budget.
    Shares,
    /// Two or more pins kept within one containment level.
    WithinDomain,
    /// A promise over a path.
    Budget,
    /// The prompt-cache edge: a stable prefix and the keeps found by prefix.
    SharesPrefix,
}

impl EdgeKind {
    pub const ALL: [EdgeKind; 7] = [
        EdgeKind::Dataflow,
        EdgeKind::Control,
        EdgeKind::Collective,
        EdgeKind::Shares,
        EdgeKind::WithinDomain,
        EdgeKind::Budget,
        EdgeKind::SharesPrefix,
    ];
    pub const WORDS: &'static [&'static str] = &["dataflow", "control", "collective", "shares", "within-domain", "budget", "shares-prefix"];

    pub fn word(self) -> &'static str {
        match self {
            EdgeKind::Dataflow => "dataflow",
            EdgeKind::Control => "control",
            EdgeKind::Collective => "collective",
            EdgeKind::Shares => "shares",
            EdgeKind::WithinDomain => "within-domain",
            EdgeKind::Budget => "budget",
            EdgeKind::SharesPrefix => "shares-prefix",
        }
    }

    pub fn from_word(word: &str) -> Option<EdgeKind> {
        EdgeKind::ALL.into_iter().find(|k| k.word() == word.trim())
    }
}

/// Which way a port faces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Direction {
    In,
    Out,
}

impl Direction {
    pub const WORDS: &'static [&'static str] = &["in", "out"];

    pub fn word(self) -> &'static str {
        match self {
            Direction::In => "in",
            Direction::Out => "out",
        }
    }

    pub fn from_word(word: &str) -> Option<Direction> {
        match word.trim() {
            "in" => Some(Direction::In),
            "out" => Some(Direction::Out),
            _ => None,
        }
    }
}

/// How close what a lowering produces is to what it realises
/// (`kernels.obligations`, the schema's `rewrite.obligation`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Obligation {
    Exact,
    /// Within this margin, as a fraction.
    RefinesWithin(f64),
    Approximate,
}

impl Obligation {
    pub const WORDS: &'static [&'static str] = &["exact", "refines-within", "approximate"];

    pub fn word(self) -> &'static str {
        match self {
            Obligation::Exact => "exact",
            Obligation::RefinesWithin(_) => "refines-within",
            Obligation::Approximate => "approximate",
        }
    }

    /// The obligation a word (and, for `refines-within`, its margin) names.
    /// `refines-within` with no margin does not read.
    pub fn from_word(word: &str, within: Option<f64>) -> Option<Obligation> {
        match (word.trim(), within) {
            ("exact", _) => Some(Obligation::Exact),
            ("approximate", _) => Some(Obligation::Approximate),
            ("refines-within", Some(e)) => Some(Obligation::RefinesWithin(e)),
            _ => None,
        }
    }

    pub fn to_json(self) -> Value {
        match self {
            Obligation::RefinesWithin(e) => json!({"obligation": self.word(), "within": e}),
            _ => json!({"obligation": self.word()}),
        }
    }
}

/// A figure's provenance kind (`kernels.provenances`; D4: five, not four).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProvenanceKind {
    Measured,
    Calibrated,
    Recorded,
    Predicted,
    Unknown,
}

impl ProvenanceKind {
    pub const ALL: [ProvenanceKind; 5] =
        [ProvenanceKind::Measured, ProvenanceKind::Calibrated, ProvenanceKind::Recorded, ProvenanceKind::Predicted, ProvenanceKind::Unknown];
    pub const WORDS: &'static [&'static str] = &["measured", "calibrated", "recorded", "predicted", "unknown"];

    pub fn word(self) -> &'static str {
        match self {
            ProvenanceKind::Measured => "measured",
            ProvenanceKind::Calibrated => "calibrated",
            ProvenanceKind::Recorded => "recorded",
            ProvenanceKind::Predicted => "predicted",
            ProvenanceKind::Unknown => "unknown",
        }
    }

    pub fn from_word(word: &str) -> Option<ProvenanceKind> {
        ProvenanceKind::ALL.into_iter().find(|k| k.word() == word.trim())
    }
}

// ---------------------------------------------------------------------------
// Figures and costs.

/// Where a figure came from (D4).
#[derive(Debug, Clone, PartialEq)]
pub enum FigureProvenance {
    /// Measured by a harness: the measurement record (`measurements/<d>.yaml`
    /// or an observed metric), the harness, how many samples, and the
    /// statistic the figure holds for (`p95`), when it says.
    Measured { source: String, harness: String, sample_size: u64, statistic: Option<String> },
    /// Fitted by a calibration record (C10; none exists yet).
    Calibrated { record: String },
    /// A record's or a model row's sourced figure, with its `source:`.
    Recorded { source: String },
    /// Worked out by a named model (`<predictor>@<version>`) at a fidelity.
    /// Never published as a figure.
    Predicted { model: String, fidelity: String },
    /// Not known, and why.
    Unknown { why: String },
}

impl FigureProvenance {
    pub fn kind(&self) -> ProvenanceKind {
        match self {
            FigureProvenance::Measured { .. } => ProvenanceKind::Measured,
            FigureProvenance::Calibrated { .. } => ProvenanceKind::Calibrated,
            FigureProvenance::Recorded { .. } => ProvenanceKind::Recorded,
            FigureProvenance::Predicted { .. } => ProvenanceKind::Predicted,
            FigureProvenance::Unknown { .. } => ProvenanceKind::Unknown,
        }
    }

    /// `{kind, …}`, the kind's own fields after it.
    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("kind".into(), json!(self.kind().word()));
        match self {
            FigureProvenance::Measured { source, harness, sample_size, statistic } => {
                o.insert("source".into(), json!(source));
                o.insert("harness".into(), json!(harness));
                o.insert("sample-size".into(), json!(sample_size));
                o.insert("statistic".into(), json!(statistic));
            }
            FigureProvenance::Calibrated { record } => {
                o.insert("record".into(), json!(record));
            }
            FigureProvenance::Recorded { source } => {
                o.insert("source".into(), json!(source));
            }
            FigureProvenance::Predicted { model, fidelity } => {
                o.insert("model".into(), json!(model));
                o.insert("fidelity".into(), json!(fidelity));
            }
            FigureProvenance::Unknown { why } => {
                o.insert("why".into(), json!(why));
            }
        }
        Value::Object(o)
    }
}

/// One figure: a value (`None`: unknown) in a unit, with where it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct Figure {
    pub value: Option<f64>,
    pub unit: String,
    pub provenance: FigureProvenance,
}

impl Figure {
    pub fn new(value: Option<f64>, unit: impl Into<String>, provenance: FigureProvenance) -> Figure {
        Figure { value, unit: unit.into(), provenance }
    }

    /// An unknown figure in `unit`, saying why.
    pub fn unknown(unit: impl Into<String>, why: impl Into<String>) -> Figure {
        Figure { value: None, unit: unit.into(), provenance: FigureProvenance::Unknown { why: why.into() } }
    }

    pub fn to_json(&self) -> Value {
        json!({"value": self.value, "unit": self.unit, "provenance": self.provenance.to_json()})
    }
}

/// What a node or an edge costs (docs/102 §7.3): compute, memory per tier,
/// bandwidth per link class, latency per promise word, money per hour,
/// energy. Every figure names its provenance.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DemandVector {
    pub compute: Option<Figure>,
    /// Tier (`device`, `host`, …) → figure.
    pub memory: BTreeMap<String, Figure>,
    /// Link class → figure.
    pub bandwidth: BTreeMap<String, Figure>,
    /// Promise word (`first-reply-within`, …) → figure.
    pub latency: BTreeMap<String, Figure>,
    pub money_per_hour: Option<Figure>,
    pub energy: Option<Figure>,
}

impl DemandVector {
    /// Whether it holds no figure at all.
    pub fn is_empty(&self) -> bool {
        self.compute.is_none()
            && self.memory.is_empty()
            && self.bandwidth.is_empty()
            && self.latency.is_empty()
            && self.money_per_hour.is_none()
            && self.energy.is_none()
    }

    /// Every figure, as `(term, figure)` — `compute`, `memory.<tier>`,
    /// `bandwidth.<class>`, `latency.<word>`, `money-per-hour`, `energy` —
    /// in that order, each map in key order.
    pub fn figures(&self) -> Vec<(String, &Figure)> {
        let mut out = Vec::new();
        if let Some(f) = &self.compute {
            out.push(("compute".to_string(), f));
        }
        for (k, f) in &self.memory {
            out.push((format!("memory.{k}"), f));
        }
        for (k, f) in &self.bandwidth {
            out.push((format!("bandwidth.{k}"), f));
        }
        for (k, f) in &self.latency {
            out.push((format!("latency.{k}"), f));
        }
        if let Some(f) = &self.money_per_hour {
            out.push(("money-per-hour".to_string(), f));
        }
        if let Some(f) = &self.energy {
            out.push(("energy".to_string(), f));
        }
        out
    }

    pub fn to_json(&self) -> Value {
        let map = |m: &BTreeMap<String, Figure>| m.iter().map(|(k, f)| (k.clone(), f.to_json())).collect::<Map<_, _>>();
        json!({
            "compute": self.compute.as_ref().map(Figure::to_json),
            "memory": map(&self.memory),
            "bandwidth": map(&self.bandwidth),
            "latency": map(&self.latency),
            "money-per-hour": self.money_per_hour.as_ref().map(Figure::to_json),
            "energy": self.energy.as_ref().map(Figure::to_json),
        })
    }
}

// ---------------------------------------------------------------------------
// Nodes, hyperedges, lowerings, choices.

/// A typed port (docs/102 §7.2): a payload type with typed attributes and a
/// cadence. Two ports meet when type and attributes are equal, or an
/// enforcer node sits between (V19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
    pub name: String,
    pub direction: Direction,
    pub payload: String,
    pub cadence: Option<String>,
    pub attrs: BTreeMap<String, String>,
    /// The fingerprint of what crosses the port, when the resolved
    /// deployment states one.
    pub fingerprint: Option<String>,
}

impl Port {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "direction": self.direction.word(),
            "payload": self.payload,
            "cadence": self.cadence,
            "attrs": self.attrs,
            "fingerprint": self.fingerprint,
        })
    }
}

/// An L0 node's reference into a workspace: never a copy of it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Reference {
    pub workspace: String,
    /// The canonical dotted path into the loaded workspace
    /// (`agents.solver`, `loops.<loop>.steps.<stage>`).
    pub path: String,
    /// `sha256:` of the loaded workspace.
    pub digest: String,
}

impl Reference {
    pub fn to_json(&self) -> Value {
        json!({"workspace": self.workspace, "path": self.path, "digest": self.digest})
    }
}

/// Where a node (or an edge) came from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeProvenance {
    /// `deployment.yaml:7:3`, or the spec path, when it was written.
    pub spec: Option<String>,
    /// `<package>@<version>#<digest>` it was merged from.
    pub package: Option<String>,
    pub reference: Option<Reference>,
    /// The file it was observed in (`observed:<file>`).
    pub observed: Option<String>,
}

impl NodeProvenance {
    pub fn to_json(&self) -> Value {
        json!({
            "spec": self.spec,
            "package": self.package,
            "reference": self.reference.as_ref().map(Reference::to_json),
            "observed": self.observed,
        })
    }
}

/// Whether a node renders on one target, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Legal {
    Renders,
    /// Through a reference decomposition: the rewrite whose `decomposes:`
    /// names the node's op.
    Decomposes { rewrite: String },
    /// A best-effort path the target leaves out.
    Unrendered { why: String },
    /// The target refused it under `rule`.
    Refused { rule: String },
    /// A plugin op with no decomposition: it renders only through its
    /// engine's settings.
    Opaque,
}

impl Legal {
    pub const WORDS: &'static [&'static str] = &["renders", "decomposes", "unrendered", "refused", "opaque"];

    pub fn word(&self) -> &'static str {
        match self {
            Legal::Renders => "renders",
            Legal::Decomposes { .. } => "decomposes",
            Legal::Unrendered { .. } => "unrendered",
            Legal::Refused { .. } => "refused",
            Legal::Opaque => "opaque",
        }
    }
}

/// A node's legality on one render target (and mode).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Legality {
    pub target: String,
    pub mode: Option<String>,
    pub legal: Legal,
}

impl Legality {
    /// `{target, mode, legal}` and the variant's own field (`rewrite`, `why`
    /// or `rule`) after them.
    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("target".into(), json!(self.target));
        o.insert("mode".into(), json!(self.mode));
        o.insert("legal".into(), json!(self.legal.word()));
        match &self.legal {
            Legal::Decomposes { rewrite } => {
                o.insert("rewrite".into(), json!(rewrite));
            }
            Legal::Unrendered { why } => {
                o.insert("why".into(), json!(why));
            }
            Legal::Refused { rule } => {
                o.insert("rule".into(), json!(rule));
            }
            Legal::Renders | Legal::Opaque => {}
        }
        Value::Object(o)
    }
}

/// The attributes a node's signature leaves out: the fields-table rows it
/// holds for the lift (`spec`, `crate::invariants::structure::SPEC_ATTR`)
/// and the decisions filed beside them, which are rows of the table too.
pub const SIGNED_OUT: &[&str] = &["spec", "decided"];

/// One node of the IR, at any level.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// Stable: `<d>#work/<w>`, `<d>#pool/<p>`, … (the resolved deployment's
    /// id where one exists); L0 `<workspace>@ws#<path>`; L1
    /// `<workspace>@ws#call/<agent>/<model>`; L5 `<d>#pool/<p>/model/<part>`;
    /// L6 `<d>#pool/<p>/graphs`, `<d>#pool/<p>/kernel/<name>`. Never a list
    /// position.
    pub id: String,
    /// `sha256:` over the node's JSON without `id`, `sig`, `provenance` and
    /// `legality` ([`Node::signature`]); set by [`Ir::sign`].
    pub sig: String,
    pub level: Level,
    /// `serving`, `agent`, or `plugin:<record>`.
    pub namespace: String,
    /// A row of `spec/kernel.yaml`, or `plugin:<record>/<name>`.
    pub op: String,
    /// A work kind, a loop stage's `does`, a member's role.
    pub kind: Option<String>,
    pub status: Status,
    pub interfaces: Vec<Interface>,
    pub ports: Vec<Port>,
    pub attrs: BTreeMap<String, Value>,
    pub demand: DemandVector,
    /// The answer class it keeps (`exact`, `exact-up-to-numerics`, …).
    pub answers: Option<String>,
    /// The origin labels its outputs carry (V14).
    pub origin: Vec<String>,
    pub provenance: NodeProvenance,
    pub legality: Vec<Legality>,
}

impl Node {
    /// A node with nothing but its identity, level, namespace, op and status.
    pub fn new(id: impl Into<String>, level: Level, namespace: impl Into<String>, op: impl Into<String>, status: Status) -> Node {
        Node {
            id: id.into(),
            sig: String::new(),
            level,
            namespace: namespace.into(),
            op: op.into(),
            kind: None,
            status,
            interfaces: Vec::new(),
            ports: Vec::new(),
            attrs: BTreeMap::new(),
            demand: DemandVector::default(),
            answers: None,
            origin: Vec::new(),
            provenance: NodeProvenance::default(),
            legality: Vec::new(),
        }
    }

    /// What the signature is taken over: every field but `id`, `sig`,
    /// `provenance` and `legality`, lists sorted — and of the attributes,
    /// only the element's own declared content: never an `observed.*`
    /// attribute (what a target said of it moves, and it is not the
    /// element), and never the fields-table rows it holds for the lift
    /// ([`SIGNED_OUT`]: the route holds every row no other node does, so a
    /// description would move it).
    fn content(&self) -> Map<String, Value> {
        self.content_with(true)
    }

    /// [`Node::content`], or with `signed` false every attribute as held
    /// (what the JSON prints).
    fn content_with(&self, signed: bool) -> Map<String, Value> {
        let mut interfaces = self.interfaces.clone();
        interfaces.sort();
        interfaces.dedup();
        let mut ports: Vec<&Port> = self.ports.iter().collect();
        ports.sort_by(|a, b| (a.direction, &a.name).cmp(&(b.direction, &b.name)));
        let origin: BTreeSet<&String> = self.origin.iter().collect();
        let mut o = Map::new();
        o.insert("level".into(), json!(self.level.word()));
        o.insert("namespace".into(), json!(self.namespace));
        o.insert("op".into(), json!(self.op));
        o.insert("kind".into(), json!(self.kind));
        o.insert("status".into(), json!(self.status.word()));
        o.insert("interfaces".into(), json!(interfaces.iter().map(|i| i.word()).collect::<Vec<_>>()));
        o.insert("ports".into(), Value::Array(ports.iter().map(|p| p.to_json()).collect()));
        if signed {
            let own: BTreeMap<&String, &Value> =
                self.attrs.iter().filter(|(k, _)| !k.starts_with("observed.") && !SIGNED_OUT.contains(&k.as_str())).collect();
            o.insert("attrs".into(), json!(own));
        } else {
            o.insert("attrs".into(), json!(self.attrs));
        }
        o.insert("demand".into(), self.demand.to_json());
        o.insert("answers".into(), json!(self.answers));
        o.insert("origin".into(), json!(origin));
        o
    }

    /// `sha256:` over the node's content ([`Node::sig`]).
    pub fn signature(&self) -> String {
        digest_of(&Value::Object(self.content()))
    }

    /// `{id, sig, level, namespace, op, kind, status, interfaces, ports,
    /// attrs, demand, answers, origin, provenance, legality}`; interfaces in
    /// kernel order, ports by direction then name, origin sorted, legality by
    /// target then mode.
    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("id".into(), json!(self.id));
        o.insert("sig".into(), json!(self.sig));
        for (k, v) in self.content_with(false) {
            o.insert(k, v);
        }
        o.insert("provenance".into(), self.provenance.to_json());
        let mut legality: Vec<&Legality> = self.legality.iter().collect();
        legality.sort_by(|a, b| (&a.target, &a.mode).cmp(&(&b.target, &b.mode)));
        o.insert("legality".into(), Value::Array(legality.iter().map(|l| l.to_json()).collect()));
        Value::Object(o)
    }
}

/// One hyperedge of the IR.
#[derive(Debug, Clone, PartialEq)]
pub struct Hyperedge {
    pub id: String,
    pub kind: EdgeKind,
    /// For `dataflow`: `cut`, `keep` or `unit`.
    pub family: Option<String>,
    /// For `control`.
    pub control: Option<Control>,
    /// Role (`src`, `dst`, `members`, …) → node ids.
    pub pins: BTreeMap<String, Vec<String>>,
    pub cadence: Option<String>,
    /// For `within-domain`, the containment level is an attr; this is the IR
    /// level the edge lives at, when it is one level's.
    pub level: Option<Level>,
    pub attrs: BTreeMap<String, Value>,
    pub demand: DemandVector,
    pub provenance: NodeProvenance,
}

impl Hyperedge {
    pub fn new(id: impl Into<String>, kind: EdgeKind) -> Hyperedge {
        Hyperedge {
            id: id.into(),
            kind,
            family: None,
            control: None,
            pins: BTreeMap::new(),
            cadence: None,
            level: None,
            attrs: BTreeMap::new(),
            demand: DemandVector::default(),
            provenance: NodeProvenance::default(),
        }
    }

    /// Every node id it pins, sorted, once each.
    pub fn pinned(&self) -> Vec<&str> {
        let set: BTreeSet<&str> = self.pins.values().flatten().map(String::as_str).collect();
        set.into_iter().collect()
    }

    /// `{id, kind, family, control, pins, cadence, level, attrs, demand,
    /// provenance}`; each pin's list sorted.
    pub fn to_json(&self) -> Value {
        let pins: Map<String, Value> = self
            .pins
            .iter()
            .map(|(k, v)| {
                let mut v = v.clone();
                v.sort();
                (k.clone(), json!(v))
            })
            .collect();
        json!({
            "id": self.id,
            "kind": self.kind.word(),
            "family": self.family,
            "control": self.control.map(Control::word),
            "pins": pins,
            "cadence": self.cadence,
            "level": self.level.map(Level::word),
            "attrs": self.attrs,
            "demand": self.demand.to_json(),
            "provenance": self.provenance.to_json(),
        })
    }
}

/// One `realised-by` link: `from` is realised by every node of `to`.
#[derive(Debug, Clone, PartialEq)]
pub struct Lowering {
    pub id: String,
    pub from: String,
    pub to: Vec<String>,
    /// The levels between `from` and `to` it skips, recorded as empty.
    pub skipped: Vec<Level>,
    pub obligation: Obligation,
    /// The facts it relies on.
    pub assumes: Vec<String>,
    /// V15: an agent ceiling word → the meter that reports it per attempt.
    pub meters: BTreeMap<String, String>,
    /// V14: an origin label of `from`'s outputs → the label realising
    /// outputs carry.
    pub origin: BTreeMap<String, String>,
    /// V14: the nodes of `to` whose outputs are the lowering's answer (a
    /// route's `answers-from` work, a served loop's answering work). Empty:
    /// every node of `to` answers.
    pub answered_by: Vec<String>,
    /// V15: the ceilings the agent keeps counting itself, so no meter of
    /// the realising form carries them (a tool call is never lowered past
    /// L1). Structured, never read from `assumes`.
    pub agent_counts: Vec<String>,
}

impl Lowering {
    pub fn new(id: impl Into<String>, from: impl Into<String>, to: Vec<String>, obligation: Obligation) -> Lowering {
        Lowering {
            id: id.into(),
            from: from.into(),
            to,
            skipped: Vec::new(),
            obligation,
            assumes: Vec::new(),
            meters: BTreeMap::new(),
            origin: BTreeMap::new(),
            answered_by: Vec::new(),
            agent_counts: Vec::new(),
        }
    }

    /// The nodes whose outputs are its answer: [`Lowering::answered_by`],
    /// or every node of `to` when it names none.
    pub fn answering(&self) -> Vec<&String> {
        let mut v: Vec<&String> = if self.answered_by.is_empty() { self.to.iter().collect() } else { self.answered_by.iter().collect() };
        v.sort();
        v.dedup();
        v
    }

    /// `{id, from, to, skipped, obligation, within, assumes, meters,
    /// origin, answered-by, agent-counts}`; lists sorted, `skipped` in level
    /// order.
    pub fn to_json(&self) -> Value {
        let mut to = self.to.clone();
        to.sort();
        let mut skipped = self.skipped.clone();
        skipped.sort();
        let mut assumes = self.assumes.clone();
        assumes.sort();
        let mut answered_by = self.answered_by.clone();
        answered_by.sort();
        answered_by.dedup();
        let mut agent_counts = self.agent_counts.clone();
        agent_counts.sort();
        agent_counts.dedup();
        let within = match self.obligation {
            Obligation::RefinesWithin(e) => Some(e),
            _ => None,
        };
        json!({
            "id": self.id,
            "from": self.from,
            "to": to,
            "skipped": skipped.iter().map(|l| l.word()).collect::<Vec<_>>(),
            "obligation": self.obligation.word(),
            "within": within,
            "assumes": assumes,
            "meters": self.meters,
            "origin": self.origin,
            "answered-by": answered_by,
            "agent-counts": agent_counts,
        })
    }
}

/// One candidate of a choice node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alternative {
    pub index: usize,
    /// The value as written (`pd-split@2`, `served by <deployment>`).
    pub value: String,
    /// The lowering it stands for, when the IR holds one.
    pub lowering: Option<String>,
    pub legal: bool,
    /// Why it is not legal, or why it lost.
    pub why: Option<String>,
}

impl Alternative {
    pub fn to_json(&self) -> Value {
        json!({"index": self.index, "value": self.value, "lowering": self.lowering, "legal": self.legal, "why": self.why})
    }
}

/// An or-node over candidate lowerings (docs/102 §7.3). The chosen index has
/// one writer: the `decided:` entry at `decided`, or a binding's `served-as`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub level: Level,
    /// The node id it is a choice at.
    pub at: String,
    /// The `decided.<path>` that writes the chosen index, when one does.
    pub decided: Option<String>,
    pub alternatives: Vec<Alternative>,
    pub chosen: Option<usize>,
}

impl Choice {
    /// `{id, level, at, decided, alternatives, chosen}`; alternatives by
    /// index.
    pub fn to_json(&self) -> Value {
        let mut alts: Vec<&Alternative> = self.alternatives.iter().collect();
        alts.sort_by_key(|a| a.index);
        json!({
            "id": self.id,
            "level": self.level.word(),
            "at": self.at,
            "decided": self.decided,
            "alternatives": alts.iter().map(|a| a.to_json()).collect::<Vec<_>>(),
            "chosen": self.chosen,
        })
    }
}

// ---------------------------------------------------------------------------
// Versions, key, the IR.

/// The IR version and each op namespace's version an IR was written in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Versions {
    pub ir: u32,
    /// `serving`, `agent`, `plugin:<record>` → version.
    pub namespaces: BTreeMap<String, u32>,
}

impl Versions {
    /// What this build writes: [`IR_VERSION`] and `spec/serving-ir.yaml`
    /// `namespaces:`.
    pub fn current() -> Versions {
        Versions { ir: IR_VERSION, namespaces: namespaces() }
    }

    pub fn to_json(&self) -> Value {
        json!({"ir": self.ir, "namespaces": self.namespaces})
    }
}

/// What an IR is keyed by: the deployment's digest, its lock's digest
/// (`None` when unlocked), and the digest of every other input it was built
/// from (`inputs`: the render targets asked for, the observed state,
/// `describe`, the profile, the workspace and its demand — `None` when it
/// was built from the deployment and its lock alone), so one key names one
/// IR. A proposal's base is a revision: `inputs` there is the digest of the
/// workspace a binding or workspace patch was made against, and `None` for
/// any other patch ([`Key::revision`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub spec: String,
    pub lock: Option<String>,
    pub inputs: Option<String>,
}

/// The first twelve hex digits of a digest.
pub fn short_hex(d: &str) -> String {
    d.strip_prefix("sha256:").unwrap_or(d).chars().take(12).collect::<String>()
}

impl Key {
    /// Whether it names no base at all.
    pub fn is_empty(&self) -> bool {
        self.spec.trim().is_empty()
    }

    /// The revision alone: the spec and the lock, no other input.
    pub fn revision(&self) -> Key {
        Key { spec: self.spec.clone(), lock: self.lock.clone(), inputs: None }
    }

    /// The artefact's file name: `ir-<spec 12 hex>-<lock 12 hex|unlocked>.json`,
    /// with `-<inputs 12 hex>` before `.json` when other inputs were read.
    pub fn artefact_name(&self) -> String {
        let inputs = self.inputs.as_deref().map(|i| format!("-{}", short_hex(i))).unwrap_or_default();
        format!("ir-{}-{}{inputs}.json", short_hex(&self.spec), self.lock.as_deref().map_or_else(|| "unlocked".to_string(), short_hex))
    }

    /// `<spec>@<lock|unlocked>`, as `--head` is written, then `+<inputs>`
    /// when it has other inputs.
    pub fn text(&self) -> String {
        let inputs = self.inputs.as_deref().map(|i| format!("+{i}")).unwrap_or_default();
        format!("{}@{}{inputs}", self.spec, self.lock.as_deref().unwrap_or("unlocked"))
    }

    /// `{spec, lock}`, and `inputs` when it has other inputs.
    pub fn to_json(&self) -> Value {
        match &self.inputs {
            None => json!({"spec": self.spec, "lock": self.lock}),
            Some(i) => json!({"spec": self.spec, "lock": self.lock, "inputs": i}),
        }
    }
}

/// The optimiser IR of one deployment (and, with a workspace, the agents
/// bound to it).
#[derive(Debug, Clone, PartialEq)]
pub struct Ir {
    pub versions: Versions,
    pub key: Key,
    pub deployment: String,
    pub nodes: Vec<Node>,
    pub hyperedges: Vec<Hyperedge>,
    pub lowerings: Vec<Lowering>,
    pub choices: Vec<Choice>,
    /// What the builder and the invariants refused, inside the IR.
    pub refusals: Vec<Refusal>,
    pub notes: Vec<String>,
}

impl Ir {
    /// An empty IR of `deployment` under `key`, at this build's versions.
    pub fn new(deployment: impl Into<String>, key: Key) -> Ir {
        Ir {
            versions: Versions::current(),
            key,
            deployment: deployment.into(),
            nodes: Vec::new(),
            hyperedges: Vec::new(),
            lowerings: Vec::new(),
            choices: Vec::new(),
            refusals: Vec::new(),
            notes: Vec::new(),
        }
    }

    /// Every node's `sig` set from its content.
    pub fn sign(&mut self) {
        for n in &mut self.nodes {
            n.sig = n.signature();
        }
    }

    /// Nodes, hyperedges, lowerings and choices by id; refusals by rule,
    /// path and fact; notes sorted, once each.
    pub fn sort(&mut self) {
        self.nodes.sort_by(|a, b| a.id.cmp(&b.id));
        self.hyperedges.sort_by(|a, b| a.id.cmp(&b.id));
        self.lowerings.sort_by(|a, b| a.id.cmp(&b.id));
        self.choices.sort_by(|a, b| a.id.cmp(&b.id));
        self.refusals.sort_by(|a, b| (a.rule, &a.path, &a.fact).cmp(&(b.rule, &b.path, &b.fact)));
        self.refusals.dedup();
        self.notes.sort();
        self.notes.dedup();
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn hyperedge(&self, id: &str) -> Option<&Hyperedge> {
        self.hyperedges.iter().find(|h| h.id == id)
    }

    pub fn lowering(&self, id: &str) -> Option<&Lowering> {
        self.lowerings.iter().find(|l| l.id == id)
    }

    pub fn choice(&self, id: &str) -> Option<&Choice> {
        self.choices.iter().find(|c| c.id == id)
    }

    /// The reverse trace: every lowering `id` takes part in realising (its
    /// `to` holds `id`), sorted by id.
    pub fn realising(&self, id: &str) -> Vec<&Lowering> {
        let mut v: Vec<&Lowering> = self.lowerings.iter().filter(|l| l.to.iter().any(|t| t == id)).collect();
        v.sort_by(|a, b| a.id.cmp(&b.id));
        v
    }

    /// Every lowering that realises `id` (its `from` is `id`), sorted by id.
    pub fn realised_by(&self, id: &str) -> Vec<&Lowering> {
        let mut v: Vec<&Lowering> = self.lowerings.iter().filter(|l| l.from == id).collect();
        v.sort_by(|a, b| a.id.cmp(&b.id));
        v
    }

    /// The nodes at one level, sorted by id.
    pub fn at_level(&self, level: Level) -> Vec<&Node> {
        let mut v: Vec<&Node> = self.nodes.iter().filter(|n| n.level == level).collect();
        v.sort_by(|a, b| a.id.cmp(&b.id));
        v
    }

    /// Everything but `digest`, keys in their order, every list sorted.
    fn body(&self) -> Map<String, Value> {
        let mut nodes: Vec<&Node> = self.nodes.iter().collect();
        nodes.sort_by(|a, b| a.id.cmp(&b.id));
        let mut edges: Vec<&Hyperedge> = self.hyperedges.iter().collect();
        edges.sort_by(|a, b| a.id.cmp(&b.id));
        let mut lowerings: Vec<&Lowering> = self.lowerings.iter().collect();
        lowerings.sort_by(|a, b| a.id.cmp(&b.id));
        let mut choices: Vec<&Choice> = self.choices.iter().collect();
        choices.sort_by(|a, b| a.id.cmp(&b.id));
        let notes: BTreeSet<&String> = self.notes.iter().collect();
        let mut o = Map::new();
        o.insert("versions".into(), self.versions.to_json());
        o.insert("key".into(), self.key.to_json());
        o.insert("deployment".into(), json!(self.deployment));
        o.insert("nodes".into(), Value::Array(nodes.iter().map(|n| n.to_json()).collect()));
        o.insert("hyperedges".into(), Value::Array(edges.iter().map(|h| h.to_json()).collect()));
        o.insert("lowerings".into(), Value::Array(lowerings.iter().map(|l| l.to_json()).collect()));
        o.insert("choices".into(), Value::Array(choices.iter().map(|c| c.to_json()).collect()));
        o.insert("refusals".into(), pact_control::change::refusals_json(&self.refusals));
        o.insert("notes".into(), json!(notes));
        o
    }

    /// `sha256:` over the canonical form of [`Ir::to_json`] without
    /// `digest`.
    pub fn digest(&self) -> String {
        digest_of(&Value::Object(self.body()))
    }

    /// `{versions, key, deployment, digest, nodes, hyperedges, lowerings,
    /// choices, refusals, notes}`.
    pub fn to_json(&self) -> Value {
        let body = self.body();
        let digest = digest_of(&Value::Object(body.clone()));
        let mut o = Map::new();
        for (k, v) in body {
            if k == "nodes" {
                o.insert("digest".into(), json!(digest));
            }
            o.insert(k, v);
        }
        Value::Object(o)
    }
}

// ---------------------------------------------------------------------------
// Admission.

/// What a consumer of the IR reads: the IR version and each op namespace at
/// its version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reads {
    /// Who reads (`propose`, `plan`, `pact ir --check`), for the refusal.
    pub consumer: String,
    pub ir: u32,
    pub namespaces: BTreeMap<String, u32>,
}

impl Reads {
    /// What this build's consumers read: [`Versions::current`].
    pub fn current(consumer: &str) -> Reads {
        let v = Versions::current();
        Reads { consumer: consumer.to_string(), ir: v.ir, namespaces: v.namespaces }
    }

    /// [`Reads::current`] and, besides, every plugin namespace the
    /// catalogue's engine-plugin records register (`plugin:<record>`, at the
    /// version of the ops the record adds, [`plugin_ops_version`]): a plugin
    /// op is opaque to a consumer — it reads its ports and demand, never
    /// what it computes — so a consumer reads every plugin the catalogue
    /// holds, at the version its record says.
    pub fn with_plugins(consumer: &str, cat: &pact_loader::serving::Catalogue) -> Reads {
        let mut r = Reads::current(consumer);
        for name in cat.subject("engine-plugins").map(|m| m.keys().cloned().collect::<Vec<_>>()).unwrap_or_default() {
            r.namespaces.insert(format!("plugin:{name}"), plugin_ops_version(cat, &name));
        }
        r
    }
}

/// The version of the ops an engine-plugin record adds to the IR: its
/// `ops-version:` (absent means 1) — never its build's version, which moves
/// with every release whether its ops change or not.
pub fn plugin_ops_version(cat: &pact_loader::serving::Catalogue, record: &str) -> u32 {
    cat.records("engine-plugins", record)
        .and_then(|r| r.get("ops-version"))
        .and_then(pact_loader::serving::text_of)
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(1)
}

/// The refusals of an IR a consumer does not read
/// ([`AN_IR_THIS_CONSUMER_DOES_NOT_READ`]): one when the IR's version is not
/// the one it reads, one per namespace the IR states (or a node of it uses)
/// that the consumer does not list, and one per namespace it lists at
/// another version. Empty: the consumer may read it. Sorted by namespace.
///
/// Held by `crates/pact-ir/tests/foundation_the_ir_contracts_hold.rs`
/// (`the_ir_admits_only_what_a_consumer_reads`, mutations measured there).
pub fn admit(ir: &Ir, reads: &Reads) -> Vec<Refusal> {
    let mut out = Vec::new();
    let consumer = &reads.consumer;
    if ir.versions.ir != reads.ir {
        out.push(Refusal::new(
            AN_IR_THIS_CONSUMER_DOES_NOT_READ,
            format!("The IR of '{}' is written in IR version {}", ir.deployment, ir.versions.ir),
            format!("IR version {}, which {consumer} reads", reads.ir),
            format!("IR version {}", ir.versions.ir),
            format!("Rebuild the IR with the `pact` {consumer} belongs to, or read it with one that reads IR version {}.", ir.versions.ir),
        ));
    }
    let mut used: BTreeMap<&str, Option<u32>> = ir.versions.namespaces.iter().map(|(k, v)| (k.as_str(), Some(*v))).collect();
    for n in &ir.nodes {
        used.entry(n.namespace.as_str()).or_insert(None);
    }
    for (ns, version) in used {
        match (reads.namespaces.get(ns), version) {
            (None, _) => out.push(
                Refusal::new(
                    AN_IR_THIS_CONSUMER_DOES_NOT_READ,
                    format!("The IR of '{}' uses ops of the namespace '{ns}'", ir.deployment),
                    format!("a namespace {consumer} reads"),
                    format!("{consumer} reads {}", words(reads.namespaces.keys())),
                    format!("Use a {consumer} that reads '{ns}', or leave out what puts its ops in the IR."),
                )
                .on(ns.to_string()),
            ),
            (Some(r), Some(v)) if *r != v => out.push(
                Refusal::new(
                    AN_IR_THIS_CONSUMER_DOES_NOT_READ,
                    format!("The IR of '{}' writes the namespace '{ns}' at version {v}", ir.deployment),
                    format!("'{ns}' at version {r}, which {consumer} reads"),
                    format!("'{ns}' at version {v}"),
                    format!("Rebuild the IR, or use a {consumer} that reads '{ns}' at version {v}."),
                )
                .on(ns.to_string()),
            ),
            _ => {}
        }
    }
    out
}

fn words<'a>(it: impl Iterator<Item = &'a String>) -> String {
    let v: Vec<String> = it.map(|w| format!("'{w}'")).collect();
    if v.is_empty() { "nothing".to_string() } else { v.join(", ") }
}

/// `plugin:<record>/<name>` as `(record, name)`; `None` for a kernel row.
pub fn plugin_op(op: &str) -> Option<(&str, &str)> {
    op.strip_prefix("plugin:")?.split_once('/').filter(|(r, n)| !r.is_empty() && !n.is_empty())
}

// ---------------------------------------------------------------------------
// `spec/serving-ir.yaml`, and the op rows of `spec/kernel.yaml`.

/// `spec/serving-ir.yaml` as compiled into `pact`.
pub const SPEC_SERVING_IR: &str = include_str!("../../../../spec/serving-ir.yaml");
/// `spec/kernel.yaml` as compiled into `pact` (its `ops:` rows and their
/// `ir-interfaces:` column).
pub const SPEC_KERNEL: &str = include_str!("../../../../spec/kernel.yaml");

/// `spec/serving-ir.yaml`, read. `None` only if the compiled-in file does not
/// parse, which a test rules out.
pub fn table() -> Option<pact_doc::Node> {
    pact_doc::parse_yaml(SPEC_SERVING_IR, camino::Utf8Path::new("spec/serving-ir.yaml")).ok()
}

/// The table as JSON, read once per process (the file is compiled in, so
/// every read would give the same value).
fn table_json() -> &'static Value {
    static TABLE: OnceLock<Value> = OnceLock::new();
    TABLE.get_or_init(|| table().map(|t| t.to_json()).unwrap_or(Value::Null))
}

fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(if *b { "yes" } else { "no" }.to_string()),
        _ => None,
    }
}

fn texts(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(a)) => a.iter().filter_map(text).collect(),
        Some(other) => text(other).into_iter().collect(),
        None => Vec::new(),
    }
}

fn rows(section: &str) -> Vec<Value> {
    table_json().get(section).and_then(Value::as_array).cloned().unwrap_or_default()
}

fn field(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(text)
}

/// `namespaces:`: op namespace → version.
pub fn namespaces() -> BTreeMap<String, u32> {
    table_json()
        .get("namespaces")
        .and_then(Value::as_object)
        .map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), u32::try_from(v.as_u64()?).ok()?))).collect())
        .unwrap_or_default()
}

/// One row of `levels:`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelRow {
    pub level: Level,
    pub status: Status,
    pub from: String,
}

/// `levels:`, in the order written (lowering order, then R and O). A row
/// whose level or status is no word of this build is left out (a test holds
/// that none is).
pub fn levels() -> Vec<LevelRow> {
    rows("levels")
        .iter()
        .filter_map(|r| {
            Some(LevelRow {
                level: Level::from_word(&field(r, "level")?)?,
                status: Status::from_word(&field(r, "status")?)?,
                from: field(r, "from").unwrap_or_default(),
            })
        })
        .collect()
}

/// One row of `spec-to-ir:` (docs/102 §7.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecToIr {
    /// A dotted path, `*` for one name.
    pub spec: String,
    pub level: Option<Level>,
    pub op: Option<String>,
    pub edge: Option<EdgeKind>,
    pub control: Option<Control>,
    pub attr: Option<String>,
    /// For an `attr` row: the pattern of the node row the attribute is of.
    pub of: Option<String>,
    pub choice: bool,
}

impl SpecToIr {
    /// How many segments the pattern has.
    pub fn len(&self) -> usize {
        self.spec.split('.').count()
    }

    /// Whether the pattern is empty (never, in the table).
    pub fn is_empty(&self) -> bool {
        self.spec.trim().is_empty()
    }

    /// Whether the pattern is a prefix of `path`, segment by segment, `*`
    /// matching any one segment.
    pub fn matches(&self, path: &str) -> bool {
        let pattern: Vec<&str> = self.spec.split('.').collect();
        let path: Vec<&str> = path.split('.').collect();
        pattern.len() <= path.len() && pattern.iter().zip(&path).all(|(p, s)| *p == "*" || p == s)
    }
}

/// `spec-to-ir:`, in the order written.
pub fn spec_to_ir() -> Vec<SpecToIr> {
    rows("spec-to-ir")
        .iter()
        .filter_map(|r| {
            Some(SpecToIr {
                spec: field(r, "spec")?,
                level: field(r, "level").and_then(|l| Level::from_word(&l)),
                op: field(r, "op"),
                edge: field(r, "edge").and_then(|e| EdgeKind::from_word(&e)),
                control: field(r, "control").and_then(|c| Control::from_word(&c)),
                attr: field(r, "attr"),
                of: field(r, "of"),
                choice: field(r, "choice").is_some_and(|c| c == "yes" || c == "true"),
            })
        })
        .collect()
}

/// The row of `spec-to-ir:` a spec path is: of the rows whose pattern is a
/// prefix of it, the one with the most segments; between equal lengths, the
/// first written. `None`: no row covers it.
pub fn spec_row(path: &str) -> Option<SpecToIr> {
    let mut best: Option<SpecToIr> = None;
    for row in spec_to_ir() {
        if row.matches(path) && best.as_ref().is_none_or(|b| row.len() > b.len()) {
            best = Some(row);
        }
    }
    best
}

/// One row of `agent-ops:` (the L0 vocabulary).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentOp {
    /// `agent`, `loop-stage`, `workflow-step`, `tool`, `together`,
    /// `waits-for`, `then`, `at-most`.
    pub element: String,
    pub op: Option<String>,
    pub edge: Option<EdgeKind>,
    pub control: Option<Control>,
}

/// `agent-ops:`, in the order written.
pub fn agent_ops() -> Vec<AgentOp> {
    rows("agent-ops")
        .iter()
        .filter_map(|r| {
            Some(AgentOp {
                element: field(r, "element")?,
                op: field(r, "op"),
                edge: field(r, "edge").and_then(|e| EdgeKind::from_word(&e)),
                control: field(r, "control").and_then(|c| Control::from_word(&c)),
            })
        })
        .collect()
}

/// `ceilings:` (V15): an agent's ceiling word → the meter a lowering reports
/// it in, per attempt.
pub fn ceilings() -> BTreeMap<String, String> {
    table_json()
        .get("ceilings")
        .and_then(Value::as_object)
        .map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), text(v)?))).collect())
        .unwrap_or_default()
}

/// One row of `proposal-targets:` (docs/102 §7.5's last table).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalTargetRow {
    pub levels: Vec<Level>,
    pub into: Vec<crate::rewrite::Into>,
    /// `agent-owner`, `field-owner` or `platform-team`.
    pub merged_by: String,
    /// `no`, or `tuned-and-free`.
    pub auto_accept: String,
}

/// `proposal-targets:`, in the order written.
pub fn proposal_targets() -> Vec<ProposalTargetRow> {
    rows("proposal-targets")
        .iter()
        .map(|r| ProposalTargetRow {
            levels: texts(r.get("levels")).iter().filter_map(|l| Level::from_word(l)).collect(),
            into: texts(r.get("into")).iter().filter_map(|i| crate::rewrite::Into::from_word(i)).collect(),
            merged_by: field(r, "merged-by").unwrap_or_default(),
            auto_accept: field(r, "auto-accept").unwrap_or_default(),
        })
        .collect()
}

/// `backoff:`: the ledger's back-off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backoff {
    pub first: std::time::Duration,
    pub factor: u32,
    pub at_most: std::time::Duration,
}

/// `backoff:`, read; `None` if a length does not read (a test rules it out).
pub fn backoff() -> Option<Backoff> {
    let b = table_json().get("backoff").cloned()?;
    Some(Backoff {
        first: pact_control::duration(&field(&b, "first")?)?,
        factor: u32::try_from(b.get("factor")?.as_u64()?).ok()?,
        at_most: pact_control::duration(&field(&b, "at-most")?)?,
    })
}

/// `worth-it-over-default:`.
pub fn worth_it_over_default() -> Option<f64> {
    table_json().get("worth-it-over-default").and_then(Value::as_f64)
}

/// One row of `predictors:` (D9): the only things that predict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PredictorRow {
    pub name: String,
    pub version: u32,
    pub fidelity: String,
    pub reads: Vec<String>,
    /// The deployment's field paths it reads (`*` one name, as
    /// `spec-to-ir` writes them): a patch moves its prediction only through
    /// one of these, so a prediction holds a patch's margin only when the
    /// patch writes one ([`PredictorRow::reads_any`]).
    pub reads_fields: Vec<String>,
}

impl PredictorRow {
    /// `<name>@<version>`, what a prediction's `model` says.
    pub fn model(&self) -> String {
        format!("{}@{}", self.name, self.version)
    }

    /// Whether it reads any of `paths` (dotted, as a patch writes them): a
    /// path is read when it lies under one of [`PredictorRow::reads_fields`]
    /// or one of those lies under it, `*` standing for one segment.
    pub fn reads_any(&self, paths: &[String]) -> bool {
        paths.iter().any(|p| self.reads_fields.iter().any(|f| pattern_overlaps(f, p)))
    }
}

/// Whether the pattern `pattern` (`*` one segment) and the path `path`
/// overlap: one is a prefix of the other, segment by segment.
pub fn pattern_overlaps(pattern: &str, path: &str) -> bool {
    pattern.split('.').zip(path.split('.')).all(|(a, b)| a == "*" || a == b)
}

/// `predictors:`, in the order written.
pub fn predictors() -> Vec<PredictorRow> {
    rows("predictors")
        .iter()
        .filter_map(|r| {
            Some(PredictorRow {
                name: field(r, "name")?,
                version: u32::try_from(r.get("version")?.as_u64()?).ok()?,
                fidelity: field(r, "fidelity").unwrap_or_default(),
                reads: texts(r.get("reads")),
                reads_fields: texts(r.get("reads-fields")),
            })
        })
        .collect()
}

/// The operations of `spec/kernel.yaml`, each with its `ir-interfaces:`
/// column (empty where it has none), sorted by name. A word of the column
/// that is no [`Interface`] is left out (a test holds that none is).
pub fn kernel_ops() -> BTreeMap<String, Vec<Interface>> {
    kernel_ops_once().clone()
}

/// [`kernel_ops`], read once per process (the file is compiled in).
fn kernel_ops_once() -> &'static BTreeMap<String, Vec<Interface>> {
    static OPS: OnceLock<BTreeMap<String, Vec<Interface>>> = OnceLock::new();
    OPS.get_or_init(read_kernel_ops)
}

fn read_kernel_ops() -> BTreeMap<String, Vec<Interface>> {
    let Ok(doc) = pact_doc::parse_yaml(SPEC_KERNEL, camino::Utf8Path::new("spec/kernel.yaml")) else {
        return BTreeMap::new();
    };
    let json = doc.to_json();
    json.get("ops")
        .and_then(Value::as_object)
        .map(|ops| {
            ops.iter()
                .map(|(name, row)| {
                    let mut i: Vec<Interface> =
                        texts(row.get("ir-interfaces")).iter().filter_map(|w| Interface::from_word(w)).collect();
                    i.sort();
                    i.dedup();
                    (name.clone(), i)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The interfaces of an op's nodes: its row's `ir-interfaces:` column; none
/// for a plugin op or an op that is no row.
pub fn interfaces_of(op: &str) -> Vec<Interface> {
    kernel_ops_once().get(op).cloned().unwrap_or_default()
}

/// Whether `op` is a row of `spec/kernel.yaml` or a plugin op.
pub fn is_an_op(op: &str) -> bool {
    plugin_op(op).is_some() || kernel_ops_once().contains_key(op)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: reading `refines-within` with no margin as a
    /// zero margin fails the last assertion; the `WORDS` assertions hold each
    /// list to its enum's `word()`.
    #[test]
    fn every_closed_word_list_is_its_enum() {
        assert_eq!(Level::ALL.map(Level::word).to_vec(), Level::WORDS.to_vec());
        assert_eq!(Status::ALL.map(Status::word).to_vec(), Status::WORDS.to_vec());
        assert_eq!(Interface::ALL.map(Interface::word).to_vec(), Interface::WORDS.to_vec());
        assert_eq!(Control::ALL.map(Control::word).to_vec(), Control::WORDS.to_vec());
        assert_eq!(EdgeKind::ALL.map(EdgeKind::word).to_vec(), EdgeKind::WORDS.to_vec());
        assert_eq!(ProvenanceKind::ALL.map(ProvenanceKind::word).to_vec(), ProvenanceKind::WORDS.to_vec());
        for w in Level::WORDS {
            assert_eq!(Level::from_word(w).map(Level::word), Some(*w));
        }
        assert_eq!(Obligation::from_word("refines-within", Some(0.1)), Some(Obligation::RefinesWithin(0.1)));
        assert_eq!(Obligation::from_word("refines-within", None), None);
    }

    /// Mutation, measured: giving `R` a rank fails this test.
    #[test]
    fn lowering_order_is_l0_down_to_l6_and_r_and_o_are_beside_it() {
        assert_eq!(Level::L0.rank(), Some(0));
        assert_eq!(Level::L6.rank(), Some(6));
        assert_eq!(Level::R.rank(), None);
        assert!(!Level::L3.lowers_to(Level::L3));
        assert!(Level::L2.lowers_to(Level::L4));
        assert!(!Level::L4.lowers_to(Level::L2));
        assert!(!Level::L3.lowers_to(Level::R));
    }
}

// ---- S1 helpers below this line (add only) ----
