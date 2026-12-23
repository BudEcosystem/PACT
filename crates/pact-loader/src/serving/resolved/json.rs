//! **The resolved deployment as JSON**, in one fixed order (plan §3.5).
//!
//! What `pact compile` prints. Every object is written with its keys in the
//! order of the type it comes from, every list sorted by id (the builder sorts
//! them; nothing here reorders), and `digest` is sha256 over the canonical
//! form — keys sorted, lists in order — of everything but `digest` itself and
//! whether it is locked.
//! The same deployment therefore prints the same bytes whatever order its
//! files were read or its keys written in, and from any directory.

use serde_json::{Map, Value, json};

use super::*;

/// The canonical form of `value`: JSON with object keys sorted and no
/// insignificant whitespace, as `pact_doc::canonical` writes a document.
pub fn canonical(value: &Value) -> String {
    let mut out = String::new();
    write(&mut out, value);
    out
}

fn write(out: &mut String, value: &Value) {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String((*k).clone()).to_string());
                out.push(':');
                write(out, &map[k.as_str()]);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(out, item);
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// `sha256:` over [`canonical`].
pub fn digest_of(value: &Value) -> String {
    format!("sha256:{}", ids::hex(canonical(value).as_bytes()))
}

/// `sha256:` over the canonical form of the whole resolved deployment without
/// its `digest` and without its lock state (`revision.lock`,
/// `revision.locked`): what it compiles to is the same before and after it is
/// locked, and whatever is keyed by this digest stays keyed.
pub fn digest(rd: &ResolvedDeployment) -> String {
    let mut b = body(rd);
    if let Some(r) = b.get_mut("revision").and_then(Value::as_object_mut) {
        r.shift_remove("lock");
        r.shift_remove("locked");
    }
    digest_of(&b)
}

/// [`digest`] taken over a printed resolved deployment: what its own
/// `digest` has to say for the text to be what was compiled.
pub fn digest_of_printed(printed: &Value) -> String {
    let mut b = printed.clone();
    if let Some(o) = b.as_object_mut() {
        o.shift_remove("digest");
        if let Some(r) = o.get_mut("revision").and_then(Value::as_object_mut) {
            for k in ["lock", "locked", "inputs"] {
                r.shift_remove(k);
            }
        }
    }
    digest_of(&b)
}

/// The whole resolved deployment, `digest` included, keys in their fixed
/// order.
pub fn to_json(rd: &ResolvedDeployment) -> Value {
    let body = body(rd);
    let digest = digest(rd);
    let mut out = Map::new();
    for (k, v) in body.as_object().into_iter().flatten() {
        out.insert(k.clone(), v.clone());
        if k == "revision" {
            out.insert("digest".into(), Value::String(digest.clone()));
        }
    }
    Value::Object(out)
}

fn body(rd: &ResolvedDeployment) -> Value {
    let mut o = Map::new();
    o.insert("resolved-version".into(), json!(RESOLVED_VERSION));
    o.insert("deployment".into(), json!(rd.deployment));
    o.insert("revision".into(), revision(&rd.revision));
    o.insert("cluster".into(), cluster(&rd.cluster));
    o.insert(
        "packages".into(),
        Value::Array(
            rd.packages
                .iter()
                .map(|p| {
                    let roles: Map<String, Value> = p.roles.iter().map(|(k, v)| (k.clone(), strs(v))).collect();
                    obj(vec![
                        ("name", json!(p.name)),
                        ("version", json!(p.version)),
                        ("digest", opt(p.digest.as_deref())),
                        ("status", json!(p.status)),
                        ("roles", Value::Object(roles)),
                    ])
                })
                .collect(),
        ),
    );
    o.insert(
        "models".into(),
        Value::Array(
            rd.models
                .iter()
                .map(|m| {
                    obj(vec![
                        ("name", json!(m.name)),
                        ("kind", opt(m.kind.as_deref())),
                        ("facts", map_of(&m.facts)),
                        ("checkpoint-precision", opt(m.checkpoint_precision.as_deref())),
                    ])
                })
                .collect(),
        ),
    );
    o.insert("works".into(), Value::Array(rd.works.iter().map(work).collect()));
    o.insert("pools".into(), Value::Array(rd.pools.iter().map(pool).collect()));
    o.insert("keeps".into(), Value::Array(rd.keeps.iter().map(keep).collect()));
    o.insert("hand-offs".into(), Value::Array(rd.hand_offs.iter().map(hand_off).collect()));
    o.insert("edges".into(), Value::Array(rd.edges.iter().map(edge).collect()));
    o.insert("route".into(), route(&rd.route));
    o.insert("changes".into(), Value::Array(rd.changes.iter().map(change).collect()));
    o.insert("fields".into(), Value::Array(rd.fields.iter().map(field).collect()));
    o.insert("observed".into(), rd.observed.as_ref().map_or(Value::Null, observed));
    Value::Object(o)
}

fn opt<T: Into<Value>>(v: Option<T>) -> Value {
    v.map_or(Value::Null, Into::into)
}

fn strs(v: &[String]) -> Value {
    json!(v)
}

fn map_of<V: Into<Value> + Clone>(m: &std::collections::BTreeMap<String, V>) -> Value {
    let mut o = Map::new();
    for (k, v) in m {
        o.insert(k.clone(), v.clone().into());
    }
    Value::Object(o)
}

fn obj(pairs: Vec<(&str, Value)>) -> Value {
    let mut o = Map::new();
    for (k, v) in pairs {
        o.insert(k.to_string(), v);
    }
    Value::Object(o)
}

/// The file of a place written `file:line:col`: what the resolved
/// deployment prints. Line and column move when keys are written in another
/// order, and the printed form (and its digest) must not; the node's id or
/// the field's path already says where in the file. Diagnostics keep the
/// line and column.
pub fn file_of(at: &str) -> &str {
    let mut parts = at.rsplitn(3, ':');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(c), Some(l), Some(file)) if c.parse::<u32>().is_ok() && l.parse::<u32>().is_ok() => file,
        _ => at,
    }
}

pub fn provenance(p: &Provenance) -> Value {
    obj(vec![("at", opt(p.at.as_deref().map(file_of))), ("origin", json!(p.origin))])
}

fn revision(r: &Revision) -> Value {
    let mut pairs = vec![
        ("spec", json!(r.spec)),
        ("lock", opt(r.lock.as_deref())),
        ("locked", json!(r.locked)),
    ];
    // Only when the planner set it, so a compile's bytes and digest are what
    // they were before the field existed.
    if let Some(g) = r.generation {
        pairs.push(("generation", json!(g)));
    }
    obj(pairs)
}

fn platform(p: &PlatformUse) -> Value {
    obj(vec![("name", json!(p.name)), ("version", opt(p.version.as_deref()))])
}

fn cluster(c: &ClusterSlice) -> Value {
    let mut pairs = vec![
        ("id", json!(c.id)),
        ("name", json!(c.name)),
        ("region", opt(c.region.as_deref())),
        (
            "classes",
            Value::Array(
                c.classes
                    .iter()
                    .map(|k| {
                        let mut pairs = vec![
                            ("id", json!(k.id)),
                            ("name", json!(k.name)),
                            ("kind", opt(k.kind.as_deref())),
                            ("per-node", opt(k.per_node)),
                            ("scale-up", opt(k.scale_up)),
                            ("memory", opt(k.memory.as_deref())),
                            ("host-memory", opt(k.host_memory.as_deref())),
                            ("facts", map_of(&k.facts)),
                            ("platform", k.platform.as_ref().map_or(Value::Null, platform)),
                            ("requested-as", map_of(&k.requested_as)),
                            ("node-labels", map_of(&k.node_labels)),
                            ("cores", opt(k.cores)),
                            ("sockets", opt(k.sockets)),
                            ("numa-nodes", opt(k.numa_nodes)),
                            ("instructions", strs(&k.instructions)),
                        ];
                        if !k.on_system.is_empty() {
                            pairs.push(("on-system", Value::Object(k.on_system.iter().map(|(n, s)| (n.clone(), system_needs(s))).collect())));
                        }
                        obj(pairs)
                    })
                    .collect(),
            ),
        ),
        (
            "levels",
            Value::Array(
                c.levels
                    .iter()
                    .map(|l| obj(vec![("id", json!(l.id)), ("name", json!(l.name)), ("contains", strs(&l.contains))]))
                    .collect(),
            ),
        ),
        ("sharing", strs(&c.sharing)),
        ("over", strs(&c.over)),
        (
            "storage",
            Value::Array(
                c.storage
                    .iter()
                    .map(|s| {
                        obj(vec![
                            ("id", json!(s.id)),
                            ("name", json!(s.name)),
                            ("kind", opt(s.kind.as_deref())),
                            ("at", opt(s.at.as_deref())),
                            ("holds", strs(&s.holds)),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "machines",
            Value::Array(
                c.machines
                    .iter()
                    .map(|m| {
                        obj(vec![
                            ("id", json!(m.id)),
                            ("name", json!(m.name)),
                            ("address", opt(m.address.as_deref())),
                            ("class", opt(m.class.as_deref())),
                            ("devices", opt(m.devices)),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "profile",
            c.profile.as_ref().map_or(Value::Null, |p| {
                obj(vec![
                    ("name", json!(p.name)),
                    ("runs", strs(&p.runs)),
                    ("refuses-exposure", strs(&p.refuses_exposure)),
                ])
            }),
        ),
    ];
    when(&mut pairs, "image-secrets", some(&c.image_secrets).map(strs));
    when(&mut pairs, "image-pull", c.image_pull.as_deref());
    obj(pairs)
}

fn port(p: &PortNode) -> Value {
    obj(vec![
        ("id", json!(p.id)),
        ("direction", opt(p.direction.map(Direction::word))),
        ("payload", json!(p.payload)),
        ("cadence", json!(p.cadence)),
        ("attributes", map_of(&p.attributes)),
        ("fingerprint", opt(p.fingerprint.as_deref())),
        ("unknown", strs(&p.unknown)),
    ])
}

/// One work, as it is printed and signed.
pub fn work(w: &WorkNode) -> Value {
    obj(vec![
        ("id", json!(w.id)),
        ("sig", json!(w.sig)),
        ("level", json!(Level::L3.word())),
        ("name", json!(w.name)),
        ("kind", opt(w.kind.as_deref())),
        ("counted-in", opt(w.counted_in.as_deref())),
        ("hands-on-every", json!(w.hands_on_every)),
        ("answers", json!(w.answers)),
        ("answers-written", opt(w.answers_written.as_deref())),
        ("model", opt(w.model.as_deref())),
        ("uses-part", opt(w.uses_part.as_deref())),
        ("pools", strs(&w.pools)),
        ("ports", Value::Array(w.ports.iter().map(port).collect())),
        ("provenance", provenance(&w.provenance)),
    ])
}

fn key(k: &CapabilityKey) -> Value {
    obj(vec![
        ("engine", json!(k.engine)),
        ("build", opt(k.build.as_deref())),
        ("platform", k.platform.as_ref().map_or(Value::Null, platform)),
        ("device-class", opt(k.device_class.as_deref())),
        ("connector", opt(k.connector.as_deref())),
        ("layout", map_of(&k.layout)),
    ])
}

/// Add `key` when there is something to say of it: a field added after a form
/// was first signed is printed only when written, so what does not use it keeps
/// its signature.
fn when<T: Into<Value>>(pairs: &mut Vec<(&'static str, Value)>, key: &'static str, value: Option<T>) {
    if let Some(v) = value {
        pairs.push((key, v.into()));
    }
}

/// The list, when it holds anything.
fn some<T>(list: &[T]) -> Option<&[T]> {
    (!list.is_empty()).then_some(list)
}

fn system_needs(s: &SystemNeeds) -> Value {
    let mut pairs = Vec::new();
    when(&mut pairs, "share-memory-as", s.share_memory_as.as_deref());
    when(&mut pairs, "share-memory-in", s.share_memory_as.as_ref().map(|_| s.share_memory_in.as_str()));
    when(&mut pairs, "share-compute-as", s.share_compute_as.as_deref());
    when(&mut pairs, "also-asks-for", (!s.also_asks_for.is_empty()).then(|| map_of(&s.also_asks_for)));
    when(&mut pairs, "runtime-class", s.runtime_class.as_deref());
    let past: Vec<Value> = s
        .tolerates
        .iter()
        .map(|t| obj(vec![("key", json!(t.key)), ("value", opt(t.value.as_deref())), ("effect", opt(t.effect.as_deref()))]))
        .collect();
    when(&mut pairs, "tolerates", (!past.is_empty()).then_some(past));
    when(&mut pairs, "capabilities", some(&s.capabilities).map(strs));
    when(&mut pairs, "runs-as", s.runs_as);
    obj(pairs)
}

fn engine(e: &EngineNode) -> Value {
    let mut pairs = vec![
        ("id", json!(e.id)),
        ("level", json!(Level::L4.word())),
        ("name", json!(e.name)),
        ("build", opt(e.build.as_deref())),
        ("basis", json!(e.basis)),
        ("kind", json!(e.kind)),
        ("key", key(&e.key)),
        (
            "tokens",
            Value::Array(
                e.tokens
                    .iter()
                    .map(|t| {
                        obj(vec![
                            ("section", json!(t.section)),
                            ("name", json!(t.name)),
                            ("plugin", opt(t.plugin.as_deref())),
                            ("basis", json!(t.basis)),
                            ("exposure", json!(t.exposure)),
                            ("source", json!(t.source)),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("plugins", strs(&e.plugins)),
        (
            "settings",
            Value::Array(
                e.settings
                    .iter()
                    .map(|s| {
                        let mut pairs = vec![
                            ("id", json!(s.id)),
                            ("neutral", json!(s.neutral)),
                            ("value", json!(s.value)),
                            ("name", opt(s.name.as_deref())),
                            ("into", opt(s.into.as_deref())),
                            ("in", opt(s.inside.as_deref())),
                            ("path", opt(s.path.as_deref())),
                            ("unit", opt(s.unit.as_deref())),
                            ("spelled", opt(s.spelled.as_deref())),
                            ("lossy", json!(s.lossy)),
                            ("bound-at", json!(s.bound_at)),
                        ];
                        // `yaml` is what a file was written in before a token
                        // could say, and is left unsaid.
                        when(&mut pairs, "format", s.format.as_deref().filter(|f| *f != "yaml"));
                        when(&mut pairs, "writes", s.writes.as_deref().map(strs));
                        when(&mut pairs, "also-writes", some(&s.also_writes).map(strs));
                        obj(pairs)
                    })
                    .collect(),
            ),
        ),
        (
            "image",
            e.image.as_ref().map_or(Value::Null, |i| {
                obj(vec![("ref", json!(i.reference)), ("digest", opt(i.digest.as_deref())), ("command", strs(&i.command))])
            }),
        ),
        (
            "ports",
            Value::Array(
                e.ports
                    .iter()
                    .map(|p| {
                        obj(vec![
                            ("name", json!(p.name)),
                            ("number", json!(p.number)),
                            ("protocol", json!(p.protocol)),
                            ("serves", strs(&p.serves)),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "launch",
            e.launch.as_ref().map_or(Value::Null, |l| {
                obj(vec![
                    ("leader", strs(&l.leader)),
                    ("workers", strs(&l.workers)),
                    ("start-order", json!(l.start_order)),
                    ("serves-from", json!(l.serves_from)),
                    ("needs-shell", json!(l.needs_shell)),
                    (
                        "runs-only",
                        Value::Object(l.runs_only.iter().map(|(k, v)| (k.clone(), strs(v))).collect()),
                    ),
                ])
            }),
        ),
        ("env", map_of(&e.env)),
        ("work-kinds", strs(&e.work_kinds)),
        (
            "probes",
            Value::Array(
                e.probes
                    .iter()
                    .map(|p| {
                        let mut pairs = vec![("name", json!(p.name)), ("path", json!(p.path)), ("port", json!(p.port))];
                        when(&mut pairs, "every", p.every.as_deref());
                        when(&mut pairs, "times-out-after", p.times_out_after.as_deref());
                        when(&mut pairs, "fails-after", p.fails_after);
                        when(&mut pairs, "waits-first", p.waits_first.as_deref());
                        obj(pairs)
                    })
                    .collect(),
            ),
        ),
    ];
    if !e.before_stop.is_empty() {
        pairs.push(("before-stop", strs(&e.before_stop)));
    }
    if !e.adds.is_empty() {
        pairs.push((
            "adds",
            Value::Array(
                e.adds
                    .iter()
                    .map(|a| obj(vec![("writes", strs(&a.writes)), ("arguments", strs(&a.arguments)), ("given", map_of(&a.given))]))
                    .collect(),
            ),
        ));
    }
    obj(pairs)
}

fn member(m: &MemberNode) -> Value {
    obj(vec![
        ("id", json!(m.id)),
        ("name", json!(m.name)),
        ("runs", strs(&m.runs)),
        ("pods", json!(m.pods)),
        ("devices-per-pod", json!(m.devices_per_pod)),
        ("parallel", map_of(&m.parallel)),
        ("cadence", opt(m.cadence.as_deref())),
    ])
}

fn unit(u: &UnitNode) -> Value {
    obj(vec![
        ("id", json!(u.id)),
        ("pods", json!(u.pods)),
        ("devices-per-pod", json!(u.devices_per_pod)),
        ("parallel", map_of(&u.parallel)),
        ("in-step", opt(u.in_step.as_deref())),
        ("fails-as", opt(u.fails_as.as_deref())),
        ("nesting", strs(&u.nesting)),
        ("members", Value::Array(u.members.iter().map(member).collect())),
    ])
}

fn assignment(a: &AssignmentGroup) -> Value {
    obj(vec![
        ("id", json!(a.id)),
        ("level", json!(Level::R.word())),
        ("class", json!(a.class)),
        ("devices-per-member", json!(a.devices_per_member)),
        ("machines-per-member", json!(a.machines_per_member)),
        ("members-at-least", opt(a.members_at_least)),
        ("keep-together", opt(a.keep_together.as_deref())),
        ("keep-together-mode", opt(a.keep_together_mode.as_deref())),
        ("spread-over", opt(a.spread_over.as_deref())),
        ("share", opt(a.share)),
        ("sharing", opt(a.sharing.as_deref())),
        (
            "fit",
            obj(vec![
                ("verdict", json!(a.fit.verdict)),
                (
                    "terms",
                    Value::Array(
                        a.fit
                            .terms
                            .iter()
                            .map(|t| obj(vec![("what", json!(t.what)), ("bytes", opt(t.bytes)), ("on-host", json!(t.on_host))]))
                            .collect(),
                    ),
                ),
            ]),
        ),
        ("placement", placement(&a.placement)),
    ])
}

fn placement(p: &assign::Placement) -> Value {
    obj(vec![
        ("kind", opt(p.kind.as_deref())),
        ("per-node", opt(p.per_node)),
        ("scale-up", opt(p.scale_up)),
        ("requested-as", map_of(&p.requested_as)),
        ("platform", p.platform.as_ref().map_or(Value::Null, platform)),
        ("cores", opt(p.cores)),
        ("sockets", opt(p.sockets)),
        ("numa-nodes", opt(p.numa_nodes)),
        ("instructions", strs(&p.instructions)),
        ("statics", map_of(&p.statics)),
    ])
}

/// One pool, as it is printed and signed.
pub fn pool(p: &PoolNode) -> Value {
    let mut pairs = vec![
        ("id", json!(p.id)),
        ("sig", json!(p.sig)),
        ("level", json!(Level::L3.word())),
        ("name", json!(p.name)),
        ("engine", engine(&p.engine)),
        ("can-run", strs(&p.can_run)),
        ("runs", strs(&p.runs)),
        ("models", strs(&p.models)),
        ("unit", unit(&p.unit)),
        (
            "replicas",
            p.replicas.as_ref().map_or(Value::Null, |r| {
                let mut pairs = vec![
                    ("at-least", opt(r.at_least)),
                    ("at-most", opt(r.at_most)),
                    ("follows", opt(r.follows.as_deref())),
                ];
                when(&mut pairs, "follows-at", r.follows_at.as_deref());
                obj(pairs)
            }),
        ),
        ("outside", json!(p.outside)),
        ("assignment", Value::Array(p.assignment.iter().map(assignment).collect())),
        ("provenance", provenance(&p.provenance)),
    ];
    if p.takes != MachineShare::default() {
        let mut takes = Vec::new();
        when(&mut takes, "cores", p.takes.cores.as_deref());
        when(&mut takes, "memory", p.takes.memory.as_deref());
        when(&mut takes, "shared-memory", p.takes.shared_memory.as_deref());
        when(&mut takes, "cores-at-most", p.takes.cores_at_most.as_deref());
        when(&mut takes, "memory-at-most", p.takes.memory_at_most.as_deref());
        pairs.push(("takes", obj(takes)));
    }
    when(&mut pairs, "stops-within", p.stops_within.as_deref());
    if let Some(u) = &p.updates {
        pairs.push(("updates", obj(vec![("extra-at-most", json!(u.extra_at_most)), ("missing-at-most", json!(u.missing_at_most))])));
    }
    obj(pairs)
}

/// One kept store, as it is printed and signed.
pub fn keep(k: &KeepNode) -> Value {
    obj(vec![
        ("id", json!(k.id)),
        ("sig", json!(k.sig)),
        ("level", json!(Level::L3.word())),
        ("name", json!(k.name)),
        ("kind", opt(k.kind.as_deref())),
        (
            "tiers",
            Value::Array(
                k.tiers
                    .iter()
                    .map(|t| {
                        obj(vec![
                            ("id", json!(t.id)),
                            ("name", json!(t.name)),
                            ("medium", opt(t.medium.as_deref())),
                            ("scope", opt(t.scope.as_deref())),
                            ("holds", opt(t.holds.as_deref())),
                            ("store", opt(t.store.as_deref())),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("forgets-by", opt(k.forgets_by.as_deref())),
        ("forgets-after", opt(k.forgets_after.as_deref())),
        ("found-by", opt(k.found_by.as_deref())),
        ("valid-while", strs(&k.valid_while)),
        ("shared-as", opt(k.shared_as.as_deref())),
        ("packed-as", opt(k.packed_as.as_deref())),
        ("kept-apart-by", opt(k.kept_apart_by.as_deref())),
        ("home", opt(k.home.as_deref())),
        ("stale-at-most", opt(k.stale_at_most.as_deref())),
        ("provenance", provenance(&k.provenance)),
    ])
}

/// One written hand-off, as it is printed and signed.
pub fn hand_off(h: &HandOffNode) -> Value {
    obj(vec![
        ("id", json!(h.id)),
        ("sig", json!(h.sig)),
        ("level", json!(Level::L3.word())),
        ("name", json!(h.name)),
        ("from", opt(h.from.as_deref())),
        ("to", opt(h.to.as_deref())),
        ("within", opt(h.within.as_deref())),
        ("carries", opt(h.carries.as_deref())),
        ("every", opt(h.every.as_deref())),
        ("over", strs(&h.over)),
        ("protocol", opt(h.protocol.as_deref())),
        ("how", opt(h.how.as_deref())),
        ("on-failure", opt(h.on_failure.as_deref())),
        ("packed-as", opt(h.packed_as.as_deref())),
        ("link-class", opt(h.link_class.as_deref())),
        ("stale-at-most", opt(h.stale_at_most.as_deref())),
        ("provenance", provenance(&h.provenance)),
    ])
}

fn end(e: &EndRef) -> Value {
    obj(vec![("kind", json!(e.kind)), ("name", json!(e.name))])
}

/// How a cut edge is carried, as it is printed and signed.
pub fn protocol(p: &ProtocolUse) -> Value {
    obj(vec![
        ("connector", json!(p.connector)),
        ("dispatch", json!(p.dispatch)),
        ("stage-contract", json!(p.stage_contract)),
        ("plugin", opt(p.plugin.as_deref())),
        ("entry", p.entry.clone()),
    ])
}

/// One derived edge, as it is printed and signed. `protocol` is printed only
/// when it is known.
pub fn edge(e: &EdgeNode) -> Value {
    let mut v = edge_body(e);
    if let (Some(p), Some(map)) = (&e.protocol, v.as_object_mut()) {
        let provenance = map.shift_remove("provenance").unwrap_or(Value::Null);
        map.insert("protocol".into(), protocol(p));
        map.insert("provenance".into(), provenance);
    }
    v
}

fn edge_body(e: &EdgeNode) -> Value {
    obj(vec![
        ("id", json!(e.id)),
        ("sig", json!(e.sig)),
        ("level", json!(Level::L3.word())),
        ("family", json!(e.family)),
        ("strength", json!(e.strength)),
        ("from", end(&e.from)),
        ("to", end(&e.to)),
        ("payload", opt(e.payload.as_deref())),
        ("cadence", opt(e.cadence.as_deref())),
        (
            "steps",
            Value::Array(e.steps.iter().map(|(a, b)| json!([a, b])).collect()),
        ),
        (
            "completion",
            match &e.completion {
                None => Value::Null,
                Some(CompletionFact::Written(h)) => obj(vec![("written", json!(h))]),
                Some(CompletionFact::RecordDefault(s)) => obj(vec![("record-default", json!(s))]),
            },
        ),
        ("needs-completion", json!(e.needs_completion)),
        ("walked", opt(e.walked)),
        ("compatible", json!(e.compatible.word())),
        ("provenance", provenance(&e.provenance)),
    ])
}

/// The route, as it is printed and signed.
pub fn route(r: &RouteNode) -> Value {
    let mut pairs = vec![
        ("id", json!(r.id)),
        ("sig", json!(r.sig)),
        ("level", json!(Level::L2.word())),
        ("api", opt(r.api.as_deref())),
        ("starts-at", opt(r.starts_at.as_deref())),
        ("also-starts-at", strs(&r.also_starts_at)),
        ("answers-from", opt(r.answers_from.as_deref())),
        (
            "steps",
            Value::Array(
                r.steps
                    .iter()
                    .map(|s| {
                        obj(vec![
                            ("id", json!(s.id)),
                            ("from", json!(s.from)),
                            ("to", json!(s.to)),
                            ("carries", opt(s.carries.as_deref())),
                            ("likely", opt(s.likely)),
                            ("returns", opt(s.returns.as_deref())),
                            ("bills", opt(s.bills.as_deref())),
                            ("walked", json!(s.walked)),
                            ("cadence", json!(s.cadence)),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "choosers",
            Value::Array(
                r.choosers
                    .iter()
                    .map(|c| {
                        obj(vec![
                            ("id", json!(c.id)),
                            ("scorer", json!(c.scorer)),
                            ("weight", opt(c.weight)),
                            ("keeps", opt(c.keeps.as_deref())),
                            ("at", opt(c.at.as_deref())),
                            ("record", opt(c.record.as_deref())),
                            ("record-build", opt(c.record_build.as_deref())),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "admission",
            r.admission.as_ref().map_or(Value::Null, |a| {
                obj(vec![
                    ("id", json!(a.id)),
                    ("memory-under", opt(a.memory_under)),
                    ("queued-at-most", opt(a.queued_at_most)),
                    ("sessions-at-most", opt(a.sessions_at_most)),
                ])
            }),
        ),
        ("when-the-picker-is-down", opt(r.picker_fallback.as_deref())),
        (
            "rounds",
            Value::Array(
                r.rounds
                    .iter()
                    .map(|x| obj(vec![("id", json!(x.id)), ("work", json!(x.work)), ("at-most", json!(x.at_most))]))
                    .collect(),
            ),
        ),
        ("turns-at-most", opt(r.turns_at_most)),
        ("sticks-by", opt(r.sticks_by.as_deref())),
        ("provenance", provenance(&r.provenance)),
    ];
    when(&mut pairs, "copies", r.copies);
    obj(pairs)
}

/// One change, as it is printed and signed.
pub fn change(c: &ChangeNode) -> Value {
    obj(vec![
        ("id", json!(c.id)),
        ("sig", json!(c.sig)),
        ("level", json!(Level::L3.word())),
        ("does", json!(c.does)),
        ("writes", opt(c.writes.as_deref())),
        ("on", opt(c.on.as_deref())),
        ("in-flight", opt(c.in_flight.as_deref())),
        ("drain-within", opt(c.drain_within.as_deref())),
        ("provenance", provenance(&c.provenance)),
    ])
}

fn field(f: &FieldFact) -> Value {
    obj(vec![
        ("path", json!(f.path)),
        ("value", f.value.clone()),
        ("origin", json!(f.origin)),
        ("bound-at", json!(f.bound_at)),
        ("decided", f.decided.clone().unwrap_or(Value::Null)),
        ("unrendered-allowed", json!(f.unrendered_allowed)),
        ("consumed-by-compiler", json!(f.consumed_by_compiler)),
        ("at", opt(f.at.as_deref().map(file_of))),
    ])
}

/// The observed slice, as a renderer's `observe()` reports it.
pub fn observed(o: &ObservedSlice) -> Value {
    obj(vec![
        ("generation", opt(o.generation.as_deref())),
        (
            "units",
            Value::Array(
                o.units
                    .iter()
                    .map(|u| {
                        let mut pairs = vec![
                            ("unit", json!(u.unit)),
                            ("revision", opt(u.revision.as_deref())),
                            ("role", opt(u.role.as_deref())),
                            ("mode", opt(u.mode.as_deref())),
                            ("drained", json!(u.drained)),
                            ("replicas", opt(u.replicas)),
                            ("pool", opt(u.pool.as_deref())),
                            ("generation", opt(u.generation)),
                            ("ready", opt(u.ready)),
                            ("restarts", opt(u.restarts)),
                        ];
                        if let Some(s) = u.started_at {
                            pairs.push(("started-at", json!(s)));
                        }
                        if let Some(r) = u.rotations {
                            pairs.push(("rotations", json!(r)));
                        }
                        obj(pairs)
                    })
                    .collect(),
            ),
        ),
        (
            "co-writers",
            Value::Array(o.co_writers.iter().map(|(n, s)| obj(vec![("name", json!(n)), ("state", json!(s.word()))])).collect()),
        ),
        (
            "split-shares",
            Value::Array(o.split_shares.iter().map(|(n, s)| obj(vec![("name", json!(n)), ("share", json!(s))])).collect()),
        ),
        (
            "gateway-replicas",
            Value::Array(
                o.gateway_replicas
                    .iter()
                    .map(|(n, g)| obj(vec![("replica", json!(n)), ("generation", opt(*g))]))
                    .collect(),
            ),
        ),
        (
            "fields",
            Value::Array(
                o.fields
                    .iter()
                    .map(|f| obj(vec![("path", json!(f.path)), ("value", f.value.clone()), ("written-by", opt(f.written_by.as_deref()))]))
                    .collect(),
            ),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_canonical_form_sorts_keys_and_keeps_list_order() {
        let a = json!({"b": 1, "a": [3, 1, {"z": null, "y": "x"}]});
        assert_eq!(canonical(&a), r#"{"a":[3,1,{"y":"x","z":null}],"b":1}"#);
        let b = json!({"a": [3, 1, {"y": "x", "z": null}], "b": 1});
        assert_eq!(digest_of(&a), digest_of(&b));
        assert_ne!(digest_of(&a), digest_of(&json!({"a": [1, 3], "b": 1})));
    }

    #[test]
    fn the_digest_sits_after_the_revision_and_covers_everything_else() {
        let mut rd = ResolvedDeployment {
            deployment: "d".into(),
            ..ResolvedDeployment::default()
        };
        let v = to_json(&rd);
        let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
        assert_eq!(&keys[..4], ["resolved-version", "deployment", "revision", "digest"]);
        let before = rd.digest();
        assert_eq!(v["digest"], json!(before));
        rd.deployment = "e".into();
        assert_ne!(rd.digest(), before);
    }

    /// Mutation, measured: printing `generation` as `null` when it is not
    /// set fails the first assertion (every compile's bytes would move);
    /// leaving it out when set fails the second.
    #[test]
    fn a_generation_is_printed_and_signed_only_when_the_planner_set_one() {
        let mut rd = ResolvedDeployment::default();
        let v = to_json(&rd);
        assert!(v["revision"].get("generation").is_none(), "{v}");
        let before = rd.digest();
        rd.revision.generation = Some(3);
        let v = to_json(&rd);
        assert_eq!(v["revision"]["generation"], json!(3));
        assert_ne!(rd.digest(), before);
    }

    /// Mutation, measured: leaving `gateway-replicas` or `fields` out of
    /// `observed` fails this test.
    #[test]
    fn an_observed_slice_prints_its_gateway_replicas_and_field_values() {
        let o = ObservedSlice {
            gateway_replicas: vec![("gw-0".into(), Some(7)), ("gw-1".into(), None)],
            fields: vec![ObservedField {
                path: "replicas.pools.p.count".into(),
                value: json!(3),
                written_by: Some("scaler".into()),
            }],
            units: vec![ObservedUnit {
                unit: "u".into(),
                pool: Some("p".into()),
                generation: Some(4),
                ready: Some(1),
                restarts: Some(0),
                ..ObservedUnit::default()
            }],
            ..ObservedSlice::default()
        };
        let v = observed(&o);
        assert_eq!(v["gateway-replicas"][1], json!({"replica": "gw-1", "generation": null}));
        assert_eq!(v["fields"][0]["written-by"], json!("scaler"));
        assert_eq!(v["units"][0]["generation"], json!(4));
    }

    /// Mutation, measured: printing `protocol` as `null` on an edge with
    /// none fails the first assertion; leaving it out when known fails the
    /// second; putting it after `provenance` fails the third.
    #[test]
    fn an_edge_prints_how_it_is_carried_only_when_that_is_known() {
        let mut e = EdgeNode::default();
        assert!(edge(&e).get("protocol").is_none());
        e.protocol = Some(ProtocolUse {
            connector: "connector-a".into(),
            dispatch: "sequential-forward".into(),
            entry: json!({"copy": {"from-response": "/a", "to-request": "/b"}}),
            stage_contract: false,
            plugin: None,
        });
        let v = edge(&e);
        assert_eq!(v["protocol"]["dispatch"], json!("sequential-forward"));
        let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
        assert_eq!(keys[keys.len() - 2..], ["protocol", "provenance"]);
    }
}
