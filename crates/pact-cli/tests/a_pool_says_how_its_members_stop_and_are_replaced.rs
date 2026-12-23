//! **What a pool says of stopping, replacing and limiting its members is what
//! each target writes, and a change to one pool restarts no other**
//! (docs/102 §8.1, §9.3): a pod names what is written for it and not the
//! revision, which is on the object that holds it; a member holding calls is
//! waited for with its engine's own command; the counts of an update are the
//! pool's; and what a process may use is written beside what it sets aside.

mod render_support;
mod serving_support;

use std::path::Path;

use render_support::{Said, render};
use serde_json::{Value, json};
use serving_support::{assert_clean, check, edited_example};

const CHAT_A: &str = "deployments/chat-a/deployment.yaml";
const PD: &str = "deployments/chat-b-pd/deployment.yaml";
const PP2: &str = "deployments/chat-pp2/deployment.yaml";
const ENGINE_A: &str = "engines/token-engine-a.yaml";
const WRITERS: &str = "  writers:\n    engine: token-engine-b\n    models: [chat-model-b]\n";
const TOGETHER: &str = "      batch.max-running: \"128\"\n";
const WAITS: &str = "before-stop: [wait-until-idle, --at, \"port:api\", --for, stop.seconds]\n";

fn said(root: &str, deployment: &str, target: &str) -> Said {
    let s = render(Path::new(root), deployment, &[target]).target(target).clone();
    assert!(s.refusals.is_empty(), "{deployment} on {target}: {:#?}", s.refusals);
    s
}

/// `chat-a` with `lines` under its pool.
fn pool(lines: &str) -> String {
    edited_example(&[(CHAT_A, TOGETHER, &format!("{TOGETHER}{lines}"))])
}

/// Every pod template of a render: a value holding `spec.containers`, beside
/// its own metadata, or a section with a `labels` of its own.
fn pods(v: &Value, at: &str, out: &mut Vec<(String, Value)>) {
    match v {
        Value::Object(m) => {
            let of_pod = |v: &Value| v.get("containers").is_some();
            if m.get("spec").is_some_and(of_pod) || m.get("template").is_some_and(of_pod) {
                out.push((at.to_string(), v.clone()));
                return;
            }
            for (k, v) in m {
                pods(v, &format!("{at}.{k}"), out);
            }
        }
        Value::Array(l) => {
            for (i, v) in l.iter().enumerate() {
                let name = v["name"].as_str().map_or_else(|| i.to_string(), str::to_string);
                pods(v, &format!("{at}.{name}"), out);
            }
        }
        _ => {}
    }
}

fn templates(s: &Said) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    for o in &s.objects {
        pods(&o["body"]["manifest"], o["name"].as_str().unwrap(), &mut out);
    }
    out
}

fn why<'a>(s: &'a Said, path: &str) -> &'a str {
    s.unrendered.iter().find(|(p, _)| p == path).map_or_else(|| panic!("{path} is not said: {:?}", s.unrendered), |(_, w)| w.as_str())
}

fn container(s: &Said) -> Value {
    templates(s)[0].1["spec"]["containers"][0].clone()
}

/// Mutation, measured: writing the revision on a pod template fails it.
#[test]
fn a_change_to_one_pool_restarts_no_other_pools_pods() {
    let was = edited_example(&[]);
    let now = edited_example(&[(PD, WRITERS, &format!("{WRITERS}    takes: {{cores: 3}}\n"))]);
    for target in ["kubernetes", "lws", "aibrix", "dynamo"] {
        let (a, b) = (templates(&said(&was, "chat-b-pd", target)), templates(&said(&now, "chat-b-pd", target)));
        assert_eq!(a.len(), b.len());
        let moved: Vec<&String> = a.iter().zip(&b).filter(|(x, y)| x.1 != y.1).map(|(x, _)| &x.0).collect();
        assert!(!moved.is_empty() && moved.len() < a.len(), "{target}: {moved:?} of {}", a.len());
        let of_writers = |p: &&String| p.contains("writers") || p.contains("decode");
        assert!(moved.iter().all(of_writers), "{target} restarts more than the pool that changed: {moved:?}");
        for (at, pod) in &a {
            let text = pod.to_string();
            assert!(!text.contains("pact/revision") && !text.contains("pact/generation"), "{target} {at}: {text}");
            assert!(text.contains("pact/contents"), "{target} {at}: {text}");
        }
    }
}

/// The revision is on every object, where `observe` reads it.
#[test]
fn every_object_carries_the_revision_it_is_for() {
    let root = edited_example(&[]);
    for target in ["kubernetes", "lws", "aibrix", "dynamo", "kserve", "llm-d"] {
        let set = render(Path::new(&root), "chat-a", if target == "llm-d" { &["lws", "llm-d"] } else { std::slice::from_ref(&target) });
        for o in &set.target(target).objects {
            let labels = &o["body"]["manifest"]["metadata"]["labels"];
            assert_eq!(labels["pact/revision"].as_str().map(str::len), Some(12), "{target}: {o:#}");
        }
    }
}

/// Weights that changed where they are restart the pods that load them.
#[test]
fn a_model_whose_files_changed_restarts_what_loads_it() {
    let was = said(&edited_example(&[]), "chat-b-pd", "dynamo");
    let now = said(&edited_example(&[("catalog.yaml", "chat-model-b weights r1", "chat-model-b weights r2")]), "chat-b-pd", "dynamo");
    for ((at, a), (_, b)) in templates(&was).iter().zip(&templates(&now)) {
        let loads = at.contains("readers") || at.contains("writers");
        assert_eq!(a != b, loads, "{at}");
    }
    let other = said(
        &edited_example(&[
            ("catalog.yaml", "moe-model-a weights r1", "moe-model-a weights r2"),
            ("catalog.yaml", "input-per-mtok: 0.40 USD", "input-per-mtok: 0.35 USD"),
        ]),
        "chat-b-pd",
        "dynamo",
    );
    assert_eq!(templates(&was), templates(&other), "a model nothing here loads, and another price");
}

/// Mutation, measured: leaving the time after the wait out of the grace
/// fails it.
#[test]
fn a_member_is_waited_for_with_its_engines_command() {
    let root = pool("    stops-within: 10m\n");
    for target in ["kubernetes", "lws", "aibrix", "dynamo", "kserve"] {
        let s = said(&root, "chat-a", target);
        let all = s.objects_text();
        assert!(all.contains(r#""preStop":{"exec":{"command":["wait-until-idle","--at","8000","--for","600"]}}"#), "{target}: {all}");
        assert!(all.contains(r#""terminationGracePeriodSeconds":630"#), "{target}: {all}");
        assert!(!s.unrendered.iter().any(|(p, _)| p.ends_with("stops-within")), "{target}");
    }
    assert!(!said(&edited_example(&[]), "chat-a", "kubernetes").objects_text().contains("preStop"), "only a pool that asks");
}

#[test]
fn a_member_that_cannot_be_waited_for_is_said_to_be_stopped() {
    let lines = format!("{TOGETHER}    stops-within: 10m\n");
    let root = edited_example(&[(CHAT_A, TOGETHER, &lines), (ENGINE_A, WAITS, "")]);
    for target in ["kubernetes", "lws", "dynamo"] {
        let s = said(&root, "chat-a", target);
        assert!(!s.objects_text().contains("preStop"));
        assert!(why(&s, "pools.together.stops-within").contains("no `before-stop:`"), "{:?}", s.unrendered);
    }
    let whole = std::fs::read_to_string(serving_support::example().join(PP2)).unwrap();
    let models = "    models: [chat-model-c]\n";
    assert!(whole.contains(models));
    let s = said(&edited_example(&[(PP2, models, &format!("{models}    stops-within: 10m\n"))]), "chat-pp2", "lws");
    assert!(!s.objects_text().contains("preStop"));
    let s = s.unrendered.iter().find(|(p, _)| p.ends_with(".stops-within")).expect("said");
    assert!(s.1.contains("answers calls on the first alone"), "{}", s.1);
}

/// Mutation, measured: leaving the two annotations off a pool's pods fails it.
#[test]
fn an_update_keeps_to_the_counts_of_its_pool() {
    let root = pool("    updates: {extra-at-most: 0, missing-at-most: 2}\n");
    let object = |target: &str, kind: &str| {
        let s = said(&root, "chat-a", target);
        assert!(!s.unrendered.iter().any(|(p, _)| p.contains(".updates")), "{target}: {:?}", s.unrendered);
        s.objects.iter().find(|o| o["kind"] == kind).unwrap()["body"]["manifest"].clone()
    };
    let counts = json!({"maxSurge": 0, "maxUnavailable": 2});
    assert_eq!(object("kubernetes", "Deployment")["spec"]["strategy"]["rollingUpdate"], counts);
    assert_eq!(object("lws", "LeaderWorkerSet")["spec"]["rolloutStrategy"]["rollingUpdateConfiguration"], counts);
    let graph = object("dynamo", "DynamoGraphDeployment");
    for c in graph["spec"]["components"].as_array().unwrap() {
        let written = c["podTemplate"]["metadata"]["annotations"].clone();
        let of_pool = c["name"] != "frontend";
        let wanted = json!({"nvidia.com/deployment-rolling-update-max-surge": "0", "nvidia.com/deployment-rolling-update-max-unavailable": "2"});
        assert_eq!(written, if of_pool { wanted } else { Value::Null }, "{c:#}");
    }
    assert!(!graph["metadata"].to_string().contains("rolling-update"));
    for target in ["aibrix", "kserve", "slurm", "bare-metal"] {
        let s = said(&root, "chat-a", target);
        assert!(s.unrendered.iter().any(|(p, _)| p.starts_with("pools.together.updates")), "{target}: {:?}", s.unrendered);
    }
}

#[test]
fn what_a_member_may_use_is_written_beside_what_it_sets_aside() {
    let root = pool("    takes: {cores: 4, memory: 8 GiB, cores-at-most: 6, memory-at-most: 12 GiB}\n");
    for target in ["kubernetes", "lws", "aibrix", "dynamo", "kserve"] {
        let all = said(&root, "chat-a", target).objects_text();
        assert!(all.contains(r#""memory":"12Gi""#) && all.contains(r#""memory":"8Gi""#), "{target}: {all}");
    }
    let c = container(&said(&root, "chat-a", "kubernetes"));
    assert_eq!((c["resources"]["limits"]["cpu"].to_string(), c["resources"]["requests"]["cpu"].to_string()), (r#""6""#.into(), r#""4""#.into()));
}

#[test]
fn a_limit_below_and_an_update_that_moves_nothing_are_refused() {
    let limit = "serving/a-limit-below-what-is-taken";
    for (lines, rule) in [
        ("    takes: {cores: 4, cores-at-most: 3}\n", limit),
        ("    takes: {memory: 8 GiB, memory-at-most: 8 GB}\n", limit),
        ("    updates: {extra-at-most: 0, missing-at-most: 0}\n", "serving/an-update-that-could-replace-nothing"),
    ] {
        let s = check(pool(lines));
        assert!(!s.ok && s.count(rule) > 0, "{lines}: {}", s.stdout);
    }
    let beside = edited_example(&[("records/render-targets/dynamo.yaml", "    memory: 2 GiB\n", "    memory: 2 GiB\n    memory-at-most: 1 GiB\n")]);
    assert!(check(beside).count(limit) > 0, "the process beside an engine");
    assert_clean(&check(pool("    takes: {cores: 4, cores-at-most: 4, memory: 8 GiB, memory-at-most: 8192 MiB}\n    updates: {extra-at-most: 1, missing-at-most: 0}\n")));
}
