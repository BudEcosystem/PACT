//! **A never field a target cannot carry refuses the render** (docs/102 §6.3:
//! "A `never` field the target cannot carry refuses the render unless a thin
//! piece carries it"; plan §5.4 rule 3).
//!
//! The hole. A workload target has no place for a route step between pools
//! or a hand-off's failure policy; the walker carries them. On a site that
//! runs no walker, nothing does — and a renderer that then listed the field
//! `unrendered` would hand the request to the target's default behaviour
//! between pools.
//!
//! What is held, through `pact render`: `chat-b-pd` (prompts and answers on
//! two pools, a hand-off between them) is rendered on every render-target
//! record twice — at site A as it is, whose profile runs every piece, and at
//! site A under the overlay's `no-walker` profile. Every never field a
//! target had the walker carry at the full site is, without a walker,
//! refused by that target (or read, or carried by a piece the site still
//! runs) — never unrendered, never carried by the missing walker without a
//! refusal; and the render exits 1.
//!
//! Mutation, measured (on a copy of the tree): the harness's thin-piece
//! refusal dropped (`crates/pact-render/src/harness.rs`, the `THIN_PIECE`
//! refusal for a carried field whose piece the profile does not run) leaves
//! the walker-carried fields of the targets that do not refuse them
//! themselves carried by a walker the site does not run, and
//! `without_a_walker_every_field_it_carried_is_refused` fails naming them.

mod render_support;
mod serving_support;

use render_support::*;

#[test]
fn without_a_walker_every_field_it_carried_is_refused() {
    let full = overlay();
    let bare = overlay_edited(&[("clusters/site-a/cluster.yaml", "profile: site\n", "profile: no-walker\n")]);
    let c = compile(&full, "chat-b-pd");
    let never: Vec<&Field> = c.fields.iter().filter(|f| f.never && !f.consumed).collect();
    let mut wrong = Vec::new();
    let mut walked = 0;
    for t in targets(&full) {
        let before = render(&full, "chat-b-pd", &[t.as_str()]);
        let after = render(&bare, "chat-b-pd", &[t.as_str()]);
        let s = after.target(&t);
        for f in &never {
            let was_walked = covers(f, &before).iter().any(|x| matches!(x, Cover::Carried(_, by) if by == "walker"));
            if !was_walked {
                continue;
            }
            walked += 1;
            let now = covers(f, &after);
            let refused = now.iter().any(|x| matches!(x, Cover::Refused(_)));
            let held = now.iter().any(|x| matches!(x, Cover::Read(_)) || matches!(x, Cover::Carried(_, by) if by != "walker"));
            if !refused && !held {
                wrong.push(format!("{t}: {} was the walker's, and with no walker it is {now:?}", f.path));
            }
            if !refused && now.iter().any(|x| matches!(x, Cover::Carried(_, by) if by == "walker")) {
                wrong.push(format!("{t}: {} is still carried by a walker the site does not run", f.path));
            }
        }
        if !s.refusals.is_empty() {
            assert_eq!(after.code, 1, "{}: refused, and exited {}", after.label(), after.code);
        }
    }
    assert!(walked > 0, "no target had the walker carry a never field of chat-b-pd: the fixture no longer tests anything");
    assert!(wrong.is_empty(), "never fields left with nobody to carry them:\n{}", wrong.join("\n"));
}

/// The refusals name the field and say what the site lacks: the rule is
/// the harness's or the target's, never a silent drop.
#[test]
fn the_refusal_names_the_field_the_missing_piece_would_have_carried() {
    let bare = overlay_edited(&[("clusters/site-a/cluster.yaml", "profile: site\n", "profile: no-walker\n")]);
    let mut seen = 0;
    for t in targets(&bare) {
        let r = render(&bare, "chat-b-pd", &[t.as_str()]);
        for f in r.refusals().filter(|f| f.path.as_deref().is_some_and(|p| p.starts_with("hand-offs.") || p.starts_with("route."))) {
            seen += 1;
            assert!(r.code == 1, "{}: a refusal and exit {}", r.label(), r.code);
            assert!(!f.fact.is_empty() && !f.action.is_empty(), "{}: {f:?}", r.label());
        }
    }
    assert!(seen > 0, "no target refused a route or hand-off field at a site with no walker");
}
