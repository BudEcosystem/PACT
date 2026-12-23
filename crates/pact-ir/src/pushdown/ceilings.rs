//! An agent's ceilings, read from its workspace (S6).
//!
//! The ceilings are the agent's `limits:` whose word is a key of
//! `spec/serving-ir.yaml` `ceilings:` (`tokens-at-most`,
//! `cost-per-request-under`, `steps-at-most`, `tool-calls-at-most`,
//! `runs-for-at-most`): the words a served form must keep a meter for (V15).
//! Every other line of `limits:` is a promise or a policy, not a ceiling
//! that counts.

use pact_doc::Node;
use pact_loader::serving::{at, text_of};

use super::Ceiling;

pub(super) fn ceilings(workspace: &Node, agent: &str) -> Vec<Ceiling> {
    let words = crate::ir::ceilings();
    let Some(limits) = workspace.get("agents").and_then(|a| a.get(agent)).and_then(|a| at(a, "limits")) else {
        return Vec::new();
    };
    let mut out: Vec<Ceiling> = limits
        .as_map()
        .into_iter()
        .flatten()
        .filter(|(word, _)| words.contains_key(word.as_str()))
        .filter_map(|(word, e)| {
            Some(Ceiling {
                word: word.clone(),
                value: text_of(&e.node)?,
            })
        })
        .collect();
    out.sort();
    out
}
