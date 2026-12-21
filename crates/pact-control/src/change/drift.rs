//! **Drift** (docs/102 §8.6; §15 test 30): a value a target holds that PACT
//! did not write.
//!
//! An observed field (`fields[]` of the observed state) whose value differs
//! from the stored value of the revision its pool runs, written by neither
//! PACT nor one of its lanes (the writers of `spec/serving-change.yaml`
//! `writers:`, and `pact` itself), is a [`DriftEvent`] — never a silent
//! change. A write the target does not attribute is drift too: nobody owns
//! it. The event is handled per family (`drift-families:`) by the
//! deployment's `on-drift: {<family>: …}`, else the family's default:
//!
//! - `revert`: the diff keeps the change that writes the revision's value
//!   back;
//! - `adopt-as-proposal`: the value becomes a proposed revision patch
//!   ([`proposal`]), printed for a person to review, never applied — the
//!   diff does not undo it, and the target revision does not take it;
//! - `alert-only`: reported, and left.
//!
//! Owner: slice S6.

use pact_loader::serving::resolved::{ObservedField, ResolvedDeployment};
use serde_json::{Map, Value};

use super::classes::ChangeTable;
use super::{DriftEvent, OnDrift};

/// The writer word PACT itself signs a write with, beside its lanes.
pub const PACT: &str = "pact";

/// What the deployment's `on-drift:` says for `family`, if it says.
fn said(target: &ResolvedDeployment, family: &str) -> Option<OnDrift> {
    let f = target.field(&format!("on-drift.{family}"))?;
    OnDrift::from_word(f.value.as_str()?)
}

/// Whether `writer` is PACT or one of the lanes the table names.
pub fn is_pacts(writer: Option<&str>, table: &ChangeTable) -> bool {
    writer.is_some_and(|w| w == PACT || table.writers().iter().any(|x| x == w))
}

/// The drift events of `fields`, the values the target reports, against
/// `stored` (path → the stored value of the revision that path's pool runs).
/// Sorted by path. A path no running revision stores is not drift: nothing
/// says what it should be.
pub fn events(target: &ResolvedDeployment, fields: &[ObservedField], stored: &dyn Fn(&str) -> Option<Value>, table: &ChangeTable) -> Vec<DriftEvent> {
    let mut out: Vec<DriftEvent> = fields
        .iter()
        .filter(|f| !is_pacts(f.written_by.as_deref(), table))
        .filter_map(|f| {
            let was = stored(&f.path)?;
            if was == f.value {
                return None;
            }
            let (family, default) = table.family_of(&f.path);
            Some(DriftEvent {
                path: f.path.clone(),
                stored: was,
                observed: f.value.clone(),
                on_drift: said(target, &family).unwrap_or(default),
                family,
                written_by: f.written_by.clone(),
            })
        })
        .collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// The proposed revision patch of the events handled `adopt-as-proposal`:
/// path → the value written out of band, sorted by path; `None` when there
/// is none. It is printed for review and never applied: adopting it is a new
/// revision, through the whole of docs/102 §8.
pub fn proposal(events: &[DriftEvent]) -> Option<Value> {
    let mut patch = Map::new();
    for e in events.iter().filter(|e| e.on_drift == OnDrift::AdoptAsProposal) {
        patch.insert(e.path.clone(), e.observed.clone());
    }
    (!patch.is_empty()).then_some(Value::Object(patch))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pact_loader::serving::resolved::FieldFact;
    use serde_json::json;

    fn field(path: &str, value: Value, by: Option<&str>) -> ObservedField {
        ObservedField {
            path: path.into(),
            value,
            written_by: by.map(str::to_string),
        }
    }

    /// Mutation, measured: treating an unattributed write as PACT's fails the
    /// second assertion; ignoring the deployment's `on-drift:` fails the
    /// fourth (the family default, revert, would be read).
    #[test]
    fn a_write_pact_did_not_make_is_an_event_handled_by_its_family() {
        let table = ChangeTable::compiled();
        let mut rd = ResolvedDeployment::default();
        rd.fields.push(FieldFact {
            path: "on-drift.settings".into(),
            value: json!("adopt-as-proposal"),
            ..FieldFact::default()
        });
        let stored = |p: &str| match p {
            "replicas.pools.a.at-least" => Some(json!(2)),
            "pools.a.settings.x" => Some(json!("1")),
            _ => None,
        };
        let fields = [
            field("replicas.pools.a.at-least", json!(3), Some("count-lane")),
            field("pools.a.settings.x", json!("2"), None),
            field("pools.a.settings.y", json!("9"), Some("someone")),
        ];
        let e = events(&rd, &fields, &stored, &table);
        assert_eq!(e.len(), 1, "{e:?}");
        assert_eq!(e[0].path, "pools.a.settings.x");
        assert_eq!(e[0].family, "settings");
        assert_eq!(e[0].on_drift, OnDrift::AdoptAsProposal);
        assert_eq!(proposal(&e), Some(json!({"pools.a.settings.x": "2"})));
        let by_hand = [field("replicas.pools.a.at-least", json!(3), Some("someone"))];
        let e = events(&rd, &by_hand, &stored, &table);
        assert_eq!(e[0].on_drift, OnDrift::AlertOnly, "counts default to alert-only");
        assert_eq!(proposal(&e), None);
    }
}
