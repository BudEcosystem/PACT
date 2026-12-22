//! Who merges a proposal at each level (S4): `spec/serving-ir.yaml`
//! `proposal-targets:`, docs/102 §7.5's last table, read as data.
//!
//! The row whose `levels` hold the proposal's level and whose `into` holds
//! what its patch is written into decides; where none does, the first row
//! whose `into` holds it (what a patch is written into says who owns what
//! it changes), and only an exact row may let it land without a person.
//! Nothing here names a level's owner in code: the words are the table's.

use super::MergedBy;
use crate::ir::{Level, ProposalTargetRow, proposal_targets};
use crate::rewrite::Into;

/// The row that decides a proposal at `level` written into `into`, and
/// whether it was an exact match.
pub(super) fn row(level: Level, into: Into) -> Option<(ProposalTargetRow, bool)> {
    let rows = proposal_targets();
    rows.iter()
        .find(|r| r.levels.contains(&level) && r.into.contains(&into))
        .map(|r| (r.clone(), true))
        .or_else(|| rows.iter().find(|r| r.into.contains(&into)).map(|r| (r.clone(), false)))
}

/// The person a row's `merged-by` word names (paths and workspace filled in
/// by the caller); a word the table does not know is a field's owner, never
/// nobody.
pub(super) fn person(word: &str) -> MergedBy {
    match word.trim() {
        "agent-owner" => MergedBy::AgentOwner { workspace: String::new() },
        "platform-team" => MergedBy::PlatformTeam,
        _ => MergedBy::FieldOwner { paths: Vec::new() },
    }
}

pub(super) fn target_of(level: Level, into: Into) -> MergedBy {
    row(level, into).map_or(MergedBy::FieldOwner { paths: Vec::new() }, |(r, _)| person(&r.merged_by))
}

/// Whether a proposal at `level` into `into` may ever land without a person:
/// an exact row saying `auto-accept: tuned-and-free`.
pub(super) fn may_auto_accept(level: Level, into: Into) -> bool {
    row(level, into).is_some_and(|(r, exact)| exact && r.auto_accept.trim() == "tuned-and-free")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: matching a row by level alone (so an L2 record
    /// patch reads the L2 row and may auto-accept) fails this test.
    #[test]
    fn each_level_and_target_reads_its_row() {
        assert_eq!(target_of(Level::L0, Into::Binding), MergedBy::AgentOwner { workspace: String::new() });
        assert_eq!(target_of(Level::L1, Into::Workspace), MergedBy::AgentOwner { workspace: String::new() });
        assert_eq!(target_of(Level::L3, Into::Deployment), MergedBy::FieldOwner { paths: Vec::new() });
        assert_eq!(target_of(Level::L4, Into::Record), MergedBy::PlatformTeam);
        assert_eq!(target_of(Level::L6, Into::Deployment), MergedBy::PlatformTeam);
        assert!(may_auto_accept(Level::L2, Into::Deployment));
        assert!(!may_auto_accept(Level::L0, Into::Binding));
        assert!(!may_auto_accept(Level::L2, Into::Record), "no exact row: a person merges it");
        assert_eq!(target_of(Level::L2, Into::Record), MergedBy::PlatformTeam, "a record is the platform team's");
    }
}
