//! Reading a [`Schema`] out of a PACT document.
//!
//! This is what makes "the schema is data, not code" true rather than
//! aspirational: `spec/schema.yaml` is loaded by the *same loader* that reads an
//! agent, so the specification expands across files by the same Expansion Rule,
//! and adding a field to PACT is a YAML edit rather than a Rust change (E-3).
//!
//! It also means the schema is subject to its own guarantees — spans, plain
//! diagnostics, deterministic ordering — which is a useful forcing function: if
//! the format is awkward for describing PACT, it is awkward for describing
//! anything.

use crate::sentences::{Form, Forms};
use crate::{Field, Group, Schema, Ty};
use pact_diag::{Diagnostic, Diagnostics};
use pact_doc::Node;

impl Schema {
    /// Build a schema from a loaded `spec/schema.yaml` document.
    ///
    /// Problems are reported into `diags` and the offending group or field is
    /// skipped, so a mistake in the specification surfaces as a readable error
    /// rather than a panic or a silently missing check.
    pub(crate) fn from_node(doc: &Node, diags: &mut Diagnostics) -> Schema {
        let mut schema = Schema::new();
        let Some(groups) = doc.get("groups").and_then(Node::as_map) else {
            diags.push(Diagnostic::error(
                "schema/no-groups",
                doc.span.clone(),
                "The specification has no 'groups' section, so nothing can be checked.",
                "Add a 'groups:' section, or a 'groups/' folder with one file per kind.",
            ));
            return schema;
        };

        for (name, entry) in groups {
            let g = &entry.node;
            let mut group = Group {
                name: name.clone(),
                describe: g
                    .get("describe")
                    .and_then(|n| n.as_str())
                    .map(str::to_string)
                    .unwrap_or_default(),
                fields: Vec::new(),
            };

            let Some(fields) = g.get("fields").and_then(Node::as_map) else {
                diags.push(Diagnostic::error(
                    "schema/group-without-fields",
                    g.span.clone(),
                    format!("The '{name}' kind lists no settings."),
                    "Add a 'fields:' section listing what this kind can have.",
                ));
                continue;
            };

            for (fname, fentry) in fields {
                let f = &fentry.node;
                // A field may be written as just its type (`name: text`) or as a
                // block. The short form is what makes the schema readable.
                let (ty_node, help, required, aliases) = match f.as_str() {
                    Some(s) => (s.to_string(), String::new(), false, Vec::new()),
                    None => (
                        f.get("type")
                            .and_then(|n| n.as_str())
                            .unwrap_or("anything")
                            .to_string(),
                        f.get("help")
                            .and_then(|n| n.as_str())
                            .unwrap_or("")
                            .to_string(),
                        f.get("required").and_then(as_bool).unwrap_or(false),
                        names(f, "aliases"),
                    ),
                };
                // The NAME of the setting, for the refusals that quote this
                // field inside a sentence about a different one. Optional, and
                // owed only where the first clause of the help will not do —
                // which `check_companions_can_be_quoted` decides below rather
                // than leaving it to whoever writes the next pair.
                let summary = f
                    .get("summary")
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                // A field that makes another one necessary says so here, so the
                // pairing is data like everything else (see `Field::needs_also`).
                let needs_also = names(f, "needs-also");
                // And the pairings that hold only for one value of this field.
                // Written `needed-when: {enough-is: enough-of-them}` — the field
                // that becomes necessary, and the value of THIS field that makes
                // it so. See `Field::needed_when`. Several values that each
                // make one field necessary are written as a list —
                // `needed-when: {law: [tuned, derived]}` — and read as one
                // pair per value.
                let needed_when: Vec<(String, String)> = f
                    .get("needed-when")
                    .and_then(Node::as_map)
                    .map(|m| {
                        m.iter()
                            .flat_map(|(want, entry)| {
                                let values: Vec<String> = match entry.node.as_list() {
                                    Some(items) => items
                                        .iter()
                                        .filter_map(|v| Some(v.as_str()?.trim().to_string()))
                                        .collect(),
                                    None => entry
                                        .node
                                        .as_str()
                                        .map(|v| v.trim().to_string())
                                        .into_iter()
                                        .collect(),
                                };
                                values.into_iter().map(move |v| (want.clone(), v))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                // And, for a closed choice that describes a CONDITION, what has
                // to be reachable for each value to hold. Written
                // `satisfied-by: {this-agent-has-procedures: skills}` — the
                // value of this field, and what the agent must be able to get
                // to. Read exactly the way `needed-when:` is, because it is the
                // same shape: a fact keyed by one value of one field. See
                // `Field::satisfied_by` for the four wrong table rows it
                // replaces.
                let satisfied_by: Vec<(String, String)> = f
                    .get("satisfied-by")
                    .and_then(Node::as_map)
                    .map(|m| {
                        m.iter()
                            .filter_map(|(value, entry)| {
                                Some((value.clone(), entry.node.as_str()?.trim().to_string()))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                // Which maps this field's value has to name, what it may say
                // instead, and the floor under a number. All three are data for
                // the same reason `needs-also` is: the alternative is one Rust
                // branch per reference, and the next reference then costs a
                // recompile rather than a line of YAML (F-1).
                // Whether a folder of prose is a way of writing this text. See
                // `Field::may_be_a_folder` for the twenty-two fields the old
                // type-only gate was forgiving by accident.
                let may_be_a_folder = f.get("may-be-a-folder").and_then(as_bool).unwrap_or(false);
                // Whether this field's value can name somewhere outside the
                // workspace. See `Field::reaches_outside`.
                let reaches_outside = f.get("reaches-outside").and_then(as_bool).unwrap_or(false);
                // Exactly one of these, whenever this field is set. See
                // `Field::needs_one_of` for the rule `needs-also:` could not
                // state and the author it refused.
                let needs_one_of = names(f, "needs-one-of");
                // At least one of these. See `Field::needs_any_of`.
                let needs_any_of = names(f, "needs-any-of");
                // Carries an amount of money when what it compares is one. See
                // `Field::may_be_money`.
                let may_be_money = f.get("may-be-money").and_then(as_bool).unwrap_or(false);
                let names_in = names(f, "names");
                // And which maps the KEYS of a `map of ...` have to name. Read
                // exactly the way `names:` is, and by the same helper, because
                // it is the same question one level over — `agent.team` and
                // `teamwork.shares` are both maps whose keys are agent names,
                // and both were held against nothing at all.
                let key_names = names(f, "key-names");
                let or_one_of = names(f, "or-one-of");
                let at_least = f.get("at-least").and_then(as_int);

                let choices: Vec<String> = f
                    .get("choices")
                    .and_then(Node::as_list)
                    .map(|l| {
                        l.iter()
                            .filter_map(|n| n.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();

                // The three closed lists behind an event address, in the order
                // they are written. Data for the same reason `choices` is: the
                // subject list grew by one entry this round, and that must stay
                // a line of YAML rather than a recompile (F-1).
                let parts: Vec<(String, Vec<String>)> = f
                    .get("parts")
                    .and_then(Node::as_map)
                    .map(|m| {
                        m.iter()
                            .map(|(name, entry)| (name.clone(), words(&entry.node)))
                            .collect()
                    })
                    .unwrap_or_default();
                // And which of the addresses those lists can spell are moments
                // this field is actually bound to. Data for the same reason
                // again, and per field rather than global: a watch observes
                // thirty moments and an interceptor runs at five, so one list
                // could only be wrong for one of them.
                let reaches = names(f, "reaches");
                // The closed answer-shape vocabulary, written the same way
                // `parts:` is — one entry per shape, with every spelling that
                // means it. Data because the Python side's `_SPELLINGS` is data
                // too, and two hand-kept copies in two languages are two things
                // to forget.
                let shapes: Vec<(String, Vec<String>)> = f
                    .get("shapes")
                    .and_then(Node::as_map)
                    .map(|m| {
                        m.iter()
                            .map(|(name, entry)| (name.clone(), words(&entry.node)))
                            .collect()
                    })
                    .unwrap_or_default();

                // The closed combine-rule vocabulary, written exactly as
                // `shapes:` is and for the same reason.
                let combine_rules: Vec<(String, Vec<String>)> = f
                    .get("combine-rules")
                    .and_then(Node::as_map)
                    .map(|m| {
                        m.iter()
                            .map(|(name, entry)| (name.clone(), words(&entry.node)))
                            .collect()
                    })
                    .unwrap_or_default();

                let vocabularies = Vocabularies {
                    choices: &choices,
                    parts: &parts,
                    reaches: &reaches,
                    shapes: &shapes,
                    combine_rules: &combine_rules,
                };
                match parse_ty(&ty_node, &vocabularies) {
                    Some(ty) => {
                        // A constraint that can never fire is the "loads and
                        // does nothing" failure the rest of this file exists to
                        // end — the same shape as `type: text` on an address, or
                        // `one-of` with no `choices:`. `key-names:` resolves the
                        // KEYS of a map, so on a field that holds no named
                        // entries it is inert, and a specification that says a
                        // thing is checked while nothing checks it is worse than
                        // one that says nothing.
                        if !key_names.is_empty() && !holds_named_entries(&ty) {
                            diags.push(Diagnostic::error(
                                "schema/key-names-without-keys",
                                fentry.key_span.clone(),
                                format!(
                                    "'{fname}' says its entries have to be named somewhere, \
                                     and it does not hold named entries."
                                ),
                                format!(
                                    "Give it `type: map of ...`, or remove the `key-names:` \
                                     line — it is {} and has no keys to check. This is a \
                                     problem with the specification itself, not with your \
                                     file. Please report it.",
                                    ty.describe()
                                ),
                            ));
                        }
                        let mut field = Field::new(fname.clone(), ty, help);
                        field.required = required;
                        field.summary = summary;
                        field.aliases = aliases;
                        field.needs_also = needs_also;
                        field.needed_when = needed_when;
                        field.satisfied_by = satisfied_by;
                        field.may_be_a_folder = may_be_a_folder;
                        field.reaches_outside = reaches_outside;
                        field.needs_one_of = needs_one_of;
                        field.needs_any_of = needs_any_of;
                        field.may_be_money = may_be_money;
                        field.names = names_in;
                        field.key_names = key_names;
                        field.or_one_of = or_one_of;
                        field.at_least = at_least;
                        field.forms = forms(f);
                        // The powers a kind FIXES, where a sibling `may:` would
                        // be a required list with one thing to say. Data for the
                        // same reason `needs-also` is — see `Field::always_may`
                        // for what it stops the shared sentence list handing to
                        // `redaction.hide`.
                        field.always_may = names(f, "always-may");
                        // 96 §A2, §A7, §C — see `Field::model_kind`,
                        // `Field::plays_role` and `Field::template`.
                        field.model_kind = names(f, "model-kind");
                        field.plays_role = f
                            .get("plays-role")
                            .and_then(Node::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        field.template = f.get("template").and_then(as_bool).unwrap_or(false);
                        // docs/97 §5.4 — see `Field::kernel_ops`.
                        field.kernel_ops = names(f, "kernel-op");
                        // docs/101 §2 and docs/102 §4.4, §5.1, §5.2 — see
                        // `Field::host_only`, `Field::partial`,
                        // `Field::keyed_by` and `Field::bound_at`. Each is
                        // held against the field's own type, or against the
                        // closed list of bind times, below and in
                        // `check_serving_attributes_say_something`.
                        field.host_only = f.get("host-only").and_then(as_bool).unwrap_or(false);
                        field.partial = f.get("partial").and_then(as_bool).unwrap_or(false);
                        field.keyed_by = names(f, "keyed-by");
                        field.bound_at = f
                            .get("bound-at")
                            .and_then(Node::as_str)
                            .map(|s| s.trim().to_string());
                        // docs/102 §6.3 — see `Field::unrendered_allowed`
                        // and `Field::absent_means`, held in
                        // `check_render_attributes_say_something`.
                        field.unrendered_allowed = f
                            .get("unrendered-allowed")
                            .and_then(Node::as_str)
                            .map(|s| s.trim().to_string());
                        field.absent_means = f
                            .get("absent-means")
                            .and_then(scalar_text)
                            .map(|s| s.trim().to_string());
                        group.fields.push(field);
                    }
                    None => diags.push(Diagnostic::error(
                        "schema/unknown-type",
                        fentry.key_span.clone(),
                        format!("'{ty_node}' is not a kind of value PACT knows about."),
                        format!("Use one of: {}.", TYPE_NAMES.join(", ")),
                    )),
                }
            }

            // Held after the whole group is built, because a `needed-when:`
            // partner is routinely written BELOW the field that demands it —
            // `waits-for:` names `enough-is:` twelve lines further down.
            check_companions_can_be_quoted(&group, fields, diags);
            schema = schema.with(group);
        }

        // Held after every group is built, because a `satisfied-by:` target
        // names the `agent` group or a workspace collection, and neither exists
        // yet while the group that carries the attribute is being read.
        check_satisfiers_name_something_real(&schema, diags);
        check_model_attributes_say_something(&schema, diags);
        check_serving_attributes_say_something(&schema, diags);
        check_render_attributes_say_something(&schema, diags);
        schema
    }
}

/// The four bind times a `bound-at:` may name (docs/102 §4.4), coarse to fine.
/// A closed kernel, like the attribute names themselves: a fifth is a change to
/// what a runtime can do, not a line of YAML.
const BIND_TIMES: [&str; 4] = ["start", "live", "request", "step"];

/// `partial:`, `keyed-by:` and `bound-at:` each mean something only on a field
/// of the right shape, and only in the words they have.
///
/// The same shape as `schema/key-names-without-keys`: an attribute that loads
/// and can never act is a check the specification claims and nothing makes.
/// `keyed-by: [form]` on a list whose entries have no `form` would merge every
/// two packages' entries as one, and `bound-at: soon` would read as `start` by
/// default, silently. Held after every group is built, because the group a
/// `list of group:` names is routinely declared below the field that names it.
fn check_serving_attributes_say_something(schema: &Schema, diags: &mut Diagnostics) {
    let refuse = |rule: &'static str, what: String, diags: &mut Diagnostics| {
        diags.push(Diagnostic::error(
            rule,
            pact_diag::Span::whole_file(camino::Utf8Path::new("spec/schema.yaml")),
            what,
            "This is a problem with the specification itself, not with your file. \
             Please report it.",
        ));
    };
    for group in schema.groups() {
        for field in &group.fields {
            let at = format!("{}.{}", group.name, field.name);
            if field.partial && !matches!(field.ty, Ty::Group(_)) {
                refuse(
                    "schema/partial-on-no-group",
                    format!(
                        "'{at}' says it holds part of a document, and it is {}, not a set of \
                         settings.",
                        field.ty.describe()
                    ),
                    diags,
                );
            }
            if !field.keyed_by.is_empty() {
                let item = match &field.ty {
                    Ty::ListOf(inner) => match inner.as_ref() {
                        Ty::Group(kind) => Some(kind.as_str()),
                        _ => None,
                    },
                    _ => None,
                };
                match item.map(|kind| (kind, schema.group(kind))) {
                    None => refuse(
                        "schema/keyed-by-on-no-list",
                        format!(
                            "'{at}' says which settings its entries merge by, and it is {}, \
                             not a list of sets of settings.",
                            field.ty.describe()
                        ),
                        diags,
                    ),
                    Some((kind, None)) => refuse(
                        "schema/keyed-by-names-no-field",
                        format!("'{at}' merges its entries by settings of '{kind}', which is not described."),
                        diags,
                    ),
                    Some((kind, Some(g))) => {
                        for key in &field.keyed_by {
                            if !g.fields.iter().any(|f| &f.name == key) {
                                refuse(
                                    "schema/keyed-by-names-no-field",
                                    format!(
                                        "'{at}' merges its entries by '{key}', and an entry \
                                         ('{kind}') has no '{key}'."
                                    ),
                                    diags,
                                );
                            }
                        }
                    }
                }
            }
            if let Some(when) = &field.bound_at
                && !BIND_TIMES.contains(&when.as_str())
            {
                refuse(
                    "schema/no-such-bind-time",
                    format!(
                        "'{at}' says it is bound at '{when}', and the bind times are {}.",
                        BIND_TIMES.join(", ")
                    ),
                    diags,
                );
            }
        }
    }
}

/// The two words an `unrendered-allowed:` may say (docs/102 §6.3). A closed
/// kernel: a third is a change to what the render harness does.
pub const RENDER_ALLOWANCES: [&str; 2] = ["never", "best-effort"];

/// A scalar written as text, a number or a yes/no, in its plain spelling.
fn scalar_text(node: &Node) -> Option<String> {
    match &node.value {
        pact_doc::Value::Str(s) => Some(s.clone()),
        pact_doc::Value::Int(i) => Some(i.to_string()),
        pact_doc::Value::Float(f) => Some(f.to_string()),
        pact_doc::Value::Bool(b) => Some(if *b { "yes" } else { "no" }.to_string()),
        _ => None,
    }
}

/// `unrendered-allowed:` says one of its two words, and a `never` field says
/// what its absence means.
///
/// The same shape as `check_serving_attributes_say_something`: an attribute
/// that loads and can never act is a check the specification claims and
/// nothing makes. `unrendered-allowed: nevr` would read as `best-effort` by
/// default, silently, and a `never` field that is optional and says nothing
/// of its absence leaves the one choice the attribute exists to take away —
/// what the target does when nothing is written — to the target.
fn check_render_attributes_say_something(schema: &Schema, diags: &mut Diagnostics) {
    let refuse = |rule: &'static str, what: String, diags: &mut Diagnostics| {
        diags.push(Diagnostic::error(
            rule,
            pact_diag::Span::whole_file(camino::Utf8Path::new("spec/schema.yaml")),
            what,
            "This is a problem with the specification itself, not with your file. \
             Please report it.",
        ));
    };
    for group in schema.groups() {
        for field in &group.fields {
            let at = format!("{}.{}", group.name, field.name);
            if let Some(word) = &field.unrendered_allowed {
                if !RENDER_ALLOWANCES.contains(&word.as_str()) {
                    refuse(
                        "schema/no-such-render-allowance",
                        format!(
                            "'{at}' says it may be left unrendered '{word}', and the words are {}.",
                            RENDER_ALLOWANCES.join(" and ")
                        ),
                        diags,
                    );
                } else if word == "never"
                    && !field.required
                    && !matches!(field.ty, Ty::Group(_))
                    && field.absent_means.as_deref().is_none_or(|m| m.trim().is_empty())
                {
                    refuse(
                        "schema/a-never-field-that-says-nothing-when-absent",
                        format!(
                            "'{at}' may never be left to a render target, may be left out, and \
                             does not say what leaving it out means, so the target's own \
                             default would decide it."
                        ),
                        diags,
                    );
                }
            }
        }
    }
}

/// Every `satisfied-by:` target is a field an agent really has, or a collection
/// an agent can really reach.
///
/// This is the direction that was missing. The table this attribute replaces was
/// Rust, so nothing held it against the schema, and two of its three rows named
/// `skills` and `resources` as fields of the `agent` group — which has neither.
/// The result was a warning that could not be satisfied and whose offered fix
/// was refused when typed. A name in the specification has to be checked by the
/// specification, or it is a comment.
fn check_satisfiers_name_something_real(schema: &Schema, diags: &mut Diagnostics) {
    let agent_fields: Vec<&str> = schema
        .group("agent")
        .map(|g| g.fields.iter().map(|f| f.name.as_str()).collect())
        .unwrap_or_default();
    let collections: Vec<&str> = schema
        .group("workspace")
        .map(|g| {
            g.fields
                .iter()
                .filter(|f| matches!(&f.ty, crate::Ty::MapOf(inner) if matches!(inner.as_ref(), crate::Ty::Group(_))))
                .map(|f| f.name.as_str())
                .collect()
        })
        .unwrap_or_default();

    for group in schema.groups() {
        for field in &group.fields {
            for (value, target) in &field.satisfied_by {
                let accepts = match &field.ty {
                    crate::Ty::OneOf(v) => v.iter().any(|c| c == value),
                    crate::Ty::ListOf(inner) => {
                        matches!(inner.as_ref(), crate::Ty::OneOf(v) if v.iter().any(|c| c == value))
                    }
                    _ => false,
                };
                if !accepts {
                    diags.push(Diagnostic::error(
                        "schema/satisfier-for-no-such-choice",
                        pact_diag::Span::whole_file(camino::Utf8Path::new("spec/schema.yaml")),
                        format!(
                            "'{}.{}' says what satisfies '{value}', and '{value}' is not one of \
                             the values it accepts.",
                            group.name, field.name
                        ),
                        "This is a problem with the specification itself, not with your file. \
                         Please report it.",
                    ));
                }
                if !agent_fields.contains(&target.as_str())
                    && !collections.contains(&target.as_str())
                {
                    diags.push(Diagnostic::error(
                        "schema/satisfier-names-nothing",
                        pact_diag::Span::whole_file(camino::Utf8Path::new("spec/schema.yaml")),
                        format!(
                            "'{}.{}' says '{value}' is satisfied by '{target}', and an agent has \
                             no '{target}' and can reach no such collection.",
                            group.name, field.name
                        ),
                        "This is a problem with the specification itself, not with your file. \
                         Please report it.",
                    ));
                }
            }
        }
    }
}

/// `model-kind:` and `plays-role:` mean something only on a line that names a
/// model, and only in the words the specification has for kinds and roles.
///
/// Either one anywhere else is a check that loads and does nothing — the
/// shape `schema/key-names-without-keys` refuses for `key-names:` — and a kind
/// spelt `embeding` would refuse every model the author could ever write. The
/// two vocabularies are read off `model.kind` and `workspace.allow-egress`, so
/// a kind or a role added there is admitted here by existing.
fn check_model_attributes_say_something(schema: &Schema, diags: &mut Diagnostics) {
    let words_of = |group: &str, field: &str| -> Vec<String> {
        fn words(ty: &crate::Ty) -> Vec<String> {
            match ty {
                crate::Ty::OneOf(v) => v.clone(),
                crate::Ty::ListOf(inner) => words(inner),
                _ => Vec::new(),
            }
        }
        schema
            .group(group)
            .and_then(|g| g.fields.iter().find(|f| f.name == field))
            .map(|f| words(&f.ty))
            .unwrap_or_default()
    };
    let kinds = words_of("model", "kind");
    let roles = words_of("workspace", "allow-egress");
    let refuse = |rule: &'static str, what: String, diags: &mut Diagnostics| {
        diags.push(Diagnostic::error(
            rule,
            pact_diag::Span::whole_file(camino::Utf8Path::new("spec/schema.yaml")),
            what,
            "This is a problem with the specification itself, not with your file. \
             Please report it.",
        ));
    };
    for group in schema.groups() {
        for field in &group.fields {
            let names_a_model = field.names.iter().any(|n| n == "pact:models");
            let at = format!("{}.{}", group.name, field.name);
            if !names_a_model && (!field.model_kind.is_empty() || !field.plays_role.is_empty()) {
                refuse(
                    "schema/model-attribute-on-no-model",
                    format!(
                        "'{at}' says what kind of model it takes, or what role that model \
                         plays, and it names no model."
                    ),
                    diags,
                );
            }
            for kind in field.model_kind.iter().filter(|k| !kinds.contains(k)) {
                refuse(
                    "schema/no-such-model-kind",
                    format!("'{at}' takes a '{kind}' model, and no model is that kind."),
                    diags,
                );
            }
            if !field.plays_role.is_empty() && !roles.contains(&field.plays_role) {
                refuse(
                    "schema/no-such-model-role",
                    format!(
                        "'{at}' plays the role '{}', and `allow-egress:` has no such role.",
                        field.plays_role
                    ),
                    diags,
                );
            }
        }
    }
}

/// Every `needed-when:` partner must be able to say what it IS, in one phrase.
///
/// The sentence that pairing produces drops the partner's description inside a
/// refusal about a different field — *"'waits-for' says 'enough-of-them', and
/// 'enough-is' is not set — so nothing says X"* — and X came from the first
/// clause of the partner's `help:`. Four of the ten pairs in the shipped
/// specification opened their help with the CONDITION rather than the thing, so
/// X was *"with `enough-of-them`"*, *"for a stage that does `ask-someone`"*, and
/// the sentence meant nothing.
///
/// Rewriting those four helps fixes the four. This is what stops the fifth: the
/// specification does not LOAD if a pair is added whose partner can produce
/// neither a `summary:` nor a usable first clause, so `pact check` refuses at
/// once with the line to type. It is the same shape as
/// `schema/key-names-without-keys` above — a rule about the specification
/// itself, addressed to whoever is editing it — because the alternative is a
/// sentence that reads as nonsense to an author who cannot tell that the tool,
/// and not their file, is the thing that is wrong.
fn check_companions_can_be_quoted(group: &Group, fields: &pact_doc::Map, diags: &mut Diagnostics) {
    for field in &group.fields {
        for (want, _) in &field.needed_when {
            // A partner that does not exist is already `schema/unknown-companion`
            // where the author is; saying it twice here helps nobody.
            let Some(other) = group.fields.iter().find(|x| &x.name == want) else {
                continue;
            };
            let quoted = crate::summary::quotable(other);
            let Some(why) = crate::summary::why_not_quotable(&quoted) else {
                continue;
            };
            // Point at the PARTNER's line, not at the field that names it: the
            // partner is where the missing `summary:` has to be typed.
            let Some(at) = fields.get(want).or_else(|| fields.get(&field.name)) else {
                continue;
            };
            let at = at.key_span.clone();
            diags.push(Diagnostic::error(
                "schema/companion-cannot-be-named",
                at,
                format!(
                    "'{}' asks for '{want}' when it says '{}', and '{want}' has nothing a refusal \
                     can call it: {why}.",
                    field.name,
                    field
                        .needed_when
                        .iter()
                        .find(|(w, _)| w == want)
                        .map_or("", |(_, v)| v.as_str()),
                ),
                format!(
                    "Add a line under `{want}:` in spec/schema.yaml naming the setting in one \
                     phrase — `summary: which question to put to them` — or start its `help:` with \
                     what it is instead of when it applies. This is a problem with the \
                     specification itself, not with your file. Please report it."
                ),
            ));
        }
    }
}

const TYPE_NAMES: &[&str] = &[
    "text",
    "yes-no",
    "number",
    "integer",
    "duration",
    "money",
    "percent",
    "threshold",
    "size",
    "file-name",
    "answer-shape",
    "combine-rule",
    "moment",
    "comparand",
    "one-of",
    "event-address",
    "anything",
    "list of <type>",
    "map of <type>",
    "group:<name>",
];

/// The closed lists a field may carry beside its `type:`, each read by the type
/// that needs it.
struct Vocabularies<'a> {
    choices: &'a [String],
    parts: &'a [(String, Vec<String>)],
    reaches: &'a [String],
    shapes: &'a [(String, Vec<String>)],
    combine_rules: &'a [(String, Vec<String>)],
}

/// `text`, `list of text`, `map of text`, `group:agent`, `one-of`, `event-address`.
fn parse_ty(s: &str, v: &Vocabularies) -> Option<Ty> {
    let (choices, parts, reaches, shapes) = (v.choices, v.parts, v.reaches, v.shapes);
    let s = s.trim();
    if let Some(inner) = s.strip_prefix("list of ") {
        return Some(Ty::ListOf(Box::new(parse_ty(inner, v)?)));
    }
    if let Some(inner) = s.strip_prefix("map of ") {
        return Some(Ty::MapOf(Box::new(parse_ty(inner, v)?)));
    }
    if let Some(name) = s.strip_prefix("group:") {
        return Some(Ty::Group(name.trim().to_string()));
    }
    Some(match s {
        "text" => Ty::Text,
        "yes-no" | "yes/no" | "boolean" => Ty::YesNo,
        "number" => Ty::Number,
        "integer" | "whole number" => Ty::Integer,
        "duration" | "time" => Ty::Duration,
        "money" => Ty::Money,
        "percent" | "percentage" => Ty::Percent,
        "threshold" | "comparison" => Ty::Threshold,
        "size" => Ty::Size,
        "file-name" => Ty::FileName,
        // Refused with no `shapes:` for the same reason `one-of` is refused with
        // no `choices:`: a closed vocabulary with nothing in it accepts
        // everything, which is the `type: text` it replaces wearing a better name.
        "answer-shape" => {
            if shapes.is_empty() {
                return None;
            }
            Ty::AnswerShape(shapes.to_vec())
        }
        // Refused with no `combine-rules:`, as `answer-shape` is with no
        // `shapes:`.
        "combine-rule" => {
            if v.combine_rules.is_empty() {
                return None;
            }
            Ty::CombineRule(v.combine_rules.to_vec())
        }
        "moment" => Ty::Moment,
        "comparand" => Ty::Comparand,
        "one-of" => {
            if choices.is_empty() {
                return None;
            }
            Ty::OneOf(choices.to_vec())
        }
        // Refused rather than defaulted when `parts:` is missing, exactly as
        // `one-of` without `choices` is: an address type that checks nothing is
        // the `type: text` this replaces, wearing a better name.
        "event-address" => {
            if parts.is_empty() || parts.iter().any(|(_, words)| words.is_empty()) {
                return None;
            }
            Ty::EventAddress(parts.to_vec(), reaches.to_vec())
        }
        "anything" => Ty::Anything,
        _ => return None,
    })
}

/// Whether a value of this type has author-chosen keys for `key-names:` to
/// resolve. A list of maps counts, since the validator walks into it.
fn holds_named_entries(ty: &Ty) -> bool {
    match ty {
        Ty::MapOf(_) => true,
        Ty::ListOf(inner) => holds_named_entries(inner),
        _ => false,
    }
}

/// The words of one position of an address. A single word is accepted where a
/// list was expected, for the same reason `names` accepts one.
fn words(n: &Node) -> Vec<String> {
    match n.as_list() {
        Some(l) => l
            .iter()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect(),
        None => n.as_str().map(str::to_string).into_iter().collect(),
    }
}

/// The closed sentence vocabulary of a field, if it has one.
///
/// Read as data rather than compiled in, so adding a fifth sentence to
/// `interceptor.rules` is a YAML edit beside the help text that describes it —
/// which is the only way the two can be kept from drifting.
fn forms(f: &Node) -> Option<Forms> {
    let block = f.get("forms")?;
    let one_of = block.get("one-of").and_then(Node::as_list)?;
    Some(Forms {
        declares: block
            .get("declares")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .to_string(),
        binds: block
            .get("binds")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .to_string(),
        // The two hole vocabularies, read the same way `parts:` is. Without them
        // a sentence from the right form with a made-up thing in it — or a
        // misspelt tool name — matched and was accepted.
        recognises: block
            .get("recognises")
            .and_then(Node::as_map)
            .map(|m| m.iter().map(|(k, e)| (k.clone(), words(&e.node))).collect())
            .unwrap_or_default(),
        resolve: block
            .get("resolve")
            .and_then(Node::as_map)
            .map(|m| {
                m.iter()
                    .filter_map(|(k, e)| Some((k.clone(), e.node.as_str()?.to_string())))
                    .collect()
            })
            .unwrap_or_default(),
        one_of: one_of
            .iter()
            .filter_map(|entry| {
                Some(Form {
                    say: entry.get("say").and_then(|n| n.as_str())?.to_string(),
                    needs: entry
                        .get("needs")
                        .and_then(|n| n.as_str())
                        .unwrap_or("")
                        .to_string(),
                    at: entry.get("at").map(words).unwrap_or_default(),
                    // Read like `required:` is, so `continues: yes` in the
                    // specification is the whole of adding this to the next
                    // sentence that carries on from another one.
                    continues: entry.get("continues").and_then(as_bool).unwrap_or(false),
                })
            })
            .collect(),
    })
}

/// A list-of-names field on a field definition. A single name is accepted where
/// a list was expected, for the same reason the validator accepts it in an
/// agent file: being strict there teaches the author nothing.
fn names(f: &Node, key: &str) -> Vec<String> {
    match f.get(key) {
        Some(n) => match n.as_list() {
            Some(l) => l
                .iter()
                .filter_map(|n| n.as_str().map(str::to_string))
                .collect(),
            None => n.as_str().map(str::to_string).into_iter().collect(),
        },
        None => Vec::new(),
    }
}

fn as_int(n: &Node) -> Option<i64> {
    crate::coerce::check(n, &Ty::Integer).and_then(|c| match c {
        crate::coerce::Coerced::Integer(i) => Some(i),
        _ => None,
    })
}

/// The schema is authored by a human too, so `yes` works here as it does
/// everywhere else.
fn as_bool(n: &Node) -> Option<bool> {
    crate::coerce::check(n, &Ty::YesNo).and_then(|c| match c {
        crate::coerce::Coerced::YesNo(b) => Some(b),
        _ => None,
    })
}

/// Convenience for tests and the CLI: build a schema from YAML text.
pub fn schema_from_yaml(text: &str, diags: &mut Diagnostics) -> Schema {
    let path = camino::Utf8Path::new("spec/schema.yaml");
    diags.add_source(path, text);
    match pact_doc::parse_yaml(text, path) {
        Ok(node) => Schema::from_node(&node, diags),
        Err(d) => {
            diags.push(*d);
            Schema::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pact_doc::parse_yaml;

    const SPEC: &str = r#"
groups:
  agent:
    fields:
      name:
        type: text
        required: yes
        help: what to call this agent
      description:
        type: text
        required: yes
        aliases: [does]
        help: one line on what it does
      instructions: text
      reasoning:
        type: one-of
        choices: [simple, careful, expert]
        help: how much thinking it needs
      finishes-within: duration
      uses: list of text
      team: map of text
      limits: group:limits
  limits:
    fields:
      cost-per-request-under: money
      measured-at: text
"#;

    fn build() -> (Schema, Diagnostics) {
        let mut d = Diagnostics::new();
        let s = schema_from_yaml(SPEC, &mut d);
        (s, d)
    }

    #[test]
    fn a_schema_written_as_yaml_loads_without_rust_changes() {
        let (s, d) = build();
        assert!(!d.has_errors(), "{}", d.render());
        let agent = s.group("agent").expect("agent kind exists");
        assert_eq!(agent.fields.len(), 8);
        assert!(s.group("limits").is_some());
    }

    #[test]
    fn the_short_and_long_field_forms_mean_the_same_thing() {
        let (s, _) = build();
        let agent = s.group("agent").unwrap();
        let short = agent
            .fields
            .iter()
            .find(|f| f.name == "instructions")
            .unwrap();
        let long = agent.fields.iter().find(|f| f.name == "name").unwrap();
        assert_eq!(short.ty, Ty::Text);
        assert_eq!(long.ty, Ty::Text);
        assert!(!short.required);
        assert!(long.required);
    }

    #[test]
    fn nested_types_parse() {
        let (s, _) = build();
        let agent = s.group("agent").unwrap();
        let by = |n: &str| {
            agent
                .fields
                .iter()
                .find(|f| f.name == n)
                .unwrap()
                .ty
                .clone()
        };
        assert_eq!(by("uses"), Ty::ListOf(Box::new(Ty::Text)));
        assert_eq!(by("team"), Ty::MapOf(Box::new(Ty::Text)));
        assert_eq!(by("limits"), Ty::Group("limits".into()));
        assert_eq!(by("finishes-within"), Ty::Duration);
        assert_eq!(
            by("reasoning"),
            Ty::OneOf(vec!["simple".into(), "careful".into(), "expert".into()])
        );
    }

    #[test]
    fn the_data_driven_schema_validates_a_real_document() {
        let (s, _) = build();
        let doc = parse_yaml(
            "name: Refund Desk\ndescription: Decides refunds\nreasoning: careful\n\
             finishes-within: 30s\nlimits:\n  cost-per-request-under: 0.05 USD\n  measured-at: p95\n",
            camino::Utf8Path::new("agent.yaml"),
        )
        .unwrap();
        let mut d = Diagnostics::new();
        s.validate(&doc, "agent", &mut d);
        assert!(!d.has_errors(), "{}", d.render());
    }

    #[test]
    fn a_mistake_in_the_specification_is_reported_not_panicked_on() {
        let mut d = Diagnostics::new();
        let s = schema_from_yaml(
            "groups:\n  agent:\n    fields:\n      x: sparkles\n",
            &mut d,
        );
        assert!(d.items().iter().any(|i| i.rule == "schema/unknown-type"));
        // The rest of the schema still builds, so one bad line does not blind
        // the whole validator.
        assert!(s.group("agent").is_some());
    }

    #[test]
    fn one_of_without_choices_is_rejected() {
        let mut d = Diagnostics::new();
        schema_from_yaml(
            "groups:\n  a:\n    fields:\n      x:\n        type: one-of\n",
            &mut d,
        );
        assert!(d.items().iter().any(|i| i.rule == "schema/unknown-type"));
    }
}
