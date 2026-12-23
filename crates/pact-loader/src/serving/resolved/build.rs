//! **Building the resolved deployment** from one merged deployment.
//!
//! Pure: it reads the catalogue and the merged deployment and returns a value.
//! It is called only on a deployment whose inputs have no error (the caller
//! gates on that), so what it cannot read it leaves out rather than refusing
//! again what the checker already refused.

use std::collections::BTreeMap;

use pact_diag::{Diagnostic, Span};
use pact_doc::{Node, Value};

use super::*;
use crate::serving::answers;
use crate::serving::capability;
use crate::serving::edges::{self, Family, Strength};
use crate::serving::lock::Lock;
use crate::serving::{Basis, Catalogue, Merged, at, cadence_order, span_of, text_of, words};

/// What is cut off the front of a file name to make it relative to the
/// catalogue's folder: everything before the catalogue's own `catalog.yaml`.
pub fn prefix_of(cat: &Catalogue) -> String {
    for (_, entry) in cat.root.as_map().into_iter().flatten() {
        let file = entry.key_span.file.as_str();
        for top in ["catalog.yaml", "catalog.yml"] {
            if file == top {
                return String::new();
            }
            if let Some(dir) = file.strip_suffix(top)
                && dir.ends_with('/')
            {
                return dir.to_string();
            }
        }
    }
    String::new()
}

/// `file:line:col`, the file relative to the catalogue's folder.
pub fn at_of(prefix: &str, span: &Span) -> String {
    let file = span.file.as_str();
    let relative = file.strip_prefix(prefix).unwrap_or(file);
    format!("{relative}:{}:{}", span.line, span.col)
}

fn text(node: &Node, key: &str) -> Option<String> {
    node.get(key).and_then(text_of).filter(|s| !s.is_empty())
}

fn int(node: &Node, key: &str) -> Option<i64> {
    match node.get(key).map(|n| &n.value) {
        Some(Value::Int(i)) => Some(*i),
        _ => None,
    }
}

fn num(node: &Node, key: &str) -> Option<f64> {
    match node.get(key).map(|n| &n.value) {
        Some(Value::Int(i)) => Some(*i as f64),
        Some(Value::Float(f)) => Some(*f),
        _ => None,
    }
}

fn entries(node: Option<&Node>) -> Vec<(&String, &Node)> {
    fields::entries(node)
}

fn ints(node: Option<&Node>) -> BTreeMap<String, i64> {
    entries(node)
        .into_iter()
        .filter_map(|(k, n)| match n.value {
            Value::Int(i) => Some((k.clone(), i)),
            _ => None,
        })
        .collect()
}

fn texts(node: Option<&Node>) -> BTreeMap<String, String> {
    entries(node)
        .into_iter()
        .filter_map(|(k, n)| text_of(n).map(|v| (k.clone(), v)))
        .collect()
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v.dedup();
    v
}

/// Where a node was written and by whom.
struct Places<'a> {
    prefix: String,
    deployment: &'a Node,
    packages: Vec<(String, String)>,
}

impl Places<'_> {
    fn of(&self, path: &str) -> Provenance {
        match span_of(self.deployment, path) {
            Some(span) => self.span(&span),
            None => Provenance {
                at: None,
                origin: "deployment".into(),
            },
        }
    }

    fn span(&self, span: &Span) -> Provenance {
        let file = span.file.as_str();
        let origin = self
            .packages
            .iter()
            .find(|(f, _)| f == file)
            .map_or_else(|| "deployment".to_string(), |(_, l)| l.clone());
        Provenance {
            at: Some(at_of(&self.prefix, span)),
            origin,
        }
    }
}

/// Resolve one merged deployment (plan §3).
///
/// `lock` is the deployment's revision lock when it is locked (read from its
/// `lock.yaml` and found fresh by the caller). The revision's `spec` is the
/// merged deployment's own digest either way.
///
/// Refused only when the deployment names no cluster the catalogue has, which
/// the checker has already refused: nothing of R can be read without it.
pub fn resolve(cat: &Catalogue, merged: &Merged, lock: Option<&Lock>) -> Result<ResolvedDeployment, Vec<Diagnostic>> {
    let d = &merged.node;
    let name = merged.name.as_str();
    let cluster_name = text(d, "cluster").unwrap_or_default();
    let Some(cluster_node) = cat.cluster(&cluster_name) else {
        return Err(vec![Diagnostic::error(
            "serving/a-deployment-that-cannot-be-resolved",
            span_of(d, "cluster").unwrap_or_else(|| d.span.clone()),
            format!(
                "Deployment '{name}' names cluster '{cluster_name}', and the catalogue has no \
                 cluster of that name, so nothing can be placed."
            ),
            "Name one of the folders under `clusters/` in `cluster:`.".to_string(),
        )]);
    };
    let prefix = prefix_of(cat);
    let places = Places {
        prefix: prefix.clone(),
        deployment: d,
        packages: package_labels(cat, merged),
    };

    let fields = fields::table(cat, merged, &prefix);
    let cluster = cluster_slice(cat, name, &cluster_name, cluster_node);
    let mut works = works(cat, merged, &places);
    let mut pools = pools(cat, merged, &places, &fields);
    let route = route(cat, merged, &places);
    let mut edges = edges_of(cat, merged, &places, &works);
    let mut keeps = keeps(name, d, &places);
    let mut hand_offs = hand_offs(name, d, &places);
    let mut changes = changes(name, d, &places);

    for w in &mut works {
        w.sig = ids::sig(&json::work(w));
    }
    for p in &mut pools {
        p.sig = ids::sig(&json::pool(p));
    }
    for k in &mut keeps {
        k.sig = ids::sig(&json::keep(k));
    }
    for h in &mut hand_offs {
        h.sig = ids::sig(&json::hand_off(h));
    }
    for e in &mut edges {
        e.sig = ids::sig(&json::edge(e));
    }
    for c in &mut changes {
        c.sig = ids::sig(&json::change(c));
    }
    let mut route = route;
    route.sig = ids::sig(&json::route(&route));

    // Locking a deployment changes nothing of what it is: its `spec` is the
    // digest of what the merged deployment runs, locked or not,
    // so a verdict, a measurement and a proposal keep the revision they name.
    // The authored digest the lock holds only says whether the lock is stale.
    let revision = Revision {
        spec: super::super::lock::deployment_digest(cat.schema, d),
        lock: lock.map(|l| l.digest.clone()),
        locked: lock.is_some(),
        generation: None,
    };

    let mut rd = ResolvedDeployment {
        deployment: name.to_string(),
        revision,
        cluster,
        packages: packages(cat, d),
        models: models(cat, d),
        works,
        pools,
        keeps,
        hand_offs,
        edges,
        route,
        changes,
        fields,
        observed: None,
    };
    // How each cut edge is carried (S2), then the edges signed again, so what
    // it says is in their `sig`.
    super::protocols::fill(cat, merged, &mut rd);
    for e in &mut rd.edges {
        e.sig = ids::sig(&json::edge(e));
    }
    Ok(rd)
}

fn package_labels(cat: &Catalogue, merged: &Merged) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for u in crate::serving::resolve::uses(&merged.node, cat.root.get("packages")) {
        for part in [u.package.get("shape"), u.package.get("decided")].into_iter().flatten() {
            let file = part.span.file.to_string();
            if !out.iter().any(|(f, _): &(String, String)| *f == file) {
                out.push((file, u.label()));
            }
        }
    }
    out
}

fn packages(cat: &Catalogue, d: &Node) -> Vec<PackageUse> {
    let mut out: Vec<PackageUse> = d
        .get("uses")
        .and_then(Node::as_list)
        .unwrap_or(&[])
        .iter()
        .filter_map(|line| {
            let name = text(line, "package")?;
            let version = text(line, "version")?;
            let status = cat
                .packages(&name, &version)
                .and_then(|p| text(p, "status"))
                .unwrap_or_else(|| "released".to_string());
            let roles = entries(line.get("roles"))
                .into_iter()
                .map(|(r, n)| (r.clone(), words(Some(n))))
                .collect();
            Some(PackageUse {
                digest: text(line, "digest"),
                status,
                roles,
                name,
                version,
            })
        })
        .collect();
    out.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    out
}

fn models(cat: &Catalogue, d: &Node) -> Vec<ModelFacts> {
    let mut names: Vec<String> = Vec::new();
    for (_, p) in entries(d.get("pools")) {
        names.extend(words(p.get("models")));
    }
    for (_, w) in entries(d.get("work")) {
        names.extend(text(w, "model"));
    }
    sorted(names)
        .into_iter()
        .map(|m| {
            let row = cat.model(&m);
            ModelFacts {
                kind: row.and_then(|r| text(r, "kind")),
                facts: texts(row.and_then(|r| r.get("facts"))),
                checkpoint_precision: row.and_then(|r| text(r, "checkpoint-precision")),
                name: m,
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// R

fn cluster_slice(cat: &Catalogue, d: &str, name: &str, c: &Node) -> ClusterSlice {
    let mut classes: Vec<ClassNode> = entries(c.get("devices"))
        .into_iter()
        .map(|(class, n)| ClassNode {
            id: ids::class(d, name, class),
            name: class.clone(),
            kind: text(n, "kind"),
            per_node: int(n, "per-node"),
            scale_up: int(n, "scale-up"),
            memory: text(n, "memory"),
            host_memory: text(n, "host-memory"),
            facts: texts(n.get("facts")),
            platform: n.get("platform").map(|p| PlatformUse {
                name: text(p, "name").unwrap_or_default(),
                version: text(p, "version"),
            }),
            requested_as: texts(n.get("requested-as")),
            on_system: entries(n.get("on-system"))
                .into_iter()
                .map(|(system, s)| {
                    let needs = SystemNeeds {
                        share_memory_as: text(s, "share-memory-as"),
                        share_memory_in: text(s, "share-memory-in").unwrap_or_else(|| "percent".to_string()),
                        share_compute_as: text(s, "share-compute-as"),
                        also_asks_for: texts(s.get("also-asks-for")),
                        runtime_class: text(s, "runtime-class"),
                        tolerates: s
                            .get("tolerates")
                            .and_then(Node::as_list)
                            .unwrap_or(&[])
                            .iter()
                            .map(|t| Toleration {
                                key: text(t, "key").unwrap_or_default(),
                                value: text(t, "value"),
                                effect: text(t, "effect"),
                            })
                            .collect(),
                        capabilities: words(s.get("capabilities")),
                        runs_as: int(s, "runs-as"),
                    };
                    (system.clone(), needs)
                })
                .collect(),
            node_labels: texts(n.get("node-labels")),
            cores: int(n, "cores"),
            sockets: int(n, "sockets"),
            numa_nodes: int(n, "numa-nodes"),
            instructions: words(n.get("instructions")),
        })
        .collect();
    classes.sort_by(|a, b| a.id.cmp(&b.id));
    let mut levels: Vec<LevelNode> = entries(c.get("levels"))
        .into_iter()
        .map(|(level, n)| LevelNode {
            id: ids::level(d, name, level),
            name: level.clone(),
            contains: sorted(words(n.get("contains"))),
        })
        .collect();
    levels.sort_by(|a, b| a.id.cmp(&b.id));
    let mut storage: Vec<StorageNode> = entries(c.get("storage"))
        .into_iter()
        .map(|(s, n)| StorageNode {
            id: ids::storage(d, name, s),
            name: s.clone(),
            kind: text(n, "kind"),
            at: text(n, "at"),
            holds: words(n.get("holds")),
        })
        .collect();
    storage.sort_by(|a, b| a.id.cmp(&b.id));
    let mut machines: Vec<MachineNode> = entries(c.get("probed").and_then(|p| p.get("machines")))
        .into_iter()
        .map(|(m, n)| MachineNode {
            id: ids::machine(d, name, m),
            name: m.clone(),
            address: text(n, "address"),
            class: text(n, "class"),
            devices: int(n, "devices"),
        })
        .collect();
    machines.sort_by(|a, b| a.id.cmp(&b.id));
    let profile = text(c, "profile").map(|p| {
        let record = cat.records("profiles", &p);
        ProfileSlice {
            runs: record.map(|r| words(r.get("runs"))).unwrap_or_default(),
            refuses_exposure: record.map(|r| words(r.get("refuses-exposure"))).unwrap_or_default(),
            name: p,
        }
    });
    ClusterSlice {
        id: ids::cluster(d, name),
        name: name.to_string(),
        region: text(c, "region"),
        classes,
        levels,
        sharing: words(c.get("sharing")),
        over: words(c.get("over")),
        storage,
        machines,
        image_secrets: words(c.get("image-secrets")),
        image_pull: text(c, "image-pull"),
        profile,
    }
}

// ---------------------------------------------------------------------------
// L3: works

fn works(cat: &Catalogue, merged: &Merged, places: &Places) -> Vec<WorkNode> {
    let d = &merged.node;
    let name = merged.name.as_str();
    let mut out: Vec<WorkNode> = entries(d.get("work"))
        .into_iter()
        .map(|(w, n)| WorkNode {
            id: ids::work(name, w),
            sig: String::new(),
            name: w.clone(),
            kind: text(n, "kind"),
            counted_in: text(n, "counted-in"),
            hands_on_every: edges::hands_on_every(d, w),
            answers: answers::class_of(cat, merged, w).word().to_string(),
            answers_written: text(n, "answers"),
            model: text(n, "model"),
            uses_part: text(n, "uses-part"),
            pools: sorted(crate::serving::route::pools_running(d, w)),
            ports: {
                let mut p = ports::ports(cat, merged, w);
                p.sort_by(|a, b| a.id.cmp(&b.id));
                p
            },
            provenance: places.of(&format!("work.{w}")),
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

// ---------------------------------------------------------------------------
// L3 and L4: pools

fn basis_word(b: Basis) -> &'static str {
    match b {
        Basis::Exact => "exact",
        Basis::Inherited => "inherited",
        Basis::Baseline => "baseline",
        Basis::Unsourced => "unsourced",
    }
}

fn engine_node(cat: &Catalogue, merged: &Merged, pool: &str, node: &Node, fields: &[FieldFact]) -> EngineNode {
    let d = merged.name.as_str();
    let engine = text(node, "engine").unwrap_or_default();
    let record = cat.engine(&engine);
    let key = tokens::key(cat, merged, pool);
    let mut tokens = tokens::tokens(cat, merged, pool);
    tokens.sort_by(|a, b| (&a.section, &a.name).cmp(&(&b.section, &b.name)));
    let loose = capability::Key {
        engine: key.engine.clone(),
        platform: key
            .platform
            .as_ref()
            .and_then(|p| p.version.clone().map(|v| (p.name.clone(), v))),
        device_class: key.device_class.clone(),
        connector: key.connector.clone(),
        layout: key.layout.clone(),
    };
    let plugins: Vec<String> = sorted(
        capability::installed(cat, &loose)
            .into_iter()
            .map(|(n, _)| n.to_string())
            .collect(),
    );
    let mut settings = settings::settings(cat, merged, pool);
    for s in &mut settings {
        let path = format!("pools.{pool}.settings.{}", s.neutral);
        if let Some(f) = fields.iter().find(|f| f.path == path) {
            s.bound_at.clone_from(&f.bound_at);
        }
    }
    settings.sort_by(|a, b| a.id.cmp(&b.id));
    let image = record.and_then(|r| r.get("image")).map(|i| ImageRef {
        reference: text(i, "ref").unwrap_or_default(),
        digest: text(i, "digest"),
        command: words(i.get("command")),
    });
    let mut ports: Vec<EnginePort> = entries(record.and_then(|r| r.get("ports")))
        .into_iter()
        .map(|(n, p)| EnginePort {
            name: n.clone(),
            number: int(p, "number").unwrap_or_default(),
            protocol: text(p, "protocol").unwrap_or_else(|| "http".to_string()),
            serves: words(p.get("serves")),
        })
        .collect();
    ports.sort_by(|a, b| a.name.cmp(&b.name));
    let launch = record.and_then(|r| r.get("launch")).map(|l| {
        let leader = words(l.get("leader"));
        let workers = if l.get("workers").is_some() {
            words(l.get("workers"))
        } else {
            leader.clone()
        };
        LaunchSpec {
            leader,
            workers,
            start_order: text(l, "start-order").unwrap_or_else(|| "together".to_string()),
            serves_from: text(l, "serves-from").unwrap_or_else(|| "leader".to_string()),
            needs_shell: text(l, "needs-shell").as_deref() == Some("yes"),
            runs_only: entries(l.get("runs-only")).into_iter().map(|(k, v)| (k.clone(), words(Some(v)))).collect(),
        }
    });
    let mut probes: Vec<ProbeSpec> = entries(record.and_then(|r| r.get("probes")))
        .into_iter()
        .map(|(n, p)| ProbeSpec {
            name: n.clone(),
            path: text(p, "path").unwrap_or_default(),
            port: text(p, "port").unwrap_or_default(),
            every: text(p, "every"),
            times_out_after: text(p, "times-out-after"),
            fails_after: int(p, "fails-after"),
            waits_first: text(p, "waits-first"),
        })
        .collect();
    probes.sort_by(|a, b| a.name.cmp(&b.name));
    let (adds, not_added) = super::additions::additions(cat, merged, pool);
    EngineNode {
        id: ids::engine(d, pool),
        name: engine,
        build: record.and_then(|r| at(r, "build.version")).and_then(text_of),
        basis: basis_word(record.map_or(Basis::Exact, Basis::of_record)).to_string(),
        kind: record.and_then(|r| text(r, "kind")).unwrap_or_else(|| "released".to_string()),
        key,
        tokens,
        plugins,
        settings,
        image,
        ports,
        launch,
        env: texts(record.and_then(|r| r.get("env"))),
        probes,
        before_stop: words(record.and_then(|r| r.get("before-stop"))),
        adds,
        not_added,
        work_kinds: sorted(entries(record.and_then(|r| r.get("work-kinds"))).into_iter().map(|(k, _)| k.clone()).collect()),
    }
}

fn pools(cat: &Catalogue, merged: &Merged, places: &Places, fields: &[FieldFact]) -> Vec<PoolNode> {
    let d = &merged.node;
    let name = merged.name.as_str();
    let mut out: Vec<PoolNode> = entries(d.get("pools"))
        .into_iter()
        .map(|(p, n)| {
            let (pods, per_pod) = crate::serving::fit::unit_size(n);
            let unit = n.get("unit");
            let mut members = members::members(cat, merged, p);
            members.sort_by(|a, b| a.id.cmp(&b.id));
            let mut assignment = assign::assign(cat, merged, p);
            assignment.sort_by(|a, b| a.id.cmp(&b.id));
            let runs = words(n.get("runs"));
            let can_run = if n.get("can-run").is_some() {
                words(n.get("can-run"))
            } else {
                runs.clone()
            };
            PoolNode {
                id: ids::pool(name, p),
                sig: String::new(),
                name: p.clone(),
                engine: engine_node(cat, merged, p, n, fields),
                can_run: sorted(can_run),
                runs: sorted(runs),
                models: sorted(words(n.get("models"))),
                unit: UnitNode {
                    id: ids::unit(name, p),
                    pods,
                    devices_per_pod: per_pod,
                    parallel: ints(unit.and_then(|u| u.get("parallel"))),
                    in_step: unit.and_then(|u| text(u, "in-step")),
                    fails_as: unit.and_then(|u| text(u, "fails-as")),
                    nesting: words(unit.and_then(|u| u.get("nesting"))),
                    members,
                },
                replicas: at(d, &format!("replicas.pools.{p}")).map(|r| ReplicaBounds {
                    at_least: int(r, "at-least"),
                    at_most: int(r, "at-most"),
                    follows: text(r, "follows"),
                    follows_at: text(r, "follows-at"),
                }),
                takes: n.get("takes").map_or_else(MachineShare::default, |t| MachineShare {
                    cores: text(t, "cores"),
                    memory: text(t, "memory"),
                    shared_memory: text(t, "shared-memory"),
                    cores_at_most: text(t, "cores-at-most"),
                    memory_at_most: text(t, "memory-at-most"),
                }),
                stops_within: text(n, "stops-within"),
                updates: n.get("updates").and_then(|u| {
                    Some(UpdateBounds { extra_at_most: int(u, "extra-at-most")?, missing_at_most: int(u, "missing-at-most")? })
                }),
                outside: edges::is_outside(n),
                assignment,
                provenance: places.of(&format!("pools.{p}")),
            }
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

// ---------------------------------------------------------------------------
// L3: keeps, hand-offs, changes

fn keeps(name: &str, d: &Node, places: &Places) -> Vec<KeepNode> {
    let mut out: Vec<KeepNode> = entries(d.get("keeps"))
        .into_iter()
        .map(|(k, n)| {
            let mut tiers: Vec<TierNode> = entries(n.get("tiers"))
                .into_iter()
                .map(|(t, tn)| TierNode {
                    id: ids::tier(name, k, t),
                    name: t.clone(),
                    medium: text(tn, "medium"),
                    scope: text(tn, "scope"),
                    holds: text(tn, "holds"),
                    store: text(tn, "store"),
                })
                .collect();
            tiers.sort_by(|a, b| a.id.cmp(&b.id));
            let forgets = n.get("forgets");
            KeepNode {
                id: ids::keep(name, k),
                sig: String::new(),
                name: k.clone(),
                kind: text(n, "kind"),
                tiers,
                forgets_by: forgets.and_then(|f| text(f, "by")),
                forgets_after: forgets.and_then(|f| text(f, "after")),
                found_by: text(n, "found-by"),
                valid_while: words(n.get("valid-while")),
                shared_as: text(n, "shared-as"),
                packed_as: text(n, "packed-as"),
                kept_apart_by: text(n, "kept-apart-by"),
                home: text(n, "home"),
                stale_at_most: text(n, "stale-at-most"),
                provenance: places.of(&format!("keeps.{k}")),
            }
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

fn hand_offs(name: &str, d: &Node, places: &Places) -> Vec<HandOffNode> {
    let mut out: Vec<HandOffNode> = entries(d.get("hand-offs"))
        .into_iter()
        .map(|(h, n)| HandOffNode {
            id: ids::hand_off(name, h),
            sig: String::new(),
            name: h.clone(),
            from: text(n, "from"),
            to: text(n, "to"),
            within: text(n, "within"),
            carries: text(n, "carries"),
            every: text(n, "every"),
            over: words(n.get("over")),
            protocol: text(n, "protocol"),
            how: text(n, "how"),
            on_failure: text(n, "on-failure"),
            packed_as: text(n, "packed-as"),
            link_class: text(n, "link-class"),
            stale_at_most: text(n, "stale-at-most"),
            provenance: places.of(&format!("hand-offs.{h}")),
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

fn changes(name: &str, d: &Node, places: &Places) -> Vec<ChangeNode> {
    let mut out: Vec<ChangeNode> = d
        .get("changes")
        .and_then(Node::as_list)
        .unwrap_or(&[])
        .iter()
        .filter_map(|c| {
            let does = text(c, "does")?;
            Some(ChangeNode {
                id: ids::change(name, &does),
                sig: String::new(),
                writes: text(c, "writes"),
                on: text(c, "on"),
                in_flight: text(c, "in-flight"),
                drain_within: text(c, "drain-within"),
                provenance: places.span(&c.span),
                does,
            })
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

// ---------------------------------------------------------------------------
// L3: derived edges

fn family_word(f: Family) -> &'static str {
    match f {
        Family::Cut => "cut",
        Family::Keep => "keep",
        Family::Unit => "unit",
    }
}

fn edges_of(cat: &Catalogue, merged: &Merged, places: &Places, works: &[WorkNode]) -> Vec<EdgeNode> {
    let d = &merged.node;
    let name = merged.name.as_str();
    let steps = edges::steps(d);
    let mut by_id: BTreeMap<String, EdgeNode> = BTreeMap::new();
    for e in edges::derive(cat, merged) {
        let family = family_word(e.family);
        // A unit edge between two members of one unit (`edges::Edge::members`)
        // names its ends as `member` `<pool>/<member>`, so two member edges of
        // one pool never fold into one node.
        let ((from_kind, from_key), (to_kind, to_key)) = match &e.members {
            Some((a, b)) => (("member", format!("{}/{a}", e.from)), ("member", format!("{}/{b}", e.to))),
            None => ((if e.family == Family::Keep { "keep" } else { "pool" }, e.from.clone()), ("pool", e.to.clone())),
        };
        let id = ids::edge(name, family, (from_kind, &from_key), (to_kind, &to_key), e.payload.as_deref());
        let step: Option<(String, String)> = (e.family == Family::Cut)
            .then(|| steps.iter().find(|(_, _, n)| n.span == e.at).map(|(a, b, _)| (a.clone(), b.clone())))
            .flatten();
        let walked = step.as_ref().map(|(a, b)| edges::walked(cat, merged, a, b));
        let node = by_id.entry(id.clone()).or_insert_with(|| EdgeNode {
            id,
            sig: String::new(),
            family: family.to_string(),
            strength: "may".to_string(),
            from: EndRef {
                kind: from_kind.to_string(),
                name: from_key.clone(),
            },
            to: EndRef {
                kind: to_kind.to_string(),
                name: to_key.clone(),
            },
            payload: e.payload.clone(),
            cadence: e.cadence.clone(),
            steps: Vec::new(),
            completion: edges::completion(cat, merged, &e).map(|c| match c {
                edges::Completion::Written(h) => CompletionFact::Written(h),
                edges::Completion::RecordDefault(s) => CompletionFact::RecordDefault(s),
            }),
            needs_completion: edges::needs_completion(merged, &e),
            walked: None,
            compatible: Compatible::Unknown,
            protocol: None,
            provenance: places.span(&e.at),
        });
        if e.strength == Strength::Does {
            node.strength = "does".to_string();
        }
        if let Some(s) = step
            && !node.steps.contains(&s)
        {
            node.steps.push(s);
            node.steps.sort();
        }
        if let Some(w) = walked {
            node.walked = Some(node.walked.unwrap_or(false) || w);
        }
        if order_of(cat, &e.cadence) < order_of(cat, &node.cadence) {
            node.cadence.clone_from(&e.cadence);
        }
    }
    let mut out: Vec<EdgeNode> = by_id.into_values().collect();
    for e in &mut out {
        e.compatible = ports::compatible(cat, merged, e, works);
    }
    out
}

/// A cadence's place, coarse first; one not written sorts last.
fn order_of(cat: &Catalogue, cadence: &Option<String>) -> usize {
    let order = cadence_order(cat.schema);
    cadence
        .as_deref()
        .and_then(|c| order.iter().position(|o| o == c))
        .unwrap_or(usize::MAX)
}

// ---------------------------------------------------------------------------
// L2: the route

fn route(cat: &Catalogue, merged: &Merged, places: &Places) -> RouteNode {
    let d = &merged.node;
    let name = merged.name.as_str();
    let order = cadence_order(cat.schema);
    let Some(r) = d.get("route") else {
        return RouteNode {
            id: ids::route(name),
            ..RouteNode::default()
        };
    };
    let mut steps: Vec<StepNode> = edges::steps(d)
        .into_iter()
        .map(|(a, b, s)| {
            let (ca, cb) = (edges::hands_on_every(d, &a), edges::hands_on_every(d, &b));
            StepNode {
                id: ids::step(name, &a, &b),
                carries: text(s, "carries"),
                likely: num(s, "likely"),
                returns: text(s, "returns"),
                bills: text(s, "bills"),
                walked: edges::walked(cat, merged, &a, &b),
                cadence: edges::coarser(&order, Some(&ca), Some(&cb)).unwrap_or(ca),
                from: a,
                to: b,
            }
        })
        .collect();
    steps.sort_by(|a, b| a.id.cmp(&b.id));
    let mut choosers: Vec<ChooserNode> = r
        .get("chooses-by")
        .and_then(Node::as_list)
        .unwrap_or(&[])
        .iter()
        .filter_map(|c| {
            let scorer = text(c, "scorer")?;
            let record = cat.records("scorers", &scorer);
            Some(ChooserNode {
                id: ids::chooser(name, &scorer),
                weight: num(c, "weight"),
                keeps: text(c, "keeps"),
                at: text(c, "at"),
                record: record.map(|_| format!("records/scorers/{scorer}")),
                record_build: record.and_then(|n| at(n, "build.version")).and_then(text_of),
                scorer,
            })
        })
        .collect();
    choosers.sort_by(|a, b| a.id.cmp(&b.id));
    let mut rounds: Vec<RoundNode> = r
        .get("rounds")
        .and_then(Node::as_list)
        .unwrap_or(&[])
        .iter()
        .filter_map(|x| {
            let work = text(x, "work")?;
            Some(RoundNode {
                id: ids::round(name, &work),
                at_most: text(x, "at-most").unwrap_or_default(),
                work,
            })
        })
        .collect();
    rounds.sort_by(|a, b| a.id.cmp(&b.id));
    RouteNode {
        id: ids::route(name),
        sig: String::new(),
        api: text(r, "api"),
        starts_at: text(r, "starts-at"),
        also_starts_at: words(r.get("also-starts-at")),
        answers_from: text(r, "answers-from"),
        steps,
        choosers,
        admission: r.get("admits").map(|a| AdmissionNode {
            id: ids::admission(name),
            memory_under: num(a, "memory-under"),
            queued_at_most: int(a, "queued-at-most"),
            sessions_at_most: int(a, "sessions-at-most"),
        }),
        picker_fallback: text(r, "when-the-picker-is-down"),
        rounds,
        turns_at_most: int(r, "turns-at-most"),
        sticks_by: text(r, "sticks-by"),
        copies: int(r, "copies"),
        provenance: places.of("route"),
    }
}
