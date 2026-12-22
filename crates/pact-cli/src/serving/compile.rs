//! `pact compile <deployment folder | catalogue>`: check, compare the lock,
//! resolve, and print the resolved deployment as JSON — one deployment's, or
//! an object keyed by deployment for a whole catalogue. A locked revision
//! says what its lock pins too (`revision.inputs`), outside its `digest`.

use anyhow::Result;
use camino::Utf8Path;
use pact_diag::Diagnostics;
use serde_json::{Map, Value};

use super::{Place, compile_one, deployments_of, load};

pub fn run(path: &Utf8Path, place: &Place, spec_text: &str, builtin_models: &str) -> Result<i32> {
    let checked = load(&place.root, spec_text, builtin_models)?;
    let names = deployments_of(&checked, place);
    let mut refused = Diagnostics::new();
    refused.borrow_sources_from(&checked.diags);
    let mut out = Map::new();
    for name in &names {
        match compile_one(&checked, name) {
            Ok(c) => {
                let mut printed = c.resolved.to_json();
                // What the lock pins, so a stored compile output says what its
                // revision was made of when a later change is planned.
                if c.resolved.revision.locked
                    && let Some(r) = printed.get_mut("revision").and_then(Value::as_object_mut)
                {
                    r.insert("inputs".into(), serde_json::json!(c.lock.inputs));
                }
                out.insert(name.clone(), printed);
            }
            Err(ds) => refused.extend(ds.items().iter().cloned()),
        }
    }
    if refused.has_errors() {
        refused.sort();
        eprint!("{}", refused.render());
        eprintln!("{} problem(s) refuse compiling {path}.", refused.error_count());
        return Ok(1);
    }
    let value = match (&place.deployment, out.len()) {
        (Some(_), 1) => out.into_iter().next().map(|(_, v)| v).unwrap_or(Value::Null),
        _ => Value::Object(out),
    };
    out!("{}", serde_json::to_string_pretty(&value)?);
    Ok(0)
}
