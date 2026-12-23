//! **One writer per field, at run time** (docs/102 §8.7 rules 1 and 2):
//! the `writers:` rows of `spec/serving-change.yaml`, read as compiled into
//! `pact` (through [`pact_loader::serving::lock::serving_change`], the one
//! reader of that file), and the refusal the count lane gives when a
//! target's own controller is left writing a count beside it.
//!
//! A row is `{path, how?, writer}`; the first row that matches wins. A row
//! with `how:` matches only a field whose `decided:` entry was chosen that
//! way; its `path` is written under `decided.` (`decided.*`), and what
//! follows `decided.` is matched against the field's own path. Paths are
//! dotted, `*` stands for one segment and `**` for any number, and a pattern
//! names every field below what it names ([`pact_render::harness::matches`],
//! the one matcher `spec/serving-fit.yaml` `carriers:` is read with).

use pact_doc::Node;
use pact_loader::serving::resolved::CoWriterState;
use pact_render::TargetRecord;
use pact_render::harness::matches;

use super::Lane;
use crate::Refusal;
use crate::observed::Observed;

/// The rule a second writer seen at run time is refused under (docs/102
/// §15 test 29). The static half is `serving/two-writers-for-one-field`.
pub const TWO_WRITERS_AT_RUN_TIME: &str = "serving/two-writers-at-run-time";

/// One `writers:` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriterRow {
    pub path: String,
    pub how: Option<String>,
    /// `count-lane`, `tuner-lane`, `revision`, `engine-agent`, …
    pub writer: String,
}

/// The `writers:` rows, in the order the table writes them.
pub fn rows() -> Vec<WriterRow> {
    let Some(table) = pact_loader::serving::lock::serving_change() else {
        return Vec::new();
    };
    table
        .get("writers")
        .and_then(Node::as_list)
        .into_iter()
        .flatten()
        .filter_map(|row| {
            Some(WriterRow {
                path: text(row, "path")?,
                how: text(row, "how"),
                writer: text(row, "writer")?,
            })
        })
        .collect()
}

fn text(node: &Node, key: &str) -> Option<String> {
    pact_loader::serving::text_of(node.get(key)?).map(|t| t.trim().to_string())
}

/// The writer the table names for the field at `path` (`how` is the
/// `decided:` entry's `how`, if the field has one).
pub fn writer_word(path: &str, how: Option<&str>) -> Option<String> {
    rows()
        .into_iter()
        .find(|row| row_matches(row, path, how))
        .map(|row| row.writer)
}

fn row_matches(row: &WriterRow, path: &str, how: Option<&str>) -> bool {
    match &row.how {
        Some(wanted) => {
            how.is_some_and(|h| h.trim() == wanted)
                && row
                    .path
                    .strip_prefix("decided.")
                    .is_some_and(|rest| matches(rest, path))
        }
        None => matches(&row.path, path),
    }
}

/// The lane a writer word names, when it names one.
pub fn lane_of(word: &str) -> Option<Lane> {
    match word.trim() {
        "count-lane" => Some(Lane::Count),
        "tuner-lane" => Some(Lane::Tuner),
        _ => None,
    }
}

/// The path of a pool's running count in the fields table.
pub fn count_path(pool: &str) -> String {
    format!("replicas.pools.{pool}.count")
}

/// Every target controller the observed state shows `enabled` that touches
/// `pool`'s count, as `(co-writer, the record that says it touches it)`.
/// A co-writer no record describes is taken to touch every field: nothing
/// says it leaves the count alone.
pub fn co_writers_on(pool: &str, observed: &Observed, records: &[TargetRecord]) -> Vec<(String, Option<String>)> {
    let path = count_path(pool);
    let mut found: Vec<(String, Option<String>)> = Vec::new();
    for (name, state) in &observed.slice.co_writers {
        if *state != CoWriterState::Enabled {
            continue;
        }
        let described: Vec<&TargetRecord> = records.iter().filter(|r| r.co_writer(name).is_some()).collect();
        if described.is_empty() {
            found.push((name.clone(), None));
            continue;
        }
        for record in described {
            let touches = record.co_writer(name).map(|c| c.touches.clone()).unwrap_or_default();
            if touches.iter().any(|t| matches(t, &path)) {
                found.push((name.clone(), Some(record.file.clone())));
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

/// The refusal for one pool whose count a target controller also writes.
pub fn refusal(pool: &str, co_writer: &str, record: Option<&str>) -> Refusal {
    let said = match record {
        Some(file) => format!("{file} says it touches `{}`", count_path(pool)),
        None => "no render-target record says what it touches, so nothing says it leaves the count alone".to_string(),
    };
    Refusal::new(
        TWO_WRITERS_AT_RUN_TIME,
        format!(
            "the count of pool '{pool}' has two writers: the controller's count lane, and the target's own controller '{co_writer}', which the observed state shows enabled ({said})"
        ),
        "one writer of every count: the count lane".to_string(),
        format!("'{co_writer}' enabled"),
        format!(
            "Turn '{co_writer}' off (the renderer leaves it out, or sets its record's slot), and observe again; the count lane writes nothing while it is on."
        ),
    )
    .on(count_path(pool))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: reading the table's rows in reverse makes the
    /// count path the revision's and this fails; dropping the `how:` test of
    /// a row makes every field the tuner lane's and the last line fails.
    #[test]
    fn the_writer_of_a_field_is_read_off_the_change_table() {
        assert!(!rows().is_empty(), "the table has writers: rows");
        assert_eq!(
            writer_word("replicas.pools.writers.count", None).as_deref(),
            Some("count-lane")
        );
        assert_eq!(
            writer_word("replicas.pools.writers.at-most", None).as_deref(),
            Some("revision")
        );
        assert_eq!(
            writer_word("pools.writers.settings.spec.drafts-per-round", Some("tuned")).as_deref(),
            Some("tuner-lane")
        );
        assert_eq!(
            writer_word("pools.writers.adapters.loaded.a", None).as_deref(),
            Some("engine-agent")
        );
        assert_eq!(
            writer_word("pools.writers.settings.spec.drafts-per-round", Some("pinned")).as_deref(),
            Some("revision")
        );
        assert_eq!(
            writer_word("pools.writers.settings.spec.drafts-per-round", None).as_deref(),
            Some("revision")
        );
    }

    #[test]
    fn a_lane_is_named_by_its_word() {
        for lane in [Lane::Count, Lane::Tuner] {
            assert_eq!(lane_of(lane.word()), Some(lane));
        }
        assert_eq!(lane_of("revision"), None);
    }
}
