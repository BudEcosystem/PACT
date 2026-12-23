//! **What the inference gateway writes, carries or refuses, by name**
//! (docs/102 §6.2, §9.3; plan §5.4, §8.5).
//!
//! - `route.when-the-picker-is-down` is a never field, so `failureMode` is
//!   always written: `refuse` (also when the author wrote nothing: its
//!   `absent-means`) as `FailClose`, `any-member` on a route of one pool as
//!   `FailOpen`; `any-member` on a route of two pools, and a value the record
//!   spells nothing for, are refused naming the value.
//! - A scorer the record spells nothing for is refused, naming it and the
//!   record; a scorer an operator pool serves takes the record's
//!   remote-scorer spelling, or is refused naming the pool.
//! - Admission: a part the record spells is written to the picker (`decide`'s
//!   `queued-at-most` as flow control's global cap); a part it does not
//!   (`listen`'s `sessions-at-most`) is carried by the site's gateway piece,
//!   and refused when the site runs none.
//! - A step between pools whose work kind spells no role label is refused,
//!   naming the kind.
//! - A call the record spells no path for is unrendered, with the route
//!   taking every path.
//! - `describe()` says every slot it writes, and refuses a record that lacks
//!   one, naming it.
//!
//! Mutations, measured (each made in `targets/inference_gateway.rs`, seen to
//! fail the test named, and undone):
//! - the `picker-failure-mode` write removed:
//!   `the_failure_mode_is_always_written` fails (the field is still claimed
//!   read, so only the object shows it);
//! - the `single-hop` check removed: `any_member_across_two_pools_is_refused`
//!   fails;
//! - the unspelled scorer skipped instead of refused:
//!   `an_unspelled_scorer_is_refused_by_name` fails;
//! - the operator-pool branch removed (every unspelled scorer refused as
//!   unspelled): `a_scorer_an_operator_pool_serves_takes_the_remote_scorer`
//!   fails;
//! - the admission `slot` branch dropped:
//!   `admission_is_written_where_spelled_and_carried_where_not` fails;
//! - the refusal of a kind with no role label dropped:
//!   `a_step_to_a_kind_with_no_role_label_is_refused` fails;
//! - the unspelled call left unsaid (no `unrendered` line):
//!   `a_call_with_no_spelled_path_is_unrendered_and_takes_every_path` fails;
//! - `match-path-value` taken out of `SLOTS`:
//!   `describe_says_every_slot_and_refuses_a_record_that_lacks_one` fails (and
//!   so does the foundation's
//!   `every_built_in_renderer_writes_only_what_its_record_lists`).

mod support;

use pact_render::{Body, Piece, RenderSet, Rendered, ResolvedDeployment, TargetRecord};
use pact_render::targets::inference_gateway::SLOTS;
use serde_json::{Value, json};
use support::*;

fn record_text() -> String {
    std::fs::read_to_string(repo().join("examples/serving/records/render-targets/llm-d.yaml")).unwrap()
}

fn gateway() -> &'static dyn pact_render::Renderer {
    pact_render::renderer("inference-gateway").expect("the inference gateway is built in")
}

fn alone(rd: &ResolvedDeployment, lock: &pact_render::Lock, text: &str, profile: &[Piece]) -> RenderSet {
    render(rd, lock, &[request("llm-d", gateway(), record("llm-d", text), None)], profile)
}

fn object<'a>(t: &'a Rendered, kind: &str) -> &'a Value {
    match &t.objects.iter().find(|o| o.kind == kind).unwrap_or_else(|| panic!("no {kind}: {:#?}", t.refusals)).body {
        Body::Manifest(v) => v,
        Body::Text { .. } => panic!("{kind} is text"),
    }
}

fn picker(t: &Rendered) -> Value {
    let text = object(t, "ConfigMap")["data"]["epp-config.yaml"].as_str().unwrap().to_string();
    let span = pact_diag::Span::whole_file("epp-config.yaml");
    pact_doc::parse_yaml(&text, &span.file).unwrap().to_json()
}

/// Set the value of field `path` as the fields table holds it.
fn set_field(rd: &mut ResolvedDeployment, path: &str, value: Value) {
    let f = rd.fields.iter_mut().find(|f| f.path == path).unwrap_or_else(|| panic!("no field {path}"));
    f.value = value;
}

/// The refusals of the gateway target, of any rule, about `path`.
fn about<'a>(t: &'a Rendered, path: &str) -> Vec<&'a pact_render::Refusal> {
    t.refusals.iter().filter(|r| r.path.as_deref() == Some(path)).collect()
}

#[test]
fn the_failure_mode_is_always_written() {
    // chat-a writes no `when-the-picker-is-down`: its absent-means is `refuse`.
    let (rd, lock) = compile(&example(), "chat-a");
    let f = rd.field("route.when-the-picker-is-down").unwrap();
    assert_eq!((f.origin.as_str(), f.value.clone()), ("absent-means", json!("refuse")));
    let set = alone(&rd, &lock, &record_text(), &every_piece());
    let t = &set.targets[0];
    assert!(about(t, "route.when-the-picker-is-down").is_empty(), "{:#?}", t.refusals);
    assert_eq!(object(t, "InferencePool")["spec"]["endpointPickerRef"]["failureMode"], "FailClose");
    assert!(t.reads.iter().any(|r| r == "route.when-the-picker-is-down"));

    // `any-member` on a route that goes to one pool: the gateway's own pick.
    let mut one = rd.clone();
    set_field(&mut one, "route.when-the-picker-is-down", json!("any-member"));
    let set = alone(&one, &lock, &record_text(), &every_piece());
    assert_eq!(object(&set.targets[0], "InferencePool")["spec"]["endpointPickerRef"]["failureMode"], "FailOpen");

    // A value the record spells nothing for is refused, naming it.
    let mut queue = rd.clone();
    set_field(&mut queue, "route.when-the-picker-is-down", json!("queue"));
    let set = alone(&queue, &lock, &record_text(), &every_piece());
    let refused = about(&set.targets[0], "route.when-the-picker-is-down");
    assert!(refused.iter().any(|r| r.fact.contains("'queue'") && r.wanted.contains("picker-down.queue")), "{refused:#?}");
}

#[test]
fn any_member_across_two_pools_is_refused() {
    let (mut rd, lock) = compile(&example(), "chat-b-pd");
    set_field(&mut rd, "route.when-the-picker-is-down", json!("any-member"));
    let set = alone(&rd, &lock, &record_text(), &every_piece());
    let refused = about(&set.targets[0], "route.when-the-picker-is-down");
    assert!(
        refused.iter().any(|r| r.fact.contains("'any-member'") && r.fact.contains("'writers'")),
        "the gateway's own pick cannot follow a request on to the writers: {refused:#?}"
    );
}

#[test]
fn an_unspelled_scorer_is_refused_by_name() {
    let (rd, lock) = compile(&example(), "chat-b-pd");
    let text = record_text().replace("    kv-transfer-cost: {plugin-type: topology-affinity-scorer, needs: topology-extractor}\n", "");
    assert_ne!(text, record_text());
    let set = alone(&rd, &lock, &text, &every_piece());
    let refused = about(&set.targets[0], "route.chooses-by.kv-transfer-cost");
    let r = refused.first().unwrap_or_else(|| panic!("{:#?}", set.targets[0].refusals));
    assert_eq!(r.rule, "serving/a-target-that-cannot-carry-it");
    assert!(r.fact.contains("'kv-transfer-cost'") && r.fact.contains("records/render-targets/llm-d.yaml"), "{r:#?}");
    assert!(r.at.as_deref().is_some_and(|a| a.starts_with("packages/pd-split/2/package.yaml:")), "at the line that chose it: {r:#?}");
    // The other scorers are still written; nothing is guessed for this one.
    let t = &set.targets[0];
    assert!(t.objects.iter().all(|o| match &o.body {
        Body::Manifest(v) => !v.to_string().contains("topology-affinity-scorer"),
        Body::Text { .. } => true,
    }));
}

#[test]
fn a_scorer_an_operator_pool_serves_takes_the_remote_scorer() {
    // A scorer `judge` served by an operator pool: a work of that name a pool
    // runs (here `readers`, for the test).
    let (mut rd, lock) = compile(&example(), "chat-b-pd");
    let mut judge = rd.work("read-prompt").unwrap().clone();
    judge.name = "judge".into();
    judge.kind = Some("score".into());
    judge.pools = vec!["readers".into()];
    rd.works.push(judge);
    let mut chooser = rd.route.choosers[0].clone();
    chooser.scorer = "judge".into();
    chooser.at = None;
    chooser.weight = Some(2.0);
    rd.route.choosers.push(chooser);

    let set = alone(&rd, &lock, &record_text(), &every_piece());
    let refused = about(&set.targets[0], "route.chooses-by.judge");
    assert!(
        refused.iter().any(|r| r.fact.contains("operator pool 'readers'") && r.wanted.contains("remote-scorer")),
        "{:#?}",
        set.targets[0].refusals
    );

    let with_remote = record_text().replace(
        "    single-handler: {plugin-type: single-profile-handler}\n",
        "    single-handler: {plugin-type: single-profile-handler}\n    remote-scorer: {plugin-type: remote-scorer-for-tests, pool-parameter: pool}\n",
    );
    let set = alone(&rd, &lock, &with_remote, &every_piece());
    let t = &set.targets[0];
    assert!(about(t, "route.chooses-by.judge").is_empty(), "{:#?}", t.refusals);
    let p = picker(t);
    let plugin = p["plugins"].as_array().unwrap().iter().find(|x| x["name"] == "judge").cloned().unwrap();
    assert_eq!(plugin, json!({"name": "judge", "type": "remote-scorer-for-tests", "parameters": {"pool": "chat-b-pd-readers"}}));
    let weights: Vec<&Value> = p["schedulingProfiles"][0]["plugins"].as_array().unwrap().iter().filter(|r| r["pluginRef"] == "judge").map(|r| &r["weight"]).collect();
    assert_eq!(weights, [&json!(2)]);
}

#[test]
fn admission_is_written_where_spelled_and_carried_where_not() {
    // decide: `admits: {queued-at-most: 128}` → flow control's global cap.
    let (rd, lock) = compile(&example(), "decide");
    let set = alone(&rd, &lock, &record_text(), &every_piece());
    let t = &set.targets[0];
    assert!(t.refusals.iter().all(|r| !r.path.as_deref().unwrap_or("").starts_with("route")), "{:#?}", t.refusals);
    let p = picker(t);
    assert_eq!(p["flowControl"]["maxRequests"], "128");
    assert_eq!(p["featureGates"], json!(["flowControl"]));
    assert!(t.reads.iter().any(|r| r == "route.admits.queued-at-most"));

    // listen: `sessions-at-most` has no setting of the picker: the site's
    // gateway piece carries it.
    let (rd, lock) = compile(&example(), "listen");
    let set = alone(&rd, &lock, &record_text(), &every_piece());
    let t = &set.targets[0];
    assert!(t.carried.iter().any(|c| c.path == "route.admits.sessions-at-most" && c.by == Piece::Gateway), "{:#?}", t.carried);
    assert!(picker(t).get("featureGates").is_none(), "nothing gated: {}", picker(t));

    // A site that runs no piece able to carry it: refused, by name.
    let set = alone(&rd, &lock, &record_text(), &[Piece::Walker, Piece::EngineAgent, Piece::Controller, Piece::Observer]);
    let refused = about(&set.targets[0], "route.admits.sessions-at-most");
    assert!(refused.iter().any(|r| r.fact.contains("'route.admits.sessions-at-most'")), "{:#?}", set.targets[0].refusals);
}

#[test]
fn a_step_to_a_kind_with_no_role_label_is_refused() {
    let (rd, lock) = compile(&example(), "chat-b-pd");
    let text = record_text().replace("    decode: {role-label: \"llm-d.ai/role\", role-value: decode}\n", "");
    assert_ne!(text, record_text());
    let set = alone(&rd, &lock, &text, &every_piece());
    let refused = about(&set.targets[0], "pools.writers.runs");
    assert!(refused.iter().any(|r| r.fact.contains("'decode'") && r.fact.contains("'writers'")), "{:#?}", set.targets[0].refusals);
    assert!(
        !set.targets[0].wanted_pod_labels.iter().any(|l| l.pool == "writers"),
        "no label is asked for a pool the picker cannot tell apart"
    );
}

#[test]
fn a_call_with_no_spelled_path_is_unrendered_and_takes_every_path() {
    // picture: `api: images`, which the record spells no path for.
    let (rd, lock) = compile(&example(), "picture");
    let set = alone(&rd, &lock, &record_text(), &every_piece());
    let t = &set.targets[0];
    assert!(t.unrendered.iter().any(|u| u.path == "route.api" && u.why.contains("'images'")), "{:#?}", t.unrendered);
    assert_eq!(object(t, "HTTPRoute")["spec"]["rules"][0]["matches"][0]["path"], json!({"type": "PathPrefix", "value": "/"}));
}

#[test]
fn describe_says_every_slot_and_refuses_a_record_that_lacks_one() {
    let rec: TargetRecord = record("llm-d", &record_text());
    let d = gateway().describe(&rec).unwrap_or_else(|r| panic!("{r:#?}"));
    let mut listed: Vec<&String> = rec.slots.keys().collect();
    listed.sort();
    let mut said: Vec<&String> = d.slots.iter().collect();
    said.sort();
    assert_eq!(said, listed, "describe() says exactly the record's slots");
    assert_eq!(d.slots.len(), SLOTS.len());
    assert_eq!(d.objects, ["pool", "picker-config-map", "picker-config", "route", "picker-deployment", "picker-service"]);

    let lacking = record_text().replace("  picker-failure-mode:\n", "  picker-failure-mode-gone:\n");
    let refused = gateway().describe(&record("llm-d", &lacking)).unwrap_err();
    assert!(refused.iter().any(|r| r.fact.contains("'picker-failure-mode'")), "{refused:#?}");
}

/// What the gateway itself refuses: a set with no workload target refuses the
/// pools' fields too, which these tests are not about.
fn of_the_route(t: &Rendered) -> Vec<&pact_render::Refusal> {
    t.refusals.iter().filter(|r| r.path.as_deref().is_some_and(|p| p.starts_with("route"))).collect()
}

/// Mutation, measured: one route per start pool fails this.
#[test]
fn two_pools_a_request_may_start_at_are_behind_one_route() {
    let dir = fresh("two-starts");
    copy_tree(&repo().join("examples/serving"), &dir);
    let file = dir.join("deployments/embed-items/deployment.yaml");
    let text = std::fs::read_to_string(&file).unwrap();
    let from = text.find("  encoders:\n").unwrap();
    let to = text.find("route:\n").unwrap();
    let second = text[from..to].replacen("encoders", "second", 1);
    let bounds = "    encoders: {at-least: 1, at-most: 8, follows: queue-depth}\n";
    let text = format!("{}{second}{}", &text[..to], &text[to..]).replace(bounds, &format!("{bounds}{}", bounds.replace("encoders", "second")));
    std::fs::write(&file, text).unwrap();
    let c = checked(&as_utf8(&dir));
    assert!(!c.diags.has_errors(), "{}", c.diags.render());
    let (rd, lock) = compile(&c, "embed-items");
    let set = alone(&rd, &lock, &record_text(), &every_piece());
    let t = &set.targets[0];
    assert!(of_the_route(t).is_empty(), "{:#?}", t.refusals);
    assert_eq!(t.objects.iter().filter(|o| o.kind == "InferencePool").count(), 2);
    assert_eq!(t.objects.iter().filter(|o| o.kind == "HTTPRoute").count(), 1);
    let rules = object(t, "HTTPRoute")["spec"]["rules"].as_array().unwrap().clone();
    assert_eq!(rules.len(), 1);
    let named: Vec<&str> = rules[0]["backendRefs"].as_array().unwrap().iter().filter_map(|b| b["name"].as_str()).collect();
    assert_eq!(named, ["embed-items-encoders", "embed-items-second"]);
}

/// Mutation, measured: a group for each start work, not each start pool,
/// fails the first half; letting starts on different pools share the route
/// fails the second.
#[test]
fn several_start_works_render_only_on_the_same_pools() {
    let (mut rd, lock) = compile(&example(), "chat-a");
    rd.route.also_starts_at = vec!["write-answer".to_string()];
    let set = alone(&rd, &lock, &record_text(), &every_piece());
    assert!(of_the_route(&set.targets[0]).is_empty(), "{:#?}", set.targets[0].refusals);
    assert_eq!(set.targets[0].objects.iter().filter(|o| o.kind == "HTTPRoute").count(), 1);
    let twice = |r: &&pact_render::Refusal| r.rule == "serving/an-object-written-twice";
    assert_eq!(set.targets[0].refusals.iter().filter(twice).count(), 0, "{:#?}", set.targets[0].refusals);

    let (mut rd, lock) = compile(&example(), "chat-b-pd");
    let last = rd.route.answers_from.clone().unwrap();
    rd.route.also_starts_at = vec![last];
    let set = alone(&rd, &lock, &record_text(), &every_piece());
    assert_eq!(about(&set.targets[0], "route.also-starts-at").len(), 1, "{:#?}", set.targets[0].refusals);
}

/// Two deployments on one gateway are told apart by the name a caller gives:
/// in the header the record names, in the host name, or both.
#[test]
fn the_route_takes_only_the_calls_that_name_its_deployment() {
    let (rd, lock) = compile(&example(), "chat-a");
    let set = alone(&rd, &lock, &record_text(), &every_piece());
    let route = object(&set.targets[0], "HTTPRoute");
    assert_eq!(route["spec"]["rules"][0]["matches"][0]["headers"], json!([{"name": "x-deployment", "value": "chat-a"}]));
    assert!(route["spec"].get("hostnames").is_none());
    let hosts = record_text().replace("match: {header: x-deployment}", "match: {host-ends-with: models.example}");
    let set = alone(&rd, &lock, &hosts, &every_piece());
    let route = object(&set.targets[0], "HTTPRoute");
    assert_eq!(route["spec"]["hostnames"], json!(["chat-a.models.example"]));
    assert!(route["spec"]["rules"][0]["matches"][0].get("headers").is_none());
}

/// A workload target that chooses the member itself has the route go to its
/// own Service, with no pool and no picker to choose a second time.
#[test]
fn a_route_to_a_service_brings_no_picker() {
    let (rd, lock) = compile(&example(), "chat-a");
    let to = |backend: &str| record_text().replace("    match: {header: x-deployment}\n", &format!("    match: {{header: x-deployment}}\n    backend: {backend}\n"));
    for (one_for, ends_with, name) in [("deployment", "-frontend", "chat-a-frontend"), ("pool", "", "chat-a-together")] {
        let text = to(&format!("{{kind: Service, one-for: {one_for}, ends-with: \"{ends_with}\", port: \"8000\"}}"));
        let set = alone(&rd, &lock, &text, &every_piece());
        let t = &set.targets[0];
        assert_eq!(t.objects.iter().map(|o| o.kind.as_str()).collect::<Vec<_>>(), ["HTTPRoute"], "{:#?}", t.refusals);
        let route = object(t, "HTTPRoute");
        assert_eq!(route["spec"]["rules"][0]["backendRefs"], json!([{"kind": "Service", "name": name, "port": 8000}]));
        // What only a picker would do is not said to be done.
        assert!(!t.reads.iter().any(|r| r.starts_with("route.chooses-by") || r.starts_with("route.admits")), "{:?}", t.reads);
    }
    let set = alone(&rd, &lock, &to("{kind: Service}"), &every_piece());
    assert!(!about(&set.targets[0], "route.starts-at").is_empty(), "a Service with no port is refused");
}
