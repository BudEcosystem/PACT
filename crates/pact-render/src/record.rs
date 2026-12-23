//! **A render-target record**, read (plan §5.2).
//!
//! Everything a renderer knows of its target is in its record: the objects it
//! writes, the modes it carries a deployment in, the target's own controllers
//! and how each is turned off, its limits, every field path it may write
//! (`slots:`, one list of alternatives per slot, chosen by the target's
//! version), the launch variables it supplies, and how it spells the
//! catalogue's own names. A substrate record (`records/substrates/<s>`) has
//! the same shape where it says the same things — the pod template every
//! container-running target shares is written through its slots.

use std::collections::BTreeMap;

use pact_doc::Node;
use pact_loader::serving::capability::{Version, read_range};
use pact_loader::serving::{Catalogue, at, text_of, words};

use crate::contract::{Mode, Refusal};

/// The rule a slot no alternative of which fits the target's version is
/// refused under, and a record that lacks what a renderer writes.
pub const CANNOT_CARRY: &str = "serving/a-target-that-cannot-carry-it";

/// The longest name a target takes when its record says none.
pub const DEFAULT_NAME_LENGTH: usize = 63;

/// One kind of object a target writes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObjectKind {
    pub api_version: Option<String>,
    pub kind: String,
    pub read_from: String,
}

/// One mode the target can carry a deployment in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModeSpec {
    pub mode: String,
    /// Field patterns of the resolved deployment it carries.
    pub carries: Vec<String>,
    pub loses: Vec<String>,
}

/// One of the target's own controllers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoWriterSpec {
    pub name: String,
    pub touches: Vec<String>,
    /// `omitting` or `setting`.
    pub disabled_by: String,
    pub slot: Option<String>,
    pub value: Option<String>,
    pub read_from: String,
}

/// One bound the target holds what it writes to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LimitSpec {
    pub value: Option<String>,
    pub says: Option<String>,
    pub read_from: String,
}

/// One alternative of a slot.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SlotAlt {
    pub path: String,
    pub within: Option<String>,
    pub versions: Option<String>,
    pub read_from: String,
}

/// A slot as the target's version selects it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotPath {
    /// The slot's name.
    pub name: String,
    /// The record it is read from.
    pub record: String,
    pub path: String,
    pub within: Option<String>,
    pub read_from: String,
}

impl SlotPath {
    /// `within` and `path`, joined.
    pub fn full(&self) -> String {
        match &self.within {
            Some(w) if !w.is_empty() => format!("{w}.{}", self.path),
            _ => self.path.clone(),
        }
    }
}

/// A launch variable the target gives a process.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Supplied {
    /// How a process reads it, in the target's words.
    pub reads_as: String,
    /// Where the target keeps it, for a variable set only when asked.
    pub field: Option<String>,
    pub read_from: String,
}

/// A process of the target's own beside an engine (`beside:`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Companion {
    pub name: String,
    pub image: String,
    pub version: String,
    pub restart_policy: String,
    pub command: Vec<String>,
    /// References to the engine it is beside, not yet filled in.
    pub arguments: Vec<String>,
    /// Kind of work → the arguments added when the engine runs only it.
    pub runs_only: BTreeMap<String, Vec<String>>,
    pub env: BTreeMap<String, String>,
    pub cores: Option<String>,
    pub memory: Option<String>,
    pub cores_at_most: Option<String>,
    pub memory_at_most: Option<String>,
    pub mounts: bool,
}

/// A render-target (or substrate) record, read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TargetRecord {
    /// The record's file name, without `.yaml`.
    pub name: String,
    /// `records/<subject>/<name>.yaml`.
    pub file: String,
    pub description: String,
    /// `build.version`: the target's interface version this site runs.
    pub version: Option<String>,
    pub renderer: Option<String>,
    pub substrate: Option<String>,
    pub objects: BTreeMap<String, ObjectKind>,
    /// In the order the record writes them: the most native first.
    pub modes: Vec<ModeSpec>,
    /// In the order the record writes them.
    pub co_writers: Vec<CoWriterSpec>,
    pub rollout_coupling: Option<String>,
    pub limits: BTreeMap<String, LimitSpec>,
    pub slots: BTreeMap<String, Vec<SlotAlt>>,
    pub supplies: BTreeMap<String, Supplied>,
    /// Engine name, or `any` → the process beside it.
    pub beside: BTreeMap<String, Companion>,
    /// what → catalogue name → key → the target's spelling.
    pub spellings: BTreeMap<String, BTreeMap<String, BTreeMap<String, String>>>,
}

fn t(node: &Node, key: &str) -> Option<String> {
    node.get(key).and_then(text_of).filter(|s| !s.is_empty())
}

fn entries(node: Option<&Node>) -> Vec<(&String, &Node)> {
    node.and_then(Node::as_map)
        .map(|m| m.iter().map(|(k, e)| (k, &e.node)).collect())
        .unwrap_or_default()
}

impl TargetRecord {
    /// Read the record `name` of `subject` from its node.
    pub fn read(subject: &str, name: &str, node: &Node) -> TargetRecord {
        let read_from = |n: &Node| t(n, "read-from").unwrap_or_default();
        TargetRecord {
            name: name.to_string(),
            file: format!("records/{subject}/{name}.yaml"),
            description: t(node, "description").unwrap_or_default(),
            version: at(node, "build.version").and_then(text_of),
            renderer: t(node, "renderer"),
            substrate: t(node, "substrate"),
            objects: entries(node.get("objects"))
                .into_iter()
                .map(|(k, n)| {
                    (
                        k.clone(),
                        ObjectKind {
                            api_version: t(n, "api-version"),
                            kind: t(n, "kind").unwrap_or_else(|| k.clone()),
                            read_from: read_from(n),
                        },
                    )
                })
                .collect(),
            modes: entries(node.get("modes"))
                .into_iter()
                .map(|(k, n)| ModeSpec {
                    mode: k.clone(),
                    carries: words(n.get("carries")),
                    loses: words(n.get("loses")),
                })
                .collect(),
            co_writers: entries(node.get("co-writers"))
                .into_iter()
                .map(|(k, n)| CoWriterSpec {
                    name: k.clone(),
                    touches: words(n.get("touches")),
                    disabled_by: t(n, "disabled-by").unwrap_or_default(),
                    slot: t(n, "slot"),
                    value: t(n, "value"),
                    read_from: read_from(n),
                })
                .collect(),
            rollout_coupling: t(node, "rollout-coupling"),
            limits: entries(node.get("limits"))
                .into_iter()
                .map(|(k, n)| {
                    (
                        k.clone(),
                        LimitSpec {
                            value: t(n, "value"),
                            says: t(n, "says"),
                            read_from: read_from(n),
                        },
                    )
                })
                .collect(),
            slots: entries(node.get("slots"))
                .into_iter()
                .map(|(k, n)| {
                    let alts = n
                        .as_list()
                        .unwrap_or(&[])
                        .iter()
                        .map(|a| SlotAlt {
                            path: t(a, "path").unwrap_or_default(),
                            within: t(a, "within"),
                            versions: t(a, "versions"),
                            read_from: read_from(a),
                        })
                        .collect();
                    (k.clone(), alts)
                })
                .collect(),
            supplies: entries(node.get("supplies"))
                .into_iter()
                .map(|(k, n)| {
                    (
                        k.clone(),
                        Supplied {
                            reads_as: t(n, "as").unwrap_or_default(),
                            field: t(n, "field"),
                            read_from: read_from(n),
                        },
                    )
                })
                .collect(),
            beside: entries(node.get("beside"))
                .into_iter()
                .map(|(k, n)| {
                    let companion = Companion {
                        name: t(n, "name").unwrap_or_default(),
                        image: t(n, "image").unwrap_or_default(),
                        version: t(n, "version").unwrap_or_default(),
                        restart_policy: t(n, "restart-policy").unwrap_or_default(),
                        command: words(n.get("command")),
                        arguments: words(n.get("arguments")),
                        runs_only: entries(n.get("runs-only")).into_iter().map(|(k, a)| (k.clone(), words(Some(a)))).collect(),
                        env: entries(n.get("env")).into_iter().filter_map(|(k, v)| Some((k.clone(), text_of(v)?))).collect(),
                        cores: t(n, "cores"),
                        memory: t(n, "memory"),
                        cores_at_most: t(n, "cores-at-most"),
                        memory_at_most: t(n, "memory-at-most"),
                        mounts: t(n, "mounts").as_deref() == Some("yes"),
                    };
                    (k.clone(), companion)
                })
                .collect(),
            spellings: entries(node.get("spellings"))
                .into_iter()
                .map(|(what, n)| {
                    let by_name = entries(Some(n))
                        .into_iter()
                        .map(|(name, m)| {
                            let keys = entries(Some(m))
                                .into_iter()
                                .filter_map(|(k, v)| text_of(v).map(|v| (k.clone(), v)))
                                .collect();
                            (name.clone(), keys)
                        })
                        .collect();
                    (what.clone(), by_name)
                })
                .collect(),
        }
    }

    /// The record `name` of `subject` in a catalogue.
    pub fn from_catalogue(cat: &Catalogue, subject: &str, name: &str) -> Option<TargetRecord> {
        cat.records(subject, name).map(|n| TargetRecord::read(subject, name, n))
    }

    /// The modes in the record's order, as far as they are modes.
    pub fn mode_order(&self) -> Vec<Mode> {
        self.modes.iter().filter_map(|m| Mode::from_word(&m.mode)).collect()
    }

    pub fn mode(&self, mode: Mode) -> Option<&ModeSpec> {
        self.modes.iter().find(|m| m.mode == mode.word())
    }

    pub fn co_writer(&self, name: &str) -> Option<&CoWriterSpec> {
        self.co_writers.iter().find(|c| c.name == name)
    }

    pub fn limit(&self, name: &str) -> Option<&LimitSpec> {
        self.limits.get(name)
    }

    /// `limits.name-length.value`, or 63.
    pub fn name_length(&self) -> usize {
        self.limit("name-length")
            .and_then(|l| l.value.as_deref())
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(DEFAULT_NAME_LENGTH)
    }

    /// How the target spells `name` (a catalogue name) as `key`, under
    /// `what` (`engines`, `work-kinds`, `scorers`, `apis`, …).
    pub fn spelling(&self, what: &str, name: &str, key: &str) -> Option<&str> {
        self.spellings.get(what)?.get(name)?.get(key).map(String::as_str)
    }

    /// The slot `name`, its first alternative whose `versions:` admits the
    /// record's `build.version` (an alternative with no `versions:` admits
    /// every version). A slot the record does not list, or none of whose
    /// alternatives admits the version, is refused naming the slot and the
    /// version.
    pub fn slot(&self, name: &str) -> Result<SlotPath, Box<Refusal>> {
        let Some(alts) = self.slots.get(name) else {
            return Err(Box::new(Refusal::new(
                CANNOT_CARRY,
                format!("{} lists no slot '{name}'", self.file),
                format!("a place in the target's objects to write '{name}'"),
                format!("the slots it lists are {}", listed(self.slots.keys())),
                format!("Add `{name}:` under `slots:` in {}, with where it was read.", self.file),
            )
            .at(self.file.clone())));
        };
        let version = self.version.as_deref().and_then(Version::read);
        for alt in alts {
            let admits = match (&alt.versions, &version) {
                (None, _) => true,
                (Some(range), Some(v)) => read_range(range).is_some_and(|r| r.admits(v)),
                (Some(_), None) => false,
            };
            if admits {
                return Ok(SlotPath {
                    name: name.to_string(),
                    record: self.name.clone(),
                    path: alt.path.clone(),
                    within: alt.within.clone(),
                    read_from: alt.read_from.clone(),
                });
            }
        }
        let version = self.version.clone().unwrap_or_else(|| "no version".to_string());
        Err(Box::new(Refusal::new(
            CANNOT_CARRY,
            format!("slot '{name}' of {} has no path for version {version}", self.file),
            format!("an alternative whose `versions:` admits {version}"),
            format!(
                "its alternatives are for {}",
                listed(alts.iter().map(|a| a.versions.clone().unwrap_or_else(|| "every version".into())))
            ),
            format!("Add an alternative for {version} to `slots.{name}` in {}, or set `build.version` to a version it has.", self.file),
        )
        .at(self.file.clone())))
    }
}

fn listed<S: AsRef<str>>(items: impl IntoIterator<Item = S>) -> String {
    let v: Vec<String> = items.into_iter().map(|s| format!("'{}'", s.as_ref())).collect();
    if v.is_empty() {
        "none".to_string()
    } else {
        v.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(text: &str) -> TargetRecord {
        let node = pact_doc::parse_yaml(text, camino::Utf8Path::new("t.yaml")).unwrap();
        TargetRecord::read("render-targets", "t", &node)
    }

    const SLOTS: &str = "description: d\nbuild: {version: \"1.2\"}\nslots:\n  replicas:\n    - {path: replicas, within: \"spec.components[]\", versions: \">=1.0\", read-from: \"read from p a:1\"}\n    - {path: replicas, within: \"spec.services.*\", versions: \"<1.0\", read-from: \"read from p a:2\"}\n";

    #[test]
    fn a_slot_is_chosen_by_the_targets_version() {
        let new = record(SLOTS);
        assert_eq!(new.slot("replicas").unwrap().full(), "spec.components[].replicas");
        let old = record(&SLOTS.replace("1.2", "0.9"));
        assert_eq!(old.slot("replicas").unwrap().full(), "spec.services.*.replicas");
    }

    #[test]
    fn a_slot_with_no_path_for_the_version_or_none_at_all_is_refused_by_name() {
        let r = record(&SLOTS.replace(">=1.0", ">=1.0,<1.1"));
        let refused = r.slot("replicas").unwrap_err();
        assert_eq!(refused.rule, CANNOT_CARRY);
        assert!(refused.fact.contains("'replicas'") && refused.fact.contains("1.2"), "{refused:?}");
        let missing = r.slot("nothing-here").unwrap_err();
        assert!(missing.fact.contains("'nothing-here'"));
    }
}
