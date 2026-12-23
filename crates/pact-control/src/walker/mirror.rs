//! **Mirrors** (docs/102 §6.8; phase 6, plan §4.9): a copy of a caller
//! class's calls sent to another deployment, whose answers are read and never
//! returned (`callers.<class>.mirrors-to`).
//!
//! Owner: slice S9 (phases 5-6). S6 prints the hops in the walker's plan.
//!
//! Read off the resolved deployment's fields table
//! (`callers.<class>.mirrors-to.deployment` and `.share`), so a mirror a
//! package writes is read as one the deployment writes. A hop is planned
//! only for a mirror the checker lets through
//! (`pact_loader::serving::callers`): one naming a deployment other than
//! this one, with a share above 0 and at most 1. Anything else is the
//! checker's to refuse and is never planned.

use pact_loader::serving::resolved::ResolvedDeployment;
use serde_json::Value;

/// One mirror: the class whose calls are copied, the deployment they are
/// copied to, and the share copied.
#[derive(Debug, Clone, PartialEq)]
pub struct MirrorHop {
    pub class: String,
    pub to: String,
    pub share: f64,
}

/// A share as the fields table holds it: a number, or text that reads as one.
fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse::<f64>().ok())
}

/// Every mirror hop of `rd`, one per caller class that mirrors, sorted by
/// class.
pub fn mirrors(rd: &ResolvedDeployment) -> Vec<MirrorHop> {
    let mut out: Vec<MirrorHop> = rd
        .fields
        .iter()
        .filter_map(|f| {
            let class = f.path.strip_prefix("callers.")?.strip_suffix(".mirrors-to.deployment")?;
            let to = f.value.as_str()?.trim().to_string();
            let share = rd.field(&format!("callers.{class}.mirrors-to.share")).and_then(|s| number(&s.value))?;
            let planned = !to.is_empty() && to != rd.deployment && share.is_finite() && share > 0.0 && share <= 1.0;
            planned.then(|| MirrorHop {
                class: class.to_string(),
                to,
                share,
            })
        })
        .collect();
    out.sort_by(|a, b| a.class.cmp(&b.class));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use pact_loader::serving::resolved::FieldFact;
    use serde_json::json;

    fn rd(fields: &[(&str, Value)]) -> ResolvedDeployment {
        ResolvedDeployment {
            deployment: "here".to_string(),
            fields: fields
                .iter()
                .map(|(p, v)| FieldFact {
                    path: (*p).to_string(),
                    value: v.clone(),
                    ..FieldFact::default()
                })
                .collect(),
            ..ResolvedDeployment::default()
        }
    }

    /// Mutation, measured: planning a mirror to the deployment itself, or a
    /// share outside (0, 1], fails the last assertion; not sorting by class
    /// fails the first (the fields are given out of order).
    #[test]
    fn one_hop_per_class_sorted_and_only_what_checks() {
        let plan = mirrors(&rd(&[
            ("callers.voice.mirrors-to.deployment", json!("shadow-b")),
            ("callers.voice.mirrors-to.share", json!(0.5)),
            ("callers.interactive.mirrors-to.deployment", json!("shadow-a")),
            ("callers.interactive.mirrors-to.share", json!("0.1")),
            ("callers.batch.rate.per-minute", json!(600)),
        ]));
        assert_eq!(
            plan,
            [
                MirrorHop {
                    class: "interactive".into(),
                    to: "shadow-a".into(),
                    share: 0.1
                },
                MirrorHop {
                    class: "voice".into(),
                    to: "shadow-b".into(),
                    share: 0.5
                },
            ]
        );
        let refused = mirrors(&rd(&[
            ("callers.a.mirrors-to.deployment", json!("here")),
            ("callers.a.mirrors-to.share", json!(0.1)),
            ("callers.b.mirrors-to.deployment", json!("there")),
            ("callers.b.mirrors-to.share", json!(0)),
            ("callers.c.mirrors-to.deployment", json!("there")),
            ("callers.c.mirrors-to.share", json!(1.5)),
        ]));
        assert!(refused.is_empty(), "{refused:?}");
    }
}
