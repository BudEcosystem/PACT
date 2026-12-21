//! **Ids survive unrelated renames and reordering** (plan §3.2; docs/102
//! §7.2 "identity"): every node of the resolved deployment has a stable id
//! made of kinds and authored keys — never a list position, a value, a file,
//! a line, a package name or version — and a content signature over
//! everything but its id and provenance. So:
//!
//! - renaming another work, pool or hand-off leaves every other id as it was;
//! - renaming a pool changes exactly its own ids and those of the edges that
//!   name it;
//! - reordering the records a deployment reads (a cluster's classes, an
//!   engine's sections) leaves `pact compile`'s output byte-identical;
//!   so does reordering the deployment's own maps, flow keys and keyed
//!   lists: a printed place is the catalogue-relative file (line and column
//!   are in diagnostics only), and the revision's `spec` digest is taken
//!   with every keyed list in the order of its keys;
//! - moving a line between a package and the deployment leaves every id and
//!   signature as it was; only the line's provenance (and the pin) moves.
//!
//! Fixture: `tests/trees/serving-resolved` (`chat-cpu`, `chat-ports`, which
//! uses the package `pd@1`).
//!
//! Mutations, measured (each in a copy of the tree, restored after):
//! - an assignment id formed from the pool's position among the pools
//!   (`resolved/assign.rs`):
//!   `renaming_a_pool_changes_its_own_ids_and_its_edges_only` and
//!   `reordering_keyed_lists_and_maps_moves_no_byte` fail;
//! - a sig taken over the provenance too (`resolved/ids.rs` `strip` keeping
//!   `provenance`): `moving_a_line_into_a_package_moves_no_id_and_no_sig`
//!   and `reordering_keyed_lists_and_maps_moves_no_byte` fail;
//! - the builder not sorting a list by id (`choosers.sort_by` taken out of
//!   `resolved/build.rs`):
//!   `reordering_keyed_lists_and_maps_moves_no_byte` fails;
//! - `resolve::keyed_lists_in_order` leaving a keyed list as written (the
//!   revision digest following the written order):
//!   `reordering_keyed_lists_and_maps_moves_no_byte` fails;
//! - `resolved::json::provenance` printing `file:line:col`:
//!   `reordering_keyed_lists_and_maps_moves_no_byte` fails;
//! - `assign::candidates` keeping the cluster's order for the classes that
//!   answer a line by `needs:` alone: `reordering_the_records_changes_no_byte`
//!   fails.

mod serving_support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::Value;
use serving_support::*;

/// Every `(id, sig)` of the output, at any depth.
fn ids(v: &Value) -> BTreeMap<String, Option<String>> {
    fn walk(v: &Value, out: &mut BTreeMap<String, Option<String>>) {
        match v {
            Value::Object(m) => {
                if let Some(Value::String(id)) = m.get("id") {
                    out.insert(id.clone(), m.get("sig").and_then(Value::as_str).map(str::to_string));
                }
                m.values().for_each(|x| walk(x, out));
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = BTreeMap::new();
    walk(v, &mut out);
    out
}


fn compiled(path: impl AsRef<Path>) -> (String, Value) {
    let r = compile(path);
    assert!(r.ok(), "{}", r.stderr);
    let v = r.json();
    (r.stdout, v)
}

/// A copy of the fixture with each `(file, from, to)` applied to every
/// occurrence.
fn rewritten(changes: &[(&str, &str, &str)]) -> String {
    let dst = fresh("resolved-ids");
    copy_tree(&tree("serving-resolved"), &dst);
    for (file, from, to) in changes {
        let p = dst.join(file);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains(from), "fixture drifted: {from:?} is not in {file}");
        std::fs::write(&p, text.replace(from, to)).unwrap();
    }
    dst.to_string_lossy().into_owned()
}

const CPU: &str = "deployments/chat-cpu/deployment.yaml";

#[test]
fn renaming_another_work_leaves_every_other_id() {
    let (_, before) = compiled(tree("serving-resolved").join("deployments/chat-cpu"));
    let renamed = rewritten(&[
        (CPU, "  vote: {", "  ballot: {"),
        (CPU, "[vote]", "[ballot]"),
        (CPU, "to: vote}", "to: ballot}"),
        (CPU, "answers-from: vote\n", "answers-from: ballot\n"),
    ]);
    let (_, after) = compiled(format!("{renamed}/deployments/chat-cpu"));
    let expected: BTreeSet<String> = ids(&before)
        .into_keys()
        .map(|id| id.replace("work/vote", "work/ballot").replace("->vote", "->ballot"))
        .collect();
    let got: BTreeSet<String> = ids(&after).into_keys().collect();
    assert_eq!(got, expected, "only the work's own ids and its route step's moved");
    let (b, a) = (ids(&before), ids(&after));
    assert_eq!(
        b["chat-cpu#pool/on-processors"], a["chat-cpu#pool/on-processors"],
        "a pool that does not run it is not even re-signed"
    );
}

#[test]
fn renaming_a_pool_changes_its_own_ids_and_its_edges_only() {
    let (_, before) = compiled(tree("serving-resolved").join("deployments/chat-cpu"));
    let renamed = rewritten(&[(CPU, "voters", "counters")]);
    let (_, after) = compiled(format!("{renamed}/deployments/chat-cpu"));
    let b: BTreeSet<String> = ids(&before).into_keys().collect();
    let a: BTreeSet<String> = ids(&after).into_keys().collect();
    let gone: Vec<&String> = b.difference(&a).collect();
    let new: Vec<&String> = a.difference(&b).collect();
    assert!(!gone.is_empty());
    assert!(gone.iter().all(|id| id.contains("voters")), "{gone:?}");
    assert!(new.iter().all(|id| id.contains("counters")), "{new:?}");
    let expected: BTreeSet<String> = gone.iter().map(|id| id.replace("voters", "counters")).collect();
    assert_eq!(new.into_iter().cloned().collect::<BTreeSet<_>>(), expected);
    for kind in ["pool/", "/unit", "/engine", "/assign/", "edge/cut/"] {
        assert!(gone.iter().any(|id| id.contains(kind)), "{kind} moved with the pool: {gone:?}");
    }
    assert!(
        b.iter().filter(|id| !id.contains("voters")).all(|id| a.contains(id)),
        "every id that does not name the pool is where it was"
    );
}

#[test]
fn renaming_a_hand_off_leaves_every_other_id() {
    let (_, before) = compiled(tree("serving-resolved").join("deployments/chat-cpu"));
    let renamed = rewritten(&[(CPU, "  drafts: {", "  handed: {")]);
    let (_, after) = compiled(format!("{renamed}/deployments/chat-cpu"));
    let (b, a) = (ids(&before), ids(&after));
    let expected: BTreeSet<String> =
        b.keys().map(|id| id.replace("hand-off/drafts", "hand-off/handed")).collect();
    assert_eq!(a.keys().cloned().collect::<BTreeSet<_>>(), expected);
    let edge = "chat-cpu#edge/cut/pool.on-processors->pool.voters";
    assert!(b.contains_key(edge) && a.contains_key(edge), "the edge keeps its id");
    assert_ne!(b[edge], a[edge], "and is re-signed: what completes it is named differently");
}

#[test]
fn reordering_the_records_changes_no_byte() {
    // Both pools ask for a device by what it has, not by name: two classes
    // answer, and which comes first is never the order the cluster lists them.
    let base = rewritten(&[(
        "deployments/chat-ports/deployment.yaml",
        "{devices: [{class: gpu-a}]}",
        "{devices: [{needs: {kind: gpu, memory: \">= 40 GB\"}}]}",
    )]);
    assert_clean(&check(&base));
    let (before, _) = compiled(Path::new(&base).join("deployments/chat-ports"));
    let dst = std::path::PathBuf::from(&base);
    // The cluster's classes and levels, written the other way round.
    let cluster = dst.join("clusters/site-r/cluster.yaml");
    let text = std::fs::read_to_string(&cluster).unwrap();
    let (head, rest) = text.split_once("devices:\n").unwrap();
    let (classes, tail) = rest.split_once("sharing:").unwrap();
    let mut blocks: Vec<String> = Vec::new();
    for line in classes.lines() {
        if line.starts_with("  ") && !line.starts_with("    ") {
            blocks.push(String::new());
        }
        let last = blocks.last_mut().unwrap();
        last.push_str(line);
        last.push('\n');
    }
    blocks.reverse();
    let tail = tail.replace("  node: {contains: []}\n  rack: {contains: [node]}\n", "  rack: {contains: [node]}\n  node: {contains: []}\n");
    std::fs::write(&cluster, format!("{head}devices:\n{}sharing:{tail}", blocks.concat())).unwrap();
    // The engine's sections, the hand-off protocols before the work kinds.
    let engine = dst.join("engines/token-engine.yaml");
    let text = std::fs::read_to_string(&engine).unwrap();
    let start = text.find("hand-off-protocol:\n").unwrap();
    let end = text.find("metrics:\n").unwrap();
    let moved = &text[start..end];
    let at = text.find("work-kinds:\n").unwrap();
    let reordered = format!("{}{moved}{}{}", &text[..at], &text[at..start], &text[end..]);
    std::fs::write(&engine, reordered).unwrap();
    assert_clean(&check(&dst));
    let (after, _) = compiled(dst.join("deployments/chat-ports"));
    assert_eq!(after, before, "the same bytes");
    assert!(before.contains("chat-ports#pool/readers/assign/gpu-a"), "the first class by name");
}

#[test]
fn reordering_keyed_lists_and_maps_moves_no_byte() {
    let scorers = "  answers-from: vote\n  chooses-by:\n    - {scorer: load, weight: 1}\n    - {scorer: queue, weight: 2}\n";
    let base = rewritten(&[(CPU, "  answers-from: vote\n", scorers)]);
    assert_clean(&check(&base));
    let (printed, before) = compiled(format!("{base}/deployments/chat-cpu"));
    let dst = Path::new(&base).join(CPU);
    let text = std::fs::read_to_string(&dst).unwrap();
    let swap = |text: &str, a: &str, b: &str| {
        assert!(text.contains(a) && text.contains(b), "{a:?} / {b:?}");
        text.replace(a, "\u{1}").replace(b, a).replace('\u{1}', b)
    };
    let pools_start = text.find("  on-processors:\n").unwrap();
    let voters_start = text.find("  voters:\n").unwrap();
    let pools_end = text.find("hand-offs:\n").unwrap();
    let swapped_pools = format!(
        "{}{}{}{}",
        &text[..pools_start],
        &text[voters_start..pools_end],
        &text[pools_start..voters_start],
        &text[pools_end..]
    );
    let mut t = swap(
        &swapped_pools,
        "  read-input: {kind: read-input, counted-in: tokens, hands-on-every: request}\n",
        "  vote: {kind: combine, counted-in: items, hands-on-every: request}\n",
    );
    t = t
        .replace("{at-least: 2, at-most: 4, follows: queue-depth}", "{follows: queue-depth, at-most: 4, at-least: 2}")
        .replace("{devices-per-pod: 1, parallel: {tp: 1}}", "{parallel: {tp: 1}, devices-per-pod: 1}");
    std::fs::write(&dst, &t).unwrap();
    assert_clean(&check(&base));
    let (maps_printed, maps) = compiled(format!("{base}/deployments/chat-cpu"));
    assert_eq!(ids(&maps), ids(&before), "every id and every signature");
    assert_eq!(maps["revision"], before["revision"], "the same deployment, the same revision");
    assert_eq!(maps_printed, printed, "maps reordered: not one byte moves");
    // The keyed list too: its items are found by their keys, never by place.
    let t = swap(&t, "    - {scorer: load, weight: 1}\n", "    - {scorer: queue, weight: 2}\n");
    std::fs::write(&dst, t).unwrap();
    assert_clean(&check(&base));
    let (after_printed, after) = compiled(format!("{base}/deployments/chat-cpu"));
    assert_eq!(ids(&after), ids(&before), "every id and every signature");
    assert_eq!(after["revision"], before["revision"], "the same deployment, the same revision");
    assert_eq!(after_printed, printed, "a keyed list reordered: not one byte moves");
    let choosers: Vec<&str> = after["route"]["choosers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(choosers, ["chat-cpu#route/chooser/load", "chat-cpu#route/chooser/queue"]);
}

#[test]
fn moving_a_line_into_a_package_moves_no_id_and_no_sig() {
    let (_, before) = compiled(tree("serving-resolved").join("deployments/chat-ports"));
    let moved = edited_all(
        "serving-resolved",
        &[
            ("deployments/chat-ports/deployment.yaml", "    unit: {devices-per-pod: 1, parallel: {tp: 1}}\n", ""),
            (
                "packages/pd/1/package.yaml",
                "      runs: [write-output]\n",
                "      runs: [write-output]\n      unit: {devices-per-pod: 1, parallel: {tp: 1}}\n",
            ),
        ],
    );
    let moved = repinned(&moved);
    assert_clean(&check(&moved));
    let (_, after) = compiled(format!("{moved}/deployments/chat-ports"));
    assert_eq!(ids(&after), ids(&before), "every id and every signature");
    let origin = |v: &Value| -> String {
        v["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["path"] == "pools.writers.unit.devices-per-pod")
            .unwrap()["origin"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(origin(&before), "deployment");
    assert_eq!(origin(&after), "pd@1", "only where the line was written moved");
}
