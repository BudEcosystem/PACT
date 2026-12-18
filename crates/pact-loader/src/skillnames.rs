//! **A skill another runtime can find by its name** (Agent Skills).
//!
//! A PACT skill is a folder holding `SKILL.md`, which is the Agent Skills
//! layout, so the same folder can be handed to a runtime that loads Agent
//! Skills. That runtime finds a skill by its name and refuses one whose name
//! is not 1 to 64 lowercase letters, digits and single hyphens, with no hyphen
//! at either end. PACT reads any name, so a skill called `Refund Policy` or
//! `refund_policy` loaded clean here and was refused the first time it left.
//!
//! A WARNING, not an error: the skill works in PACT exactly as written, and the
//! name is a promise only to somewhere else. The name read is the one Agent
//! Skills reads: `name:` when it is written, else the folder's.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `loader/not-an-agent-skills-name` *(warning)* | a skill's name is not one an Agent Skills runtime accepts |

use pact_diag::{Diagnostic, Diagnostics};
use pact_doc::Node;

/// The longest name Agent Skills accepts.
const LONGEST: usize = 64;

/// Whether `name` is one an Agent Skills runtime accepts.
pub fn is_an_agent_skills_name(name: &str) -> bool {
    (1..=LONGEST).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
}

/// The nearest name that is one: lowercase, every other character a hyphen,
/// runs of hyphens made one, none at either end, cut to the longest allowed.
pub fn nearest(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        let c = c.to_ascii_lowercase();
        let c = if c.is_ascii_lowercase() || c.is_ascii_digit() {
            c
        } else {
            '-'
        };
        if c == '-' && (out.is_empty() || out.ends_with('-')) {
            continue;
        }
        out.push(c);
    }
    out.truncate(LONGEST);
    out.trim_end_matches('-').to_string()
}

/// Say so for every skill whose name an Agent Skills runtime would refuse.
pub fn check(document: &Node, diags: &mut Diagnostics) {
    for (key, entry) in document
        .get("skills")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
    {
        let written = entry.node.get("name");
        let name = written.and_then(Node::as_str).unwrap_or(key).trim();
        if is_an_agent_skills_name(name) {
            continue;
        }
        let span = written.map_or_else(|| entry.key_span.clone(), |n| n.span.clone());
        let nearest = nearest(name);
        let fix = match (written.is_some(), nearest.is_empty()) {
            (_, true) => "Name it with lowercase letters, digits and hyphens, as `refund-policy`."
                .to_string(),
            (true, false) => format!("Write `name: {nearest}`."),
            (false, false) => format!(
                "Rename its folder to `skills/{nearest}/`, and write `{nearest}` wherever \
                 `{name}` is named (`uses:`)."
            ),
        };
        diags.push(Diagnostic::warning(
            "loader/not-an-agent-skills-name",
            span,
            format!(
                "'{name}' is not a name an Agent Skills runtime accepts: it takes 1 to {LONGEST} \
                 lowercase letters, digits and single hyphens, with no hyphen at either end. \
                 PACT reads it as written; a runtime that loads this skill by its name refuses it."
            ),
            fix,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_agent_skills_accepts() {
        for ok in ["refund-policy", "a", "pdf2text", &"x".repeat(64)] {
            assert!(is_an_agent_skills_name(ok), "{ok}");
        }
        for bad in [
            "",
            "Refund Policy",
            "refund_policy",
            "-refund",
            "refund-",
            "refund--policy",
            &"x".repeat(65),
        ] {
            assert!(!is_an_agent_skills_name(bad), "{bad}");
        }
    }

    #[test]
    fn the_nearest_name_is_one() {
        assert_eq!(nearest("Refund Policy"), "refund-policy");
        assert_eq!(nearest("  refund__policy!! "), "refund-policy");
        assert_eq!(nearest("---"), "");
        assert!(is_an_agent_skills_name(&nearest(&"Ab ".repeat(40))));
    }
}
