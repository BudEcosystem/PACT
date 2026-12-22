//! The builder's step: a demand vector, with provenance, on every node and
//! edge (docs/102 §7.3 "Costs"; plan D4). Owner: slice S2 of phases 5-6.
//!
//! Runs last, over every node and hyperedge the other steps made, and fills
//! each term a figure is recorded or measured for. **The builder never
//! predicts**: a figure nobody recorded or measured is `unknown`, saying why
//! — only the named predictors (`pact_ir::predict`) predict, and never into
//! the IR.
//!
//! | Term | Where | Figure, provenance |
//! |---|---|---|
//! | memory per tier | a pool (L3, the resolved pool's id) | the fit's terms per member, summed by tier (`device`, `host`): `recorded`, naming the fit, the engine record and the model row |
//! | memory per tier | a keep's tier (L3) | the tier's `holds:`: `recorded`, naming the deployment's line |
//! | money per hour | a pool | the device class's `price` (the request's quota, `on-demand` when it names none) × the devices of its floor of members: `recorded`, naming the price's source |
//! | energy | a pool | the class's `power` × the same devices, in watts at most: `recorded` |
//! | latency per promise word | the route (L2) and every L1 call it realises | `measurements/<d>.yaml` read at the deployment's typical input (`first-reply-within` from `input-seconds`, `per-word-under` from `output-per-second`): `measured`, with its harness, sample size **and statistic** — only when the record's `revision:` is this revision's digest (or its first twelve hex digits); a measurement of another revision, or of none named, is `unknown` |
//! | bandwidth per link class | a hand-off and every edge it completes | the cluster's `link-classes.<c>.bandwidth`: `recorded`, naming it and the transport record |
//! | everything else | every node and edge | `unknown`, saying why |
//!
//! A term another step already filled is kept as it is: this step only
//! fills what is empty, so it never overwrites an observation.

use std::collections::BTreeMap;

use pact_control::demand::derive::PROMISE_WORDS;
use pact_control::figures::curve::Curve;
use pact_doc::Node as Doc;
use pact_loader::serving::exposure::{bytes_per_second, money_per_hour, watts};
use pact_loader::serving::resolved::{CompletionFact, ResolvedDeployment};
use pact_loader::serving::{Catalogue, text_of};

use super::Inputs;
use crate::ir::{DemandVector, EdgeKind, Figure, FigureProvenance, Hyperedge, Interface, Ir, Level, Node};

/// The quota a device request that names none is priced at (the figures'
/// own default).
const DEFAULT_QUOTA: &str = pact_control::figures::DEFAULT_QUOTA;

/// The units figures are written in.
const BYTES_PER_MEMBER: &str = "bytes per member";
const BYTES: &str = "bytes";
const BYTES_A_SECOND: &str = "bytes a second";
const SECONDS: &str = "seconds";
const WATTS: &str = "W";
const OPERATIONS: &str = "operations a second";

/// Why a term nobody gives is unknown.
const NO_COMPUTE: &str = "nothing measured or calibrated what it computes, and the builder never predicts";
const NOT_PRICED: &str = "only a pool holds devices, so only a pool is priced";
const NO_POWER: &str = "only a pool holds devices, so only a pool draws power";
const NO_MEMORY: &str = "no fit term, tier or record says what it holds";

pub(crate) fn fill(inputs: &Inputs, ir: &mut Ir) {
    let figures = Figures::read(inputs);
    for n in &mut ir.nodes {
        let mut v = figures.of_node(n);
        defaults(&mut v, n.level, &n.interfaces);
        merge(&mut n.demand, v);
    }
    for h in &mut ir.hyperedges {
        let mut v = figures.of_edge(h);
        defaults(&mut v, Level::R, &[]);
        merge(&mut h.demand, v);
    }
}

/// Fill what a node at `level` with `interfaces` owes and nothing gave.
fn defaults(v: &mut DemandVector, level: Level, interfaces: &[Interface]) {
    v.compute.get_or_insert_with(|| Figure::unknown(OPERATIONS, NO_COMPUTE));
    v.money_per_hour.get_or_insert_with(|| Figure::unknown("per hour", NOT_PRICED));
    v.energy.get_or_insert_with(|| Figure::unknown(WATTS, NO_POWER));
    let holds = interfaces.iter().any(|i| matches!(i, Interface::Placeable | Interface::HoldsState));
    if holds && v.memory.is_empty() && level != Level::L0 {
        v.memory.insert("device".into(), Figure::unknown(BYTES, NO_MEMORY));
    }
}

/// `add` laid into `into`: a term already there is kept.
fn merge(into: &mut DemandVector, add: DemandVector) {
    if into.compute.is_none() {
        into.compute = add.compute;
    }
    for (k, f) in add.memory {
        into.memory.entry(k).or_insert(f);
    }
    for (k, f) in add.bandwidth {
        into.bandwidth.entry(k).or_insert(f);
    }
    for (k, f) in add.latency {
        into.latency.entry(k).or_insert(f);
    }
    if into.money_per_hour.is_none() {
        into.money_per_hour = add.money_per_hour;
    }
    if into.energy.is_none() {
        into.energy = add.energy;
    }
}

/// Every figure the inputs record or measure, by the id it belongs to.
#[derive(Debug, Default)]
pub(crate) struct Figures {
    /// Node or edge id → its figures.
    by_id: BTreeMap<String, DemandVector>,
    /// The route's id, whose latency the L1 calls it serves share.
    route: String,
    /// The deployment the IR is of.
    deployment: String,
}

impl Figures {
    pub(crate) fn read(inputs: &Inputs) -> Figures {
        let rd = inputs.deployment;
        let cat = &inputs.catalogue;
        let mut out = Figures { by_id: BTreeMap::new(), route: rd.route.id.clone(), deployment: rd.deployment.clone() };
        let cluster = cat.cluster(&rd.cluster.name);
        let cluster_file = format!("clusters/{}/cluster.yaml", rd.cluster.name);
        for p in &rd.pools {
            let v = out.by_id.entry(p.id.clone()).or_default();
            if p.outside {
                let why = format!("'{}' is run outside this catalogue", p.name);
                v.memory.insert("device".into(), Figure::unknown(BYTES_PER_MEMBER, why.clone()));
                v.money_per_hour = Some(Figure::unknown("per hour", why.clone()));
                v.energy = Some(Figure::unknown(WATTS, why));
                continue;
            }
            pool_memory(v, rd, p);
            pool_devices(v, rd, p, cluster, &cluster_file);
        }
        for k in &rd.keeps {
            for t in &k.tiers {
                let tier = t.medium.clone().unwrap_or_else(|| t.name.clone());
                let at = format!("deployments/{}: keeps.{}.tiers.{}.holds", rd.deployment, k.name, t.name);
                let f = match t.holds.as_deref() {
                    Some(h) => match pact_loader::hardware::bytes(h) {
                        Some(b) => Figure::new(Some(b as f64), BYTES, FigureProvenance::Recorded { source: at }),
                        None => Figure::unknown(BYTES, format!("{at} does not read as an amount of memory")),
                    },
                    None => Figure::unknown(BYTES, format!("the tier '{}' of '{}' says nothing of what it holds", t.name, k.name)),
                };
                out.by_id.entry(t.id.clone()).or_default().memory.insert(tier, f);
            }
        }
        // Bandwidth per link class, on a hand-off and every edge it completes.
        for h in &rd.hand_offs {
            let Some(class) = h.link_class.as_deref() else {
                continue;
            };
            let f = link_bandwidth(cat, cluster, &cluster_file, class, &h.over);
            out.by_id.entry(h.id.clone()).or_default().bandwidth.insert(class.to_string(), f.clone());
            for e in rd.edges.iter().filter(|e| matches!(&e.completion, Some(CompletionFact::Written(w)) if *w == h.name)) {
                out.by_id.entry(e.id.clone()).or_default().bandwidth.insert(class.to_string(), f.clone());
            }
        }
        // Latency per promise word, on the route.
        let latency = latency(cat, rd);
        out.by_id.entry(rd.route.id.clone()).or_default().latency.extend(latency);
        out
    }

    /// The figures of node `n`: its own, or for an L1 call the route's for
    /// each word the call promises, when this deployment serves the call.
    pub(crate) fn of_node(&self, n: &Node) -> DemandVector {
        let mut v = self.by_id.get(&n.id).cloned().unwrap_or_default();
        if n.level == Level::L1 {
            let promised: Vec<String> =
                n.attrs.get("promises").and_then(serde_json::Value::as_object).map(|m| m.keys().cloned().collect()).unwrap_or_default();
            let served = self.by_id.get(&self.route).filter(|_| self.serves(n));
            for word in promised {
                let f = served
                    .and_then(|r| r.latency.get(&word).cloned())
                    .unwrap_or_else(|| Figure::unknown(SECONDS, "no deployment this IR holds measured it for this call"));
                v.latency.insert(word, f);
            }
        }
        v
    }

    /// Whether the L1 call `n` is served by this deployment: its model row's
    /// `served-by` (the call's `served-by` attribute) names it.
    fn serves(&self, n: &Node) -> bool {
        n.attrs
            .get("served-by")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|a| a.iter().any(|d| d.as_str() == Some(self.deployment.as_str())))
    }

    pub(crate) fn of_edge(&self, h: &Hyperedge) -> DemandVector {
        let mut v = self.by_id.get(&h.id).cloned().unwrap_or_default();
        if h.kind == EdgeKind::Dataflow && v.bandwidth.is_empty() {
            v.bandwidth.insert("unassigned".into(), Figure::unknown(BYTES_A_SECOND, "no hand-off names a link class for it"));
        }
        v
    }
}


/// The fit of `p`'s members, summed by tier: recorded, or unknown when a
/// term has no size.
fn pool_memory(v: &mut DemandVector, rd: &ResolvedDeployment, p: &pact_loader::serving::resolved::PoolNode) {
    let several = p.assignment.len() > 1;
    for g in &p.assignment {
        let mut tiers: BTreeMap<&str, Option<u64>> = BTreeMap::new();
        for t in &g.fit.terms {
            let tier = if t.on_host { "host" } else { "device" };
            let sum = tiers.entry(tier).or_insert(Some(0));
            *sum = match (*sum, t.bytes) {
                (Some(a), Some(b)) => Some(a + b),
                _ => None,
            };
        }
        let what: Vec<&str> = g.fit.terms.iter().map(|t| t.what.as_str()).collect();
        let source = format!(
            "deployments/{}: the fit of '{}' on '{}' (engines/{} memory terms, the model rows' sizes): {}",
            rd.deployment,
            p.name,
            g.class,
            p.engine.name,
            what.join(", ")
        );
        for (tier, bytes) in tiers {
            let key = if several { format!("{}.{tier}", g.class) } else { tier.to_string() };
            let f = match bytes {
                Some(b) => Figure::new(Some(b as f64), BYTES_PER_MEMBER, FigureProvenance::Recorded { source: source.clone() }),
                None => Figure::unknown(BYTES_PER_MEMBER, format!("a term of the fit of '{}' on '{}' has no size", p.name, g.class)),
            };
            v.memory.insert(key, f);
        }
    }
    if p.assignment.is_empty() {
        v.memory.insert("device".into(), Figure::unknown(BYTES_PER_MEMBER, format!("'{}' is placed on no device class", p.name)));
    }
}

/// `value.path` of a document, by dotted path.
fn at<'a>(n: &'a Doc, path: &[&str]) -> Option<&'a Doc> {
    path.iter().try_fold(n, |n, k| n.get(k))
}

/// What `p`'s devices cost an hour and draw at most, at its floor of
/// members: recorded from the device class's `price` and `power`.
fn pool_devices(v: &mut DemandVector, rd: &ResolvedDeployment, p: &pact_loader::serving::resolved::PoolNode, cluster: Option<&Doc>, file: &str) {
    if p.assignment.is_empty() {
        let why = format!("'{}' is placed on no device class", p.name);
        v.money_per_hour = Some(Figure::unknown("per hour", why.clone()));
        v.energy = Some(Figure::unknown(WATTS, why));
        return;
    }
    let floor = p.replicas.as_ref().and_then(|r| r.at_least).unwrap_or(1).max(0) as u64;
    let requests = rd
        .field(&format!("pools.{}.runs-on.devices", p.name))
        .and_then(|f| f.value.as_array().cloned())
        .unwrap_or_default();
    let mut money: Result<(f64, String, Vec<String>), String> = Ok((0.0, String::new(), Vec::new()));
    let mut power: Result<(f64, Vec<String>), String> = Ok((0.0, Vec::new()));
    for g in &p.assignment {
        let members = g.members_at_least.map_or(floor, |n| n.max(0) as u64);
        let count = members * g.devices_per_member;
        let quota = requests
            .iter()
            .find(|r| r.get("class").and_then(serde_json::Value::as_str) == Some(g.class.as_str()))
            .and_then(|r| r.get("quota")?.as_str().map(str::to_string))
            .unwrap_or_else(|| DEFAULT_QUOTA.to_string());
        let class = cluster.and_then(|c| at(c, &["devices", &g.class]));
        let price_at = format!("{file} devices.{}.price.{quota}", g.class);
        money = money.and_then(|(sum, currency, mut sources)| {
            let figure = class.and_then(|c| at(c, &["price", &quota])).ok_or_else(|| format!("{price_at} is not written"))?;
            let written = figure.get("value").and_then(text_of).ok_or_else(|| format!("{price_at} has no value"))?;
            let (amount, cur) = money_per_hour(&written).ok_or_else(|| format!("{price_at} is `{written}`, which is not money an hour"))?;
            if !currency.is_empty() && currency != cur {
                return Err(format!("'{}' is priced in {currency} and {cur}", p.name));
            }
            sources.push(format!("{price_at} ({}) × {count} device(s)", source_of(figure)));
            Ok((sum + amount * count as f64, cur, sources))
        });
        let power_at = format!("{file} devices.{}.power", g.class);
        power = power.and_then(|(sum, mut sources)| {
            let figure = class.and_then(|c| c.get("power")).ok_or_else(|| format!("{power_at} is not written"))?;
            let written = figure.get("value").and_then(text_of).ok_or_else(|| format!("{power_at} has no value"))?;
            let w = watts(&written).ok_or_else(|| format!("{power_at} is `{written}`, which is not watts"))?;
            sources.push(format!("{power_at} ({}) × {count} device(s)", source_of(figure)));
            Ok((sum + w * count as f64, sources))
        });
    }
    v.money_per_hour = Some(match money {
        Ok((sum, cur, sources)) => Figure::new(Some(sum), format!("{cur} per hour"), FigureProvenance::Recorded { source: sources.join("; ") }),
        Err(why) => Figure::unknown("per hour", why),
    });
    v.energy = Some(match power {
        Ok((sum, sources)) => Figure::new(Some(sum), WATTS, FigureProvenance::Recorded { source: sources.join("; ") }),
        Err(why) => Figure::unknown(WATTS, why),
    });
}

/// A recorded figure's `provenance.source`, or what it is when it says none.
fn source_of(figure: &Doc) -> String {
    figure.get("provenance").and_then(|p| p.get("source")).and_then(text_of).unwrap_or_else(|| "no source written".to_string())
}

/// A link class's bandwidth: recorded from the cluster's line, naming the
/// transport records the hand-off goes over.
fn link_bandwidth(cat: &Catalogue, cluster: Option<&Doc>, file: &str, class: &str, over: &[String]) -> Figure {
    let at_line = format!("{file} link-classes.{class}.bandwidth");
    let Some(written) = cluster.and_then(|c| at(c, &["link-classes", class, "bandwidth"])).and_then(text_of) else {
        return Figure::unknown(BYTES_A_SECOND, format!("{at_line} is not written"));
    };
    let Some(rate) = bytes_per_second(&written).or_else(|| bits_per_second(&written).map(|b| b / 8.0)) else {
        return Figure::unknown(BYTES_A_SECOND, format!("{at_line} is `{written}`, which is not a rate"));
    };
    let mut sources = vec![at_line];
    for t in over {
        if let Some(s) = cat.records("transports", t).and_then(|r| at(r, &["tokens", "transports", t, "source"])).and_then(text_of) {
            sources.push(format!("records/transports/{t}: {s}"));
        }
    }
    Figure::new(Some(rate), BYTES_A_SECOND, FigureProvenance::Recorded { source: sources.join("; ") })
}

/// Bits a second: `400 Gb/s`, `100 Mbit/s`.
fn bits_per_second(text: &str) -> Option<f64> {
    let t = text.trim();
    let at = t.find(|c: char| !(c.is_ascii_digit() || c == '.'))?;
    let (n, unit) = t.split_at(at);
    let n: f64 = n.parse().ok()?;
    let unit = unit.trim().strip_suffix("/s")?;
    let scale = match unit {
        "b" | "bit" => 1.0,
        "Kb" | "Kbit" => 1e3,
        "Mb" | "Mbit" => 1e6,
        "Gb" | "Gbit" => 1e9,
        "Tb" | "Tbit" => 1e12,
        _ => return None,
    };
    Some(n * scale)
}

/// The route's latency per promise word the deployment writes: measured
/// from `measurements/<d>.yaml` at the deployment's typical input, with its
/// harness, sample size and statistic; unknown, saying why, otherwise.
fn latency(cat: &Catalogue, rd: &ResolvedDeployment) -> BTreeMap<String, Figure> {
    let words: Vec<&str> = PROMISE_WORDS.iter().copied().filter(|w| rd.field(&format!("promises.{w}")).is_some()).collect();
    let mut out = BTreeMap::new();
    if words.is_empty() {
        return out;
    }
    let file = format!("measurements/{}.yaml", rd.deployment);
    let measured = cat.measurement(&rd.deployment);
    let typical = pact_control::figures::publish::typical_input(cat, rd);
    let spec = pact_loader::serving::resolved::json::digest(rd);
    for word in words {
        let f = match (measured, &typical) {
            (None, _) => Figure::unknown(SECONDS, format!("there is no {file}")),
            (Some(m), typical) => match measured_at(m, &file, &spec) {
                Err(why) => Figure::unknown(SECONDS, why),
                Ok(()) => measured_latency(m, &file, word, typical.as_ref().map(|(_, t)| *t)),
            },
        };
        out.insert(word.to_string(), f);
    }
    out
}

/// Whether the measurement was taken on the revision whose digest is
/// `spec`: its `revision:` is that digest, or its first twelve (or more)
/// hex digits. A measurement keyed to another revision — the deployment
/// since changed, or a patch the optimiser is weighing — or to none is
/// attached to no figure of this one (docs/102 §7.2: a measurement attaches
/// by what it was taken on, never by the deployment's name alone).
pub(crate) fn measured_at(m: &Doc, file: &str, spec: &str) -> Result<(), String> {
    let hex = |d: &str| d.trim().strip_prefix("sha256:").unwrap_or(d.trim()).to_ascii_lowercase();
    match m.get("revision").and_then(text_of) {
        None => Err(format!("{file} names no revision it was measured at (`revision:`), so it is attached to none")),
        Some(r) if hex(&r).len() >= 12 && hex(spec).starts_with(&hex(&r)) => Ok(()),
        Some(r) => Err(format!("{file} was measured at the revision {r}, and this one is {spec}: nobody measured it")),
    }
}

/// One promise word read off a measurement record.
fn measured_latency(m: &Doc, file: &str, word: &str, typical: Option<f64>) -> Figure {
    let prov = m.get("provenance");
    let harness = prov.and_then(|p| p.get("harness")).and_then(text_of).filter(|h| !h.is_empty());
    let sample = prov.and_then(|p| p.get("sample-size")).and_then(text_of).and_then(|t| t.parse::<u64>().ok());
    let (Some(harness), Some(sample_size)) = (harness, sample) else {
        return Figure::unknown(SECONDS, format!("{file} does not say how it was measured (a harness and a sample size)"));
    };
    let Some(typical) = typical else {
        return Figure::unknown(SECONDS, "the deployment's load says no typical input to read the measurement at");
    };
    let value = match word {
        "first-reply-within" => Curve::read(m.get("input-seconds")).and_then(|c| c.at(typical)),
        "per-word-under" => Curve::read(m.get("output-per-second")).and_then(|c| c.at(typical)).filter(|r| *r > 0.0).map(|r| 1.0 / r),
        _ => return Figure::unknown(SECONDS, format!("{file} measures nothing `{word}` is read from")),
    };
    match value {
        Some(v) => Figure::new(
            Some(v),
            SECONDS,
            FigureProvenance::Measured {
                source: format!("{file} at {typical} input"),
                harness,
                sample_size,
                statistic: m.get("statistic").and_then(text_of),
            },
        ),
        None => Figure::unknown(SECONDS, format!("{file} measured no input as long as {typical}")),
    }
}

#[cfg(test)]
mod tests {
    //! Costs over `tests/trees/serving-ir-agent`'s `tries-a`, on a hand-built
    //! IR holding the resolved deployment's ids. An operation is read from
    //! the table, never spelled here.
    use std::path::{Path, PathBuf};

    use pact_loader::serving::{Checked, resolve};
    use serde_json::json;

    use super::*;
    use crate::ir::{ProvenanceKind, spec_row};
    use crate::testing::IrBuilder;

    fn repo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn checked() -> Checked {
        let text = std::fs::read_to_string(repo().join("spec/schema.yaml")).unwrap();
        let mut d = pact_diag::Diagnostics::new();
        let schema = pact_schema::from_doc::schema_from_yaml(&text, &mut d);
        let models = std::fs::read_to_string(repo().join("models/catalog.yaml")).unwrap();
        let root = camino::Utf8PathBuf::from_path_buf(repo().join("tests/trees/serving-ir-agent")).unwrap();
        let c = pact_loader::serving::checked(&root, &schema, &models);
        assert!(!c.diags.has_errors(), "{}", c.diags.render());
        c
    }

    fn compile(c: &Checked, name: &str) -> ResolvedDeployment {
        let cat = c.catalogue();
        let m = resolve::merged(&cat).into_iter().find(|m| !m.is_fixture && m.name == name).unwrap();
        pact_loader::serving::resolved::resolve(&cat, &m, None).unwrap()
    }

    fn op_of(path: &str) -> String {
        spec_row(path).and_then(|r| r.op).unwrap()
    }

    /// The IR `costs::fill` is given: the resolved deployment's own ids, two
    /// calls (one served here, one not), an L4 unit, an L0 reference and
    /// three dataflow edges.
    fn ir(rd: &ResolvedDeployment) -> Ir {
        let pool = op_of("pools.readers");
        let ask = op_of("work.attempt");
        IrBuilder::new("tries-a")
            .node("tries-a#pool/readers", Level::L3, &pool)
            .node("tries-a#pool/writers", Level::L3, &pool)
            .node("tries-a#pool/writers/unit", Level::L4, &op_of("pools.writers.unit"))
            .node(&rd.route.id, Level::L2, &op_of("route.admits"))
            .node("tries-a#keep/prompts/tier/device", Level::L3, &op_of("keeps.prompts.tiers.device"))
            .node("desk@ws#call/solver/text-model-a", Level::L1, &ask)
            .attr("desk@ws#call/solver/text-model-a", "promises", json!({"first-reply-within": "2s", "finishes-within": "8s"}))
            .attr("desk@ws#call/solver/text-model-a", "served-by", json!(["tries-a"]))
            .node("desk@ws#call/helper/text-model-b", Level::L1, &ask)
            .attr("desk@ws#call/helper/text-model-b", "promises", json!({"first-reply-within": "1s"}))
            .attr("desk@ws#call/helper/text-model-b", "served-by", json!(["plain-b"]))
            .node("desk@ws#agents.solver", Level::L0, &ask)
            .edge("tries-a#hand-off/kv", EdgeKind::Dataflow, &[("from", &["tries-a#pool/readers"]), ("to", &["tries-a#pool/writers"])])
            .edge("tries-a#edge/cut/pool.readers->pool.writers/kv", EdgeKind::Dataflow, &[("from", &["tries-a#pool/readers"])])
            .edge("tries-a#edge/elsewhere", EdgeKind::Dataflow, &[("from", &["tries-a#pool/writers"])])
            .build()
    }

    fn filled() -> (Ir, ResolvedDeployment) {
        let c = checked();
        let rd = compile(&c, "tries-a");
        let mut ir = ir(&rd);
        let inputs = Inputs::new(c.catalogue(), &rd);
        fill(&inputs, &mut ir);
        (ir, rd)
    }

    fn recorded(f: &Figure) -> &str {
        match &f.provenance {
            FigureProvenance::Recorded { source } => source,
            other => panic!("{other:?} is not recorded"),
        }
    }

    /// Mutation measured: pricing a pool at one member's devices whatever
    /// its floor of members fails this.
    #[test]
    fn a_pool_costs_what_its_records_say_at_its_floor() {
        let (ir, rd) = filled();
        let writers = ir.node("tries-a#pool/writers").unwrap();
        let money = writers.demand.money_per_hour.as_ref().unwrap();
        assert_eq!((money.value, money.unit.as_str()), (Some(5.0), "USD per hour"), "two devices at 2.50 USD");
        assert!(recorded(money).contains("devices.gpu-80g.price.on-demand (the site's rate card"), "{}", recorded(money));
        let energy = writers.demand.energy.as_ref().unwrap();
        assert_eq!((energy.value, energy.unit.as_str()), (Some(1400.0), WATTS));
        assert!(recorded(energy).contains("devices.gpu-80g.power"));
        let readers = ir.node("tries-a#pool/readers").unwrap();
        assert_eq!(readers.demand.money_per_hour.as_ref().unwrap().value, Some(2.5));
        let pool = rd.pools.iter().find(|p| p.name == "writers").unwrap();
        let device: u64 = pool.assignment[0].fit.terms.iter().filter(|t| !t.on_host).map(|t| t.bytes.unwrap()).sum();
        let memory = &writers.demand.memory["device"];
        assert_eq!((memory.value, memory.unit.as_str()), (Some(device as f64), BYTES_PER_MEMBER));
        assert!(device > 0);
        assert!(recorded(memory).contains("the fit of 'writers' on 'gpu-80g' (engines/token-engine"));
        let tier = &ir.node("tries-a#keep/prompts/tier/device").unwrap().demand.memory["device"];
        assert_eq!(tier.value, pact_loader::hardware::bytes("8 GiB").map(|b| b as f64));
        assert_eq!(recorded(tier), "deployments/tries-a: keeps.prompts.tiers.device.holds");
    }

    /// Mutation measured: dropping the measurement's statistic, or giving a
    /// call another deployment serves this one's latency, fails this.
    #[test]
    fn latency_is_measured_with_its_statistic_and_only_for_what_it_measured() {
        let (ir, rd) = filled();
        let route = ir.node(&rd.route.id).unwrap();
        let first = &route.demand.latency["first-reply-within"];
        assert!((first.value.unwrap() - 0.5).abs() < 1e-9, "read at the typical input of 4000: {first:?}");
        match &first.provenance {
            FigureProvenance::Measured { source, harness, sample_size, statistic } => {
                assert_eq!(source, "measurements/tries-a.yaml at 4000 input");
                assert!(harness.starts_with("a replay of recorded questions"));
                assert_eq!((*sample_size, statistic.as_deref()), (200, Some("p95")));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(route.demand.latency["finishes-within"].provenance.kind(), ProvenanceKind::Unknown, "nothing it measured reads a whole answer");
        let served = ir.node("desk@ws#call/solver/text-model-a").unwrap();
        assert_eq!(served.demand.latency["first-reply-within"], *first);
        let other = ir.node("desk@ws#call/helper/text-model-b").unwrap();
        assert_eq!(other.demand.latency["first-reply-within"].provenance.kind(), ProvenanceKind::Unknown);
    }

    /// Mutation measured: reading `Gb/s` as bytes, or leaving the completed
    /// edge without its hand-off's figure, fails this.
    #[test]
    fn bandwidth_is_the_link_class_of_the_hand_off_and_what_it_completes() {
        let (ir, _) = filled();
        for id in ["tries-a#hand-off/kv", "tries-a#edge/cut/pool.readers->pool.writers/kv"] {
            let f = &ir.hyperedge(id).unwrap().demand.bandwidth["in-rack"];
            assert_eq!((f.value, f.unit.as_str()), (Some(5e10), BYTES_A_SECOND), "{id}");
            assert!(recorded(f).contains("link-classes.in-rack.bandwidth") && recorded(f).contains("records/transports/rdma"), "{}", recorded(f));
        }
        let other = &ir.hyperedge("tries-a#edge/elsewhere").unwrap().demand.bandwidth;
        assert_eq!(other["unassigned"].provenance.kind(), ProvenanceKind::Unknown);
        assert_eq!(bits_per_second("100 Mbit/s"), Some(1e8));
        assert_eq!(bits_per_second("3 TB/s"), None);
    }

    /// Mutation measured: a default that fills `predicted` fails this.
    #[test]
    fn every_figure_names_its_provenance_and_none_is_predicted() {
        let (ir, _) = filled();
        for n in &ir.nodes {
            assert!(n.demand.compute.is_some() && n.demand.money_per_hour.is_some() && n.demand.energy.is_some(), "{}", n.id);
            for (term, f) in n.demand.figures() {
                assert_ne!(f.provenance.kind(), ProvenanceKind::Predicted, "{} {term}", n.id);
                if let FigureProvenance::Unknown { why } = &f.provenance {
                    assert!(!why.is_empty() && f.value.is_none(), "{} {term}", n.id);
                }
            }
        }
        for h in &ir.hyperedges {
            assert!(h.demand.compute.is_some(), "{}", h.id);
            assert!(h.demand.figures().iter().all(|(_, f)| f.provenance.kind() != ProvenanceKind::Predicted));
        }
        assert_eq!(ir.node("tries-a#pool/writers/unit").unwrap().demand.memory["device"].provenance.kind(), ProvenanceKind::Unknown);
        assert!(ir.node("desk@ws#agents.solver").unwrap().demand.memory.is_empty(), "a reference holds no memory");
    }

    /// Mutation measured: overwriting what another step filled fails this.
    #[test]
    fn a_figure_another_step_filled_is_kept() {
        let c = checked();
        let rd = compile(&c, "tries-a");
        let mut ir = ir(&rd);
        let mine = Figure::new(Some(9.0), "USD per hour", FigureProvenance::Calibrated { record: "cal/x".into() });
        ir.nodes.iter_mut().find(|n| n.id == "tries-a#pool/writers").unwrap().demand.money_per_hour = Some(mine.clone());
        fill(&Inputs::new(c.catalogue(), &rd), &mut ir);
        assert_eq!(ir.node("tries-a#pool/writers").unwrap().demand.money_per_hour, Some(mine));
    }

    /// Mutation measured: publishing a latency from a measurement that names
    /// no harness fails this.
    #[test]
    fn a_measurement_that_does_not_say_how_gives_nothing() {
        let m = pact_doc::parse_yaml("statistic: p95\ninput-seconds: {\"1000\": 0.2}\n", camino::Utf8Path::new("m.yaml")).unwrap();
        let f = measured_latency(&m, "measurements/x.yaml", "first-reply-within", Some(500.0));
        assert_eq!(f.provenance.kind(), ProvenanceKind::Unknown);
        let m = pact_doc::parse_yaml(
            "provenance: {harness: h, sample-size: 10}\ninput-seconds: {\"1000\": 0.2}\n",
            camino::Utf8Path::new("m.yaml"),
        )
        .unwrap();
        let f = measured_latency(&m, "measurements/x.yaml", "first-reply-within", Some(500.0));
        assert!(matches!(f.provenance, FigureProvenance::Measured { statistic: None, .. }), "no statistic written is none, never invented");
        assert_eq!(measured_latency(&m, "x", "first-reply-within", Some(5000.0)).provenance.kind(), ProvenanceKind::Unknown, "never past the top");
    }
}
