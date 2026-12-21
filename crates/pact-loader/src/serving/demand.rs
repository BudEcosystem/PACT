//! **demand** — the fields `pact demand` reads and writes (docs/101 §5.1,
//! §4.11d), and the comparison of a kept cache with the p95 gap between a
//! session's turns.
//!
//! | Rule | Severity | Fires when |
//! |---|---|---|
//! | `serving/a-cache-that-forgets-before-the-next-turn` | warning | the route sticks a session to one member (`route.sticks-by`), a keep is found by the session's own prefix (`found-by: session-prefix`), and its `forgets.after` is shorter than `expects.turns.gap`, the p95 gap: most sessions' next turn finds the cache gone and is served cold |
//! | `serving/a-rate-that-does-not-read` | error | a tier's `reads-at` or `writes-at` is not a rate of bytes — an amount, as `holds:` is written, per second: `25 GB/s` |
//! | `loader/a-memory-figure-that-does-not-read` | error | an engine's (or an engine plugin's) kept-state token writes a `per-token` that is not an amount of memory — `160 KiB` |
//! | `serving/a-quantity-that-does-not-read` | error | a figure of `expects.requests[].reuse.shared-prefix-tokens` is not a count of tokens; a round's `counted-in` is not one of the quantities of `spec/schema.yaml`, or not one the round's work is `sized-by` in its engine's record |
//! | `serving/a-distribution-out-of-order` | error | the figures of `reuse.shared-prefix-tokens` are not at-least ≤ typical ≤ p95 ≤ at-most |
//!
//! The quantities are read from the schema ([`super::quantities`]); what a
//! work is sized by is read from its engine's record through
//! [`capability::lookup`](super::capability::lookup), and a refusal resting on
//! a baseline record is reported, not enforced ([`super::decide_on`]). No
//! engine is named here.
//!
//! Owner: slice S1 (phases 3-4).

use pact_diag::{Diagnostic, Diagnostics};
use pact_doc::Node;
use pact_schema::Ty;
use pact_schema::coerce::{Coerced, check as coerce};

use super::capability::{self, Lookup};
use super::{Catalogue, Merged, at, decide_on, quantities, span_of, text_of, words};

/// The rule a cache that forgets before the next turn is reported under.
pub const FORGETS: &str = "serving/a-cache-that-forgets-before-the-next-turn";
/// The rule a rate of bytes that does not read is refused under.
pub const RATE: &str = "serving/a-rate-that-does-not-read";
const MEMORY_FIGURE: &str = "loader/a-memory-figure-that-does-not-read";
const QUANTITY: &str = "serving/a-quantity-that-does-not-read";
const ORDER: &str = "serving/a-distribution-out-of-order";

/// The figures of a distribution, in the order they must hold.
const FIGURES: [&str; 4] = ["at-least", "typical", "p95", "at-most"];

/// Every rule of this file, over every merged deployment of the catalogue,
/// and the kept-state tokens of its engine records.
pub fn check(cat: &Catalogue, merged: &[Merged], diags: &mut Diagnostics) {
    per_token(cat, diags);
    for deployment in merged {
        let node = &deployment.node;
        forgets_before_the_next_turn(&deployment.name, node, diags);
        rates(node, diags);
        reuse(node, diags);
        rounds(cat, node, diags);
    }
}

/// Whether a kept cache that forgets an entry `forgets_after_s` seconds after
/// it was last used still holds it when the next turn of a session arrives,
/// `gap_p95_s` seconds after the last (docs/101 §5.1): compared with the p95
/// gap, never the mean, so ninety-five sessions in a hundred find their cache.
pub fn cache_holds(forgets_after_s: f64, gap_p95_s: f64) -> bool {
    forgets_after_s >= gap_p95_s
}

/// A length of time as the specification reads it, in seconds.
pub fn seconds(text: &str) -> Option<f64> {
    match coerce(&Node::str(text.trim(), pact_diag::Span::whole_file("a length of time")), &Ty::Duration) {
        Some(Coerced::Duration(ms)) => Some(ms as f64 / 1000.0),
        _ => None,
    }
}

/// A rate of bytes, in bytes per second: an amount as `holds:` is written,
/// then `/s` — `25 GB/s`, `12GiB/s`. `None` when it does not read.
pub fn byte_rate(text: &str) -> Option<f64> {
    let amount = text.trim().strip_suffix("/s")?;
    crate::hardware::bytes(amount).map(|b| b as f64)
}

/// What one token of kept state takes, in bytes — `160 KiB`.
pub fn per_token_bytes(text: &str) -> Option<u64> {
    crate::hardware::bytes(text)
}

/// `serving/a-cache-that-forgets-before-the-next-turn`.
fn forgets_before_the_next_turn(name: &str, node: &Node, diags: &mut Diagnostics) {
    let Some(sticks) = at(node, "route.sticks-by").and_then(text_of) else {
        return;
    };
    let Some(gap_text) = at(node, "expects.turns.gap").and_then(text_of) else {
        return;
    };
    let Some(gap) = seconds(&gap_text) else {
        return; // not a length of time: the schema's refusal
    };
    for (k, entry) in node.get("keeps").and_then(Node::as_map).into_iter().flatten() {
        let keep = &entry.node;
        if keep.get("found-by").and_then(text_of).as_deref() != Some("session-prefix") {
            continue;
        }
        let Some(after_text) = at(keep, "forgets.after").and_then(text_of) else {
            continue;
        };
        let Some(after) = seconds(&after_text) else {
            continue;
        };
        if cache_holds(after, gap) {
            continue;
        }
        let path = format!("keeps.{k}.forgets.after");
        diags.push(Diagnostic::warning(
            FORGETS,
            span_of(node, &path).unwrap_or_else(|| node.span.clone()),
            format!(
                "The deployment '{name}' keeps each session on one member (`sticks-by: {sticks}`) \
                 and finds its cache '{k}' by the session's own prefix, and forgets an entry \
                 after {after_text} — while the p95 gap between a session's turns is \
                 {gap_text} (`expects.turns.gap`). More than one session in twenty comes back \
                 to find its cache gone, and is served cold."
            ),
            format!(
                "Make `forgets.after` at least {gap_text}, or have it derived from the gap: \
                 `decided: {{{path}: {{how: derived, law: at-least-quantile, quantile: p95, \
                 inputs: [expects.turns.gap]}}}}`."
            ),
        ));
    }
}

/// `serving/a-rate-that-does-not-read` on every tier's `reads-at` and `writes-at`.
fn rates(node: &Node, diags: &mut Diagnostics) {
    for (k, entry) in node.get("keeps").and_then(Node::as_map).into_iter().flatten() {
        for (t, tier) in entry.node.get("tiers").and_then(Node::as_map).into_iter().flatten() {
            for field in ["reads-at", "writes-at"] {
                let Some(written) = tier.node.get(field).and_then(text_of) else {
                    continue;
                };
                if byte_rate(&written).is_some() {
                    continue;
                }
                let path = format!("keeps.{k}.tiers.{t}.{field}");
                diags.push(Diagnostic::error(
                    RATE,
                    span_of(node, &path).unwrap_or_else(|| tier.node.span.clone()),
                    format!(
                        "`{field}: {written}` does not read: it is how fast an entry moves to or \
                         from the tier '{t}', a rate of bytes — an amount, as `holds:` is \
                         written, per second."
                    ),
                    format!("Write it as an amount per second — `{field}: 25 GB/s`."),
                ));
            }
        }
    }
}

/// `loader/a-memory-figure-that-does-not-read` on every kept-state token's
/// `per-token`, in the engine records and the engine plugins.
fn per_token(cat: &Catalogue, diags: &mut Diagnostics) {
    let mut holders: Vec<(String, &Node, &str)> = Vec::new();
    for (e, entry) in cat.engines().into_iter().flatten() {
        holders.push((format!("engines/{e}"), &entry.node, "keeps"));
    }
    for (p, entry) in cat.subject("engine-plugins").into_iter().flatten() {
        holders.push((format!("records/engine-plugins/{p}"), &entry.node, "tokens.keeps"));
    }
    holders.sort_by(|a, b| a.0.cmp(&b.0));
    for (file, record, section) in holders {
        for (k, token) in at(record, section).and_then(Node::as_map).into_iter().flatten() {
            let Some(written) = token.node.get("per-token").and_then(text_of) else {
                continue;
            };
            if per_token_bytes(&written).is_some() {
                continue;
            }
            diags.push(Diagnostic::error(
                MEMORY_FIGURE,
                span_of(record, &format!("{section}.{k}.per-token")).unwrap_or_else(|| token.node.span.clone()),
                format!(
                    "`per-token: {written}` in {file} does not read: it is how much memory one \
                     token of the kept state '{k}' takes, an amount such as `160 KiB`."
                ),
                "Write an amount with its unit — `per-token: 160 KiB` — or take the line out."
                    .to_string(),
            ));
        }
    }
}

/// The reuse a request shape says: a count of tokens per figure, in order.
fn reuse(node: &Node, diags: &mut Diagnostics) {
    for (i, _) in at(node, "expects.requests").and_then(Node::as_list).unwrap_or_default().iter().enumerate() {
        let base = format!("expects.requests.{i}.reuse.shared-prefix-tokens");
        let Some(dist) = at(node, &base) else { continue };
        let mut read: Vec<(&str, String, f64)> = Vec::new();
        for which in FIGURES {
            let Some(written) = dist.get(which).and_then(text_of) else {
                continue;
            };
            match written.parse::<f64>() {
                Ok(n) if n.is_finite() && n >= 0.0 && n.fract() == 0.0 => read.push((which, written, n)),
                _ => diags.push(Diagnostic::error(
                    QUANTITY,
                    span_of(node, &format!("{base}.{which}")).unwrap_or_else(|| dist.span.clone()),
                    format!(
                        "`{which}: {written}` does not read: it is how many tokens at the start of \
                         a request repeat the one before it, a whole number."
                    ),
                    format!("Write a count of tokens — `{which}: 3380`."),
                )),
            }
        }
        for pair in read.windows(2) {
            let ((low, lw, l), (high, hw, h)) = (&pair[0], &pair[1]);
            if l <= h {
                continue;
            }
            diags.push(Diagnostic::error(
                ORDER,
                span_of(node, &format!("{base}.{high}")).unwrap_or_else(|| dist.span.clone()),
                format!(
                    "'shared-prefix-tokens' gives `{low}: {lw}` and `{high}: {hw}`, and a {high} \
                     is never below the {low}: the figures of a size are at-least ≤ typical ≤ \
                     p95 ≤ at-most, so these cannot all be true."
                ),
                format!("Make `{high}` at least {lw}, or `{low}` at most {hw}."),
            ));
            break;
        }
    }
}

/// A round's `counted-in`: one of the quantities, and one its work is sized by.
fn rounds(cat: &Catalogue, node: &Node, diags: &mut Diagnostics) {
    let vocabulary = quantities(cat.schema);
    for (i, round) in at(node, "route.rounds").and_then(Node::as_list).unwrap_or_default().iter().enumerate() {
        let Some(word) = round.get("counted-in").and_then(text_of) else {
            continue;
        };
        let path = format!("route.rounds.{i}.counted-in");
        let span = span_of(node, &path).unwrap_or_else(|| round.span.clone());
        if !vocabulary.contains(&word) {
            let near = pact_schema::suggest::closest(&word, &vocabulary.iter().map(String::as_str).collect::<Vec<_>>())
                .map(|n| format!("Did you mean `{n}`? "))
                .unwrap_or_default();
            diags.push(Diagnostic::error(
                QUANTITY,
                span,
                format!(
                    "`counted-in: {word}` does not read: it is the quantity one round adds to, \
                     one of the quantities a request is sized in."
                ),
                format!("{near}Write one of: {}.", vocabulary.join(", ")),
            ));
            continue;
        }
        let Some(work) = round.get("work").and_then(text_of) else {
            continue;
        };
        let Some(kind) = at(node, &format!("work.{work}.kind")).and_then(text_of) else {
            continue;
        };
        let mut pools: Vec<(String, String)> = node
            .get("pools")
            .and_then(Node::as_map)
            .into_iter()
            .flatten()
            .filter(|(_, p)| words(p.node.get("runs")).contains(&work))
            .filter_map(|(name, p)| p.node.get("engine").and_then(text_of).map(|e| (name.clone(), e)))
            .collect();
        pools.sort();
        for (pool, engine) in pools {
            let Lookup::Listed(token) = capability::lookup(cat, &engine, "work-kinds", &kind) else {
                continue;
            };
            let sized_by = words(token.node.get("sized-by"));
            if sized_by.is_empty() || sized_by.contains(&word) {
                continue;
            }
            diags.push(decide_on(
                token.basis,
                Diagnostic::error(
                    QUANTITY,
                    span.clone(),
                    format!(
                        "The round of '{work}' is counted in {word}, and '{work}' runs on the \
                         pool '{pool}', whose engine '{engine}' sizes '{kind}' by {} — so a \
                         round adds nothing that is counted.",
                        sized_by.join(", ")
                    ),
                    format!("Write `counted-in:` as one of: {}.", sized_by.join(", ")),
                ),
            ));
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mutation, measured: comparing with `>` fails the equal case; reading
    /// the arguments the other way round fails the first two.
    #[test]
    fn a_cache_holds_only_when_it_outlasts_the_p95_gap() {
        assert!(cache_holds(60.0, 41.0));
        assert!(!cache_holds(30.0, 41.0));
        assert!(cache_holds(41.0, 41.0), "an entry that lasts exactly the gap is found");
    }

    /// Mutation, measured: accepting an amount with no `/s` fails the third
    /// assertion (and `a_tier_rate_is_bytes_per_second` in pact-control).
    #[test]
    fn a_rate_of_bytes_is_an_amount_per_second() {
        assert_eq!(byte_rate("25 GB/s"), Some(25e9));
        assert_eq!(byte_rate("1 KiB/s"), Some(1024.0));
        assert_eq!(byte_rate("25 GB"), None);
        assert_eq!(byte_rate("fast"), None);
        assert_eq!(per_token_bytes("160 KiB"), Some(160 * 1024));
        assert_eq!(seconds("44.6s"), Some(44.6));
    }
}
