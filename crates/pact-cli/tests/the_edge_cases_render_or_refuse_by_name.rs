//! **The edge cases render or refuse by name** (plan §9, the edge-case
//! matrix; docs/102 §9, §14 phase 2).
//!
//! The hole. The shapes a target spells least well — a unit of two kinds of
//! member, a pool on two kinds of device, two engines in one deployment, an
//! operator pool, the image and speech families, a box with processors only
//! — are the ones a renderer most easily renders half of: one member, one
//! class, one pool written and the other dropped, with exit 0.
//!
//! What is held, through `pact render`, on the worked catalogue with the
//! edge-case overlay (`tests/trees/serving-render-edges`): the matrix below,
//! one row per (deployment, target set). A row that renders exits 0 with no
//! refusal, in the mode named when one is, and every pool of the deployment
//! and every name the row lists (each member, each device class) is in the
//! objects; no piece the site does not run carries anything. A row that is
//! refused exits 1 with a refusal under the rule named whose fact names
//! every word the row lists. Beyond the matrix, every pair of the sweep
//! either renders cleanly or is refused with at least one refusal — nothing
//! exits 0 with a refusal, or 1 without one.
//!
//! The matrix as encoded departs from plan §9 where a slice found better
//! evidence or the worked records decide it (S9's done note lists each):
//! the image family is refused everywhere (no launch writes a part's number
//! format); Slurm refuses a unit of members on the worked record (its
//! heterogeneous-job slots are not in it, since no worked deployment writes
//! them); two engines are native on no Dynamo graph and staged only once
//! the third engine is spelled; an operator pool is staged on AIBrix and
//! refused by Dynamo and the inference gateway, naming the kind.
//!
//! Mutations, measured (on a copy of the tree): a renderer that drops all
//! but the first member of a unit (`targets/aibrix.rs`, fn `roles`, the
//! members cut to the first) fails
//! `every_row_of_the_matrix_renders_or_refuses_as_it_says` at
//! members-unit (no `feed-forward` in the objects); one that renders only a
//! pool's first assignment group (`targets/lws.rs`, the groups cut to the
//! first) fails it at mixed-pool (no `gpu-48g`).

mod render_support;
mod serving_support;

use std::path::{Path, PathBuf};

use render_support::*;

/// Which catalogue a row renders on.
#[derive(Clone, Copy, Debug)]
enum On {
    /// `examples/serving` with the overlay.
    Edges,
    /// The same, with `token-engine-c` spelled in every record exactly as
    /// `token-engine-a` is (no target is named to do it).
    Spelled,
}

#[derive(Clone, Copy, Debug)]
enum Expect {
    /// Exit 0, no refusal, in this mode when one is given; every name in the
    /// objects.
    Renders(Option<&'static str>, &'static [&'static str]),
    /// Exit 1 and a refusal under the rule whose fact holds every word.
    Refused(&'static str, &'static [&'static str]),
}

use Expect::{Refused, Renders};

const CANNOT: &str = "serving/a-target-that-cannot-carry-it";
const UNRENDERABLE: &str = "serving/an-unrenderable-required-field";

const MEMBERS: &[&str] = &["attend", "feed-forward"];
const MEMBERS_REFUSED: &[&str] = &["'split'", "'attend'", "'feed-forward'"];
const CLASSES: &[&str] = &["gpu-80g", "gpu-48g"];

/// The matrix: (case, catalogue, deployment, targets, outcome). A gateway
/// target is rendered beside a workload target, as it is meant to be.
const MATRIX: &[(&str, On, &str, &[&str], Expect)] = &[
    // A heterogeneous unit: one unit of two kinds of member.
    ("members", On::Edges, "members-unit", &["dynamo"], Refused(CANNOT, MEMBERS_REFUSED)),
    ("members", On::Edges, "members-unit", &["aibrix"], Refused(CANNOT, &["'member-engine'", "by their engine"])),
    ("members", On::Edges, "members-unit", &["lws"], Refused(CANNOT, MEMBERS_REFUSED)),
    ("members", On::Edges, "members-unit", &["kserve"], Refused(CANNOT, MEMBERS_REFUSED)),
    ("members", On::Edges, "members-unit", &["slurm"], Refused(CANNOT, &["no slot 'het-"])),
    ("members", On::Edges, "members-unit", &["bare-metal"], Renders(None, MEMBERS)),
    // Mixed hardware: one pool on two device classes at once.
    ("mixed", On::Edges, "mixed-pool", &["dynamo"], Renders(Some("native"), CLASSES)),
    ("mixed", On::Edges, "mixed-pool", &["aibrix"], Renders(Some("native"), CLASSES)),
    ("mixed", On::Edges, "mixed-pool", &["lws"], Renders(Some("native"), CLASSES)),
    ("mixed", On::Edges, "mixed-pool", &["kserve"], Renders(Some("native"), CLASSES)),
    ("mixed", On::Edges, "mixed-pool", &["lws", "llm-d"], Renders(None, CLASSES)),
    ("mixed", On::Edges, "mixed-pool", &["slurm"], Renders(None, CLASSES)),
    ("mixed", On::Edges, "mixed-pool", &["bare-metal"], Renders(None, CLASSES)),
    // Engines differing per pool.
    ("two engines", On::Spelled, "two-engines-pd", &["dynamo"], Renders(Some("staged"), &[])),
    ("two engines", On::Spelled, "two-engines-pd", &["aibrix"], Refused(CANNOT, &["'token-engine-c'", "sglang-bootstrap-port"])),
    ("two engines", On::Spelled, "two-engines-pd", &["lws"], Renders(None, &[])),
    ("two engines", On::Spelled, "two-engines-pd", &["kserve"], Renders(None, &[])),
    ("two engines", On::Spelled, "two-engines-pd", &["lws", "llm-d"], Renders(None, &[])),
    ("two engines", On::Spelled, "two-engines-pd", &["slurm"], Renders(None, &[])),
    ("two engines", On::Spelled, "two-engines-pd", &["bare-metal"], Renders(None, &[])),
    ("an engine no target spells", On::Edges, "two-engines-pd", &["dynamo"], Refused(CANNOT, &["'token-engine-c'"])),
    // An operator pool behind a chat pool.
    ("operator", On::Edges, "vote", &["dynamo"], Refused(CANNOT, &["'combine'"])),
    ("operator", On::Edges, "vote", &["aibrix"], Renders(Some("staged"), &[])),
    ("operator", On::Edges, "vote", &["lws"], Renders(None, &[])),
    ("operator", On::Edges, "vote", &["kserve"], Renders(None, &[])),
    ("operator", On::Edges, "vote", &["lws", "llm-d"], Refused(CANNOT, &["'combine'"])),
    ("operator", On::Edges, "vote", &["slurm"], Renders(None, &[])),
    ("operator", On::Edges, "vote", &["bare-metal"], Renders(None, &[])),
    // The image family: three kinds of work on one pool, weights at eight bits.
    ("image", On::Edges, "picture", &["dynamo"], Refused(CANNOT, &["'denoise'"])),
    ("image", On::Edges, "picture", &["kserve"], Refused(CANNOT, &["'images'"])),
    ("image", On::Edges, "picture", &["aibrix"], Refused(CANNOT, &["precision.weights"])),
    ("image", On::Edges, "picture", &["lws"], Refused(UNRENDERABLE, &["precision.weights"])),
    ("image", On::Edges, "picture", &["slurm"], Refused(UNRENDERABLE, &["precision.weights"])),
    ("image", On::Edges, "picture", &["bare-metal"], Refused(UNRENDERABLE, &["precision.weights"])),
    // The speech families.
    ("speech to text", On::Edges, "listen", &["dynamo"], Refused(CANNOT, &["'transcribe'"])),
    ("speech to text", On::Edges, "listen", &["kserve"], Refused(CANNOT, &["'realtime'"])),
    ("speech to text", On::Edges, "listen", &["aibrix"], Renders(None, &[])),
    ("speech to text", On::Edges, "listen", &["lws"], Renders(None, &[])),
    ("speech to text", On::Edges, "listen", &["slurm"], Renders(None, &[])),
    ("speech to text", On::Edges, "listen", &["bare-metal"], Renders(None, &[])),
    ("text to speech", On::Edges, "speak", &["dynamo"], Refused(CANNOT, &["'synthesize'"])),
    ("text to speech", On::Edges, "speak", &["kserve"], Refused(CANNOT, &["'speech'"])),
    ("text to speech", On::Edges, "speak", &["aibrix"], Renders(None, &[])),
    ("text to speech", On::Edges, "speak", &["lws"], Renders(None, &[])),
    ("text to speech", On::Edges, "speak", &["slurm"], Renders(None, &[])),
    ("text to speech", On::Edges, "speak", &["bare-metal"], Renders(None, &[])),
    // Processors only, at the edge: three pieces of pact run there.
    ("edge", On::Edges, "edge-chat", &["dynamo"], Renders(None, &[])),
    ("edge", On::Edges, "edge-chat", &["aibrix"], Renders(None, &[])),
    ("edge", On::Edges, "edge-chat", &["lws"], Renders(None, &[])),
    ("edge", On::Edges, "edge-chat", &["kserve"], Renders(None, &[])),
    ("edge", On::Edges, "edge-chat", &["lws", "llm-d"], Renders(None, &[])),
    ("edge", On::Edges, "edge-chat", &["slurm"], Renders(None, &[])),
    ("edge", On::Edges, "edge-chat", &["bare-metal"], Renders(None, &["10.0.3.11"])),
];

/// The overlay with `token-engine-c` spelled in every record that spells
/// `token-engine-a`, by copying that line under the other name.
fn spelled() -> PathBuf {
    let root = overlay();
    for t in targets(&root) {
        let p = root.join(format!("records/render-targets/{t}.yaml"));
        let text = std::fs::read_to_string(&p).unwrap();
        let mut out = String::new();
        for line in text.lines() {
            out.push_str(line);
            out.push('\n');
            let indent = line.len() - line.trim_start().len();
            if let Some(rest) = line.trim_start().strip_prefix("token-engine-a:") {
                out.push_str(&format!("{}token-engine-c:{rest}\n", &line[..indent]));
            }
        }
        std::fs::write(&p, out).unwrap();
    }
    root
}

fn check(root: &Path, case: &str, deployment: &str, ts: &[&str], expect: Expect) -> Result<(), String> {
    let names: Vec<String> = ts.iter().map(|t| target(root, t)).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let r = render(root, deployment, &refs);
    let label = format!("[{case}] {}", r.label());
    let refusals: Vec<&render_support::Refused> = r.refusals().collect();
    match expect {
        Renders(mode, words) => {
            if !r.ok() || !refusals.is_empty() {
                return Err(format!(
                    "{label}: expected to render; refused: {:?}",
                    refusals.iter().map(|f| (&f.rule, &f.path, &f.fact)).collect::<Vec<_>>()
                ));
            }
            if let Some(m) = mode {
                let modes: Vec<&str> = r.said.iter().map(|s| s.mode.as_str()).collect();
                if modes[0] != m {
                    return Err(format!("{label}: expected mode {m}, rendered {modes:?}"));
                }
            }
            let text: String = r.said.iter().map(Said::objects_text).collect();
            let c = compile(root, deployment);
            for w in c.pools().iter().map(String::as_str).chain(words.iter().copied()) {
                if !text.contains(w) {
                    return Err(format!("{label}: '{w}' is in no object: dropped in silence"));
                }
            }
            let runs: Vec<String> = c.json["cluster"]["profile"]["runs"]
                .as_array()
                .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            for s in &r.said {
                for (p, by, _) in &s.carried {
                    if !runs.contains(by) {
                        return Err(format!("{label}: {p} is carried by {by}, which this site does not run ({runs:?})"));
                    }
                }
            }
            Ok(())
        }
        Refused(rule, words) => {
            let named = refusals.iter().any(|f| f.rule == rule && words.iter().all(|w| f.fact.contains(w)));
            if r.code != 1 || !named {
                return Err(format!(
                    "{label}: expected a refusal under {rule} naming {words:?}; exit {} with {:?}",
                    r.code,
                    refusals.iter().map(|f| (&f.rule, &f.fact)).collect::<Vec<_>>()
                ));
            }
            Ok(())
        }
    }
}

#[test]
fn every_row_of_the_matrix_renders_or_refuses_as_it_says() {
    let edges = overlay();
    let spelled = spelled();
    let wrong: Vec<String> = MATRIX
        .iter()
        .filter_map(|&(case, on, d, ts, expect)| {
            let root = match on {
                On::Edges => &edges,
                On::Spelled => &spelled,
            };
            check(root, case, d, ts, expect).err()
        })
        .collect();
    assert!(wrong.is_empty(), "{} row(s) of the matrix out of line:\n{}", wrong.len(), wrong.join("\n"));
}

/// Every deployment of the overlay checks clean, warnings denied: the matrix
/// is never held on a catalogue that is itself refused.
#[test]
fn the_overlay_checks_clean() {
    let out = serving_support::check_with(&["--deny-warnings"], overlay());
    serving_support::assert_clean(&out);
}

/// Every pair of the sweep renders cleanly or is refused with a refusal:
/// nothing exits 0 refused, nothing exits 1 unexplained, and a render that
/// exits 0 writes an object.
#[test]
fn nothing_is_dropped_without_a_refusal() {
    let root = overlay();
    let mut wrong = Vec::new();
    for r in sweep(&root) {
        let n = r.refusals().count();
        let objects: usize = r.said.iter().map(|s| s.objects.len()).sum();
        if r.ok() && n > 0 {
            wrong.push(format!("{}: exit 0 with {n} refusal(s)", r.label()));
        }
        if !r.ok() && n == 0 {
            wrong.push(format!("{}: exit {} with no refusal", r.label(), r.code));
        }
        if r.ok() && objects == 0 {
            wrong.push(format!("{}: exit 0 and no object", r.label()));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A package upgraded between revisions (pd-split@2 → @3, roles kept): the
/// revision moves, and the pools, units and objects keep their ids and names
/// on every target that renders the deployment (plan §3.2, §9).
#[test]
fn a_package_upgrade_keeps_every_id_and_name() {
    let before = overlay();
    let after = overlay_edited(&[(
        "deployments/chat-b-pd/deployment.yaml",
        "{package: pd-split, version: 2,",
        "{package: pd-split, version: 3,",
    )]);
    // Pin @3 at the digest it has, in chat-b-pd only (moe-pd still pins @2).
    let said = serving_support::check(&after).stdout;
    let now = said
        .split("now has digest '")
        .nth(1)
        .and_then(|t| t.split('\'').next())
        .unwrap_or_else(|| panic!("the check names pd-split@3's digest:\n{said}"))
        .to_string();
    let file = after.join("deployments/chat-b-pd/deployment.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    let (head, tail) = text.split_once("{package: pd-split, version: 3, digest: \"").unwrap();
    let (_, rest) = tail.split_once('"').unwrap();
    std::fs::write(&file, format!("{head}{{package: pd-split, version: 3, digest: \"{now}\"{rest}")).unwrap();
    serving_support::assert_clean(&serving_support::check_with(&["--deny-warnings"], &after));
    let (c2, c3) = (compile(&before, "chat-b-pd"), compile(&after, "chat-b-pd"));
    let ids = |c: &Compiled| -> Vec<String> {
        c.json["pools"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|p| [p["id"].as_str().unwrap().to_string(), p["unit"]["id"].as_str().unwrap().to_string()])
            .collect()
    };
    assert_eq!(ids(&c2), ids(&c3), "pool and unit ids survive the upgrade");
    assert_ne!(c2.json["route"]["sig"], c3.json["route"]["sig"], "the route changed, so its signature moves");
    assert_ne!(c2.json["revision"]["spec"], c3.json["revision"]["spec"], "a new revision");
    let mut rendered = 0;
    for t in targets(&before) {
        let (r2, r3) = (render(&before, "chat-b-pd", &[t.as_str()]), render(&after, "chat-b-pd", &[t.as_str()]));
        if !r2.ok() {
            continue;
        }
        rendered += 1;
        assert!(r3.ok(), "{}: renders at @2 and not at @3: {:?}", r3.label(), r3.refusals().collect::<Vec<_>>());
        let names = |r: &Rendered| -> Vec<String> {
            r.said.iter().flat_map(|s| s.objects.iter().map(|o| o["id"].as_str().unwrap_or_default().to_string())).collect()
        };
        assert_eq!(names(&r2), names(&r3), "{}: object ids", r3.label());
        let disturbs = |r: &Rendered| r.json["targets"][0]["ops"].as_array().unwrap().iter().map(|o| o["disturbs"].clone()).collect::<Vec<_>>();
        assert_eq!(disturbs(&r2), disturbs(&r3), "{}: the units an op disturbs", r3.label());
        assert_ne!(r2.json["revision"], r3.json["revision"], "{}: the revision label moves", r3.label());
    }
    assert!(rendered > 0, "no target renders chat-b-pd");
}
