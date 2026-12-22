//! **Rows of one unit, by role.** A target reports a unit that spans machines
//! as one row for each role in it (a leader's, a worker's), and each row says
//! how many whole units it has a member in. So the rows of one unit are
//! counted **once**: within a role the rows add up, and the unit is as many
//! as the role that has the fewest. A row that says no role is a whole unit
//! by itself and stays as it is.
//!
//! The planner ([`super::simulate::State::read`]), the diff and the holds all
//! count through here, so none of them can take a leader and its worker for
//! two units and drain the one that serves.

use std::collections::{BTreeMap, BTreeSet};

use pact_loader::serving::resolved::ObservedUnit;

/// How many units `rows` (of one unit at one revision) come to, counting
/// `amount` of each row `keep` holds. A role some row has and no kept row
/// does counts none: half a unit is no unit.
pub fn count<'a>(
    rows: impl IntoIterator<Item = &'a ObservedUnit>,
    keep: impl Fn(&ObservedUnit) -> bool,
    amount: impl Fn(&ObservedUnit) -> i64,
) -> i64 {
    let mut whole = 0i64;
    let mut by: BTreeMap<&str, i64> = BTreeMap::new();
    for u in rows {
        let n = if keep(u) { amount(u).max(0) } else { 0 };
        match u.role.as_deref() {
            None => whole = whole.saturating_add(n),
            Some(role) => {
                let sum = by.entry(role).or_default();
                *sum = sum.saturating_add(n);
            }
        }
    }
    whole.saturating_add(by.into_values().min().unwrap_or(0))
}

/// How many units a row stands for: one when it does not say.
pub fn replicas(u: &ObservedUnit) -> i64 {
    u.replicas.unwrap_or(1).max(0)
}

/// `units` with the role rows of each unit folded into one row with no role:
/// per unit, pool, revision, drained and generation (a unit whose members
/// report different generations is at the lowest).
pub fn folded(units: &[ObservedUnit]) -> Vec<ObservedUnit> {
    type Key = (String, Option<String>, Option<String>, bool);
    let mut out: Vec<ObservedUnit> = units.iter().filter(|u| u.role.is_none()).cloned().collect();
    let mut by: BTreeMap<Key, Vec<&ObservedUnit>> = BTreeMap::new();
    for u in units.iter().filter(|u| u.role.is_some()) {
        by.entry((u.unit.clone(), u.revision.clone(), u.pool.clone(), u.drained)).or_default().push(u);
    }
    for rows in by.into_values() {
        let roles = |rows: &[&ObservedUnit]| rows.iter().filter_map(|u| u.role.clone()).collect::<BTreeSet<String>>();
        let mut at: BTreeMap<Option<u64>, Vec<&ObservedUnit>> = BTreeMap::new();
        for u in &rows {
            at.entry(u.generation).or_default().push(u);
        }
        let every = roles(&rows);
        let groups: Vec<Vec<&ObservedUnit>> = if at.values().all(|g| roles(g) == every) {
            at.into_values().collect()
        } else {
            vec![rows]
        };
        for g in groups {
            let Some(first) = g.first() else { continue };
            let known = g.iter().any(|u| u.ready.is_some());
            let n = count(g.iter().copied(), |_| true, |u| replicas(u).max(u.ready.unwrap_or(0)));
            out.push(ObservedUnit {
                role: None,
                replicas: Some(n),
                // One member whose readiness is not said is not ready, where
                // another's is.
                ready: known.then(|| count(g.iter().copied(), |_| true, |u| u.ready.unwrap_or(0))),
                generation: g.iter().map(|u| u.generation).min().flatten(),
                restarts: g.iter().map(|u| u.restarts).collect::<Option<Vec<_>>>().and_then(|r| r.into_iter().max()),
                started_at: g.iter().filter_map(|u| u.started_at).min(),
                rotations: g.iter().filter_map(|u| u.rotations).max(),
                ..(*first).clone()
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(role: Option<&str>, replicas: i64, ready: Option<i64>, generation: u64) -> ObservedUnit {
        ObservedUnit {
            unit: "u".into(),
            revision: Some("r".into()),
            role: role.map(str::to_string),
            replicas: Some(replicas),
            ready,
            generation: Some(generation),
            ..ObservedUnit::default()
        }
    }

    fn counts(units: &[ObservedUnit]) -> Vec<(Option<i64>, Option<i64>, Option<u64>)> {
        folded(units).into_iter().map(|u| (u.replicas, u.ready, u.generation)).collect()
    }

    /// Mutation, measured: summing across roles fails every assertion but
    /// the last.
    #[test]
    fn a_leader_and_its_worker_are_one_unit() {
        assert_eq!(counts(&[row(Some("leader"), 1, Some(1), 3), row(Some("worker"), 1, Some(1), 3)]), [(Some(1), Some(1), Some(3))]);
        // A worker that is not ready: the unit is not.
        assert_eq!(counts(&[row(Some("leader"), 2, Some(2), 3), row(Some("worker"), 2, Some(1), 3)]), [(Some(2), Some(1), Some(3))]);
        assert_eq!(counts(&[row(Some("leader"), 1, Some(1), 3), row(Some("worker"), 1, None, 3)]), [(Some(1), Some(0), Some(3))]);
        // Members at two generations: one unit, at the lower.
        assert_eq!(counts(&[row(Some("leader"), 1, Some(1), 4), row(Some("worker"), 1, Some(1), 3)]), [(Some(1), Some(1), Some(3))]);
        // Two units of one role alone, and rows with no role, add up.
        assert_eq!(counts(&[row(None, 1, Some(1), 3), row(None, 2, Some(2), 3)]).len(), 2);
    }

    #[test]
    fn half_a_unit_kept_is_no_unit() {
        let rows = [row(Some("leader"), 1, Some(1), 4), row(Some("worker"), 1, Some(1), 3)];
        assert_eq!(count(&rows, |u| u.generation >= Some(4), |u| u.ready.unwrap_or(0)), 0);
        assert_eq!(count(&rows, |_| true, |u| u.ready.unwrap_or(0)), 1);
    }
}
