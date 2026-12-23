//! **The resolved deployment** (docs/102 §7, as amended by §17.9).
//!
//! One deployment of a host's catalogue, with everything a renderer, a diff or
//! a later optimiser needs worked out once: packages merged, capabilities
//! resolved under the capability key, the three families of derived edge,
//! pools assigned onto the cluster's devices, typed ports, stable ids, and a
//! fields table that says, for every leaf the author (or a package) wrote, its
//! value, where it came from, when it is bound and whether a render target may
//! leave it out.
//!
//! It is the lower slice of doc 102's graph IR — levels L2 to L4, the cluster
//! slice R and the observed slice O — and nothing more: the optimiser IR (the
//! agent and call levels L0 and L1, the model and kernel levels L5 and L6,
//! choice nodes, costs, rewrites) is built later, on top of this.
//!
//! | Level | Holds | Built by |
//! |---|---|---|
//! | L2 | the route: steps, choosers with their scorer record, admission, picker fallback, rounds | [`build`] |
//! | L3 | works with typed ports, pools, keeps and tiers, written hand-offs, derived edges, changes | [`build`], [`ports`] |
//! | L4 | per pool the engine instance template: record, build, basis, capability key, resolved tokens and settings, launch, unit members | [`build`], [`tokens`], [`settings`], [`members`] |
//! | R | the cluster slice: device classes, levels as a graph, storage, profile; per pool its assignment groups | [`build`], [`assign`] |
//! | O | an `observe()` slice a renderer reads back from target objects; never filled by compile | a renderer |
//!
//! Every node has a stable id ([`ids`]), formed from the authored keys and
//! never from a list position, a value, a file or a package; and a content
//! signature `sig` over everything but its id and provenance. Every list is
//! sorted by id and every object is written with its keys in one fixed order
//! ([`json`]), so the same deployment compiles to the same bytes whatever
//! order its files or keys were written in.
//!
//! Nothing here branches on an engine's, a target's or a vendor's name: what
//! an engine can do is read from its record.

pub mod additions;
pub mod assign;
pub mod build;
pub mod check;
pub mod fields;
pub mod ids;
pub mod json;
pub mod members;
pub mod ports;
pub mod protocols;
pub mod settings;
pub mod tokens;

pub use build::resolve;
pub use check::check;

use std::collections::BTreeMap;

/// The version of this shape. A consumer that meets a version it does not
/// know refuses the resolved deployment rather than guessing at it.
///
/// 2 (phases 3-4): a revision may carry the fence generation the planner
/// rendered it under, a cut edge the hand-off protocol it is carried by, and
/// the observed slice what a control plane reads back (pools, generations,
/// readiness, restarts, gateway replicas, out-of-band field values).
pub const RESOLVED_VERSION: u32 = 2;

/// The level of doc 102 §7.1 a node lives at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// The route and gateway.
    L2,
    /// The deployment: works, pools, keeps, edges.
    L3,
    /// The engine: instance templates, members, settings.
    L4,
    /// The resources: devices, levels, links.
    R,
    /// What was observed on a target.
    O,
}

impl Level {
    pub fn word(self) -> &'static str {
        match self {
            Level::L2 => "L2",
            Level::L3 => "L3",
            Level::L4 => "L4",
            Level::R => "R",
            Level::O => "O",
        }
    }
}

/// Where a node or a field was written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Provenance {
    /// `file:line:col`, the file relative to the catalogue's folder, so the
    /// same catalogue compiles to the same bytes from any directory. `None`
    /// for a value nobody wrote (an `absent-means`, a record's default).
    pub at: Option<String>,
    /// `deployment`, `<package>@<version>`, `absent-means`, or `record`.
    pub origin: String,
}

/// Which revision was compiled.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Revision {
    /// `sha256:` of the merged deployment without its `lock:`, the same
    /// before and after it is locked.
    pub spec: String,
    /// The lock's `digest:`, when it is locked.
    pub lock: Option<String>,
    pub locked: bool,
    /// The fence generation this revision is rendered under (docs/102 §8.7
    /// rule 9). Set only by the planner before it renders a target
    /// revision; `pact compile` and `pact render` never set it. Printed, and
    /// in the digest, only when set.
    pub generation: Option<u64>,
}

/// One deployment, resolved.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResolvedDeployment {
    /// The deployment's folder name.
    pub deployment: String,
    pub revision: Revision,
    pub cluster: ClusterSlice,
    /// The packages it uses, sorted by name and version.
    pub packages: Vec<PackageUse>,
    /// The models its pools load and its works name, sorted by name.
    pub models: Vec<ModelFacts>,
    pub works: Vec<WorkNode>,
    pub pools: Vec<PoolNode>,
    pub keeps: Vec<KeepNode>,
    pub hand_offs: Vec<HandOffNode>,
    pub edges: Vec<EdgeNode>,
    pub route: RouteNode,
    pub changes: Vec<ChangeNode>,
    /// Every leaf of the merged deployment, and every `never` field left
    /// unwritten with its `absent-means`, sorted by path.
    pub fields: Vec<FieldFact>,
    /// Filled by a renderer's `observe()`, never by compile.
    pub observed: Option<ObservedSlice>,
}

impl ResolvedDeployment {
    pub fn pool(&self, name: &str) -> Option<&PoolNode> {
        self.pools.iter().find(|p| p.name == name)
    }

    pub fn work(&self, name: &str) -> Option<&WorkNode> {
        self.works.iter().find(|w| w.name == name)
    }

    pub fn field(&self, path: &str) -> Option<&FieldFact> {
        self.fields.iter().find(|f| f.path == path)
    }

    /// The JSON `pact compile` prints ([`json::to_json`]).
    pub fn to_json(&self) -> serde_json::Value {
        json::to_json(self)
    }

    /// `sha256:` over the canonical form of [`Self::to_json`] without its
    /// `digest` ([`json::digest`]).
    pub fn digest(&self) -> String {
        json::digest(self)
    }
}

/// One package a deployment uses (`uses[]`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackageUse {
    pub name: String,
    pub version: String,
    pub digest: Option<String>,
    /// `released`, `service` or `research` (`released` when not written).
    pub status: String,
    /// role → the pools or works that play it.
    pub roles: BTreeMap<String, Vec<String>>,
}

/// What a renderer may read of one model a pool loads (`model.<fact>`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelFacts {
    pub name: String,
    pub kind: Option<String>,
    /// The row's `facts:`.
    pub facts: BTreeMap<String, String>,
    pub checkpoint_precision: Option<String>,
}

// ---------------------------------------------------------------------------
// L3: works and their ports

/// Which way a port faces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Direction {
    In,
    Out,
}

impl Direction {
    pub fn word(self) -> &'static str {
        match self {
            Direction::In => "in",
            Direction::Out => "out",
        }
    }
}

/// One typed port of a work (docs/102 §7.2): a payload with its attributes,
/// each valued from the pool that runs the work, or `unknown`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PortNode {
    /// `<d>#work/<w>:in/<payload>` or `:out/<payload>`.
    pub id: String,
    pub direction: Option<Direction>,
    pub payload: String,
    pub cadence: String,
    /// attribute → value, `unknown` where nothing says.
    pub attributes: BTreeMap<String, String>,
    /// For a payload that is engine state: `sha256:` of the known
    /// attributes, with the unknown ones listed (docs/102 §4.4).
    pub fingerprint: Option<String>,
    pub unknown: Vec<String>,
}

/// One kind of work (`work.<w>`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorkNode {
    /// `<d>#work/<w>`.
    pub id: String,
    pub sig: String,
    pub name: String,
    pub kind: Option<String>,
    pub counted_in: Option<String>,
    /// `hands-on-every`, `request` when not written.
    pub hands_on_every: String,
    /// The class the checker derives (rule 15).
    pub answers: String,
    /// The class the author claimed, if any.
    pub answers_written: Option<String>,
    pub model: Option<String>,
    pub uses_part: Option<String>,
    /// The pools that run it now, by name, sorted.
    pub pools: Vec<String>,
    /// Sorted by id.
    pub ports: Vec<PortNode>,
    pub provenance: Provenance,
}

// ---------------------------------------------------------------------------
// L3 and L4: pools and their engine instance template

/// The platform part of a capability key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlatformUse {
    pub name: String,
    pub version: Option<String>,
}

/// The conditions a pool's tokens are resolved under (docs/102 §4.5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CapabilityKey {
    pub engine: String,
    /// The engine record's `build.version`.
    pub build: Option<String>,
    pub platform: Option<PlatformUse>,
    pub device_class: Option<String>,
    pub connector: Option<String>,
    /// Axis → size.
    pub layout: BTreeMap<String, i64>,
}

/// One capability a pool uses, resolved under its key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TokenUse {
    /// `work-kinds`, `parallel-axes`, `payloads`, …
    pub section: String,
    /// The name as the record writes it.
    pub name: String,
    /// The `records/engine-plugins/` record that adds it, when not the
    /// engine's own.
    pub plugin: Option<String>,
    /// `exact`, `inherited`, `baseline` or `unsourced`.
    pub basis: String,
    /// `stable` when the token says none.
    pub exposure: String,
    pub source: String,
}

/// One setting of a pool, in neutral words and in the engine's own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingNode {
    /// `<d>#pool/<p>/setting/<neutral-name>`.
    pub id: String,
    /// The neutral name the pool writes — `memory.device-fraction`.
    pub neutral: String,
    /// The value as written.
    pub value: String,
    /// The engine's own name for it (`setting-token.name`), when known.
    pub name: Option<String>,
    /// `flag`, `env`, `file` or `json-path-in`, when known.
    pub into: Option<String>,
    /// The flag or file it is written inside.
    pub inside: Option<String>,
    /// The path inside that flag or file.
    pub path: Option<String>,
    pub unit: Option<String>,
    /// The value in the engine's own spelling (`written-as`), when known.
    pub spelled: Option<String>,
    /// For `into: file`, how the file is written: `yaml`, `json`, `toml` or
    /// `properties` (`yaml` when the token says none).
    pub format: Option<String>,
    /// The arguments the value is written as, for a token with `writes:`
    /// (`Some` of none for a value that writes nothing).
    pub writes: Option<Vec<String>>,
    /// Arguments added beside it (`also-writes`), references not yet filled in.
    pub also_writes: Vec<String>,
    /// Whether the value may change an answer: the token says `lossy: yes`
    /// or lists the value under `lossy-values` ([`settings::lossy`]).
    pub lossy: bool,
    /// When it is bound: the narrowest of the schema's, the engine's and
    /// `decided:`.
    pub bound_at: String,
}

/// A packaged build.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImageRef {
    pub reference: String,
    pub digest: Option<String>,
    /// The program the build starts (`image.command`), when the record says.
    pub command: Vec<String>,
}

/// One port an engine listens on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnginePort {
    pub name: String,
    pub number: i64,
    /// `http` when the record says none.
    pub protocol: String,
    pub serves: Vec<String>,
}

/// How a member is started, as the engine record writes it (references not
/// yet filled in: that is the renderer's, `pact_render::launch`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchSpec {
    pub leader: Vec<String>,
    /// The leader's when the record writes none.
    pub workers: Vec<String>,
    /// `together` when the record says none.
    pub start_order: String,
    /// `leader` when the record says none.
    pub serves_from: String,
    pub needs_shell: bool,
    /// Per kind of work, the arguments that make a member run that kind and
    /// no other (`launch.runs-only`), references not yet filled in.
    pub runs_only: BTreeMap<String, Vec<String>>,
}

/// One health question.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProbeSpec {
    /// `ready`, `alive` or `started`.
    pub name: String,
    /// Empty for a port asked by gRPC's health call, or only whether it is
    /// open.
    pub path: String,
    /// The name of one of the engine's ports.
    pub port: String,
    pub every: Option<String>,
    pub times_out_after: Option<String>,
    pub fails_after: Option<i64>,
    pub waits_first: Option<String>,
}

/// Arguments a line of the deployment adds to a pool's launch: a reader of
/// answers, a number format made as the weights load, a tier of kept state,
/// an adapter ([`additions`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchAdd {
    /// The fields of the deployment they write, as the fields table names them.
    pub writes: Vec<String>,
    /// As the engine's record writes them, references not yet filled in.
    pub arguments: Vec<String>,
    /// The references of this line's own (`tier.holds`, `adapter.name`,
    /// `speaks.template`), with what each stands for.
    pub given: BTreeMap<String, String>,
}

/// The engine instance template of one pool (L4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EngineNode {
    /// `<d>#pool/<p>/engine`.
    pub id: String,
    /// The record's name under `engines/`.
    pub name: String,
    pub build: Option<String>,
    /// `exact`, `inherited` or `baseline`.
    pub basis: String,
    /// `released`, `service` or `research` (`released` when not written).
    pub kind: String,
    pub key: CapabilityKey,
    /// Every token the pool uses, sorted by (section, name).
    pub tokens: Vec<TokenUse>,
    /// The plugins installed into the engine under the key, by record name.
    pub plugins: Vec<String>,
    /// Sorted by id.
    pub settings: Vec<SettingNode>,
    pub image: Option<ImageRef>,
    /// Sorted by name.
    pub ports: Vec<EnginePort>,
    pub launch: Option<LaunchSpec>,
    pub env: BTreeMap<String, String>,
    /// Sorted by name.
    pub probes: Vec<ProbeSpec>,
    /// The command that returns once a member holds no calls, references not
    /// yet filled in; empty when the engine's record gives none.
    pub before_stop: Vec<String>,
    /// What the deployment's other lines add to the launch, in the order they
    /// are written to it.
    pub adds: Vec<LaunchAdd>,
    /// The fields such a line writes that this engine's record gives no
    /// arguments for, with why.
    pub not_added: BTreeMap<String, String>,
    /// Every kind of work the engine record lists (`work-kinds:`), sorted:
    /// what a member runs when it is not told to run fewer.
    pub work_kinds: Vec<String>,
}

/// One member of a unit (`unit.members.<m>`), or the one implicit member.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemberNode {
    /// `<d>#pool/<p>/unit/member/<m>`.
    pub id: String,
    pub name: String,
    pub runs: Vec<String>,
    pub pods: u64,
    pub devices_per_pod: u64,
    pub parallel: BTreeMap<String, i64>,
    /// How often its members pass work to each other (the engine's
    /// `unit-members.<m>.cadence`).
    pub cadence: Option<String>,
}

/// A pool's unit: what goes down and is restarted together.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnitNode {
    /// `<d>#pool/<p>/unit`.
    pub id: String,
    pub pods: u64,
    pub devices_per_pod: u64,
    pub parallel: BTreeMap<String, i64>,
    pub in_step: Option<String>,
    pub fails_as: Option<String>,
    pub nesting: Vec<String>,
    /// Sorted by id; empty for a unit of one member.
    pub members: Vec<MemberNode>,
}

/// The bounds on a pool's count.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReplicaBounds {
    pub at_least: Option<i64>,
    pub at_most: Option<i64>,
    pub follows: Option<String>,
    pub follows_at: Option<String>,
}

/// What each machine of a member sets aside for it (`takes:`), as written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MachineShare {
    pub cores: Option<String>,
    pub memory: Option<String>,
    pub shared_memory: Option<String>,
    /// The most it may use.
    pub cores_at_most: Option<String>,
    pub memory_at_most: Option<String>,
}

/// How many members of a pool may be extra, and how many missing, while they
/// are replaced (`updates:`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpdateBounds {
    pub extra_at_most: i64,
    pub missing_at_most: i64,
}

/// One term of a memory budget, as the fit read it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TermFact {
    pub what: String,
    pub bytes: Option<u64>,
    pub on_host: bool,
}

/// How a unit fits on one class.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FitFact {
    /// `fits`, `over`, `unknown` or `undecided`.
    pub verdict: String,
    pub terms: Vec<TermFact>,
}

/// A pool's members on one device class (R): what a renderer asks the
/// substrate for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AssignmentGroup {
    /// `<d>#pool/<p>/assign/<class>`.
    pub id: String,
    pub class: String,
    pub devices_per_member: u64,
    pub machines_per_member: u64,
    /// The members of the pool's `at-least` this group takes.
    pub members_at_least: Option<i64>,
    pub keep_together: Option<String>,
    pub keep_together_mode: Option<String>,
    pub spread_over: Option<String>,
    pub share: Option<f64>,
    pub sharing: Option<String>,
    pub fit: FitFact,
    /// What a renderer asks the substrate for on this class: its counts,
    /// its name on each substrate, platform, processor facts, and the
    /// static launch variables of one member ([`assign::Placement`]).
    pub placement: assign::Placement,
}

/// One pool (`pools.<p>`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PoolNode {
    /// `<d>#pool/<p>`.
    pub id: String,
    pub sig: String,
    pub name: String,
    pub engine: EngineNode,
    pub can_run: Vec<String>,
    pub runs: Vec<String>,
    pub models: Vec<String>,
    pub unit: UnitNode,
    pub replicas: Option<ReplicaBounds>,
    pub takes: MachineShare,
    /// The longest a member may take to finish its calls before it is stopped.
    pub stops_within: Option<String>,
    pub updates: Option<UpdateBounds>,
    pub outside: bool,
    /// Sorted by id.
    pub assignment: Vec<AssignmentGroup>,
    pub provenance: Provenance,
}

// ---------------------------------------------------------------------------
// L3: kept state, hand-offs, edges, changes

/// One tier of kept state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TierNode {
    /// `<d>#keep/<k>/tier/<t>`.
    pub id: String,
    pub name: String,
    pub medium: Option<String>,
    pub scope: Option<String>,
    pub holds: Option<String>,
    pub store: Option<String>,
}

/// State that outlives one request (`keeps.<k>`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeepNode {
    /// `<d>#keep/<k>`.
    pub id: String,
    pub sig: String,
    pub name: String,
    pub kind: Option<String>,
    pub tiers: Vec<TierNode>,
    pub forgets_by: Option<String>,
    pub forgets_after: Option<String>,
    pub found_by: Option<String>,
    pub valid_while: Vec<String>,
    pub shared_as: Option<String>,
    pub packed_as: Option<String>,
    pub kept_apart_by: Option<String>,
    pub home: Option<String>,
    pub stale_at_most: Option<String>,
    pub provenance: Provenance,
}

/// A written hand-off (`hand-offs.<h>`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HandOffNode {
    /// `<d>#hand-off/<h>`.
    pub id: String,
    pub sig: String,
    pub name: String,
    pub from: Option<String>,
    pub to: Option<String>,
    pub within: Option<String>,
    pub carries: Option<String>,
    pub every: Option<String>,
    pub over: Vec<String>,
    pub protocol: Option<String>,
    pub how: Option<String>,
    pub on_failure: Option<String>,
    pub packed_as: Option<String>,
    pub link_class: Option<String>,
    pub stale_at_most: Option<String>,
    pub provenance: Provenance,
}

/// One end of an edge.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct EndRef {
    /// `pool`, `keep` or `member` (a member's name is `<pool>/<member>`).
    pub kind: String,
    pub name: String,
}

/// What completes an edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompletionFact {
    /// A written hand-off, by name.
    Written(String),
    /// A record's default, with its source.
    RecordDefault(String),
}

/// Whether the two ends of a cut edge meet (V19).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Compatible {
    Yes,
    No,
    #[default]
    Unknown,
}

impl Compatible {
    pub fn word(self) -> &'static str {
        match self {
            Compatible::Yes => "yes",
            Compatible::No => "no",
            Compatible::Unknown => "unknown",
        }
    }
}

/// One derived edge (docs/102 §4.2), its may- and does-strength one node.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EdgeNode {
    /// `<d>#edge/<family>/<from-kind>.<from-key>-><to-kind>.<to-key>[/<payload>]`.
    pub id: String,
    pub sig: String,
    /// `cut`, `keep` or `unit`.
    pub family: String,
    /// `does` or `may`: the stronger of the two.
    pub strength: String,
    pub from: EndRef,
    pub to: EndRef,
    pub payload: Option<String>,
    pub cadence: Option<String>,
    /// The route steps a cut edge was derived from, as `[from, to]`, sorted.
    pub steps: Vec<(String, String)>,
    pub completion: Option<CompletionFact>,
    /// `false` when an end is a pool run outside, so nothing here carries it.
    pub needs_completion: bool,
    /// For a cut edge: whether the route walker walks one of its steps (not
    /// when every step lies on a loop the engine runs on its own).
    pub walked: Option<bool>,
    pub compatible: Compatible,
    /// For a cut edge between two pools: the hand-off protocol that carries
    /// it, as the engines' records say (docs/102 §6.6). Filled by
    /// [`protocols::fill`]; printed only when known.
    pub protocol: Option<ProtocolUse>,
    pub provenance: Provenance,
}

/// How one cut edge is carried between two engines (docs/102 §6.6): the
/// stage contract, or one entry of a record's `hand-off-protocol:`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProtocolUse {
    /// The connector it is carried over (the capability key's).
    pub connector: String,
    /// A member of the dispatch kernel: `sequential-forward`,
    /// `concurrent-rendezvous` or `consumer-only`.
    pub dispatch: String,
    /// The `hand-off-protocol` entry as the record writes it (its
    /// `producer-request`, `consumer-request`, `both-requests`, `copy`,
    /// `member-facts` and `on-producer-failure`), as JSON; `null` under the
    /// stage contract.
    pub entry: serde_json::Value,
    /// Both engines take the one neutral hand-off between stages.
    pub stage_contract: bool,
    /// The `records/engine-plugins/` record the entry comes from, when not
    /// the engine's own.
    pub plugin: Option<String>,
}

/// One change while serving (`changes[]`, keyed by `does`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangeNode {
    /// `<d>#change/<does>`.
    pub id: String,
    pub sig: String,
    pub does: String,
    pub writes: Option<String>,
    pub on: Option<String>,
    pub in_flight: Option<String>,
    pub drain_within: Option<String>,
    pub provenance: Provenance,
}

// ---------------------------------------------------------------------------
// L2: the route

/// One step of the route (`route.then[]`, keyed by `[from, to]`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StepNode {
    /// `<d>#route/then/<from>-><to>`.
    pub id: String,
    pub from: String,
    pub to: String,
    pub carries: Option<String>,
    pub likely: Option<f64>,
    pub returns: Option<String>,
    pub bills: Option<String>,
    /// Whether the route walker walks it.
    pub walked: bool,
    /// The cadence it is crossed at: the coarser of its two works'.
    pub cadence: String,
}

/// One scorer (`route.chooses-by[]`, keyed by `scorer`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChooserNode {
    /// `<d>#route/chooser/<scorer>`.
    pub id: String,
    pub scorer: String,
    pub weight: Option<f64>,
    pub keeps: Option<String>,
    pub at: Option<String>,
    /// `records/scorers/<scorer>`, when the catalogue has it.
    pub record: Option<String>,
    pub record_build: Option<String>,
}

/// When requests are let in.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AdmissionNode {
    /// `<d>#route/admission`.
    pub id: String,
    pub memory_under: Option<f64>,
    pub queued_at_most: Option<i64>,
    pub sessions_at_most: Option<i64>,
}

/// How many rounds one work may repeat (`route.rounds[]`, keyed by `work`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoundNode {
    /// `<d>#route/round/<work>`.
    pub id: String,
    pub work: String,
    pub at_most: String,
}

/// The route (L2).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RouteNode {
    /// `<d>#route`.
    pub id: String,
    pub sig: String,
    pub api: Option<String>,
    pub starts_at: Option<String>,
    pub also_starts_at: Vec<String>,
    pub answers_from: Option<String>,
    /// Sorted by id.
    pub steps: Vec<StepNode>,
    /// Sorted by id.
    pub choosers: Vec<ChooserNode>,
    pub admission: Option<AdmissionNode>,
    /// `when-the-picker-is-down`.
    pub picker_fallback: Option<String>,
    /// Sorted by id.
    pub rounds: Vec<RoundNode>,
    pub turns_at_most: Option<i64>,
    pub sticks_by: Option<String>,
    /// How many copies of the front door run.
    pub copies: Option<i64>,
    pub provenance: Provenance,
}

// ---------------------------------------------------------------------------
// R: the cluster slice

/// A mark on a class's machines that a member is let past.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Toleration {
    pub key: String,
    pub value: Option<String>,
    pub effect: Option<String>,
}

/// What one system must be told of a device class (`on-system.<system>`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemNeeds {
    pub share_memory_as: Option<String>,
    /// `percent` when the class says none.
    pub share_memory_in: String,
    pub share_compute_as: Option<String>,
    pub also_asks_for: BTreeMap<String, String>,
    pub runtime_class: Option<String>,
    pub tolerates: Vec<Toleration>,
    pub capabilities: Vec<String>,
    pub runs_as: Option<i64>,
}

/// One device class.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClassNode {
    /// `<d>#cluster/<c>/class/<class>`.
    pub id: String,
    pub name: String,
    pub kind: Option<String>,
    pub per_node: Option<i64>,
    pub scale_up: Option<i64>,
    pub memory: Option<String>,
    pub host_memory: Option<String>,
    pub facts: BTreeMap<String, String>,
    pub platform: Option<PlatformUse>,
    /// substrate → the substrate's name for the device.
    pub requested_as: BTreeMap<String, String>,
    /// system → what else it must be told (`on-system:`).
    pub on_system: BTreeMap<String, SystemNeeds>,
    /// The labels every machine of the class carries (`node-labels:`).
    pub node_labels: BTreeMap<String, String>,
    pub cores: Option<i64>,
    pub sockets: Option<i64>,
    pub numa_nodes: Option<i64>,
    pub instructions: Vec<String>,
}

/// One containment level, with the levels one instance of it holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LevelNode {
    /// `<d>#cluster/<c>/level/<level>`.
    pub id: String,
    pub name: String,
    pub contains: Vec<String>,
}

/// One place for files (`cluster.storage.<s>`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StorageNode {
    /// `<d>#cluster/<c>/storage/<s>`.
    pub id: String,
    pub name: String,
    pub kind: Option<String>,
    pub at: Option<String>,
    pub holds: Vec<String>,
}

/// One machine a probe found (`probed.machines.<m>`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MachineNode {
    /// `<d>#cluster/<c>/machine/<m>`.
    pub id: String,
    pub name: String,
    pub address: Option<String>,
    pub class: Option<String>,
    pub devices: Option<i64>,
}

/// The site profile the cluster runs under.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileSlice {
    pub name: String,
    /// The thin pieces the site runs.
    pub runs: Vec<String>,
    pub refuses_exposure: Vec<String>,
}

/// The cluster a deployment is checked against (R).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClusterSlice {
    /// `<d>#cluster/<c>`.
    pub id: String,
    pub name: String,
    pub region: Option<String>,
    pub classes: Vec<ClassNode>,
    pub levels: Vec<LevelNode>,
    pub sharing: Vec<String>,
    pub over: Vec<String>,
    pub storage: Vec<StorageNode>,
    pub machines: Vec<MachineNode>,
    /// The secrets the site fetches packaged builds with.
    pub image_secrets: Vec<String>,
    /// `always`, `if-missing` or `never`, when the site says.
    pub image_pull: Option<String>,
    pub profile: Option<ProfileSlice>,
}

// ---------------------------------------------------------------------------
// The fields table

/// One leaf of the merged deployment, or one `never` field left unwritten.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FieldFact {
    /// Dotted; a keyed list's item is addressed by its keys (`route.then.
    /// read-prompt->write-answer.carries`, `changes.drain.in-flight`), a map's
    /// entry by its key.
    pub path: String,
    pub value: serde_json::Value,
    /// `deployment`, `<package>@<version>`, or `absent-means`.
    pub origin: String,
    /// `start`, `live`, `request` or `step`.
    pub bound_at: String,
    /// The `decided:` entry keyed by exactly this path.
    pub decided: Option<serde_json::Value>,
    /// `never` or `best-effort`, inherited down the path.
    pub unrendered_allowed: String,
    /// Whether the compiler itself reads it (`uses`, `cluster`, `decided`,
    /// `description`, `expects`, `lock`, and the planner's `revision`,
    /// `if-it-will-not-start`, `on-drift`), so no target owes it.
    pub consumed_by_compiler: bool,
    /// `file:line:col`, catalogue-relative; `None` for an absent-means.
    pub at: Option<String>,
}

impl FieldFact {
    pub fn is_never(&self) -> bool {
        self.unrendered_allowed == "never"
    }
}

// ---------------------------------------------------------------------------
// O: what a target says back

/// Whether a target's own controller is writing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoWriterState {
    Enabled,
    Disabled,
}

impl CoWriterState {
    pub fn word(self) -> &'static str {
        match self {
            CoWriterState::Enabled => "enabled",
            CoWriterState::Disabled => "disabled",
        }
    }
}

/// One unit as a target reports it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObservedUnit {
    /// The unit's id.
    pub unit: String,
    /// The revision label it carries (the lock digest's first 12 hex).
    pub revision: Option<String>,
    pub role: Option<String>,
    pub mode: Option<String>,
    pub drained: bool,
    pub replicas: Option<i64>,
    /// The pool the unit belongs to, when the target says.
    pub pool: Option<String>,
    /// The fence generation it was written under (`pact/generation`).
    pub generation: Option<u64>,
    /// How many of its members are ready.
    pub ready: Option<i64>,
    /// How many times it has been restarted in place.
    pub restarts: Option<i64>,
    /// When the substrate started the unit's allocation, a tick (docs/102
    /// §6.7: a job is rotated at started-at + walltime − rotate-before).
    pub started_at: Option<u64>,
    /// How many times it was replaced before its walltime.
    pub rotations: Option<u64>,
}

/// One field's value as a target holds it, read back so a diff can see a
/// write PACT did not make (docs/102 §8.6).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ObservedField {
    /// The field's path in the fields table.
    pub path: String,
    pub value: serde_json::Value,
    /// Who the target says wrote it, when it says.
    pub written_by: Option<String>,
}

/// What a renderer's `observe()` reads back from target objects (O).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ObservedSlice {
    pub generation: Option<String>,
    /// Sorted by unit id.
    pub units: Vec<ObservedUnit>,
    /// co-writer name → state, sorted by name.
    pub co_writers: Vec<(String, CoWriterState)>,
    /// split name → share, sorted by name.
    pub split_shares: Vec<(String, f64)>,
    /// gateway replica → the configuration generation it acknowledges,
    /// sorted by replica.
    pub gateway_replicas: Vec<(String, Option<u64>)>,
    /// Field values the target holds, sorted by path.
    pub fields: Vec<ObservedField>,
}
