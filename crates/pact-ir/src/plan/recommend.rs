//! Composing, checking, predicting and ranking candidate deployments (S5;
//! docs/101 §11 phase 5, §4.10; plan §4.5).
//!
//! **Candidates.** Every package version of the catalogue × every engine
//! whose record (with the plugins installed into it, through the capability
//! key) lists the tokens the package requires × every cluster (or the one
//! asked for) × each device class of it × the smallest layout that fits.
//! A package whose shape routes no request alone (it writes no
//! `route.starts-at`) adds to another's arrangement and is not composed on
//! its own; a research package is composed whatever its engine lists (D8:
//! an unmet token of a research package is a note, not a loss) and lost to
//! the research gate below.
//!
//! **What the demand needs.** Before anything is composed, a package is
//! held to the model's `kind:` (the calls its route answers must be ones a
//! model of that kind answers: `kind-answers:` in `spec/serving-fit.yaml`)
//! and to the parts its row lists (each part's `does:` a kind of work the
//! package runs), and the row, the engine and the cluster to the demand's
//! `requirements` and `residency`, by the reading `pact demand --against`
//! makes ([`pact_control::demand::against`]). A known miss loses, naming the
//! requirement; what the records do not say is printed among the winner's
//! reasons and at the head of its draft, never taken as met. Where the
//! demand needs tool calls and the engine lists readers for them, the draft
//! turns one on (`speaks.tool-calls`) in the pools that answer.
//!
//! **The axis.** A layout splits a pool on the engine's own axis whose
//! record says each device added `multiplies` and exchanges by
//! `all-reduce`, whatever its name (the first by name when it lists
//! several); an engine that lists none is tried on one device.
//!
//! **Composing.** A deployment that `uses:` the package (pinned by its
//! digest, each role bound to a pool of its name), with the fill-ins a
//! demand can say — the model row, the device class, replica bounds
//! `at-least: 1` (the count is the host's to say) — the engine on every
//! pool, the layout, the cluster, the demand's promises, and, where an
//! engine keeps a cache that grows, the admission line the package's own
//! fixture was checked with. Nothing else is invented: a fill-in the demand
//! cannot say is left for the check to name. No `expects:`: how often
//! requests arrive is the host's.
//!
//! **Checking.** The catalogue with the draft laid in is checked in memory
//! ([`pact_loader::serving::check_loaded`]); an error the catalogue alone
//! did not have loses the candidate, under its rule. A layout whose unit
//! cannot hold its model (`loader/a-unit-that-cannot-hold-its-model`) is
//! tried at the next size of the splitting axis the class's machines hold, up to
//! `per-node`. A draft [`research::bindable`] refuses is lost: research,
//! checked and never bound.
//!
//! **Predicting and ranking.** Each survivor is predicted by the named
//! predictors ([`crate::predict::say`]); one whose predicted low is already
//! above a promise of the demand cannot keep it and is lost. The rest are
//! ranked by `prefer` — `cheapest`: the money an hour its devices cost at
//! their floor, read from the cluster's recorded `price`; `fastest`: the
//! predicted per-word low (the largest low any predictor gives, each being
//! a floor on it); `balanced`: fastest, then cheapest — an unknown ranking
//! last, ties by the considered key.
//!
//! **The draft.** The winner's `deployment.yaml` carries `decided.uses`
//! (`how: pinned`, the predictors named as its source, every loser under
//! `instead-of` with why) and `revision.predicted` (each word a predictor
//! gave both ends of, `grounded: no`). It is never bound: no `served-by`, no
//! binding, no measurement is written, and [`Recommendation::binds`] is
//! `false`.

use std::collections::{BTreeMap, BTreeSet};

use camino::Utf8Path;
use pact_diag::{Diagnostic, Diagnostics, Severity, Span};
use pact_doc::{Entry, Node};
use pact_loader::serving::capability::{Key, Lookup, available, found_under, lookup_under, reference};
use pact_loader::serving::{Catalogue, Checked, at, check_loaded, research, text_of, words};

use pact_control::demand::against::{self, Held, Verdict};

use super::compose::{Item, Y, draft_duration, shown_duration, shown_range};
use super::{Considered, PlanRequest, Prefer, Recommendation};
use crate::Refusal;
use crate::ir;
use crate::optimise::Term;
use crate::predict::{self, Said, Subject};

/// The catalogue does not check, so nothing composed from it would.
pub const A_CATALOGUE_THAT_DOES_NOT_CHECK: &str = "plan/a-catalogue-that-does-not-check";
/// The model asked for has no row in the catalogue.
pub const A_MODEL_WITH_NO_ROW: &str = "plan/a-model-the-catalogue-has-no-row-for";
/// The cluster asked for has no record in the catalogue.
pub const A_CLUSTER_WITH_NO_RECORD: &str = "plan/a-cluster-the-catalogue-has-no-record-of";
/// The winner's finished draft does not check (never expected: said, not hidden).
pub const A_DRAFT_THAT_DOES_NOT_CHECK: &str = "plan/a-draft-that-does-not-check";

/// The package answers other calls, or runs other work, than the model does.
pub const ANOTHER_KIND_OF_MODEL: &str = "plan/an-arrangement-for-another-kind-of-model";
/// The model, the engine or the cluster is known not to meet the demand.
pub const A_NEED_NOT_MET: &str = "plan/a-need-of-the-demand-not-met";

/// The rule the checker refuses a role's missing capability under.
const AN_ENGINE_THAT_CANNOT: &str = "serving/an-engine-that-cannot";

/// The words the predictors are asked for, as a promise writes them.
const WORDS: [&str; 2] = ["first-reply-within", "per-word-under"];

/// One candidate, weighed.
struct Tried {
    considered: Considered,
    /// For one that checked: the composition, the predictions and the
    /// admission line's fixture.
    draft: Option<Draft>,
    /// The money an hour at its floor and the currency, or why unknown.
    cost: Result<(f64, String), String>,
    cost_from: Option<String>,
    survived: bool,
}

struct Draft {
    doc: Y,
    said: Vec<Said>,
    admits_from: Option<String>,
}

type DiagKey = (String, String, usize, usize, String);

fn key_of(d: &Diagnostic) -> DiagKey {
    (d.rule.to_string(), d.span.file.to_string(), d.span.line, d.span.col, d.message.clone())
}

pub(super) fn recommend(req: &PlanRequest) -> Recommendation {
    let mut rec = Recommendation {
        model: req.model.clone(),
        chosen: None,
        draft: None,
        considered: Vec::new(),
        binds: false,
        refusals: Vec::new(),
    };
    let base = check(req, req.catalogue.clone());
    if base.diags.has_errors() {
        let mut rules: Vec<&str> = base.diags.items().iter().filter(|d| d.severity == Severity::Error).map(|d| d.rule).collect();
        rules.sort();
        rules.dedup();
        rec.refusals.push(Refusal::new(
            A_CATALOGUE_THAT_DOES_NOT_CHECK,
            format!("the catalogue has {} problem(s) of its own ({})", base.diags.error_count(), rules.join(", ")),
            "a catalogue that checks clean",
            "nothing composed from it would check",
            "Run `pact check` on the catalogue and fix what it says, then plan again.",
        ));
        return rec;
    }
    let cat = base.catalogue();
    if cat.model(&req.model).is_none() {
        rec.refusals.push(
            Refusal::new(
                A_MODEL_WITH_NO_ROW,
                format!("the catalogue has no row called '{}'", req.model),
                "a row of the catalogue's `models:` to serve",
                listed(&names(cat.models())),
                "Name a row with `--model <ROW>`.",
            )
            .on("models"),
        );
        return rec;
    }
    let clusters = match &req.cluster {
        Some(c) if cat.cluster(c).is_none() => {
            rec.refusals.push(
                Refusal::new(
                    A_CLUSTER_WITH_NO_RECORD,
                    format!("the catalogue has no cluster called '{c}'"),
                    "a cluster under `clusters/`",
                    listed(&names(cat.clusters())),
                    "Name one with `--cluster <C>`, or leave it out to weigh every cluster.",
                )
                .on("clusters"),
            );
            return rec;
        }
        Some(c) => vec![c.clone()],
        None => names(cat.clusters()),
    };
    let base_errors: BTreeSet<DiagKey> = base.diags.items().iter().map(key_of).collect();
    let name = draft_name(&cat, &req.model);
    let mut tried: Vec<Tried> = Vec::new();
    for (package, version, pkg) in packages(&cat) {
        let label = format!("{package}@{version}");
        if at(pkg, "shape.route.starts-at").is_none() {
            tried.push(lost(
                &label,
                "",
                "",
                "",
                BTreeMap::new(),
                vec!["adds to another package's arrangement: its shape routes no request alone (it writes no \
                      `route.starts-at`), and `pact plan` composes one package at a time"
                    .to_string()],
                Vec::new(),
            ));
            continue;
        }
        let is_research = pkg.get("status").and_then(text_of).as_deref().is_some_and(research::never_bound);
        let unfit = another_kind(&cat, &req.model, &label, pkg);
        if !unfit.is_empty() {
            tried.push(lost(&label, "", "", "", BTreeMap::new(), unfit, vec![ANOTHER_KIND_OF_MODEL.to_string()]));
            continue;
        }
        for engine in names(cat.engines()) {
            if !is_research {
                let missing = unlisted(&cat, pkg, &engine);
                if !missing.is_empty() {
                    let because = missing
                        .iter()
                        .map(|(role, token)| {
                            format!(
                                "the record of '{engine}', with the plugins installed into it, does not list '{token}', \
                                 which '{label}' requires of '{role}'"
                            )
                        })
                        .collect();
                    tried.push(lost(&label, &engine, "", "", BTreeMap::new(), because, vec![AN_ENGINE_THAT_CANNOT.to_string()]));
                    continue;
                }
            }
            let missed = missed(&needs(req, &cat, &engine, None));
            if !missed.is_empty() {
                tried.push(lost(&label, &engine, "", "", BTreeMap::new(), missed, vec![A_NEED_NOT_MET.to_string()]));
                continue;
            }
            if clusters.is_empty() {
                let because = vec!["the catalogue has no cluster to place it on".to_string()];
                tried.push(lost(&label, &engine, "", "", BTreeMap::new(), because, Vec::new()));
            }
            for cluster in &clusters {
                let missed = self::missed(&needs(req, &cat, &engine, Some(cluster)));
                if !missed.is_empty() {
                    tried.push(lost(&label, &engine, cluster, "", BTreeMap::new(), missed, vec![A_NEED_NOT_MET.to_string()]));
                    continue;
                }
                let classes = names(cat.cluster(cluster).and_then(|c| c.get("devices")).and_then(Node::as_map));
                if classes.is_empty() {
                    let because = vec![format!("'{cluster}' records no device class to place it on")];
                    tried.push(lost(&label, &engine, cluster, "", BTreeMap::new(), because, Vec::new()));
                }
                for class in classes {
                    let c = Candidate { package: &package, version: &version, pkg, engine: &engine, cluster, class: &class };
                    tried.push(attempt(req, &cat, &base_errors, &name, &c));
                }
            }
        }
    }
    tried.sort_by_key(|t| sort_key(&t.considered));
    rank(req, &mut tried);
    if let Some(winner) = tried.iter().position(|t| t.considered.won) {
        let text = finish(&tried, winner);
        let (_, errors) = check_with(req, &base_errors, &name, &text);
        for d in errors {
            rec.refusals.push(
                Refusal::new(
                    A_DRAFT_THAT_DOES_NOT_CHECK,
                    format!("the recommended draft does not check: {}", d.message),
                    "a draft that checks as the candidate did",
                    d.rule,
                    "Report it: the draft was composed from a candidate that checked.",
                )
                .at(format!("deployments/{name}/deployment.yaml")),
            );
        }
        rec.chosen = Some(winner);
        rec.draft = Some(text);
    }
    rec.considered = tried.into_iter().map(|t| t.considered).collect();
    rec
}

/// The catalogue `node`, checked as `pact check` checks it.
fn check(req: &PlanRequest, node: Node) -> Checked {
    check_loaded(Utf8Path::new(""), node, Diagnostics::new(), req.schema, req.builtin_models)
}

/// The catalogue with `text` laid in as `deployments/<name>/deployment.yaml`,
/// checked; and the errors it has that the catalogue alone did not.
fn check_with(req: &PlanRequest, base: &BTreeSet<DiagKey>, name: &str, text: &str) -> (Checked, Vec<Diagnostic>) {
    let file = format!("deployments/{name}/deployment.yaml");
    let mut node = req.catalogue.clone();
    let mut said = Vec::new();
    match pact_doc::parse_yaml(text, Utf8Path::new(&file)) {
        Ok(draft) => {
            if let Some(root) = node.as_map_mut() {
                let deployments = root
                    .entry("deployments".to_string())
                    .or_insert_with(|| Entry { key_span: Span::whole_file(&file), node: Node::map(Default::default(), Span::whole_file(&file)) });
                if let Some(map) = deployments.node.as_map_mut() {
                    map.insert(name.to_string(), Entry { key_span: Span::whole_file(&file), node: draft });
                }
            }
        }
        Err(d) => said.push(*d),
    }
    let checked = check(req, node);
    said.extend(
        checked
            .diags
            .items()
            .iter()
            .filter(|d| d.severity == Severity::Error && !base.contains(&key_of(d)))
            .cloned(),
    );
    (checked, said)
}

/// Why `pkg` arranges the serving of another kind of model than `model`:
/// its route answers calls no model of that kind does, or it runs none of
/// the work one of the model's parts does. Empty when it fits, or when the
/// records do not say.
fn another_kind(cat: &Catalogue, model: &str, label: &str, pkg: &Node) -> Vec<String> {
    let mut out = Vec::new();
    let row = cat.model(model);
    let kind = row.and_then(|r| r.get("kind")).and_then(text_of);
    let api = at(pkg, "shape.route.api").and_then(text_of);
    let table = pact_loader::serving::lock::serving_fit();
    let of_kind = table
        .as_ref()
        .and_then(|t| t.get("kind-answers"))
        .and_then(Node::as_list)
        .into_iter()
        .flatten()
        .find(|r| kind.is_some() && r.get("kind").and_then(text_of) == kind);
    if let (Some(kind), Some(api)) = (&kind, &api) {
        let answers = of_kind.map(|r| words(r.get("apis")));
        if let Some(answers) = answers.filter(|a| !a.contains(api)) {
            out.push(format!("'{label}' answers {api} calls, and '{model}' is a {kind} model, which answers {}", answers.join(", ")));
        }
    }
    let runs: BTreeSet<String> = at(pkg, "shape.work")
        .and_then(Node::as_map)
        .into_iter()
        .flatten()
        .filter_map(|(_, w)| w.node.get("kind").and_then(text_of))
        .collect();
    if runs.is_empty() {
        return out;
    }
    if let (Some(kind), Some(row)) = (&kind, of_kind) {
        for w in words(row.get("never-runs")).iter().filter(|w| runs.contains(*w)) {
            out.push(format!("'{label}' runs {w} work, and '{model}' is a {kind} model, which does none"));
        }
    }
    for (part, e) in row.and_then(|r| r.get("parts")).and_then(Node::as_map).into_iter().flatten() {
        if let Some(does) = e.node.get("does").and_then(text_of).filter(|d| !runs.contains(d)) {
            out.push(format!("the part '{part}' of '{model}' does {does}, and '{label}' runs no such work"));
        }
    }
    out
}

/// The tool-call readers `engine` lists (with its plugins), sorted.
fn readers(cat: &Catalogue, engine: &str) -> Vec<String> {
    let mut out: Vec<String> = available(cat, &Key::engine(engine), "parsers.tool-calls").into_iter().map(str::to_string).collect();
    out.sort();
    out
}

/// Whether the demand asks for tool calls to be read.
fn needs_calls(req: &PlanRequest) -> bool {
    req.demand.requirements.get("tool-calling").is_some_and(|c| c != "no")
}

/// What the demand needs, each held to the model's row and `engine` (or,
/// with a cluster, to where that cluster is): the requirement, and what is
/// known of it.
fn needs(req: &PlanRequest, cat: &Catalogue, engine: &str, cluster: Option<&str>) -> Vec<(String, Held)> {
    let mut out = Vec::new();
    if let Some(cluster) = cluster {
        if let Some(residency) = &req.demand.residency {
            out.push((format!("data-stays-in: {residency}"), against::of_residency(cat, cluster, residency)));
        }
        return out;
    }
    for (word, wanted) in &req.demand.requirements {
        if let Some(h) = against::of_model(cat, &req.model, word, wanted) {
            out.push((format!("{word}: {wanted}"), h));
        }
    }
    if needs_calls(req) && readers(cat, engine).is_empty() {
        out.push((
            format!("tool-calling: {}", req.demand.requirements["tool-calling"]),
            Held { verdict: Verdict::NotMet, says: format!("the record of '{engine}' lists no reader of tool calls") },
        ));
    }
    out
}

/// The known misses of `held`, in words.
fn missed(held: &[(String, Held)]) -> Vec<String> {
    let of = |v: Verdict| held.iter().filter(move |(_, h)| h.verdict == v);
    of(Verdict::NotMet).map(|(need, h)| format!("does not meet `{need}`: {}", h.says)).collect()
}

/// What nothing says of the demand's needs, in words.
fn unsaid(req: &PlanRequest, cat: &Catalogue, c: &Candidate) -> Vec<String> {
    let mut held = needs(req, cat, c.engine, None);
    held.extend(needs(req, cat, c.engine, Some(c.cluster)));
    held.into_iter()
        .filter(|(_, h)| h.verdict == Verdict::Unknown)
        .map(|(need, h)| format!("not shown to meet `{need}`: {}", h.says))
        .collect()
}

/// What one candidate is.
struct Candidate<'a> {
    package: &'a str,
    version: &'a str,
    pkg: &'a Node,
    engine: &'a str,
    cluster: &'a str,
    class: &'a str,
}

impl Candidate<'_> {
    fn label(&self) -> String {
        format!("{}@{}", self.package, self.version)
    }
}

fn attempt(req: &PlanRequest, cat: &Catalogue, base: &BTreeSet<DiagKey>, name: &str, c: &Candidate) -> Tried {
    let sizes = layouts(cat, c);
    let admits = admission(cat, c);
    let mut outcome = None;
    for (i, tp) in sizes.iter().enumerate() {
        let doc = compose(req, cat, c, *tp, admits.as_ref());
        let (checked, errors) = check_with(req, base, name, &doc.block(0));
        let over = errors.iter().any(|d| d.rule == pact_loader::hardware::UNIT_FIT);
        let last = i + 1 == sizes.len();
        outcome = Some((*tp, doc, checked, errors, over));
        if !over || last {
            break;
        }
    }
    let (tp, doc, checked, errors, over) = outcome.expect("at least one layout is tried");
    let axis = axis(cat, c.engine);
    let layout: BTreeMap<String, i64> = axis.iter().map(|a| (a.clone(), tp)).collect();
    let ccat = checked.catalogue();
    let mut because = Vec::new();
    let mut rules: Vec<String> = errors.iter().map(|d| d.rule.to_string()).collect();
    rules.sort();
    rules.dedup();
    let bindable = research::bindable(&ccat, name);
    if !bindable {
        let reasons = ccat.deployment(name).map(|d| research::reasons(&ccat, d)).unwrap_or_default();
        because.push(format!(
            "research: checked and never bound ({})",
            if reasons.is_empty() { "its research gate has not lifted".to_string() } else { reasons.join("; ") }
        ));
    }
    if over {
        let message = errors.iter().find(|d| d.rule == pact_loader::hardware::UNIT_FIT).map(|d| d.message.clone()).unwrap_or_default();
        because.push(format!(
            "does not fit on '{}' of '{}' {}: {message}",
            c.class,
            c.cluster,
            match &axis {
                Some(a) => format!("at any layout up to {a} {tp}"),
                None => format!("on one device, and '{}' lists no axis that splits a model across several (`occupies: multiplies`, `collective: all-reduce`)", c.engine),
            }
        ));
    }
    let mut seen = BTreeSet::new();
    for d in &errors {
        if d.rule != pact_loader::hardware::UNIT_FIT && seen.insert(d.rule) {
            because.push(format!("the composed deployment does not check: {} ({})", d.message, d.rule));
        }
    }
    let considered = |won: bool, because: Vec<String>, rules: Vec<String>, predicted| Considered {
        package: c.label(),
        engine: c.engine.to_string(),
        cluster: c.cluster.to_string(),
        class: c.class.to_string(),
        layout: layout.clone(),
        won,
        because,
        rules,
        predicted,
    };
    if !because.is_empty() {
        return Tried {
            considered: considered(false, because, rules, Vec::new()),
            draft: None,
            cost: Err(String::new()),
            cost_from: None,
            survived: false,
        };
    }
    // It checks and may be bound: predict it.
    let merged = ccat.deployment(name).cloned().unwrap_or_else(|| Node::null(Span::whole_file("draft")));
    let subject = Subject::of_deployment(&ccat, name, &merged, predict::prompts_of_demand(req.demand));
    let terms: Vec<Term> = WORDS.iter().map(|w| Term::Latency((*w).to_string())).collect();
    let said = predict::say(&ccat, &subject, &terms);
    for s in &said {
        let p = &s.prediction;
        let word = p.term.strip_prefix("latency:").unwrap_or(&p.term);
        let promise = req.demand.promises.get(word);
        if let (Some(low), Some(promise)) = (p.low, promise)
            && let Some(limit) = pact_loader::serving::exposure::seconds(promise)
            && low > limit
        {
            because.push(format!(
                "cannot keep `{word}: {promise}`: {} predicts at least {} ({})",
                p.model,
                shown_duration(low),
                p.fidelity
            ));
        }
    }
    let (cost, cost_from) = cost_of(&ccat, &merged, c);
    let survived = because.is_empty();
    because.extend(unsaid(req, cat, c));
    Tried {
        considered: considered(false, because, Vec::new(), said.iter().map(|s| s.prediction.clone()).collect()),
        draft: Some(Draft { doc, said, admits_from: admits.map(|(_, f)| f) }),
        cost,
        cost_from,
        survived,
    }
}

/// What the winner is predicted to do of each promise of the demand that is
/// a length of time: `kept` when a named predictor's high is within it,
/// `not predicted` when none says a high (an unknown never counts as kept,
/// and a floor below the promise does not show it kept). In words.
fn promises_kept(req: &PlanRequest, t: &Tried) -> String {
    let said: Vec<&Said> = t.draft.as_ref().map(|d| d.said.iter().collect()).unwrap_or_default();
    let mut kept = Vec::new();
    let mut open = Vec::new();
    for (word, value) in &req.demand.promises {
        let Some(limit) = pact_loader::serving::exposure::seconds(value) else {
            continue;
        };
        let term = Term::Latency(word.clone()).word();
        if said.iter().any(|s| s.prediction.term == term && s.prediction.high.is_some_and(|h| h <= limit)) {
            kept.push(format!("`{word}`"));
        } else {
            open.push(format!("`{word}`"));
        }
    }
    match (kept.is_empty(), open.is_empty()) {
        (_, true) if kept.is_empty() => "the demand makes no promise of time".to_string(),
        (_, true) => format!("predicted to keep {}", kept.join(", ")),
        (true, false) => format!("not predicted to keep {}: nothing predicts it, and an unknown is never taken as kept", open.join(", ")),
        (false, false) => format!(
            "predicted to keep {}; not predicted to keep {}: nothing predicts it, and an unknown is never taken as kept",
            kept.join(", "),
            open.join(", ")
        ),
    }
}

fn lost(
    package: &str,
    engine: &str,
    cluster: &str,
    class: &str,
    layout: BTreeMap<String, i64>,
    because: Vec<String>,
    rules: Vec<String>,
) -> Tried {
    Tried {
        considered: Considered {
            package: package.to_string(),
            engine: engine.to_string(),
            cluster: cluster.to_string(),
            class: class.to_string(),
            layout,
            won: false,
            because,
            rules,
            predicted: Vec::new(),
        },
        draft: None,
        cost: Err(String::new()),
        cost_from: None,
        survived: false,
    }
}

// ─────────────────────────────────────────────────────────── ranking

/// The predicted per-word low: the largest low any predictor gives.
fn speed(t: &Tried) -> Option<f64> {
    speed_by(t).map(|(low, _)| low)
}

/// [`speed`], with the model that gave it (the first, on a tie).
fn speed_by(t: &Tried) -> Option<(f64, String)> {
    t.considered
        .predicted
        .iter()
        .filter(|p| p.term == Term::Latency("per-word-under".to_string()).word())
        .filter_map(|p| Some((p.low?, p.model.clone())))
        .reduce(|a, b| if b.0 > a.0 { b } else { a })
}

fn rank(req: &PlanRequest, tried: &mut [Tried]) {
    // Costs in more than one currency are not compared.
    let currencies: BTreeSet<String> = tried.iter().filter(|t| t.survived).filter_map(|t| t.cost.as_ref().ok().map(|c| c.1.clone())).collect();
    if currencies.len() > 1 {
        for t in tried.iter_mut().filter(|t| t.survived) {
            if t.cost.is_ok() {
                t.cost = Err(format!("prices are recorded in more than one currency ({})", currencies.iter().cloned().collect::<Vec<_>>().join(", ")));
            }
        }
    }
    let mut order: Vec<usize> = (0..tried.len()).filter(|&i| tried[i].survived).collect();
    let known = |v: Option<f64>| (v.is_none(), v.unwrap_or(0.0));
    order.sort_by(|&a, &b| {
        let (ta, tb) = (&tried[a], &tried[b]);
        let cost = |t: &Tried| known(t.cost.as_ref().ok().map(|c| c.0));
        let fast = |t: &Tried| known(speed(t));
        let ord = match req.prefer {
            Prefer::Cheapest => cmp(cost(ta), cost(tb)),
            Prefer::Fastest => cmp(fast(ta), fast(tb)),
            Prefer::Balanced => cmp(fast(ta), fast(tb)).then_with(|| cmp(cost(ta), cost(tb))),
        };
        ord.then(a.cmp(&b))
    });
    let Some(&winner) = order.first() else {
        return;
    };
    let n = order.len();
    let won_value = value(&tried[winner].considered);
    let (w_cost, w_speed) = (tried[winner].cost.clone(), speed_by(&tried[winner]));
    let kept = promises_kept(req, &tried[winner]);
    for (place, &i) in order.iter().enumerate() {
        let t = &mut tried[i];
        let head = if place == 0 {
            t.considered.won = true;
            format!(
                "recommended: {} of the {n} that check, may be bound and are not predicted to break a promise of the demand; {kept}",
                match req.prefer {
                    Prefer::Cheapest => "the cheapest",
                    Prefer::Fastest => "the fastest",
                    Prefer::Balanced => "the fastest, then the cheapest,",
                }
            )
        } else {
            let by_cost = || match (&t.cost, &w_cost) {
                (Ok((mine, cur)), Ok((theirs, _))) if mine > theirs => {
                    format!("it costs {} an hour at its floor against {}", money(*mine, cur), money(*theirs, cur))
                }
                (Err(_), Ok(_)) => "its price is unknown, and an unknown ranks last".to_string(),
                (Err(_), Err(_)) => "its price is unknown, as the winner's is, and it sorts after it".to_string(),
                _ => "it ties with the winner on price and sorts after it".to_string(),
            };
            let by_speed = || match (speed_by(t), &w_speed) {
                (Some((mine, by)), Some((theirs, their_by))) if mine > *theirs => format!(
                    "its predicted per-word low is {} by {by} against {} by {their_by}",
                    shown_duration(mine),
                    shown_duration(*theirs)
                ),
                (None, Some(_)) => "nothing predicts its per-word low, and an unknown ranks last".to_string(),
                _ => String::new(),
            };
            let why = match req.prefer {
                Prefer::Cheapest => by_cost(),
                Prefer::Fastest => Some(by_speed()).filter(|s| !s.is_empty()).unwrap_or_else(|| "it ties with the winner and sorts after it".to_string()),
                Prefer::Balanced => Some(by_speed()).filter(|s| !s.is_empty()).unwrap_or_else(by_cost),
            };
            format!("lost to {won_value}: {why}")
        };
        t.considered.because.insert(0, head);
    }
    // What every candidate that was predicted was predicted from, and its
    // recorded price: shown beside its figures, each naming its source.
    for t in tried.iter_mut() {
        if let Some(from) = &t.cost_from {
            t.considered.because.push(from.clone());
        } else if let Err(why) = &t.cost
            && t.draft.is_some()
            && !why.is_empty()
        {
            t.considered.because.push(format!("price unknown: {why}"));
        }
        if let Some(d) = &t.draft {
            for s in &d.said {
                let p = &s.prediction;
                let line = match (&s.from, &s.why) {
                    (Some(from), _) => format!("{} {} — {} ({}): {from}", p.term, shown_range(p.low, p.high), p.model, p.fidelity),
                    (None, Some(why)) => format!("{} unknown — {} ({}): {why}", p.term, p.model, p.fidelity),
                    (None, None) => continue,
                };
                t.considered.because.push(line);
            }
        }
    }
}

fn cmp(a: (bool, f64), b: (bool, f64)) -> std::cmp::Ordering {
    a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
}

fn money(amount: f64, currency: &str) -> String {
    pact_control::figures::curve::money_text(amount, currency)
}

/// The money an hour the draft's devices cost at its floor: each pool's
/// devices × its `at-least` × the class's recorded price for the quota it
/// asks for (`on-demand` when it says none).
fn cost_of(cat: &Catalogue, merged: &Node, c: &Candidate) -> (Result<(f64, String), String>, Option<String>) {
    let Some(cluster) = cat.cluster(c.cluster) else {
        return (Err(format!("no cluster '{}'", c.cluster)), None);
    };
    let mut total = 0.0;
    let mut currency: Option<String> = None;
    let mut parts = Vec::new();
    for (pool, entry) in merged.get("pools").and_then(Node::as_map).into_iter().flatten() {
        let p = &entry.node;
        if p.get("outside").and_then(text_of).as_deref() == Some("yes") {
            continue;
        }
        let devices: i64 = at(p, "unit.devices-per-pod").and_then(text_of).and_then(|t| t.parse().ok()).unwrap_or(1)
            * at(p, "unit.pods").and_then(text_of).and_then(|t| t.parse().ok()).unwrap_or(1);
        let floor: i64 = at(merged, &format!("replicas.pools.{pool}.at-least")).and_then(text_of).and_then(|t| t.parse().ok()).unwrap_or(1);
        let request = at(p, "runs-on.devices").and_then(Node::as_list).and_then(|l| l.first());
        let class = request.and_then(|r| r.get("class")).and_then(text_of).unwrap_or_default();
        let quota = request
            .and_then(|r| r.get("quota"))
            .and_then(text_of)
            .unwrap_or_else(|| pact_control::figures::DEFAULT_QUOTA.to_string());
        let written = at(cluster, &format!("devices.{class}.price.{quota}.value")).and_then(text_of);
        let Some((each, cur)) = written.as_deref().and_then(pact_loader::serving::exposure::money_per_hour) else {
            return (Err(format!("the class '{class}' of '{}' records no `price.{quota}` that reads", c.cluster)), None);
        };
        if currency.as_ref().is_some_and(|x| *x != cur) {
            return (Err(format!("the pools of '{}' are priced in more than one currency", c.cluster)), None);
        }
        let count = devices.max(0) * floor.max(0);
        total += each * count as f64;
        parts.push(format!("pool '{pool}' {count} × '{class}' at {} ({quota})", money(each, &cur)));
        currency = Some(cur);
    }
    let Some(currency) = currency else {
        return (Err("it runs no pool of its own".to_string()), None);
    };
    let from = format!(
        "recorded price: {} an hour at its floor — {}, from the record of '{}'",
        money(total, &currency),
        parts.join(", "),
        c.cluster
    );
    (Ok((total, currency)), Some(from))
}

// ─────────────────────────────────────────────────────────── composing

/// The sizes of the splitting axis tried, smallest first: 1, and where the
/// engine lists such an [`axis`], each power of two up to the class's `per-node` (and
/// `per-node` itself).
fn layouts(cat: &Catalogue, c: &Candidate) -> Vec<i64> {
    let per_node = cat
        .cluster(c.cluster)
        .and_then(|cl| at(cl, &format!("devices.{}.per-node", c.class)))
        .and_then(text_of)
        .and_then(|t| t.parse::<i64>().ok())
        .unwrap_or(1)
        .max(1);
    if axis(cat, c.engine).is_none() {
        return vec![1];
    }
    let mut sizes = Vec::new();
    let mut n = 1;
    while n <= per_node {
        sizes.push(n);
        n *= 2;
    }
    if !sizes.contains(&per_node) {
        sizes.push(per_node);
    }
    sizes
}

/// The axis the engine (with its plugins) splits each layer of a model on:
/// the one its record says `occupies: multiplies` devices and exchanges by
/// `collective: all-reduce`, by whatever name; the first by name when it
/// lists several, `None` when it lists none.
fn axis(cat: &Catalogue, engine: &str) -> Option<String> {
    crate::predict::layer_axes(cat, engine).into_iter().next()
}

/// The admission line to draw and the fixture it is read from: only where
/// the engine keeps a cache that grows with the requests in flight and the
/// package does not draw one, from the first of the package's fixtures (by
/// name) that writes `route.admits.memory-under`.
fn admission(cat: &Catalogue, c: &Candidate) -> Option<(String, String)> {
    if at(c.pkg, "shape.route.admits.memory-under").is_some() {
        return None;
    }
    let key = Key::engine(c.engine);
    let grows = available(cat, &key, "keeps").into_iter().any(|kind| match lookup_under(cat, &key, "keeps", kind) {
        Lookup::Listed(t) => t.node.get("grows").and_then(text_of).as_deref() == Some("yes"),
        Lookup::NotListed | Lookup::NoRecord => false,
    });
    if !grows {
        return None;
    }
    let mut fixtures: Vec<(&String, &Entry)> = c.pkg.get("fixtures").and_then(Node::as_map).into_iter().flatten().collect();
    fixtures.sort_by(|a, b| a.0.cmp(b.0));
    fixtures.into_iter().find_map(|(f, e)| {
        let line = at(&e.node, "route.admits.memory-under").and_then(text_of)?;
        Some((line, format!("{}/{f}", c.label())))
    })
}

/// The tokens the package requires that the engine (with its plugins) does
/// not list, as `(role, token)`.
fn unlisted(cat: &Catalogue, pkg: &Node, engine: &str) -> Vec<(String, String)> {
    let key = Key::engine(engine);
    let mut out = Vec::new();
    for (role, entry) in pkg.get("requires").and_then(Node::as_map).into_iter().flatten() {
        for token in words(Some(&entry.node)) {
            let (section, name) = reference(cat.schema, &token).unwrap_or_else(|| {
                let (s, n) = token.split_once('.').unwrap_or((token.as_str(), ""));
                (s.to_string(), n.to_string())
            });
            if found_under(cat, &key, &section, &name).is_none() {
                out.push((role.clone(), token.clone()));
            }
        }
    }
    out
}

/// The deployment a candidate composes to, without `decided` and
/// `revision` (which only the winner's draft carries).
fn compose(req: &PlanRequest, cat: &Catalogue, c: &Candidate, tp: i64, admits: Option<&(String, String)>) -> Y {
    let shape = c.pkg.get("shape");
    let sets = |path: &str| shape.is_some_and(|s| at(s, path).is_some());
    let roles = words(c.pkg.get("roles"));
    let mut doc = Y::Map(Vec::new());
    let axis = axis(cat, c.engine);
    for line in header(req, c, axis.as_deref(), tp) {
        doc.note(line);
    }
    for line in unsaid(req, cat, c) {
        doc.note(line);
    }
    doc.set(
        "description",
        Y::text(format!(
            "{} on {}, {} on {} of {}, drafted by pact plan and bound by nobody",
            req.model,
            c.label(),
            c.engine,
            c.class,
            c.cluster
        )),
    );
    doc.set("cluster", Y::text(c.cluster));
    let digest = pact_loader::serving::packages::digest(c.pkg);
    let bound = Y::Map(roles.iter().map(|r| Item::Pair(r.clone(), Y::text(r.clone()))).collect());
    doc.set(
        "uses",
        Y::List(vec![Y::map(vec![
            ("package", Y::text(c.package)),
            ("version", version_value(c.version)),
            ("digest", Y::text(digest)),
            ("roles", bound),
        ])]),
    );
    let fills: BTreeMap<String, String> = c
        .pkg
        .get("fill-in")
        .and_then(Node::as_list)
        .into_iter()
        .flatten()
        .filter(|f| f.get("needed-when").is_none())
        .filter_map(|f| Some((f.get("path").and_then(text_of)?, f.get("type").and_then(text_of)?)))
        .collect();
    // The pools that answer read the calls the demand needs read.
    let readers = if needs_calls(req) { readers(cat, c.engine) } else { Vec::new() };
    let answers = shape.and_then(|s| at(s, "route.answers-from").or_else(|| at(s, "route.starts-at"))).and_then(text_of);
    let runs = |role: &str| words(shape.and_then(|s| at(s, &format!("pools.{role}.runs"))));
    let answering: Vec<&String> = roles.iter().filter(|r| answers.as_ref().is_some_and(|a| runs(r).contains(a))).collect();
    for role in &roles {
        let pool = doc.child("pools").child(role);
        let p = |field: &str| format!("pools.{role}.{field}");
        if !sets(&p("engine")) {
            pool.set("engine", Y::text(c.engine));
        }
        if !sets(&p("models")) {
            pool.set("models", Y::List(vec![Y::text(req.model.clone())]));
        }
        if !sets(&p("unit.devices-per-pod")) {
            pool.child("unit").set("devices-per-pod", Y::word(tp.to_string()));
        }
        if let Some(axis) = axis.as_deref().filter(|a| !sets(&p(&format!("unit.parallel.{a}")))) {
            pool.child("unit").child("parallel").set(axis, Y::word(tp.to_string()));
        }
        if let Some(reader) = readers.first()
            && (answering.is_empty() || answering.contains(&role))
            && !sets(&p("speaks.tool-calls"))
        {
            let speaks = pool.child("speaks");
            if readers.len() > 1 {
                speaks.note(format!("the engine lists {}; which one reads this model's calls is in neither record", readers.join(", ")));
            }
            speaks.set("tool-calls", Y::text(reader.clone()));
        }
        if !sets(&p("runs-on.devices")) {
            pool.child("runs-on").set("devices", Y::List(vec![Y::map(vec![("class", Y::text(c.class))])]));
        }
    }
    if let Some((line, _)) = admits {
        doc.child("route").child("admits").set("memory-under", Y::word(line.clone()));
    }
    for role in &roles {
        let path = format!("replicas.pools.{role}");
        if !sets(&path) && fills.get(&path).is_none_or(|t| t == "count-range") {
            doc.child("replicas").child("pools").set(role, Y::map(vec![("at-least", Y::word("1"))]));
        }
    }
    // A fill-in of a sort the demand says, at a place not written above.
    for (path, ty) in &fills {
        if path.starts_with("pools.") || path.starts_with("replicas.pools.") {
            continue;
        }
        let value = match ty.as_str() {
            "model-name" => Y::List(vec![Y::text(req.model.clone())]),
            "device-request" => Y::List(vec![Y::map(vec![("class", Y::text(c.class))])]),
            "engine-name" => Y::text(c.engine),
            _ => continue,
        };
        let mut at_place = &mut doc;
        let segments: Vec<&str> = path.split('.').collect();
        for s in &segments[..segments.len() - 1] {
            at_place = at_place.child(s);
        }
        at_place.set(segments[segments.len() - 1], value);
    }
    if !req.demand.promises.is_empty() {
        let promises = doc.child("promises");
        for (word, value) in &req.demand.promises {
            if word == STATISTIC {
                let (written, why) = promise_statistic(value);
                if let Some(why) = why {
                    promises.note(why);
                }
                promises.set(word, Y::text(written));
                continue;
            }
            promises.set(word, Y::text(value.clone()));
        }
        let durations = req.demand.promises.values().any(|v| pact_loader::serving::exposure::seconds(v).is_some());
        if durations && !req.demand.promises.contains_key("statistic") {
            promises.note("held at the p95, as the binding reads a demand's promises");
            promises.set("statistic", Y::text("p95"));
        }
    }
    doc
}

/// The word under a demand's promises that says which statistic they are
/// held at (an agent's `limits.measured-at`).
const STATISTIC: &str = "statistic";

/// An agent's `measured-at` as a deployment's `promises.statistic` takes it
/// (`p50 p95 p99 mean`), and why, when it is not the word itself: a
/// quantile between two is held at the next one up, never the one below,
/// and `max` — no quantile a deployment promises at — at the highest there
/// is, said so, since nothing a deployment writes keeps a maximum.
fn promise_statistic(measured_at: &str) -> (String, Option<String>) {
    match measured_at {
        "p50" | "p95" | "p99" | "mean" => (measured_at.to_string(), None),
        "p90" => ("p95".to_string(), Some("the agent's limits are measured at the p90; a deployment promises at p50, p95 or p99, so they are held at the p95, the next one up".to_string())),
        other => (
            "p99".to_string(),
            Some(format!("the agent's limits are measured at '{other}', which no deployment promises at; they are held at the p99, the highest a deployment promises at, which is less than the agent asks")),
        ),
    }
}

fn header(req: &PlanRequest, c: &Candidate, axis: Option<&str>, tp: i64) -> Vec<String> {
    let who = match (&req.demand.agent, req.demand.workspace.as_str()) {
        (Some(a), w) if !w.is_empty() => format!("the agent '{a}' of '{w}'"),
        (Some(a), _) => format!("the agent '{a}'"),
        (None, w) if !w.is_empty() => format!("'{w}'"),
        _ => "the demand".to_string(),
    };
    vec![
        format!("Drafted by `pact plan` for {} as {who} asks for it, preferring {}:", req.model, req.prefer.word()),
        format!(
            "{} on '{}', '{}' of '{}', {}.",
            c.label(),
            c.engine,
            c.class,
            c.cluster,
            axis.map_or_else(|| "one device".to_string(), |a| format!("{a} {tp}"))
        ),
        "Nothing is bound: no row's `served-by` names it, and no binding or measurement".to_string(),
        "is written. A figure under `revision.predicted` is a prediction naming the model".to_string(),
        "that worked it out, never a measurement, and is never published.".to_string(),
        "No `expects:` is written: how often requests arrive is the host's to say, and".to_string(),
        "each pool's replica count is the host's too (`at-least: 1` is only the floor).".to_string(),
    ]
}

fn version_value(v: &str) -> Y {
    if v.parse::<u64>().is_ok() { Y::word(v) } else { Y::text(v) }
}

/// The winner's draft, finished: `decided` and `revision.predicted`.
fn finish(tried: &[Tried], winner: usize) -> String {
    let t = &tried[winner];
    let d = t.draft.as_ref().expect("a winner checked, so it has a draft");
    let mut doc = d.doc.clone();
    let models: Vec<String> = ir::predictors().iter().map(ir::PredictorRow::model).collect();
    let instead: Vec<Y> = tried
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != winner)
        .map(|(_, o)| {
            Y::map(vec![
                ("value", Y::text(value(&o.considered))),
                ("because", Y::text(o.considered.because.first().cloned().unwrap_or_else(|| "it lost".to_string()))),
            ])
        })
        .collect();
    let decided = doc.child("decided");
    let uses = decided.child("uses");
    uses.set("how", Y::text("pinned"));
    uses.set("source", Y::text(format!("pact plan, predictors {}", models.join(", "))));
    if !instead.is_empty() {
        uses.set("instead-of", Y::List(instead));
    }
    if let Some(fixture) = &d.admits_from {
        decided.set(
            "route.admits.memory-under",
            Y::map(vec![
                ("how", Y::text("pinned")),
                ("source", Y::text(format!("the line the fixture '{fixture}' was checked with; the host tunes it"))),
            ]),
        );
    }
    // Each word a predictor gave both ends of, the first such model.
    let mut written: BTreeSet<String> = BTreeSet::new();
    let mut predicted = Vec::new();
    let mut notes = Vec::new();
    for s in &d.said {
        let p = &s.prediction;
        let word = p.term.strip_prefix("latency:").unwrap_or(&p.term).to_string();
        match (p.low, p.high) {
            (Some(low), Some(high)) if !written.contains(&word) => {
                written.insert(word.clone());
                predicted.push((
                    word,
                    Y::map(vec![
                        ("low", Y::text(draft_duration(low))),
                        ("high", Y::text(draft_duration(high))),
                        ("by", Y::text(p.model.clone())),
                        ("grounded", Y::word("no")),
                    ]),
                ));
            }
            (Some(low), None) => notes.push(format!(
                "{word}: at least {} by {} ({}): a floor says no high, and a prediction written here owes one",
                shown_duration(low),
                p.model,
                p.fidelity
            )),
            _ => {}
        }
    }
    if predicted.is_empty() {
        // Nothing has both ends: the floors are said, and no `revision:` is
        // written (an empty one is not a revision's plan).
        for n in notes {
            doc.note(format!("revision.predicted.{n}"));
        }
    } else {
        let revision = doc.child("revision");
        for n in notes {
            revision.note(n);
        }
        let at_predicted = revision.child("predicted");
        for (word, y) in predicted {
            at_predicted.set(&word, y);
        }
    }
    doc.block(0)
}

// ─────────────────────────────────────────────────────────── names

/// The value a candidate is weighed as, under `instead-of`.
pub(super) fn value(c: &Considered) -> String {
    let layout: Vec<String> = c.layout.iter().map(|(k, v)| format!("{k} {v}")).collect();
    match (c.engine.is_empty(), c.cluster.is_empty(), c.class.is_empty()) {
        (true, _, _) => c.package.clone(),
        (false, true, _) => format!("{} on {}", c.package, c.engine),
        (false, false, true) => format!("{} on {}, at {}", c.package, c.engine, c.cluster),
        (false, false, false) => format!("{} on {}, {} of {} ({})", c.package, c.engine, c.class, c.cluster, layout.join(", ")),
    }
}

/// (package name, version as a number where it is one, version, engine,
/// cluster, class, layout).
fn sort_key(c: &Considered) -> (String, u64, String, String, String, String, BTreeMap<String, i64>) {
    let (name, version) = c.package.rsplit_once('@').unwrap_or((c.package.as_str(), ""));
    (
        name.to_string(),
        version.parse().unwrap_or(u64::MAX),
        version.to_string(),
        c.engine.clone(),
        c.cluster.clone(),
        c.class.clone(),
        c.layout.clone(),
    )
}

/// Every package version: (name, version, package), by name then version.
fn packages<'a>(cat: &Catalogue<'a>) -> Vec<(String, String, &'a Node)> {
    let mut out = Vec::new();
    for (name, versions) in cat.all_packages().into_iter().flatten() {
        for (version, entry) in versions.node.as_map().into_iter().flatten() {
            out.push((name.clone(), version.clone(), &entry.node));
        }
    }
    out.sort_by(|a, b| (&a.0, a.1.parse::<u64>().unwrap_or(u64::MAX), &a.1).cmp(&(&b.0, b.1.parse::<u64>().unwrap_or(u64::MAX), &b.1)));
    out
}

fn names(map: Option<&pact_doc::Map>) -> Vec<String> {
    let mut v: Vec<String> = map.map(|m| m.keys().cloned().collect()).unwrap_or_default();
    v.sort();
    v
}

fn listed(items: &[String]) -> String {
    if items.is_empty() {
        "none".to_string()
    } else {
        items.join(", ")
    }
}

/// The draft's name: the model's, or the model's with `-planned` when a
/// deployment of that name exists (then `-planned-2`, …).
fn draft_name(cat: &Catalogue, model: &str) -> String {
    let taken = |n: &str| cat.deployment(n).is_some();
    if !taken(model) {
        return model.to_string();
    }
    let mut n = format!("{model}-planned");
    let mut i = 2;
    while taken(&n) {
        n = format!("{model}-planned-{i}");
        i += 1;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::promise_statistic;

    /// An agent's `measured-at` becomes a statistic a deployment's
    /// `promises.statistic` takes (S9-R1), never a lower quantile.
    ///
    /// Mutation, measured: rounding `p90` down to `p50`, or copying `max`
    /// as written (the draft would not check), fails this.
    #[test]
    fn a_measured_at_is_held_at_a_statistic_a_deployment_promises_at() {
        for word in ["p50", "p95", "p99", "mean"] {
            assert_eq!(promise_statistic(word), (word.to_string(), None));
        }
        let (p90, why) = promise_statistic("p90");
        assert_eq!(p90, "p95");
        assert!(why.is_some_and(|w| w.contains("next one up")));
        let (max, why) = promise_statistic("max");
        assert_eq!(max, "p99");
        assert!(why.is_some_and(|w| w.contains("less than the agent asks")));
    }
}
