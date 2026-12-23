//! **The pp-2 example renders on Dynamo, AIBrix, LWS and Slurm** (plan §11;
//! docs/101 §4.3's pp-2 deployment; docs/102 §9).
//!
//! The hole. `chat-pp2` is one unit across two machines — tp 4 inside each,
//! pp 2 across them, failing as one. It is the shape every target spells
//! differently (a multi-node component, a group of two pods, a job of two
//! nodes), and the easiest one to get subtly wrong: two machines written as
//! four, or four devices written as two machines, still renders.
//!
//! What is held, through `pact render` on the worked catalogue: on each of
//! the four targets the deployment either renders with no refusal — and the
//! engine is started on two machines (`--nodes 2` in the launch the engine
//! record gives its workers) with four devices each (`--devices 4` in its
//! leader's), its leader and its workers both started — or, where a slice
//! found the target cannot hold it, is refused by name. AIBrix starts every
//! pod of a role from one template, and `token-engine-a` starts its leader
//! and its workers with different arguments, so AIBrix refuses the unit
//! naming the engine and the pool (S4's evidence, `requests-to-integration.md`
//! R-S4-2; owner question S4-3 may accept a rank-parametric launch, and then
//! AIBrix moves to the rendering side of this table).
//!
//! This test waits on three changes to the shared example tree
//! (`requests-to-integration.md`): R-S5-1 (the leader's port is the
//! engine's), R-S5-2 (site B runs pact's pieces) and R-S7-2 (site B's probed
//! machines). Until they land it fails, naming what each target refused.
//!
//! Mutation, measured (on a copy of the tree with the three changes
//! applied, where the test passes): the static launch variable `nodes`
//! written as devices per pod instead of pods
//! (`crates/pact-render/src/launch.rs`, `statics`) fails
//! `chat_pp2_renders_as_one_unit_of_two_machines` (`--nodes 4`).

mod render_support;
mod serving_support;

use render_support::*;

/// The four targets, and whether each renders the unit.
const TABLE: [(&str, bool); 4] = [("dynamo", true), ("aibrix", false), ("lws", true), ("slurm", true)];

fn either(text: &str, flag: &str, value: &str) -> bool {
    text.contains(&format!("\"{flag}\", \"{value}\"")) || text.contains(&format!("\"{flag}\",\"{value}\"")) || text.contains(&format!("{flag} {value}"))
}

#[test]
fn chat_pp2_renders_as_one_unit_of_two_machines() {
    let root = overlay();
    let c = compile(&root, "chat-pp2");
    let pods = c.json["pools"][0]["unit"]["pods"].as_i64();
    assert_eq!(pods, Some(2), "chat-pp2 is one unit of two pods");
    let mut wrong = Vec::new();
    for (name, renders) in TABLE {
        let t = target(&root, name);
        let r = render(&root, "chat-pp2", &[t.as_str()]);
        let s = r.target(&t);
        if renders {
            if !r.ok() || !s.refusals.is_empty() {
                wrong.push(format!("{}: refused: {:?}", r.label(), s.refusals.iter().map(|f| (&f.rule, &f.path, &f.fact)).collect::<Vec<_>>()));
                continue;
            }
            let text = s.objects_text();
            if !either(&text, "--nodes", "2") {
                wrong.push(format!("{}: the workers are not told the unit is two machines (`--nodes 2`)", r.label()));
            }
            if !either(&text, "--devices", "4") {
                wrong.push(format!("{}: the leader is not told it has four devices (`--devices 4`)", r.label()));
            }
            if !text.contains("--headless") {
                wrong.push(format!("{}: no worker is started", r.label()));
            }
        } else {
            let named = s.refusals.iter().any(|f| {
                f.path.as_deref() == Some("pools.stages.unit.pods") && f.fact.contains("'stages'") && f.fact.contains("'token-engine-a'")
            });
            if r.ok() || !named {
                wrong.push(format!("{}: expected a refusal of pools.stages.unit.pods naming the pool and the engine; got {:?}", r.label(), s.refusals));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
