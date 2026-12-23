//! **The live-change table** (`spec/serving-change.yaml`, docs/102 §8.1,
//! §8.6, §8.7), read once and asked by path.
//!
//! Every decision the diff, drift, fencing and the fault lane make about a
//! field — its change class, whether it is topology, whether a lock input is
//! the platform's, whether it is diffed at all, its drift family and default,
//! which writer owns it while it serves, and the fencing rules — is a row of
//! that file, compiled into `pact`. Nothing here names a field family in
//! code: a new row changes what is decided without a binary change.
//!
//! Paths are dotted field paths of the fields table (`*` one segment, `**`
//! any number); a pattern that runs out before the path matches every path
//! below it, so `work` holds `work.read-prompt.kind`. Lock input keys are
//! matched the same way with `/` for the dot.
//!
//! Owner: slice S6.

use serde_json::Value;

use super::{Class, OnDrift};

/// Whether `pattern` holds `path`, segments split by `sep`: `*` is one
/// segment, `**` any number, and a pattern that ends first holds everything
/// below it.
pub fn matches_by(pattern: &str, path: &str, sep: char) -> bool {
    fn go(p: &[&str], s: &[&str]) -> bool {
        match p.split_first() {
            None => true,
            Some((&"**", rest)) => (0..=s.len()).any(|k| go(rest, &s[k..])),
            Some((seg, rest)) => s.split_first().is_some_and(|(first, tail)| (*seg == "*" || seg == first) && go(rest, tail)),
        }
    }
    let p: Vec<&str> = pattern.split(sep).filter(|x| !x.is_empty()).collect();
    let s: Vec<&str> = path.split(sep).filter(|x| !x.is_empty()).collect();
    go(&p, &s)
}

/// [`matches_by`] on dotted field paths.
pub fn matches(pattern: &str, path: &str) -> bool {
    matches_by(pattern, path, '.')
}

/// One row of `classes:`: by path or by bind time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassRow {
    pub path: Option<String>,
    pub bound_at: Option<String>,
    pub class: Class,
}

/// One row of `lock-inputs:`: what a moved lock input does to what runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputRow {
    pub key: String,
    /// `None`: nothing that runs reads it (`no-change:` says why).
    pub class: Option<Class>,
    /// Which pools it touches (`model`, `settings`, `stores`, `hand-offs`,
    /// `assigned`, `none`; `engine` for a platform input, `every` for an
    /// input no row holds).
    pub pools: String,
}

/// One row of `drift-families:`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FamilyRow {
    pub path: String,
    pub family: String,
    pub default: OnDrift,
}

/// One row of `writers:`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriterRow {
    pub path: String,
    /// Matches only a field `decided:` says was chosen this way.
    pub how: Option<String>,
    pub writer: String,
}

/// `fencing:`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fencing {
    /// Highest first.
    pub priority: Vec<String>,
    /// What leases are taken in order of (`unit-id`).
    pub lease_order: String,
    pub all_or_nothing_per_op: bool,
    pub monotonic: bool,
    pub rejects_lower: bool,
    /// What a drained unit does when its lease runs out (`resume`).
    pub drained_on_expiry: String,
    /// The kinds of op that need the machines' clocks to agree (`lease`).
    pub needs_time_sync: Vec<String>,
}

/// `spec/serving-change.yaml`, read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangeTable {
    pub classes: Vec<ClassRow>,
    pub topology: Vec<String>,
    pub platform_inputs: Vec<String>,
    pub lock_inputs: Vec<InputRow>,
    /// Paths bound at start whose change starts no unit.
    pub starts_nothing: Vec<String>,
    pub not_diffed: Vec<String>,
    pub drift_families: Vec<FamilyRow>,
    pub writers: Vec<WriterRow>,
    pub fencing: Fencing,
}

fn text(v: &Value, key: &str) -> Option<String> {
    match v.get(key)? {
        Value::String(s) => Some(s.trim().to_string()),
        Value::Bool(b) => Some(if *b { "yes".into() } else { "no".into() }),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn texts(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
        .collect()
}

fn yes(v: &Value, key: &str) -> bool {
    matches!(text(v, key).as_deref(), Some("yes" | "true"))
}

impl ChangeTable {
    /// The table compiled into this `pact`. A table that does not read is
    /// a build defect, held by this module's tests; it reads as empty.
    pub fn compiled() -> ChangeTable {
        pact_loader::serving::lock::serving_change()
            .map(|n| ChangeTable::from_json(&n.to_json()))
            .unwrap_or_default()
    }

    /// The table from its JSON form. Rows that do not read are left out.
    pub fn from_json(v: &Value) -> ChangeTable {
        let rows = |key: &str| v.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
        let classes = rows("classes")
            .iter()
            .filter_map(|r| {
                Some(ClassRow {
                    path: text(r, "path"),
                    bound_at: text(r, "bound-at"),
                    class: Class::from_word(&text(r, "class")?)?,
                })
            })
            .collect();
        let drift_families = rows("drift-families")
            .iter()
            .filter_map(|r| {
                Some(FamilyRow {
                    path: text(r, "path")?,
                    family: text(r, "family")?,
                    default: OnDrift::from_word(&text(r, "default")?)?,
                })
            })
            .collect();
        let writers = rows("writers")
            .iter()
            .filter_map(|r| {
                Some(WriterRow {
                    path: text(r, "path")?,
                    how: text(r, "how"),
                    writer: text(r, "writer")?,
                })
            })
            .collect();
        let f = v.get("fencing").cloned().unwrap_or(Value::Null);
        let leases = f.get("leases").cloned().unwrap_or(Value::Null);
        let generation = f.get("generation").cloned().unwrap_or(Value::Null);
        let expiry = f.get("on-lease-expiry").cloned().unwrap_or(Value::Null);
        ChangeTable {
            classes,
            topology: texts(v.get("topology")),
            platform_inputs: texts(v.get("platform-inputs")),
            lock_inputs: rows("lock-inputs")
                .iter()
                .filter_map(|r| {
                    let class = match text(r, "class") {
                        Some(c) => Some(Class::from_word(&c)?),
                        None => text(r, "no-change").map(|_| None)?,
                    };
                    Some(InputRow {
                        key: text(r, "key")?,
                        class,
                        pools: text(r, "pools").unwrap_or_else(|| "none".to_string()),
                    })
                })
                .collect(),
            starts_nothing: texts(v.get("starts-nothing")),
            not_diffed: texts(v.get("not-diffed")),
            drift_families,
            writers,
            fencing: Fencing {
                priority: texts(f.get("priority")),
                lease_order: text(&leases, "order").unwrap_or_default(),
                all_or_nothing_per_op: yes(&leases, "all-or-nothing-per-op"),
                monotonic: yes(&generation, "monotonic"),
                rejects_lower: yes(&generation, "rejects-lower"),
                drained_on_expiry: text(&expiry, "drained-units").unwrap_or_default(),
                needs_time_sync: texts(f.get("needs-time-sync")),
            },
        }
    }

    /// Whether a change to `path` is a change of topology.
    pub fn is_topology(&self, path: &str) -> bool {
        self.topology.iter().any(|p| matches(p, path))
    }

    /// Whether the lock input `key` (`engines/<e>`) is the platform's.
    pub fn is_platform_input(&self, key: &str) -> bool {
        self.platform_inputs.iter().any(|p| matches_by(p, key, '/'))
    }

    /// What the lock input `key` moving does: the platform's row (P, on the
    /// pools whose engine or plugin it is), else the first of `lock-inputs:`
    /// that holds it, else P on every pool (never wrong, only dearer).
    pub fn input_row(&self, key: &str) -> InputRow {
        let row = |class, pools: &str| InputRow { key: key.to_string(), class: Some(class), pools: pools.to_string() };
        if self.is_platform_input(key) {
            return row(Class::P, "engine");
        }
        self.lock_inputs
            .iter()
            .find(|r| matches_by(&r.key, key, '/'))
            .cloned()
            .unwrap_or_else(|| row(Class::P, "every"))
    }

    /// Whether a change to `path`, bound at start, starts no unit.
    pub fn starts_nothing(&self, path: &str) -> bool {
        self.starts_nothing.iter().any(|p| matches(p, path))
    }

    /// Whether `path` is compared at all.
    pub fn diffed(&self, path: &str) -> bool {
        !self.not_diffed.iter().any(|p| matches(p, path))
    }

    /// The class of a change to `path`, bound at `bound_at`: T for a
    /// topology path, whatever its bind time (a role is `runs`, never
    /// routing); otherwise the first row that holds it by path or by bind
    /// time; U when none does (a unit replacement is never wrong, only
    /// dearer).
    pub fn class_of(&self, path: &str, bound_at: &str) -> Class {
        if self.is_topology(path) {
            return Class::T;
        }
        self.classes
            .iter()
            .find(|r| r.path.as_deref().is_some_and(|p| matches(p, path)) || r.bound_at.as_deref() == Some(bound_at))
            .map_or(Class::U, |r| r.class)
    }

    /// The drift family of `path` and what is done about drift in it when
    /// the deployment's `on-drift:` says nothing.
    pub fn family_of(&self, path: &str) -> (String, OnDrift) {
        self.drift_families
            .iter()
            .find(|r| matches(&r.path, path))
            .map_or(("meaning".to_string(), OnDrift::Revert), |r| (r.family.clone(), r.default))
    }

    /// The one writer of `path` while it serves; `how` is how `decided:`
    /// says the field was chosen, when it says.
    pub fn writer_of(&self, path: &str, how: Option<&str>) -> String {
        let decided = format!("decided.{path}");
        self.writers
            .iter()
            .find(|r| match &r.how {
                Some(h) => how == Some(h.as_str()) && matches(&r.path, &decided),
                None => matches(&r.path, path),
            })
            .map_or_else(|| "revision".to_string(), |r| r.writer.clone())
    }

    /// Every writer the table names: the pieces of PACT that write a field
    /// while it serves.
    pub fn writers(&self) -> Vec<String> {
        let mut w: Vec<String> = self.writers.iter().map(|r| r.writer.clone()).collect();
        w.sort();
        w.dedup();
        w
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: reading `classes:` rows by path only (the
    /// `bound-at` arm dropped) fails the live and start assertions; checking
    /// topology after the rows fails `pools.a.runs` (it is bound at start, so
    /// it would read U).
    #[test]
    fn the_compiled_table_classes_each_change_by_its_rows() {
        let t = ChangeTable::compiled();
        assert!(!t.classes.is_empty() && !t.writers.is_empty() && !t.drift_families.is_empty(), "{t:?}");
        assert_eq!(t.class_of("route.admits.memory-under", "start"), Class::A);
        assert_eq!(t.class_of("route.chooses-by.load.weight", "live"), Class::R);
        assert_eq!(t.class_of("replicas.pools.a.at-least", "live"), Class::C);
        assert_eq!(t.class_of("keeps.k.forgets.after", "live"), Class::E);
        assert_eq!(t.class_of("pools.a.settings.cache.block-size", "start"), Class::U);
        assert_eq!(t.class_of("pools.a.runs", "start"), Class::T);
        assert_eq!(t.class_of("work.w.kind", "start"), Class::T);
        assert!(t.is_platform_input("engines/token-engine-b"));
        assert!(!t.is_platform_input("clusters/site-a"));
        assert!(!t.diffed("revision.on-stall") && !t.diffed("on-drift.counts") && t.diffed("route.starts-at"));
    }

    /// Mutation, measured: matching a `how:` row by path alone gives every
    /// `decided.*`-less field to the tuner lane and fails the third
    /// assertion; first-match turned into last-match gives counts to the
    /// revision and fails the first.
    #[test]
    fn one_writer_is_named_for_each_field() {
        let t = ChangeTable::compiled();
        assert_eq!(t.writer_of("replicas.pools.a.count", None), "count-lane");
        assert_eq!(t.writer_of("replicas.pools.a.at-most", None), "revision");
        assert_eq!(t.writer_of("pools.a.settings.spec.drafts-per-round", None), "revision");
        assert_eq!(t.writer_of("pools.a.settings.spec.drafts-per-round", Some("tuned")), "tuner-lane");
        assert_eq!(t.writer_of("pools.a.adapters.loaded.x.model", None), "engine-agent");
        assert_eq!(t.family_of("replicas.pools.a.at-least"), ("counts".to_string(), OnDrift::AlertOnly));
        assert_eq!(t.family_of("pools.a.settings.x"), ("settings".to_string(), OnDrift::Revert));
        assert_eq!(t.fencing.needs_time_sync, ["lease"]);
        assert_eq!(t.fencing.drained_on_expiry, "resume");
        assert!(t.fencing.rejects_lower && t.fencing.all_or_nothing_per_op);
        assert_eq!(t.fencing.priority.first().map(String::as_str), Some("fault"));
    }

    #[test]
    fn a_pattern_that_ends_first_holds_everything_below_it() {
        assert!(matches("work", "work.w.kind"));
        assert!(matches("callers.*.rate.**", "callers.c.rate.per-second"));
        assert!(!matches("callers.*.rate.**", "callers.c.retries.at-most"));
        assert!(matches_by("engines/*", "engines/e", '/'));
        assert!(!matches_by("engines/*", "clusters/e", '/'));
    }
}
