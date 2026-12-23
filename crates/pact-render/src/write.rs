//! **The Writer**: the only way a renderer produces output (plan §5.3).
//!
//! A renderer never writes a field path of its own. It names a slot of its
//! record (or of the substrate record its target names), and the Writer looks
//! the slot up — the alternative the target's version selects — fills the
//! slot's places (`[]` a list entry, `*` a map key) from the keys it is
//! given, and writes the value there. Every slot used, every concrete path
//! written, every field read, every field left unrendered or carried, every
//! refusal, every co-writer turned off, every object and every op is recorded,
//! so the harness can hold the render to its record and to the deployment.
//!
//! Text targets (a job script, a unit file) write their lines through slots
//! too: a slot's path is then a line with `{}` where the value goes
//! ([`Writer::line`]).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use crate::contract::{Body, Carried, CoWriter, Condition, Mode, Object, Op, Phase, Piece, PodLabel, Refusal, Unrendered};
use crate::record::{CANNOT_CARRY, SlotPath, TargetRecord};

/// The rule a slot written with the wrong number or kind of keys is refused
/// under: a renderer's mistake, said as plainly as an author's.
pub const SLOT_MISFILLED: &str = "serving/a-slot-written-without-its-place";

/// The rule a second object with an id or a file the render already wrote is
/// refused under: two things of the deployment would become one object, and
/// one of them would be lost when the objects are written or applied.
pub const WRITTEN_TWICE: &str = "serving/an-object-written-twice";

/// The rule an object whose file would be written anywhere but below the
/// render's own folder is refused under.
pub const FILE_OUTSIDE: &str = "serving/an-object-written-outside-its-folder";

/// Whether `file` is a plain path below the folder it is written into: parts
/// joined by `/`, none empty, `.` or `..`, and no character a file's name or
/// a path on any system reads as something else.
pub fn is_plain_file(file: &str) -> bool {
    file.split('/').all(|part| !matches!(part, "" | "." | "..") && !part.chars().any(|c| c.is_control() || c == '\\' || c == ':'))
}

/// An object (or a part of one, such as a pod template) being written, with
/// every concrete path a slot has written into it.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    value: Value,
    written: BTreeSet<String>,
}

impl Default for Draft {
    fn default() -> Self {
        Draft {
            value: Value::Object(Map::new()),
            written: BTreeSet::new(),
        }
    }
}

impl Draft {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn value(&self) -> &Value {
        &self.value
    }

    /// The value written at the concrete dotted path `path`, when there is one
    /// ([`Writer::path_of`] gives a slot's).
    pub fn at(&self, path: &str) -> Option<Value> {
        path.split('.').try_fold(&self.value, |v, k| v.get(k).or_else(|| v.get(k.parse::<usize>().ok()?))).cloned()
    }

    /// The concrete dotted paths written, list entries by index.
    pub fn written(&self) -> &BTreeSet<String> {
        &self.written
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Seg {
    Key(String),
    Index(usize),
}

fn shown(segs: &[Seg]) -> String {
    segs.iter()
        .map(|s| match s {
            Seg::Key(k) => k.clone(),
            Seg::Index(i) => i.to_string(),
        })
        .collect::<Vec<_>>()
        .join(".")
}

/// The slot's full path with its places filled from `keys`, in order: a
/// segment `name[]` is the key `name` and then a list entry (its key a whole
/// number); a segment `*` is a map key.
fn fill(full: &str, keys: &[&str]) -> Result<Vec<Seg>, String> {
    let mut out = Vec::new();
    let mut keys = keys.iter();
    for part in full.split('.').filter(|p| !p.is_empty()) {
        if part == "*" {
            let k = keys.next().ok_or_else(|| format!("no key for the `*` of `{full}`"))?;
            out.push(Seg::Key((*k).to_string()));
        } else if let Some(name) = part.strip_suffix("[]") {
            out.push(Seg::Key(name.to_string()));
            let k = keys.next().ok_or_else(|| format!("no entry for the `[]` of `{full}`"))?;
            let i = k.parse::<usize>().map_err(|_| format!("`{k}` is not an entry of the list in `{full}`"))?;
            out.push(Seg::Index(i));
        } else {
            out.push(Seg::Key(part.to_string()));
        }
    }
    if keys.next().is_some() {
        return Err(format!("more keys than `{full}` has places"));
    }
    Ok(out)
}

fn slot_of<'v>(root: &'v mut Value, segs: &[Seg]) -> &'v mut Value {
    let mut here = root;
    for seg in segs {
        here = match seg {
            Seg::Key(k) => {
                if !here.is_object() {
                    *here = Value::Object(Map::new());
                }
                here.as_object_mut()
                    .map(|m| m.entry(k.clone()).or_insert(Value::Null))
                    .unwrap_or_else(|| unreachable!("made an object above"))
            }
            Seg::Index(i) => {
                if !here.is_array() {
                    *here = Value::Array(Vec::new());
                }
                let items = here.as_array_mut().unwrap_or_else(|| unreachable!("made a list above"));
                while items.len() <= *i {
                    items.push(Value::Null);
                }
                &mut items[*i]
            }
        };
    }
    here
}

/// Everything one render of one target wrote and said.
pub struct Writer<'a> {
    record: &'a TargetRecord,
    substrate: Option<&'a TargetRecord>,
    deployment: String,
    target: String,
    mode: Mode,
    pub(crate) slots_used: BTreeSet<String>,
    pub(crate) reads: Vec<String>,
    pub(crate) unrendered: Vec<Unrendered>,
    pub(crate) carried: Vec<Carried>,
    pub(crate) refusals: Vec<Refusal>,
    pub(crate) disabled: Vec<CoWriter>,
    pub(crate) objects: Vec<Object>,
    pub(crate) written: BTreeMap<String, BTreeSet<String>>,
    pub(crate) ops: Vec<Op>,
    pub(crate) wanted_pod_labels: Vec<PodLabel>,
    /// Pool → whether every place that starts it asks for its share.
    pub(crate) shares: BTreeMap<String, bool>,
    /// Fields the shared launch and pod template write, whatever the renderer
    /// says of them ([`Writer::wrote`]).
    pub(crate) wrote: BTreeSet<String>,
    /// Whether every count was left out of what it writes
    /// ([`Writer::left_counts_out`]).
    pub(crate) counts_left: bool,
    /// What every object carries of its revision ([`crate::names::stamp`]).
    pub(crate) stamp: Vec<(&'static str, String)>,
}

impl<'a> Writer<'a> {
    pub fn new(deployment: &str, target: &str, mode: Mode, record: &'a TargetRecord, substrate: Option<&'a TargetRecord>) -> Self {
        Writer {
            record,
            substrate,
            deployment: deployment.to_string(),
            target: target.to_string(),
            mode,
            slots_used: BTreeSet::new(),
            reads: Vec::new(),
            unrendered: Vec::new(),
            carried: Vec::new(),
            refusals: Vec::new(),
            disabled: Vec::new(),
            shares: BTreeMap::new(),
            wrote: BTreeSet::new(),
            counts_left: false,
            stamp: Vec::new(),
            objects: Vec::new(),
            written: BTreeMap::new(),
            ops: Vec::new(),
            wanted_pod_labels: Vec::new(),
        }
    }

    pub fn record(&self) -> &TargetRecord {
        self.record
    }

    pub fn substrate(&self) -> Option<&TargetRecord> {
        self.substrate
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn target(&self) -> &str {
        &self.target
    }

    /// Whether this render has refused anything so far.
    pub fn has_refused(&self) -> bool {
        !self.refusals.is_empty()
    }

    /// Whether the target's record, or its substrate's, lists slot `name`.
    pub fn has_slot(&self, name: &str) -> bool {
        self.record.slots.contains_key(name) || self.substrate.is_some_and(|s| s.slots.contains_key(name))
    }

    /// Slot `name` as the target's version selects it: the target's own
    /// record first, then its substrate's. Refused (and recorded) when
    /// neither has a path for it.
    pub fn slot(&mut self, name: &str) -> Option<SlotPath> {
        let from = if self.record.slots.contains_key(name) {
            Some(self.record)
        } else {
            self.substrate.filter(|s| s.slots.contains_key(name))
        };
        match from.unwrap_or(self.record).slot(name) {
            Ok(slot) => {
                self.slots_used.insert(format!("{}:{name}", slot.record));
                Some(slot)
            }
            Err(r) => {
                self.refuse(*r);
                None
            }
        }
    }

    fn place(&mut self, slot: &str, keys: &[&str]) -> Option<Vec<Seg>> {
        let path = self.slot(slot)?;
        match fill(&path.full(), keys) {
            Ok(segs) => Some(segs),
            Err(why) => {
                self.refuse(Refusal::new(
                    SLOT_MISFILLED,
                    format!("the renderer for '{}' wrote slot '{slot}' without its place: {why}", self.target),
                    "one key for each `[]` and `*` of the slot's path".to_string(),
                    format!("it was given {}", keys.len()),
                    "Report this: it is a mistake in the renderer, not in your files.".to_string(),
                ));
                None
            }
        }
    }

    /// Write `value` at slot `slot` of `draft`, its places filled from
    /// `keys`. `false` when the slot was refused.
    pub fn set(&mut self, draft: &mut Draft, slot: &str, keys: &[&str], value: Value) -> bool {
        let Some(segs) = self.place(slot, keys) else {
            return false;
        };
        *slot_of(&mut draft.value, &segs) = value;
        draft.written.insert(shown(&segs));
        true
    }

    /// Append `value` to the list at slot `slot` of `draft`.
    pub fn push(&mut self, draft: &mut Draft, slot: &str, keys: &[&str], value: Value) -> bool {
        let Some(mut segs) = self.place(slot, keys) else {
            return false;
        };
        let list = slot_of(&mut draft.value, &segs);
        if !list.is_array() {
            *list = Value::Array(Vec::new());
        }
        let items = list.as_array_mut().unwrap_or_else(|| unreachable!("made a list above"));
        items.push(value);
        segs.push(Seg::Index(items.len() - 1));
        draft.written.insert(shown(&segs));
        true
    }

    /// Put `part` (a pod template, say) at slot `slot` of `draft`, with every
    /// path written into it.
    pub fn put(&mut self, draft: &mut Draft, slot: &str, keys: &[&str], part: Draft) -> bool {
        let Some(segs) = self.place(slot, keys) else {
            return false;
        };
        *slot_of(&mut draft.value, &segs) = part.value;
        let prefix = shown(&segs);
        if part.written.is_empty() {
            draft.written.insert(prefix);
        } else {
            for w in part.written {
                draft.written.insert(if prefix.is_empty() { w } else { format!("{prefix}.{w}") });
            }
        }
        true
    }

    /// The concrete path slot `slot` names with `keys`, for a `verify` op's
    /// condition. Refused like a write.
    pub fn path_of(&mut self, slot: &str, keys: &[&str]) -> Option<String> {
        self.place(slot, keys).map(|segs| shown(&segs))
    }

    /// A new object of the record's kind `object`, its interface version,
    /// kind and name written through the slots `object-api-version`,
    /// `object-kind` and `object-name` (the target's record or its
    /// substrate's).
    pub fn draft(&mut self, object: &str, name: &str) -> Draft {
        let mut d = Draft::new();
        let Some(kind) = self.object_kind(object).cloned() else {
            self.refuse(
                Refusal::new(
                    CANNOT_CARRY,
                    format!("{} lists no object '{object}'", self.record.file),
                    format!("the kind of object '{object}' is, with where it was read"),
                    String::new(),
                    format!("Add `{object}:` under `objects:` in {}.", self.record.file),
                )
                .at(self.record.file.clone()),
            );
            return d;
        };
        if let Some(v) = kind.api_version {
            self.set(&mut d, "object-api-version", &[], Value::String(v));
        }
        self.set(&mut d, "object-kind", &[], Value::String(kind.kind));
        self.set(&mut d, "object-name", &[], Value::String(name.to_string()));
        d
    }

    /// The object `object`: the target's record's, else its substrate's (what
    /// every target on it may write beside its own).
    fn object_kind(&self, object: &str) -> Option<&crate::record::ObjectKind> {
        self.record.objects.get(object).or_else(|| self.substrate.and_then(|s| s.objects.get(object)))
    }

    /// Whether this render has already written an object of kind `object`
    /// called `name`.
    pub fn has_object(&self, object: &str, name: &str) -> bool {
        let id = self.object_id(object, name).0;
        self.objects.iter().any(|o| o.id == id)
    }

    /// How the target spells `name` as `key` under `what`: its own record's
    /// word, else its substrate's.
    pub fn spelling(&self, what: &str, name: &str, key: &str) -> Option<String> {
        self.record
            .spelling(what, name, key)
            .or_else(|| self.substrate.and_then(|s| s.spelling(what, name, key)))
            .map(str::to_string)
    }

    /// Say that what every target shares — the launch and the pod template —
    /// wrote `fields`. The harness counts each as read, over what the
    /// renderer said of it, when the mode carries it.
    pub fn wrote(&mut self, fields: BTreeSet<String>) {
        self.wrote.extend(fields);
    }

    /// Say that no count was written, because something outside `pact` moves
    /// them (`replicas.counted-by: outside`).
    pub fn left_counts_out(&mut self) {
        self.counts_left = true;
    }

    /// Say whether the share of a device pool `pool` asks for was asked for
    /// in what this render writes. One place that could not is enough for the
    /// pool to be left without it.
    pub fn share(&mut self, pool: &str, asked: bool) {
        let e = self.shares.entry(pool.to_string()).or_insert(true);
        *e = *e && asked;
    }

    fn object_id(&self, object: &str, name: &str) -> (String, String) {
        let kind = self.object_kind(object).map_or_else(|| object.to_string(), |k| k.kind.clone());
        (format!("{}#{}/{kind}/{name}", self.deployment, self.target), kind)
    }

    /// Whether `file` is no plain path below the render's folder: then
    /// refused, and its object dropped.
    fn outside(&mut self, id: &str, file: &str) -> bool {
        if is_plain_file(file) {
            return false;
        }
        self.refuse(Refusal::new(
            FILE_OUTSIDE,
            format!("the render for '{}' would write the object '{id}' to {file:?}, which is not a file inside the folder it writes", self.target),
            "a file name of plain parts, below the folder `--to` names".to_string(),
            "a name that goes into the file's path (a machine's, or a pool's) holds a part a path reads as another place".to_string(),
            "Rename the machine or the pool: letters, digits, `-` and `.` only.".to_string(),
        ));
        true
    }

    /// Whether an object of id `id` or file `file` is already written: then
    /// refused, and the second one dropped.
    fn twice(&mut self, id: &str, file: &str) -> bool {
        let Some(first) = self.objects.iter().find(|o| o.id == id || o.file == file) else {
            return false;
        };
        let same = if first.id == id { format!("id '{id}'") } else { format!("file '{file}'") };
        self.refuse(Refusal::new(
            WRITTEN_TWICE,
            format!("the render for '{}' would write two objects of {same}, so one would replace the other", self.target),
            "one object for each pool (and device class, and replica) of the deployment, each under its own name".to_string(),
            "two parts of the deployment take the same name once it is made a name the target takes".to_string(),
            "Rename one of the pools (or deployments) so that their names differ in letters and digits, not only in `_`, `.` or case.".to_string(),
        ));
        true
    }

    /// Finish `draft` as the object of kind `object` called `name`, written
    /// to `file` by `pact render --to`, with the revision it is for in its own
    /// labels where it is an object of a substrate. Returns its id.
    pub fn finish(&mut self, mut draft: Draft, object: &str, name: &str, file: &str) -> String {
        let (id, kind) = self.object_id(object, name);
        if self.outside(&id, file) || self.twice(&id, file) {
            return id;
        }
        if self.substrate.is_some() {
            for (k, v) in self.stamp.clone() {
                self.set(&mut draft, "object-label", &[k], Value::String(v));
            }
        }
        self.written.insert(id.clone(), draft.written);
        self.objects.push(Object {
            id: id.clone(),
            target: self.target.clone(),
            kind,
            name: name.to_string(),
            file: file.to_string(),
            body: Body::Manifest(draft.value),
        });
        id
    }

    /// A text object of kind `object` called `name`. Its lines are written
    /// through [`Writer::line`].
    pub fn text(&mut self, object: &str, name: &str, file: &str, media_type: &str, text: String) -> String {
        if !self.record.objects.contains_key(object) {
            self.refuse(
                Refusal::new(
                    CANNOT_CARRY,
                    format!("{} lists no object '{object}'", self.record.file),
                    format!("the kind of object '{object}' is, with where it was read"),
                    String::new(),
                    format!("Add `{object}:` under `objects:` in {}.", self.record.file),
                )
                .at(self.record.file.clone()),
            );
        }
        let (id, kind) = self.object_id(object, name);
        if self.outside(&id, file) || self.twice(&id, file) {
            return id;
        }
        self.objects.push(Object {
            id: id.clone(),
            target: self.target.clone(),
            kind,
            name: name.to_string(),
            file: file.to_string(),
            body: Body::Text {
                media_type: media_type.to_string(),
                text,
            },
        });
        id
    }

    /// One line of a text object: slot `slot`'s path, each `*` filled from
    /// `keys` and `{}` replaced by `value`.
    pub fn line(&mut self, slot: &str, keys: &[&str], value: &str) -> Option<String> {
        let path = self.slot(slot)?;
        let mut keys = keys.iter();
        let mut out = String::new();
        let full = path.full();
        let mut rest = full.as_str();
        while let Some(i) = rest.find('*') {
            out.push_str(&rest[..i]);
            out.push_str(keys.next().copied().unwrap_or("*"));
            rest = &rest[i + 1..];
        }
        out.push_str(rest);
        Some(out.replace("{}", value))
    }

    /// Mark the fields matching `pattern` (dotted; `*` one segment, `**` any
    /// number) as read into this target's objects.
    pub fn read(&mut self, pattern: &str) {
        self.reads.push(pattern.to_string());
    }

    pub fn unrendered(&mut self, path: &str, why: &str) {
        self.unrendered.push(Unrendered {
            path: path.to_string(),
            why: why.to_string(),
        });
    }

    pub fn carried(&mut self, path: &str, by: Piece, why: &str) {
        self.carried.push(Carried {
            path: path.to_string(),
            by,
            why: why.to_string(),
        });
    }

    pub fn refuse(&mut self, refusal: Refusal) {
        self.refusals.push(refusal);
    }

    /// Say that the record's co-writer `name` is turned off: by omitting its
    /// objects, or by the slot and value its record names (which this render
    /// must also have written).
    pub fn disabled(&mut self, name: &str) {
        let Some(spec) = self.record.co_writer(name).cloned() else {
            self.refuse(
                Refusal::new(
                    CANNOT_CARRY,
                    format!("{} lists no co-writer '{name}'", self.record.file),
                    format!("how '{name}' is turned off, with where it was read"),
                    String::new(),
                    format!("Add `{name}:` under `co-writers:` in {}.", self.record.file),
                )
                .at(self.record.file.clone()),
            );
            return;
        };
        let how = match (spec.disabled_by.as_str(), &spec.slot, &spec.value) {
            ("setting", Some(slot), Some(value)) => format!("set {slot} to {value}"),
            ("setting", Some(slot), None) => format!("set {slot}"),
            _ => "omitted".to_string(),
        };
        self.disabled.push(CoWriter {
            name: spec.name,
            touches: spec.touches,
            how,
        });
    }

    /// An op on object `object`, restarting the units `disturbs` names.
    pub fn op(&mut self, object: &str, phase: Phase, disturbs: Vec<String>) {
        self.ops.push(Op {
            id: format!("{object}@{}", phase.word()),
            object: object.to_string(),
            phase,
            disturbs,
            condition: None,
        });
    }

    /// A `verify` op: wait until slot `slot` of `object` holds `value`.
    pub fn verify(&mut self, object: &str, slot: &str, keys: &[&str], value: &str) {
        let Some(path) = self.path_of(slot, keys) else {
            return;
        };
        self.ops.push(Op {
            id: format!("{object}@{}", Phase::Verify.word()),
            object: object.to_string(),
            phase: Phase::Verify,
            disturbs: Vec::new(),
            condition: Some(Condition {
                path,
                value: value.to_string(),
            }),
        });
    }

    /// Ask the workload targets for a label on the pods of `pool`.
    pub fn want_pod_label(&mut self, pool: &str, key: &str, value: &str) {
        self.wanted_pod_labels.push(PodLabel {
            pool: pool.to_string(),
            key: key.to_string(),
            value: value.to_string(),
            serving: false,
        });
    }

    /// Ask the workload targets for a label on the pods of `pool` that answer
    /// calls, and on no other pod of it.
    pub fn want_serving_label(&mut self, pool: &str, key: &str, value: &str) {
        self.wanted_pod_labels.push(PodLabel {
            pool: pool.to_string(),
            key: key.to_string(),
            value: value.to_string(),
            serving: true,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> TargetRecord {
        let node = pact_doc::parse_yaml(
            "objects:\n  thing: {kind: Thing, read-from: x}\nslots:\n  object-kind:\n    - {path: kind, read-from: x}\n  object-name:\n    - {path: name, within: metadata, read-from: x}\n  item:\n    - {path: \"items[]\", read-from: x}\n",
            camino::Utf8Path::new("records/render-targets/t.yaml"),
        )
        .unwrap();
        TargetRecord::read("render-targets", "t", &node)
    }

    #[test]
    fn a_second_object_of_one_name_is_refused_not_written() {
        let r = record();
        let mut w = Writer::new("d", "t", Mode::Native, &r, None);
        let a = w.draft("thing", "d-x");
        w.finish(a, "thing", "d-x", "d-x.yaml");
        assert!(!w.has_refused());
        let b = w.draft("thing", "d-x");
        w.finish(b, "thing", "d-x", "d-x.yaml");
        assert_eq!(w.objects.len(), 1, "the second object replaced nothing and was not kept");
        assert_eq!(w.refusals.iter().filter(|r| r.rule == WRITTEN_TWICE).count(), 1);
        let c = w.draft("thing", "d-y");
        w.finish(c, "thing", "d-y", "d-x.yaml");
        assert_eq!(w.refusals.iter().filter(|r| r.rule == WRITTEN_TWICE).count(), 2, "one file written twice is refused too");
    }

    #[test]
    fn a_slot_written_without_its_place_is_refused_under_its_rule() {
        let r = record();
        let mut w = Writer::new("d", "t", Mode::Native, &r, None);
        let mut d = Draft::new();
        assert!(!w.set(&mut d, "item", &[], Value::Bool(true)));
        assert_eq!(w.refusals.len(), 1);
        assert_eq!(w.refusals[0].rule, SLOT_MISFILLED);
        assert!(d.written().is_empty());
    }

    #[test]
    fn places_are_filled_in_order() {
        assert_eq!(
            shown(&fill("spec.components[].replicas", &["2"]).unwrap()),
            "spec.components.2.replicas"
        );
        assert_eq!(shown(&fill("spec.services.*.replicas", &["readers"]).unwrap()), "spec.services.readers.replicas");
        assert!(fill("spec.components[].replicas", &[]).is_err());
        assert!(fill("spec.components[].replicas", &["x"]).is_err());
        assert!(fill("spec.replicas", &["extra"]).is_err());
    }
}
