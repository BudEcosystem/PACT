//! **The inference gateway** (docs/102 §9.3, first row): an InferencePool of
//! the Gateway API Inference Extension per pool a request starts at, the
//! llm-d endpoint picker's configuration (an `EndpointPickerConfig`, held as
//! text in a ConfigMap), and an HTTPRoute from the site's gateway to the pool.
//!
//! A gateway-kind target: it renders no workloads and is used beside a
//! workload target (`--target <workload> --target llm-d`). The harness renders
//! it first, and the role labels its picker filters prefill and decode members
//! by are asked of the workload target's pods ([`Writer::want_pod_label`],
//! plan §5.6).
//!
//! What it writes, and from where (every path a slot of
//! `records/render-targets/llm-d.yaml`, every vendor word a spelling there):
//!
//! - **The pick group.** A request starts at a work (`route.starts-at`,
//!   `also-starts-at`); each pool that runs it gets one InferencePool. The
//!   pools the route's steps reach from there are chosen by the same picker,
//!   one scheduling profile each, so the pool spans them: its selector is the
//!   standard `pact/deployment` label, and each profile keeps its own members
//!   by the role label the work kind spells. A pool reached by nothing else is
//!   selected by `pact/deployment` and `pact/pool`, and needs no role label.
//! - **Ports.** `targetPorts` are the engine ports that serve `api`; every pool
//!   of the group must serve it on the same ones.
//! - **When the picker is down.** `route.when-the-picker-is-down` is a never
//!   field, so `failureMode` is always written, from the record's
//!   `picker-down` spellings (`refuse` → `FailClose`; `any-member` →
//!   `FailOpen`, for a request that goes to one pool only).
//! - **Choosers.** One plugin per scorer, its type from
//!   `spellings.scorers.<scorer>.plugin-type`, in every profile (or only in
//!   the profile of the pool its `at:` names), weighted by its
//!   `chooses-by[].weight` (1 when unwritten, so unweighted scorers count
//!   alike). A scorer an operator pool serves (a work of that name a pool
//!   runs) takes the record's `picker.remote-scorer` spelling, or is refused;
//!   so is any scorer nothing spells.
//! - **Admission.** Each part of `route.admits` the record spells under
//!   `admits:` is written to the picker (a plugin, a flow-control slot, a
//!   feature gate); a part it does not spell is carried by a piece of `pact`
//!   the site runs that can carry it (`spec/serving-fit.yaml` `carriers:`),
//!   or refused.
//! - **The hand-off between stages.** A step the walker walks (the resolved
//!   deployment's `walked`) is carried by the walker, with the hand-offs
//!   between its two pools and `answers-from`. The walker drives the stages
//!   one call each, as llm-d's own coordinator does, naming each call's
//!   stage in a header the picker's `header-profile-handler` reads
//!   (`docs/communication.md:1356-1358`); a handler that runs every stage in
//!   one call would need a proxy inside each answering pod
//!   (`docs/disaggregation.md:131-140`), which a gateway target cannot put
//!   into pods another target writes.
//! - **A step inside one pool** (both works run by the same single pool) is
//!   the engine's own: the gateway sends the request to one member, which
//!   runs both, and the step is read.
//!
//! - **The picker.** The InferencePool names its endpoint picker as a
//!   Service; the render starts it: a Deployment running the image the record
//!   spells, reading the ConfigMap mounted as a folder, choosing for the
//!   InferencePool by name, and a Service on the picker port.
//! - **A member that answers on its leader alone.** When a pool of the group
//!   spans several machines a member and its engine serves from the leader,
//!   the workers answer no calls: the workload targets are asked to label the
//!   pods that answer (`pact/serves`), and the selector holds that label.
//!
//! Ops: the ConfigMap, the picker's Deployment and its Service are `build`;
//! the InferencePool and the HTTPRoute send traffic and are `shift`. No `verify` op: the InferencePool's conditions
//! live under the parents a route attaches it to, which exist only after the
//! shift (gateway-api-inference-extension `site-src/reference/spec.md:188`,
//! `:374`).

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::resolved::{FieldFact, PoolNode, ResolvedDeployment, ids};
use serde_json::{Value, json};

use crate::contract::{
    Description, Lock, Mode, Object, ObservedSlice, ObservedUnit, Phase, Piece, Refusal, Renderer, Slice,
    TargetKind,
};
use crate::harness::{carriers, matches, piece_carries};
use crate::record::{CANNOT_CARRY, TargetRecord};
use crate::write::{Draft, Writer};
use crate::{names, yaml};

/// The renderer a record names with `renderer: inference-gateway`.
pub struct InferenceGateway;

/// The one instance [`crate::targets::renderers`] lists.
pub static INFERENCE_GATEWAY: InferenceGateway = InferenceGateway;

const ID: &str = "inference-gateway";

/// Every slot of its own record this renderer writes through.
pub const SLOTS: [&str; 47] = [
    "deployment-replicas",
    "deployment-selector",
    "deployment-template",
    "service-selector",
    "service-ports",
    "service-port-number",
    "service-target-port",
    "object-label",
    "pool-selector",
    "pool-target-ports",
    "target-port-number",
    "pool-app-protocol",
    "picker-ref-name",
    "picker-ref-port",
    "picker-failure-mode",
    "config-file",
    "picker-api-version",
    "picker-kind",
    "picker-plugins",
    "plugin-name",
    "plugin-type",
    "plugin-parameter",
    "picker-profiles",
    "profile-name",
    "profile-plugins",
    "profile-plugin-ref",
    "profile-plugin-weight",
    "picker-feature-gates",
    "flow-saturation-detector",
    "flow-max-requests",
    "route-parents",
    "parent-group",
    "parent-kind",
    "parent-name",
    "route-rules",
    "rule-backends",
    "backend-group",
    "backend-kind",
    "backend-name",
    "rule-matches",
    "match-path-type",
    "match-path-value",
    "match-headers",
    "match-header-name",
    "match-header-value",
    "route-hostnames",
    "backend-port",
];

/// The kinds of object it writes, by the record's `objects:` key.
pub const OBJECTS: [&str; 6] = ["pool", "picker-config-map", "picker-config", "route", "picker-deployment", "picker-service"];

/// The record's `limits:` it reads.
const PICKER_PORT: &str = "picker-port";

impl Renderer for InferenceGateway {
    fn id(&self) -> &'static str {
        ID
    }

    fn version(&self) -> u32 {
        2
    }

    fn kind(&self) -> TargetKind {
        TargetKind::Gateway
    }

    fn modes(&self) -> &'static [Mode] {
        &[Mode::Native]
    }

    fn describe(&self, record: &TargetRecord) -> Result<Description, Vec<Refusal>> {
        let mut missing = Vec::new();
        for slot in SLOTS {
            if !record.slots.contains_key(slot) {
                missing.push(lacks(record, "slot", slot, "slots"));
            }
        }
        for object in OBJECTS {
            if !record.objects.contains_key(object) {
                missing.push(lacks(record, "object", object, "objects"));
            }
        }
        if record.limit(PICKER_PORT).and_then(|l| l.value.as_deref()).is_none() {
            missing.push(lacks(record, "limit", PICKER_PORT, "limits"));
        }
        if record.mode(Mode::Native).is_none() {
            missing.push(lacks(record, "mode", "native", "modes"));
        }
        if !missing.is_empty() {
            return Err(missing);
        }
        Ok(Description {
            slots: SLOTS.iter().map(|s| (*s).to_string()).collect(),
            objects: OBJECTS.iter().map(|o| (*o).to_string()).collect(),
            modes: vec![Mode::Native],
            co_writers: Vec::new(),
        })
    }

    fn render(&self, slice: &Slice, lock: &Lock, _mode: Mode, w: &mut Writer) {
        Render::new(slice, lock).run(w);
    }

    fn observe(&self, objects: &[Object], record: &TargetRecord) -> ObservedSlice {
        observe(objects, record)
    }
}

fn lacks(record: &TargetRecord, what: &str, name: &str, section: &str) -> Refusal {
    Refusal::new(
        CANNOT_CARRY,
        format!("{} lists no {what} '{name}', which the inference gateway writes", record.file),
        format!("`{section}.{name}` in {}, with where it was read", record.file),
        String::new(),
        format!("Add `{name}:` under `{section}:` in {}.", record.file),
    )
    .at(record.file.clone())
}

/// What tells one deployment's route from another's on a gateway: the
/// gateway it hangs from and the path it takes, as `record` spells them for
/// calls of `api`. Two deployments with equal ones are not told apart: the
/// gateway sends every call to one of them.
pub fn route_match(record: &TargetRecord, api: Option<&str>) -> (String, String, String) {
    let parent = ["group", "kind", "name"].map(|k| record.spelling("gateway", "parent", k).unwrap_or_default()).join("/");
    let spelled = |what: &str, name: &str| Some((record.spelling(what, name, "path-type")?.to_string(), record.spelling(what, name, "path")?.to_string()));
    let (path_type, path) = api
        .and_then(|a| spelled("apis", a))
        .or_else(|| spelled("routes", "every-path"))
        .unwrap_or_else(|| ("PathPrefix".to_string(), "/".to_string()));
    (parent, path_type, path)
}

// ---------------------------------------------------------------------------
// What one InferencePool holds

/// The pools one picker chooses between: the pool a request starts at, then
/// every pool the route's steps reach from its work, by name.
struct Group<'a> {
    start: &'a PoolNode,
    pools: Vec<&'a PoolNode>,
    /// The works of the route this group's pools run, start first.
    works: BTreeSet<String>,
}

impl Group<'_> {
    fn single(&self) -> bool {
        self.pools.len() == 1
    }
}

/// One plugin entry of the picker's configuration.
struct Plugin {
    name: String,
    kind: String,
    params: Vec<(String, Value)>,
}

/// One scheduling profile: a pool, the plugins it runs, scorers weighted.
struct Profile {
    name: String,
    refs: Vec<(String, Option<Value>)>,
}

/// What every picker of this deployment holds alike: the scorers' plugins
/// and the admission settings.
#[derive(Default)]
struct Shared {
    /// (scorer, plugin, the pool its `at:` names).
    scorers: Vec<(String, Plugin, Option<String>, Value)>,
    /// Plugins a scorer needs beside it, by type.
    needs: BTreeSet<String>,
    admission: Vec<Plugin>,
    gates: BTreeSet<String>,
    detector: Option<String>,
    /// Slot → value, for admission parts written straight into a slot.
    slotted: BTreeMap<String, Value>,
}

struct Render<'s, 'a> {
    s: &'s Slice<'a>,
    rd: &'a ResolvedDeployment,
    rec: &'a TargetRecord,
    lock: &'s Lock,
}

/// A JSON number, whole when it is one.
fn number(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        // A whole number written as one: `4`, not `4.0`.
        json!(x as i64)
    } else {
        json!(x)
    }
}

/// A spelled value as JSON: a number when it reads as one.
fn spelled_value(text: &str) -> Value {
    if let Ok(i) = text.parse::<i64>() {
        return json!(i);
    }
    if let Ok(f) = text.parse::<f64>() {
        return number(f);
    }
    json!(text)
}

/// A field's value as text.
fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

impl<'s, 'a> Render<'s, 'a> {
    fn new(s: &'s Slice<'a>, lock: &'s Lock) -> Self {
        Render {
            s,
            rd: s.resolved,
            rec: s.record,
            lock,
        }
    }

    fn file(&self) -> &str {
        &self.rec.file
    }

    fn spelling(&self, what: &str, name: &str, key: &str) -> Option<&'a str> {
        self.rec.spelling(what, name, key)
    }

    /// Mark `pattern` read, as far as the fields it names were assigned to
    /// this target.
    fn read(&self, w: &mut Writer, pattern: &str) {
        if self.s.assigned.iter().any(|f| matches(pattern, f)) {
            w.read(pattern);
        }
    }

    /// Refuse what this target cannot carry, about field `path`. When the
    /// fact is about the record, what is available is that the record does
    /// not spell it; otherwise the fact says it all.
    fn refuse(&self, w: &mut Writer, path: &str, fact: String, wanted: String, action: String) {
        let available = if fact.contains(self.file()) {
            format!("{} does not spell it", self.file())
        } else {
            format!("what deployment '{}' writes and {} spells, and neither holds it", self.rd.deployment, self.file())
        };
        self.refuse_with(w, path, fact, wanted, available, action);
    }

    /// A refusal that says what is there in its own words.
    fn refuse_with(&self, w: &mut Writer, path: &str, fact: String, wanted: String, available: String, action: String) {
        w.refuse(Refusal::new(CANNOT_CARRY, fact, wanted, available, action).on(path.to_string()));
    }

    fn run(&self, w: &mut Writer) {
        let groups = self.groups(w);
        if groups.is_empty() {
            if !w.has_refused() {
                self.refuse(
                    w,
                    "route.starts-at",
                    format!("deployment '{}' has no pool a request starts at", self.rd.deployment),
                    "a route whose `starts-at` work some pool runs".to_string(),
                    "Write `route.starts-at`, or render this deployment without a gateway target.".to_string(),
                );
            }
            return;
        }
        self.read(w, "route.starts-at");
        self.read(w, "route.also-starts-at");
        if self.spelling("gateway", "backend", "kind").is_some() {
            // The workload target chooses the member behind its own Service:
            // this target writes the route to it and no picker.
            let (path_type, path) = self.api(w);
            self.route(w, &groups, (&path_type, &path));
            return;
        }
        self.steps(w);
        let shared = self.shared(w, &groups);
        let failure = self.failure_mode(w, &groups);
        let (path_type, path) = self.api(w);
        for g in &groups {
            self.one(w, g, &shared, failure.as_deref());
        }
        self.route(w, &groups, (&path_type, &path));
    }

    // -- groups --------------------------------------------------------------

    fn groups(&self, w: &mut Writer) -> Vec<Group<'a>> {
        let route = &self.rd.route;
        let mut starts: Vec<&str> = route.starts_at.iter().map(String::as_str).collect();
        starts.extend(route.also_starts_at.iter().map(String::as_str));
        starts.retain(|s| self.rd.work(s).is_some());
        let mut entry: Option<(&str, BTreeSet<&str>)> = None;
        for start in &starts {
            let pools: BTreeSet<&str> = self.rd.work(start).into_iter().flat_map(|n| n.pools.iter().map(String::as_str)).collect();
            if pools.is_empty() {
                self.refuse(
                    w,
                    "route.starts-at",
                    format!("a request starts at work '{start}', and no pool runs it"),
                    "a pool whose `runs:` holds it".to_string(),
                    format!("Add '{start}' to the `runs:` of a pool."),
                );
                return Vec::new();
            }
            match &entry {
                None => entry = Some((start, pools)),
                // One route takes every call, so whichever pool it sends one
                // to has to run the work that call starts at.
                Some((first, run_by)) if *run_by != pools => {
                    self.refuse_with(
                        w,
                        "route.also-starts-at",
                        format!("requests start at work '{first}' and at work '{start}', which different pools run, and the gateway's one route cannot tell their calls apart"),
                        "every work a request starts at run by the same pools".to_string(),
                        format!(
                            "'{first}' is run by {}, '{start}' by {}",
                            run_by.iter().copied().collect::<Vec<_>>().join(", "),
                            pools.iter().copied().collect::<Vec<_>>().join(", ")
                        ),
                        "Run both works on the same pools, or give each its own deployment.".to_string(),
                    );
                    return Vec::new();
                }
                Some(_) => {}
            }
        }
        let Some((_, entry)) = entry else { return Vec::new() };
        // Every work the steps reach from the starts.
        let mut works: BTreeSet<String> = starts.iter().map(|s| (*s).to_string()).collect();
        let mut frontier: Vec<String> = works.iter().cloned().collect();
        while let Some(from) = frontier.pop() {
            for step in route.steps.iter().filter(|st| st.from == from) {
                if works.insert(step.to.clone()) {
                    frontier.push(step.to.clone());
                }
            }
        }
        // One group per pool a request may start at.
        let mut out = Vec::new();
        for pool in entry.into_iter().filter_map(|p| self.rd.pool(p)) {
            let mut others: BTreeSet<&str> = BTreeSet::new();
            for wk in works.iter().filter(|wk| !starts.contains(&wk.as_str())) {
                if let Some(node) = self.rd.work(wk) {
                    others.extend(node.pools.iter().map(String::as_str));
                }
            }
            others.remove(pool.name.as_str());
            let mut pools = vec![pool];
            pools.extend(others.into_iter().filter_map(|o| self.rd.pool(o)));
            out.push(Group {
                start: pool,
                pools,
                works: works.clone(),
            });
        }
        out
    }

    /// The role label and stage of `pool` within `g`, from the kinds of the
    /// route's works it runs. Refused (and `None`) when the record spells
    /// none, or two.
    fn role_of(&self, w: &mut Writer, g: &Group, pool: &PoolNode) -> Option<(String, String, Option<String>)> {
        let mut roles: BTreeSet<(String, String, Option<String>)> = BTreeSet::new();
        let mut kinds: Vec<String> = Vec::new();
        for wk in pool.runs.iter().filter(|r| g.works.contains(*r)) {
            let Some(kind) = self.rd.work(wk).and_then(|n| n.kind.clone()) else { continue };
            match (self.spelling("work-kinds", &kind, "role-label"), self.spelling("work-kinds", &kind, "role-value")) {
                (Some(k), Some(v)) => {
                    roles.insert((k.to_string(), v.to_string(), self.spelling("work-kinds", &kind, "stage").map(str::to_string)));
                }
                _ => kinds.push(kind),
            }
        }
        if let Some(kind) = kinds.first() {
            self.refuse(
                w,
                &format!("pools.{}.runs", pool.name),
                format!(
                    "pool '{}' is chosen by the same picker as '{}', and no role label is spelled for its work kind '{kind}' in {}",
                    pool.name,
                    g.start.name,
                    self.file()
                ),
                format!("`spellings.work-kinds.{kind}.role-label` and `role-value`, so the picker can tell its members from the others"),
                format!("Spell the role label of '{kind}' in {}, or render on a target that routes between pools itself.", self.file()),
            );
            return None;
        }
        if roles.len() > 1 {
            let labels: Vec<String> = roles.iter().map(|(k, v, _)| format!("{k}={v}")).collect();
            self.refuse_with(
                w,
                &format!("pools.{}.runs", pool.name),
                format!("pool '{}' runs works of the route that carry different role labels, and a pod carries one", pool.name),
                "one role label per pool".to_string(),
                format!("the role labels its works carry: {}", labels.join(", ")),
                "Split the works over pools of their own.".to_string(),
            );
            return None;
        }
        roles.into_iter().next()
    }

    // -- steps and hand-offs ---------------------------------------------------

    fn steps(&self, w: &mut Writer) {
        let route = &self.rd.route;
        let mut walked = false;
        let pools = |wk: &str| self.rd.work(wk).map(|n| n.pools.clone()).unwrap_or_default();
        if route.steps.is_empty() {
            // No step (`route.then` left out means none): the member the
            // gateway sends a request to answers it.
            self.read(w, "route.then");
        }
        for step in &route.steps {
            let path = format!("route.then.{}->{}", step.from, step.to);
            let (a, b) = (pools(&step.from), pools(&step.to));
            if a.len() == 1 && a == b {
                // Both works in one engine: the gateway sends the request to
                // one member, which runs both.
                self.read(w, &path);
                continue;
            }
            if !step.walked {
                self.refuse(
                    w,
                    &path,
                    format!("the step from '{}' to '{}' crosses pools and the walker does not walk it", step.from, step.to),
                    "a step the gateway sends to one member, or one the walker walks".to_string(),
                    "Render on a target that holds this step, or let the walker walk it.".to_string(),
                );
                continue;
            }
            walked = true;
            w.carried(
                &path,
                Piece::Walker,
                "the picker chooses both members; the hand-off between them is the walker's, where the target puts a proxy in each pod",
            );
            for h in &self.rd.hand_offs {
                let joins = h.from.as_ref().is_some_and(|f| a.contains(f)) && h.to.as_ref().is_some_and(|t| b.contains(t));
                if joins {
                    w.carried(&format!("hand-offs.{}", h.name), Piece::Walker, "the hand-off of a step the walker walks");
                }
            }
        }
        if walked {
            w.carried("route.answers-from", Piece::Walker, "the answer comes back through the steps the walker walks");
        } else {
            self.read(w, "route.answers-from");
        }
    }

    // -- choosers and admission ----------------------------------------------

    fn shared(&self, w: &mut Writer, groups: &[Group]) -> Shared {
        let mut out = Shared::default();
        let in_some_group = |p: &str| groups.iter().any(|g| g.pools.iter().any(|q| q.name == p));
        for c in &self.rd.route.choosers {
            let path = format!("route.chooses-by.{}", c.scorer);
            if let Some(at) = &c.at
                && !in_some_group(at)
            {
                self.refuse(
                    w,
                    &path,
                    format!("scorer '{}' chooses among the members of '{at}', and no request reaches '{at}' through this gateway", c.scorer),
                    format!("'{at}' among the pools a request starts at or steps to"),
                    "Name a pool the route reaches in `at:`, or leave `at:` out.".to_string(),
                );
                continue;
            }
            let plugin = match self.spelling("scorers", &c.scorer, "plugin-type") {
                Some(kind) => {
                    if let Some(need) = self.spelling("scorers", &c.scorer, "needs") {
                        out.needs.insert(need.to_string());
                    }
                    let params = self.params("scorers", &c.scorer);
                    Plugin {
                        name: c.scorer.clone(),
                        kind: kind.to_string(),
                        params,
                    }
                }
                None => match self.operator_pool(&c.scorer) {
                    Some(op) => match (self.spelling("picker", "remote-scorer", "plugin-type"), self.spelling("picker", "remote-scorer", "pool-parameter")) {
                        (Some(kind), Some(param)) => Plugin {
                            name: c.scorer.clone(),
                            kind: kind.to_string(),
                            params: vec![(param.to_string(), json!(names::object_name(self.rec, &self.rd.deployment, Some(&op), None)))],
                        },
                        _ => {
                            self.refuse(
                                w,
                                &path,
                                format!(
                                    "scorer '{}' is served by the operator pool '{op}', and no remote-scorer plugin is spelled in {}",
                                    c.scorer,
                                    self.file()
                                ),
                                "`spellings.picker.remote-scorer.plugin-type` and `pool-parameter`: the plugin that asks an operator pool to score".to_string(),
                                format!("Spell the remote-scorer plugin in {}, or choose by a scorer the picker has.", self.file()),
                            );
                            continue;
                        }
                    },
                    None => {
                        self.refuse(
                            w,
                            &path,
                            format!("no plugin-type is spelled for scorer '{}' in {}", c.scorer, self.file()),
                            format!("`spellings.scorers.{}.plugin-type`: the picker's plugin that scores as '{}' does", c.scorer, c.scorer),
                            format!("Spell scorer '{}' in {}, or choose by a scorer the picker has.", c.scorer, self.file()),
                        );
                        continue;
                    }
                },
            };
            self.read(w, &path);
            out.scorers.push((c.scorer.clone(), plugin, c.at.clone(), number(c.weight.unwrap_or(1.0))));
        }
        self.admission(w, &mut out);
        out
    }

    /// The pool that serves scorer `scorer` as a work of the deployment, if
    /// one does.
    fn operator_pool(&self, scorer: &str) -> Option<String> {
        self.rd.work(scorer).and_then(|wk| wk.pools.first().cloned())
    }

    /// Fixed parameters a spelling lists as `with.<parameter>: <value>`.
    fn params(&self, what: &str, name: &str) -> Vec<(String, Value)> {
        self.rec
            .spellings
            .get(what)
            .and_then(|m| m.get(name))
            .map(|keys| {
                keys.iter()
                    .filter_map(|(k, v)| k.strip_prefix("with.").map(|p| (p.to_string(), spelled_value(v))))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn admission(&self, w: &mut Writer, out: &mut Shared) {
        let parts: Vec<&FieldFact> = self.rd.fields.iter().filter(|f| matches("route.admits", &f.path)).collect();
        let rows = carriers();
        for f in parts {
            let Some(part) = f.path.strip_prefix("route.admits.") else {
                // `route.admits` itself: nothing written, so every request is
                // let in, which is the picker's own way with no flow control.
                self.read(w, &f.path);
                continue;
            };
            let spelled = self.rec.spellings.get("admits").and_then(|m| m.get(part));
            match spelled {
                Some(sp) if sp.contains_key("plugin-type") || sp.contains_key("slot") => {
                    if let Some(kind) = sp.get("plugin-type") {
                        let name = format!("admits-{part}");
                        let mut params = Vec::new();
                        if let Some(p) = sp.get("parameter") {
                            params.push((p.clone(), f.value.clone()));
                        }
                        params.extend(self.params("admits", part));
                        if sp.get("detector").map(String::as_str) == Some("yes") {
                            out.detector = Some(name.clone());
                        }
                        out.admission.push(Plugin {
                            name,
                            kind: kind.clone(),
                            params,
                        });
                    }
                    if let Some(slot) = sp.get("slot") {
                        let value = if sp.get("as").map(String::as_str) == Some("quantity") { json!(text(&f.value)) } else { f.value.clone() };
                        out.slotted.insert(slot.clone(), value);
                    }
                    if let Some(gate) = sp.get("gate") {
                        out.gates.insert(gate.clone());
                    }
                    self.read(w, &f.path);
                }
                _ => match self.s.profile.iter().find(|p| piece_carries(&rows, **p, f)) {
                    Some(piece) => w.carried(&f.path, *piece, "the picker has no setting spelled for it"),
                    None => self.refuse(
                        w,
                        &f.path,
                        format!("'{}' has no setting of the picker spelled in {}, and no piece this site runs carries it", f.path, self.file()),
                        format!("`spellings.admits.{part}` in {}, or a piece that carries it", self.file()),
                        format!("Spell how the picker holds '{part}' in {}, or run a piece that carries it.", self.file()),
                    ),
                },
            }
        }
    }

    // -- the picker's failure mode and the route's path -------------------------

    /// `route.when-the-picker-is-down` as the target spells it, checked
    /// against every group; `None` when refused.
    fn failure_mode(&self, w: &mut Writer, groups: &[Group]) -> Option<String> {
        let path = "route.when-the-picker-is-down";
        let value = self
            .rd
            .field(path)
            .map(|f| text(&f.value))
            .or_else(|| self.rd.route.picker_fallback.clone())
            .unwrap_or_else(|| "refuse".to_string());
        let Some(mode) = self.spelling("picker-down", &value, "failure-mode") else {
            self.refuse(
                w,
                path,
                format!("when the picker is down a request is to '{value}', and {} spells no failure mode for it", self.file()),
                format!("`spellings.picker-down.{value}.failure-mode`"),
                "Choose `refuse` (the gateway drops the request), or render on a target that can hold it.".to_string(),
            );
            return None;
        };
        if self.spelling("picker-down", &value, "single-hop") == Some("yes")
            && let Some(g) = groups.iter().find(|g| !g.single())
        {
            self.refuse(
                w,
                path,
                format!(
                    "when the picker is down a request is to go to '{value}', and a request starting at '{}' goes on to {}: the gateway's own choice cannot follow the route",
                    g.start.name,
                    g.pools.iter().skip(1).map(|p| format!("'{}'", p.name)).collect::<Vec<_>>().join(", ")
                ),
                "a route that goes to one pool".to_string(),
                "Choose `refuse` for a route of several pools.".to_string(),
            );
            return None;
        }
        self.read(w, path);
        Some(mode.to_string())
    }

    fn api(&self, w: &mut Writer) -> (String, String) {
        let every = || {
            (
                self.spelling("routes", "every-path", "path-type").unwrap_or("PathPrefix").to_string(),
                self.spelling("routes", "every-path", "path").unwrap_or("/").to_string(),
            )
        };
        let Some(api) = &self.rd.route.api else {
            return every();
        };
        match (self.spelling("apis", api, "path-type"), self.spelling("apis", api, "path")) {
            (Some(t), Some(p)) => {
                self.read(w, "route.api");
                (t.to_string(), p.to_string())
            }
            _ => {
                w.unrendered("route.api", &format!("no path is spelled for '{api}' calls in {}; the route takes every path", self.file()));
                every()
            }
        }
    }

    // -- one InferencePool and its picker ----------------------------------------

    fn one(&self, w: &mut Writer, g: &Group, shared: &Shared, failure: Option<&str>) {
        let d = &self.rd.deployment;
        let start = &g.start.name;
        let labels = names::pod_labels(self.rd, self.lock, start, &[]);
        let label = |k: &str| labels.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone()).unwrap_or_default();

        // Profiles: one per pool, the role filter first when there are several.
        let mut plugins: Vec<Plugin> = Vec::new();
        let mut profiles: Vec<Profile> = Vec::new();
        let mut roles: BTreeSet<(String, String)> = BTreeSet::new();
        for pool in &g.pools {
            let mut profile = Profile {
                name: pool.name.clone(),
                refs: Vec::new(),
            };
            if !g.single() {
                let Some((key, value, _)) = self.role_of(w, g, pool) else { continue };
                let (Some(filter), Some(param)) = (self.spelling("picker", "role-filter", "plugin-type"), self.spelling("picker", "role-filter", "parameter")) else {
                    self.refuse(
                        w,
                        &format!("pools.{}", pool.name),
                        format!("no role filter is spelled in {}", self.file()),
                        "`spellings.picker.role-filter.plugin-type` and `parameter`".to_string(),
                        format!("Spell the picker's label filter in {}.", self.file()),
                    );
                    continue;
                };
                let name = format!("{}-members", pool.name);
                plugins.push(Plugin {
                    name: name.clone(),
                    kind: filter.to_string(),
                    params: vec![(param.to_string(), json!({ key.clone(): value.clone() }))],
                });
                profile.refs.push((name, None));
                w.want_pod_label(&pool.name, &key, &value);
                roles.insert((key, value));
            }
            for (scorer, _, at, weight) in &shared.scorers {
                if at.as_ref().is_none_or(|a| *a == pool.name) {
                    profile.refs.push((scorer.clone(), Some(weight.clone())));
                }
            }
            profiles.push(profile);
        }
        if !g.single() {
            self.overlap(w, g, &roles);
        }
        for (scorer, plugin, at, _) in &shared.scorers {
            if at.as_ref().is_none_or(|a| g.pools.iter().any(|p| p.name == *a)) {
                plugins.push(Plugin {
                    name: scorer.clone(),
                    kind: plugin.kind.clone(),
                    params: plugin.params.clone(),
                });
            }
        }
        for need in &shared.needs {
            plugins.push(Plugin {
                name: need.clone(),
                kind: need.clone(),
                params: Vec::new(),
            });
        }
        for p in &shared.admission {
            plugins.push(Plugin {
                name: p.name.clone(),
                kind: p.kind.clone(),
                params: p.params.clone(),
            });
        }
        plugins.push(self.handler(w, g));

        // The picker's configuration, as text in a ConfigMap.
        let epp = names::object_name(self.rec, d, Some(start), Some("epp"));
        let text = self.picker_text(w, &plugins, &profiles, shared);
        let file = self.spelling("picker", "config-file", "name").unwrap_or("config.yaml");
        let mut cm = w.draft("picker-config-map", &epp);
        self.object_labels(w, &mut cm, &label(names::DEPLOYMENT));
        w.set(&mut cm, "config-file", &[file], json!(text));
        let cm_id = w.finish(cm, "picker-config-map", &epp, &format!("configmap-{epp}.yaml"));
        w.op(&cm_id, Phase::Build, Vec::new());
        let pool_name = names::object_name(self.rec, d, Some(start), None);
        self.picker(w, &epp, &pool_name, file, &label(names::DEPLOYMENT));

        // The InferencePool.
        let name = names::object_name(self.rec, d, Some(start), None);
        let mut pool = w.draft("pool", &name);
        self.object_labels(w, &mut pool, &label(names::DEPLOYMENT));
        w.set(&mut pool, "pool-selector", &[names::DEPLOYMENT], json!(label(names::DEPLOYMENT)));
        if g.single() {
            w.set(&mut pool, "pool-selector", &[names::POOL], json!(label(names::POOL)));
        }
        // A member that answers calls on its first machine alone: the picker
        // is to see that pod only, so the workload targets are asked to label
        // the pods that answer, and the selector holds the label.
        if g.pools.iter().any(|p| !names::every_pod_serves(p)) {
            for p in &g.pools {
                w.want_serving_label(&p.name, names::SERVES, "yes");
            }
            w.set(&mut pool, "pool-selector", &[names::SERVES], json!("yes"));
        }
        self.ports(w, g, &mut pool);
        w.set(&mut pool, "picker-ref-name", &[], json!(epp));
        if let Some(port) = self.rec.limit(PICKER_PORT).and_then(|l| l.value.as_deref()) {
            w.set(&mut pool, "picker-ref-port", &[], spelled_value(port));
        }
        if let Some(mode) = failure {
            w.set(&mut pool, "picker-failure-mode", &[], json!(mode));
        }
        let pool_id = w.finish(pool, "pool", &name, &format!("inferencepool-{name}.yaml"));
        w.op(&pool_id, Phase::Shift, Vec::new());
    }

    /// The HTTPRoute from the site's gateway to the InferencePools: one for
    /// the deployment, since two with the same match would leave all calls to
    /// one of them. Its rule lists the InferencePool of every pool a request
    /// may start at; the gateway shares calls between them evenly.
    fn route(&self, w: &mut Writer, groups: &[Group], (path_type, path): (&str, &str)) {
        let d = &self.rd.deployment;
        let backends: Vec<String> = groups.iter().map(|g| names::object_name(self.rec, d, Some(&g.start.name), None)).collect();
        let name = match backends.as_slice() {
            [one] => one.clone(),
            _ => names::object_name(self.rec, d, None, None),
        };
        let labels = names::pod_labels(self.rd, self.lock, &groups[0].start.name, &[]);
        let deployment = labels.iter().find(|(key, _)| key == names::DEPLOYMENT).map(|(_, v)| v.clone()).unwrap_or_default();
        let mut route = w.draft("route", &name);
        self.object_labels(w, &mut route, &deployment);
        let parent = |k: &str| self.spelling("gateway", "parent", k);
        match (parent("group"), parent("kind"), parent("name")) {
            (Some(group), Some(kind), Some(gw)) => {
                w.push(&mut route, "route-parents", &[], json!({}));
                w.set(&mut route, "parent-group", &["0"], json!(group));
                w.set(&mut route, "parent-kind", &["0"], json!(kind));
                w.set(&mut route, "parent-name", &["0"], json!(gw));
            }
            _ => self.refuse(
                w,
                "route.starts-at",
                format!("{} names no gateway the route hangs from", self.file()),
                "`spellings.gateway.parent` with `group`, `kind` and `name`".to_string(),
                format!("Name the site's gateway in {}.", self.file()),
            ),
        }
        w.push(&mut route, "route-rules", &[], json!({}));
        let pool_kind = self.rec.objects.get("pool").map(|o| (o.api_version.clone().unwrap_or_default(), o.kind.clone())).unwrap_or_default();
        let group = pool_kind.0.rsplit_once('/').map_or(pool_kind.0.as_str(), |(g, _)| g).to_string();
        let service = |k: &str| self.spelling("gateway", "backend", k);
        let services = service("kind").map(|kind| {
            let suffix = service("ends-with").unwrap_or_default();
            let named: Vec<String> = match service("one-for") {
                Some("pool") => backends.iter().map(|b| format!("{b}{suffix}")).collect(),
                _ => vec![format!("{}{suffix}", names::object_name(self.rec, d, None, None))],
            };
            (kind, named)
        });
        if let Some((kind, named)) = &services {
            for (i, backend) in named.iter().enumerate() {
                let i = i.to_string();
                w.push(&mut route, "rule-backends", &["0"], json!({}));
                w.set(&mut route, "backend-kind", &["0", &i], json!(kind));
                w.set(&mut route, "backend-name", &["0", &i], json!(backend));
                match service("port").map(spelled_value) {
                    Some(port) => {
                        w.set(&mut route, "backend-port", &["0", &i], port);
                    }
                    None => self.refuse(
                        w,
                        "route.starts-at",
                        format!("{} names no port of the {kind} calls go to", self.file()),
                        "`spellings.gateway.backend.port`".to_string(),
                        format!("Write the port the {kind} answers on in {}.", self.file()),
                    ),
                }
            }
        }
        for (i, backend) in backends.iter().enumerate().filter(|_| services.is_none()) {
            let i = i.to_string();
            w.push(&mut route, "rule-backends", &["0"], json!({}));
            w.set(&mut route, "backend-group", &["0", &i], json!(group));
            w.set(&mut route, "backend-kind", &["0", &i], json!(pool_kind.1));
            w.set(&mut route, "backend-name", &["0", &i], json!(backend));
        }
        w.push(&mut route, "rule-matches", &["0"], json!({}));
        w.set(&mut route, "match-path-type", &["0", "0"], json!(path_type));
        w.set(&mut route, "match-path-value", &["0", "0"], json!(path));
        // What tells this deployment's calls from another's on one gateway:
        // the deployment's name, in a header or as the first part of a host
        // name, where the record says callers put it.
        let mine = names::object_name(self.rec, d, None, None);
        if let Some(header) = self.spelling("gateway", "match", "header") {
            w.push(&mut route, "match-headers", &["0", "0"], json!({}));
            w.set(&mut route, "match-header-name", &["0", "0", "0"], json!(header));
            w.set(&mut route, "match-header-value", &["0", "0", "0"], json!(mine));
        }
        if let Some(domain) = self.spelling("gateway", "match", "host-ends-with") {
            w.push(&mut route, "route-hostnames", &[], json!(format!("{mine}.{}", domain.trim_start_matches('.'))));
        }
        let route_id = w.finish(route, "route", &name, &format!("httproute-{name}.yaml"));
        w.op(&route_id, Phase::Shift, Vec::new());
    }

    /// The endpoint picker itself: a Deployment that runs the picker the site
    /// builds (`spellings.picker.image`), reading the configuration from the
    /// ConfigMap mounted as a folder and choosing for the InferencePool
    /// `pool`, under the site's service account; and a Service on the port
    /// the InferencePool's `endpointPickerRef` names. Every flag, folder and
    /// name is a spelling of the record.
    fn picker(&self, w: &mut Writer, epp: &str, pool: &str, file: &str, deployment: &str) {
        let sp = |k: &str| self.spelling("picker", "process", k);
        let (Some(image), Some(account), Some(folder), Some(pool_flag), Some(config_flag), Some(port_flag), Some(port_name)) = (
            sp("image"),
            sp("service-account"),
            sp("config-folder"),
            sp("pool-flag"),
            sp("config-flag"),
            sp("port-flag"),
            sp("port-name"),
        ) else {
            self.refuse(
                w,
                "route.starts-at",
                format!("{} does not say how the endpoint picker is started", self.file()),
                "`spellings.picker.process` with `image`, `service-account`, `config-folder`, `pool-flag`, `config-flag`, `port-flag` and `port-name`".to_string(),
                format!("Spell how the site starts its endpoint picker in {}.", self.file()),
            );
            return;
        };
        let Some(port) = self.rec.limit(PICKER_PORT).and_then(|l| l.value.clone()) else { return };
        // The picker's pods carry its own label alone: with the deployment's,
        // an InferencePool that selects by the deployment would count them
        // as members.
        let picked = |w: &mut Writer, d: &mut Draft, slot: &str| {
            w.set(d, slot, &[names::PICKER], json!(epp));
        };

        // The Deployment.
        let mut dep = w.draft("picker-deployment", epp);
        self.object_labels(w, &mut dep, deployment);
        w.set(&mut dep, "deployment-replicas", &[], json!(1));
        picked(w, &mut dep, "deployment-selector");
        let mut pod = Draft::new();
        picked(w, &mut pod, "pod-label");
        w.set(&mut pod, "pod-service-account", &[], json!(account));
        w.push(&mut pod, "pod-containers", &[], json!({}));
        w.set(&mut pod, "container-name", &["0"], json!(names::PICKER.rsplit('/').next().unwrap_or("picker")));
        w.set(&mut pod, "container-image", &["0"], json!(image));
        let config = format!("{}/{file}", folder.trim_end_matches('/'));
        w.set(&mut pod, "container-args", &["0"], json!([pool_flag, pool, config_flag, config, port_flag, port]));
        w.push(&mut pod, "container-ports", &["0"], json!({}));
        w.set(&mut pod, "port-name", &["0", "0"], json!(port_name));
        w.set(&mut pod, "port-number", &["0", "0"], spelled_value(&port));
        w.push(&mut pod, "container-mounts", &["0"], json!({}));
        w.set(&mut pod, "mount-name", &["0", "0"], json!("config"));
        w.set(&mut pod, "mount-path", &["0", "0"], json!(folder));
        w.push(&mut pod, "pod-volumes", &[], json!({}));
        w.set(&mut pod, "volume-name", &["0"], json!("config"));
        w.set(&mut pod, "volume-config-map", &["0"], json!(epp));
        w.put(&mut dep, "deployment-template", &[], pod);
        let dep_id = w.finish(dep, "picker-deployment", epp, &format!("deployment-{epp}.yaml"));
        w.op(&dep_id, Phase::Build, Vec::new());

        // The Service the InferencePool names.
        let mut svc = w.draft("picker-service", epp);
        self.object_labels(w, &mut svc, deployment);
        picked(w, &mut svc, "service-selector");
        w.push(&mut svc, "service-ports", &[], json!({}));
        w.set(&mut svc, "service-port-number", &["0"], spelled_value(&port));
        w.set(&mut svc, "service-target-port", &["0"], spelled_value(&port));
        let svc_id = w.finish(svc, "picker-service", epp, &format!("service-{epp}.yaml"));
        w.op(&svc_id, Phase::Build, Vec::new());
    }

    /// The labels every object of this target carries: the deployment, the
    /// revision it was rendered from, and the fence generation it was written
    /// under when the render has one (docs/102 §8.7 rule 3).
    fn object_labels(&self, w: &mut Writer, d: &mut Draft, deployment: &str) {
        w.set(d, "object-label", &[names::DEPLOYMENT], json!(deployment));
        w.set(d, "object-label", &[names::REVISION], json!(self.lock.short()));
        if let Some(g) = self.rd.revision.generation {
            w.set(d, "object-label", &[names::GENERATION], json!(g.to_string()));
        }
    }

    /// Refuse a group whose role filters would also pick the members of a
    /// pool outside it: the selector is the deployment's.
    fn overlap(&self, w: &mut Writer, g: &Group, roles: &BTreeSet<(String, String)>) {
        for pool in self.rd.pools.iter().filter(|p| !g.pools.iter().any(|q| q.name == p.name)) {
            for wk in &pool.runs {
                let Some(kind) = self.rd.work(wk).and_then(|n| n.kind.clone()) else { continue };
                let role = (self.spelling("work-kinds", &kind, "role-label"), self.spelling("work-kinds", &kind, "role-value"));
                if let (Some(k), Some(v)) = role
                    && roles.contains(&(k.to_string(), v.to_string()))
                {
                    self.refuse(
                        w,
                        &format!("pools.{}.runs", pool.name),
                        format!(
                            "pool '{}' runs '{wk}', whose role label the picker for '{}' filters by, and no request of that picker goes to '{}'",
                            pool.name, g.start.name, pool.name
                        ),
                        "the members a picker chooses between told apart from every other pool of the deployment".to_string(),
                        "Give the pools their own deployments, or route to them.".to_string(),
                    );
                }
            }
        }
    }

    /// The handler that chooses which profile runs: the one profile of a
    /// single pool; or, for several pools the walker takes a request through,
    /// the profile a call names in a header (`header-profile-handler`), the
    /// first stage's when it names none. A handler that ran every stage in one
    /// call (`disagg-profile-handler`) would land each request on an answering
    /// pool's member, which runs the whole request when no proxy in its pod
    /// hands the prompt on (llm-d-inference-scheduler
    /// `docs/disaggregation.md:131-140`): the prompt pool would serve nothing
    /// through the gateway.
    fn handler(&self, w: &mut Writer, g: &Group) -> Plugin {
        if g.single() {
            let kind = self.spelling("picker", "single-handler", "plugin-type").unwrap_or_default().to_string();
            if kind.is_empty() {
                self.refuse(
                    w,
                    "route.starts-at",
                    format!("{} spells no single-profile handler", self.file()),
                    "`spellings.picker.single-handler.plugin-type`".to_string(),
                    format!("Spell it in {}.", self.file()),
                );
            }
            return Plugin {
                name: kind.clone(),
                kind,
                params: Vec::new(),
            };
        }
        // Several pools: the walker takes each request through the steps and
        // asks the picker for one stage per call, naming the stage's profile
        // in a header; a call that names none is the first stage's.
        let sp = |k: &str| self.spelling("picker", "walked-handler", k);
        match (sp("plugin-type"), sp("header-parameter"), sp("header"), sp("default-parameter")) {
            (Some(kind), Some(header_param), Some(header), Some(default_param)) => Plugin {
                name: kind.to_string(),
                kind: kind.to_string(),
                params: vec![(header_param.to_string(), json!(header)), (default_param.to_string(), json!(g.start.name))],
            },
            _ => {
                self.refuse(
                    w,
                    "route.starts-at",
                    format!(
                        "a request to '{}' goes through {} pools, one stage per call of the walker, and {} spells no handler that runs the one stage a call names",
                        g.start.name,
                        g.pools.len(),
                        self.file()
                    ),
                    "`spellings.picker.walked-handler` with `plugin-type`, `header-parameter`, `header` and `default-parameter`".to_string(),
                    "Spell the picker's handler of one profile per call, or render on a target that routes between pools itself.".to_string(),
                );
                Plugin {
                    name: String::new(),
                    kind: String::new(),
                    params: Vec::new(),
                }
            }
        }
    }

    /// The pool's `targetPorts` and `appProtocol`: the ports whose `serves`
    /// holds `api`, the same on every pool of the group.
    fn ports(&self, w: &mut Writer, g: &Group, d: &mut Draft) {
        let mut seen: Option<(BTreeSet<i64>, BTreeSet<String>, String)> = None;
        for pool in &g.pools {
            let api: Vec<_> = pool.engine.ports.iter().filter(|p| p.serves.iter().any(|s| s == "api")).collect();
            if api.is_empty() {
                self.refuse(
                    w,
                    &format!("pools.{}.engine", pool.name),
                    format!("engine '{}' of pool '{}' serves calls on no port", pool.engine.name, pool.name),
                    "a port whose `serves:` holds `api` in the engine's record".to_string(),
                    format!("Add `serves: [api]` to a port of engines/{}.yaml.", pool.engine.name),
                );
                return;
            }
            let numbers: BTreeSet<i64> = api.iter().map(|p| p.number).collect();
            let protocols: BTreeSet<String> = api.iter().map(|p| p.protocol.clone()).collect();
            match &seen {
                None => seen = Some((numbers, protocols, pool.name.clone())),
                Some((n, pr, first)) if *n != numbers || *pr != protocols => {
                    self.refuse(
                        w,
                        &format!("pools.{}.engine", pool.name),
                        format!("pool '{}' serves calls on other ports than '{first}', and one picker chooses between them", pool.name),
                        "the same `api` ports on every pool a request goes through".to_string(),
                        "Serve calls on the same port in every pool of the route.".to_string(),
                    );
                    return;
                }
                Some(_) => {}
            }
        }
        let Some((numbers, protocols, _)) = seen else { return };
        for (i, n) in numbers.iter().enumerate() {
            w.push(d, "pool-target-ports", &[], json!({}));
            w.set(d, "target-port-number", &[&i.to_string()], json!(n));
        }
        let protocol = protocols.iter().next().cloned().unwrap_or_default();
        match self.spelling("protocols", &protocol, "app-protocol") {
            Some(app) if protocols.len() == 1 => {
                w.set(d, "pool-app-protocol", &[], json!(app));
            }
            _ => self.refuse(
                w,
                &format!("pools.{}.engine", g.start.name),
                format!("the pool's calls are served over '{}', and {} spells no protocol of the pool for it", protocols.iter().cloned().collect::<Vec<_>>().join("', '"), self.file()),
                format!("`spellings.protocols.{protocol}.app-protocol`"),
                "Serve calls over a protocol the pool takes.".to_string(),
            ),
        }
    }

    /// The `EndpointPickerConfig`, written through the record's slots and
    /// emitted as YAML text.
    fn picker_text(&self, w: &mut Writer, plugins: &[Plugin], profiles: &[Profile], shared: &Shared) -> String {
        let mut d = Draft::new();
        if let Some(kind) = self.rec.objects.get("picker-config").cloned() {
            if let Some(v) = kind.api_version {
                w.set(&mut d, "picker-api-version", &[], json!(v));
            }
            w.set(&mut d, "picker-kind", &[], json!(kind.kind));
        }
        if !shared.gates.is_empty() {
            w.set(&mut d, "picker-feature-gates", &[], json!(shared.gates.iter().collect::<Vec<_>>()));
        }
        for (i, p) in plugins.iter().filter(|p| !p.kind.is_empty()).enumerate() {
            let i = i.to_string();
            w.push(&mut d, "picker-plugins", &[], json!({}));
            w.set(&mut d, "plugin-name", &[&i], json!(p.name));
            w.set(&mut d, "plugin-type", &[&i], json!(p.kind));
            for (k, v) in &p.params {
                w.set(&mut d, "plugin-parameter", &[&i, k], v.clone());
            }
        }
        for (i, profile) in profiles.iter().enumerate() {
            let i = i.to_string();
            w.push(&mut d, "picker-profiles", &[], json!({}));
            w.set(&mut d, "profile-name", &[&i], json!(profile.name));
            for (j, (r, weight)) in profile.refs.iter().enumerate() {
                let j = j.to_string();
                w.push(&mut d, "profile-plugins", &[&i], json!({}));
                w.set(&mut d, "profile-plugin-ref", &[&i, &j], json!(r));
                if let Some(weight) = weight {
                    w.set(&mut d, "profile-plugin-weight", &[&i, &j], weight.clone());
                }
            }
        }
        if let Some(detector) = &shared.detector {
            w.set(&mut d, "flow-saturation-detector", &[], json!(detector));
        }
        for (slot, value) in &shared.slotted {
            w.set(&mut d, slot, &[], value.clone());
        }
        yaml::emit(d.value())
    }
}

// ---------------------------------------------------------------------------
// observe

/// The value at slot `slot` of `v`, its places filled from `keys`.
fn at<'v>(record: &TargetRecord, v: &'v Value, slot: &str, keys: &[&str]) -> Option<&'v Value> {
    let full = record.slot(slot).ok()?.full();
    let mut keys = keys.iter();
    let mut here = v;
    for part in full.split('.').filter(|p| !p.is_empty()) {
        if part == "*" {
            here = here.get(*keys.next()?)?;
        } else if let Some(name) = part.strip_suffix("[]") {
            here = here.get(name)?.get(keys.next()?.parse::<usize>().ok()?)?;
        } else {
            here = here.get(part)?;
        }
    }
    Some(here)
}

fn count(record: &TargetRecord, v: &Value, slot: &str, keys: &[&str]) -> usize {
    at(record, v, slot, keys).and_then(Value::as_array).map_or(0, Vec::len)
}

fn manifest(o: &Object) -> Option<&Value> {
    match &o.body {
        crate::contract::Body::Manifest(v) => Some(v),
        crate::contract::Body::Text { .. } => None,
    }
}

/// The picker configuration a ConfigMap holds, read back.
fn picker_of(record: &TargetRecord, cm: &Value) -> Option<Value> {
    let file = record.spelling("picker", "config-file", "name").unwrap_or("config.yaml");
    let text = at(record, cm, "config-file", &[file])?.as_str()?;
    let span = pact_diag::Span::whole_file("picker-config.yaml");
    pact_doc::parse_yaml(text, &span.file).ok().map(|n| n.to_json())
}

/// Read the objects of this target back: per pool each InferencePool fronts,
/// the revision it was rendered from, the role label the picker keeps its
/// members by, and the failure mode; and every scorer's weight in every
/// profile, as a share of the pick (`<pool>/<profile>/<plugin>`).
///
/// Each unit names its pool, and the fence generation the InferencePool was
/// written under when its labels carry `pact/generation`. Gateway replicas'
/// configuration generations are left empty: the InferencePool's status
/// holds, per parent Gateway, its `parentRef` and `conditions` (read from
/// gateway-api-inference-extension site-src/guides/implementers.md:196-204)
/// and no generation a replica acknowledged; PACT's own gateway reports its
/// acknowledgements through the observed-state file. The splits are left empty
/// too: a scorer's weight is no share of traffic, and the route sends all of
/// it to the one InferencePool whatever its revision.
pub fn observe(objects: &[Object], record: &TargetRecord) -> ObservedSlice {
    let mut out = ObservedSlice::default();
    let kind_of = |k: &str| record.objects.get(k).map(|o| o.kind.clone()).unwrap_or_default();
    let (pool_kind, cm_kind) = (kind_of("pool"), kind_of("picker-config-map"));
    for o in objects.iter().filter(|o| o.kind == pool_kind) {
        let Some(v) = manifest(o) else { continue };
        let deployment = o.id.split_once('#').map_or("", |(d, _)| d);
        let revision = at(record, v, "object-label", &[names::REVISION]).and_then(Value::as_str).map(str::to_string);
        let generation = at(record, v, "object-label", &[names::GENERATION]).and_then(Value::as_str).and_then(|g| g.parse().ok());
        let failure = at(record, v, "picker-failure-mode", &[]).and_then(Value::as_str).map(str::to_string);
        let epp = at(record, v, "picker-ref-name", &[]).and_then(Value::as_str).unwrap_or_default();
        let picker = objects
            .iter()
            .filter(|c| c.kind == cm_kind && c.name == epp)
            .find_map(|c| manifest(c).and_then(|m| picker_of(record, m)));
        let selected = at(record, v, "pool-selector", &[names::POOL]).and_then(Value::as_str).map(str::to_string);
        let mut pools: Vec<(String, Option<String>)> = Vec::new();
        if let Some(p) = &picker {
            // Each profile is a pool; its role filter's label is the role.
            let param = record.spelling("picker", "role-filter", "parameter").unwrap_or_default();
            let filters: BTreeMap<String, String> = (0..count(record, p, "picker-plugins", &[]))
                .filter_map(|i| {
                    let i = i.to_string();
                    let name = at(record, p, "plugin-name", &[&i])?.as_str()?.to_string();
                    let labels = at(record, p, "plugin-parameter", &[&i, param])?.as_object()?;
                    let role = labels.values().next()?.as_str()?.to_string();
                    Some((name, role))
                })
                .collect();
            for i in 0..count(record, p, "picker-profiles", &[]) {
                let i = i.to_string();
                let Some(name) = at(record, p, "profile-name", &[&i]).and_then(Value::as_str) else { continue };
                let mut role = None;
                for j in 0..count(record, p, "profile-plugins", &[&i]) {
                    let j = j.to_string();
                    let Some(r) = at(record, p, "profile-plugin-ref", &[&i, &j]).and_then(Value::as_str) else { continue };
                    if let Some(found) = filters.get(r) {
                        role = Some(found.clone());
                    }
                }
                pools.push((name.to_string(), role));
            }
        } else if let Some(p) = selected {
            pools.push((p, None));
        }
        for (pool, role) in pools {
            out.units.push(ObservedUnit {
                unit: ids::unit(deployment, &pool),
                revision: revision.clone(),
                role,
                mode: failure.clone(),
                drained: false,
                replicas: None,
                pool: Some(pool),
                generation,
                ready: None,
                restarts: None,
                started_at: None,
                rotations: None,
            });
        }
    }
    out.units.sort_by(|a, b| a.unit.cmp(&b.unit));
    out.units.dedup_by(|a, b| a.unit == b.unit);
    out
}
