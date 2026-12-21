//! **What becomes of every field** the render answers for.
//!
//! A field is this render's to answer for when it was assigned to this
//! target, or when the mode's `carries:` does not name it (so no target of the
//! set was given it for being carried by this one). Each such field is, once:
//!
//! - **read** — written into a graph, or held by how a graph runs (a value
//!   the record lists under `spellings.holds.<pattern>`);
//! - **carried** by a thin piece of `pact` the site runs, whose row of
//!   `spec/serving-fit.yaml` `carriers:` holds it;
//! - **left out** (`unrendered`), only when it is `best-effort`;
//! - **refused**, naming the fact, when it may never be left to a target's
//!   default and nothing above takes it.

use std::collections::BTreeSet;

use pact_loader::serving::resolved::FieldFact;

use crate::contract::{Piece, Refusal, Slice};
use crate::harness::{CarrierRow, carriers, matches, piece_carries};
use crate::record::CANNOT_CARRY;
use crate::write::Writer;

/// The fields one render answers for, and which it has answered.
pub struct Claims<'a> {
    fields: Vec<&'a FieldFact>,
    carries: Vec<String>,
    assigned: &'a BTreeSet<String>,
    profile: Vec<Piece>,
    rows: Vec<CarrierRow>,
    file: String,
    done: BTreeSet<String>,
}

/// A field's value as one word or line.
pub fn text(f: &FieldFact) -> String {
    match &f.value {
        serde_json::Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

impl<'a> Claims<'a> {
    pub fn new(s: &'a Slice) -> Self {
        Claims {
            fields: s.resolved.fields.iter().filter(|f| !f.consumed_by_compiler).collect(),
            carries: s.record.mode(s.mode).map(|m| m.carries.clone()).unwrap_or_default(),
            assigned: &s.assigned,
            profile: s.profile.clone(),
            rows: carriers(),
            file: s.record.file.clone(),
            done: BTreeSet::new(),
        }
    }

    fn mine(&self, f: &FieldFact) -> bool {
        self.assigned.contains(&f.path) || !self.carries.iter().any(|c| matches(c, &f.path))
    }

    /// The fields under `pattern` this render answers for and has not yet.
    pub fn open(&self, pattern: &str) -> Vec<&'a FieldFact> {
        self.fields
            .iter()
            .copied()
            .filter(|f| matches(pattern, &f.path) && self.mine(f) && !self.done.contains(&f.path))
            .collect()
    }

    /// The field at exactly `path`, when this render answers for it.
    pub fn at(&self, path: &str) -> Option<&'a FieldFact> {
        self.open(path).into_iter().find(|f| f.path == path)
    }

    /// Read every field under `pattern` into the graphs.
    pub fn read(&mut self, w: &mut Writer, pattern: &str) {
        for f in self.open(pattern) {
            w.read(&f.path);
            self.done.insert(f.path.clone());
        }
    }

    /// Every field under `pattern` carried by `piece`, whether or not the site
    /// runs it (the harness refuses it if not).
    pub fn carried(&mut self, w: &mut Writer, pattern: &str, piece: Piece, why: &str) {
        for f in self.open(pattern) {
            w.carried(&f.path, piece, why);
            self.done.insert(f.path.clone());
        }
    }

    /// Every best-effort field under `pattern` left out with `why`; a never
    /// one among them is settled instead ([`Claims::settle`]).
    pub fn unrendered(&mut self, w: &mut Writer, pattern: &str, why: &str) {
        for f in self.open(pattern) {
            if f.is_never() {
                self.settle(w, f, why);
            } else {
                w.unrendered(&f.path, why);
                self.done.insert(f.path.clone());
            }
        }
    }

    /// Read the field at `path` when its value is one the record says a graph
    /// holds (`spellings.holds.<key>.<value>`); otherwise settle it.
    pub fn hold(&mut self, w: &mut Writer, path: &str, key: &str) {
        let Some(f) = self.at(path) else {
            return;
        };
        let value = text(f);
        if w.record().spelling("holds", key, &value).is_some() {
            w.read(&f.path);
            self.done.insert(f.path.clone());
        } else {
            let held: Vec<String> = w.record().spellings.get("holds").and_then(|h| h.get(key)).map(|v| v.keys().cloned().collect()).unwrap_or_default();
            let why = if held.is_empty() {
                format!("a Dynamo graph holds no value of it ({} lists none under `spellings.holds.{key}`)", self.file)
            } else {
                format!("a Dynamo graph holds only {} of it, by {}", held.join(", "), self.file)
            };
            self.settle(w, f, &why);
        }
    }

    /// The first piece the site runs that may carry `f`.
    fn piece_for(&self, f: &FieldFact) -> Option<Piece> {
        Piece::ALL.into_iter().find(|p| self.profile.contains(p) && piece_carries(&self.rows, *p, f))
    }

    /// A field no graph writes: carried by a piece the site runs that can, or
    /// — when it may never be left to a default — refused, naming the fact;
    /// a best-effort one is left out.
    pub fn settle(&mut self, w: &mut Writer, f: &FieldFact, why: &str) {
        self.done.insert(f.path.clone());
        if let Some(p) = self.piece_for(f) {
            w.carried(&f.path, p, why);
            return;
        }
        if !f.is_never() {
            w.unrendered(&f.path, why);
            return;
        }
        let runs = if self.profile.is_empty() {
            "this site runs no piece of pact".to_string()
        } else {
            format!(
                "this site runs {}, and none of them carries it",
                self.profile.iter().map(|p| p.word()).collect::<Vec<_>>().join(", ")
            )
        };
        w.refuse(
            Refusal::new(
                CANNOT_CARRY,
                format!("'{}' ({}) may never be left to a target's default, and {why}", f.path, text(f)),
                "a place in a Dynamo graph for it, or a piece of pact that carries it".to_string(),
                runs,
                format!("Render with a target whose record carries `{}`, or have the site's profile run a piece that carries it.", f.path),
            )
            .on(f.path.clone()),
        );
    }

    /// Every field under `pattern` answered by a refusal already made, whose
    /// path names the pattern.
    pub fn refused(&mut self, pattern: &str) {
        for f in self.open(pattern) {
            self.done.insert(f.path.clone());
        }
    }

    /// Every field left: settled, with `why`.
    pub fn finish(&mut self, w: &mut Writer, why: &str) {
        for f in self.open("**") {
            self.settle(w, f, why);
        }
    }
}
