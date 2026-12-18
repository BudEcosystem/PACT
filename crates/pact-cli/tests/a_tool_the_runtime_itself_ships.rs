//! `resource-kind: host-tool` — one of the tools the runtime itself ships,
//! named by `capability:` and set up by `settings:` — and a `sandbox` that says
//! how big it is, how long it may sit unused and what its programs may reach.
//!
//! Each case runs the real binary over files on disk.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn pact() -> Command {
    Command::new(env!("CARGO_BIN_EXE_pact"))
}

const CAPABILITIES: [&str; 4] = ["web-search", "web-fetch", "planner", "await"];

/// A one-agent workspace using a host tool for each capability and a sandbox,
/// with `resources/<name>.yaml` replaced where `over` says.
fn tree(name: &str, egress: &str, over: &[(&str, &str)]) -> PathBuf {
    let dst = std::env::temp_dir().join(format!("pact-host-tool-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dst);
    let mut files: Vec<(String, String)> = vec![
        (
            "workspace.yaml".into(),
            format!("name: Hosted\ndescription: A probe.\n{egress}"),
        ),
        (
            "agents/desk/agent.yaml".into(),
            format!(
                "description: Researches.\ninstructions: Research the question.\nuses: [{}, sandbox]\n",
                CAPABILITIES.join(", ")
            ),
        ),
        (
            "resources/sandbox.yaml".into(),
            "resource-kind: sandbox\ndescription: Runs code.\nengines: [python]\n\
             size: {cpus: 2, memory: 2GB}\nidle-timeout: 20m\n\
             network: {mode: filtered, allow: [api.example.com], block: [ads.example.com]}\n"
                .into(),
        ),
        (
            "tools/sandbox.yaml".into(),
            "description: Runs code.\nconnect: sandbox\n".into(),
        ),
    ];
    for cap in CAPABILITIES {
        files.push((
            format!("resources/{cap}.yaml"),
            format!(
                "resource-kind: host-tool\ncapability: {cap}\ndescription: The runtime's {cap}.\n\
                 settings:\n  max-results: 5\n"
            ),
        ));
        files.push((
            format!("tools/{cap}.yaml"),
            format!("description: The runtime's {cap}.\nconnect: {cap}\n"),
        ));
    }
    for (path, body) in over {
        files.retain(|(p, _)| p != path);
        files.push(((*path).to_string(), (*body).to_string()));
    }
    for (path, body) in files {
        let p = dst.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, body).unwrap();
    }
    dst
}

fn rules(dst: &Path) -> (i32, Vec<String>) {
    let out = pact()
        .args(["check", "--json", "--deny-warnings", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let rules = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["severity"] != "note")
        .map(|d| d["rule"].as_str().unwrap().to_string())
        .collect();
    (out.status.code().unwrap_or(-1), rules)
}

#[test]
fn every_capability_and_a_sandbox_with_every_new_line_check_clean() {
    let dst = tree("clean", "", &[]);
    assert_eq!(rules(&dst), (0, vec![]));
    let out = pact()
        .args(["show", dst.to_str().unwrap()])
        .output()
        .expect("runs");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let search = &doc["resources"]["web-search"];
    assert_eq!(search["resource-kind"], "host-tool");
    assert_eq!(search["capability"], "web-search");
    assert_eq!(search["settings"]["max-results"], 5);
    let sandbox = &doc["resources"]["sandbox"];
    assert_eq!(
        sandbox["size"],
        serde_json::json!({"cpus": 2, "memory": "2GB"})
    );
    assert_eq!(sandbox["idle-timeout"], "20m");
    assert_eq!(sandbox["network"]["mode"], "filtered");
    assert_eq!(
        sandbox["network"]["allow"],
        serde_json::json!(["api.example.com"])
    );
}

#[test]
fn a_capability_is_one_of_the_four_and_a_host_tool_names_one() {
    let unknown = "resource-kind: host-tool\ncapability: image-generation\ndescription: x.\n";
    let (code, said) = rules(&tree("unknown", "", &[("resources/planner.yaml", unknown)]));
    assert_eq!(code, 1);
    assert!(said.contains(&"schema/wrong-type".to_string()), "{said:?}");

    let none = "resource-kind: host-tool\ndescription: x.\n";
    let (code, said) = rules(&tree("none", "", &[("resources/planner.yaml", none)]));
    assert_eq!(code, 1);
    assert!(
        said.contains(&"schema/missing-companion".to_string()),
        "{said:?}"
    );
}

#[test]
fn a_tool_on_a_host_tool_writes_no_actions_and_each_line_is_on_its_own_kind() {
    let with_actions =
        "description: x.\nconnect: planner\nactions:\n  plan:\n    description: Plan.\n";
    let (_, said) = rules(&tree(
        "actions",
        "",
        &[("tools/planner.yaml", with_actions)],
    ));
    assert_eq!(
        said,
        vec!["loader/actions-the-runtime-supplies".to_string()]
    );

    let misplaced =
        "resource-kind: host-tool\ncapability: planner\ndescription: x.\nnetwork: off\n";
    let (_, said) = rules(&tree(
        "misplaced",
        "",
        &[("resources/planner.yaml", misplaced)],
    ));
    assert_eq!(said, vec!["loader/a-line-of-another-kind".to_string()]);
}

#[test]
fn a_sandboxs_size_timeout_and_network_are_held_to_their_grammar() {
    for (line, rule) in [
        (
            "idle-timeout: sometimes\n",
            "loader/not-a-length-of-time-or-never",
        ),
        (
            "size: {cpus: 2, memory: lots}\n",
            "loader/not-an-amount-of-memory",
        ),
        (
            "size: {cpus: 0, memory: 2GB}\n",
            "loader/a-room-with-no-processor",
        ),
        ("network: filtered\n", "loader/a-filter-with-nothing-in-it"),
        (
            "network: {mode: off, allow: [x.example.com]}\n",
            "loader/a-list-only-a-filter-reads",
        ),
        ("network: closed\n", "schema/wrong-type"),
    ] {
        let body = format!("resource-kind: sandbox\ndescription: x.\nengines: [python]\n{line}");
        let (code, said) = rules(&tree("grammar", "", &[("resources/sandbox.yaml", &body)]));
        assert_eq!(code, 1, "{line}: {said:?}");
        assert!(said.contains(&rule.to_string()), "{line}: {said:?}");
    }
    for line in ["idle-timeout: never\n", "network: off\n", "network: open\n"] {
        let body = format!("resource-kind: sandbox\ndescription: x.\nengines: [python]\n{line}");
        let (code, said) = rules(&tree(
            "grammar-ok",
            "",
            &[("resources/sandbox.yaml", &body)],
        ));
        assert_eq!((code, said.len()), (0, 0), "{line}: {said:?}");
    }
}

#[test]
fn the_web_and_an_open_network_are_held_to_the_boundary() {
    let (code, said) = rules(&tree("closed", "allow-egress: []\n", &[]));
    assert_eq!(code, 1);
    assert_eq!(
        said.iter()
            .filter(|r| *r == "loader/reaches-outside-the-box")
            .count(),
        3,
        "web-search, web-fetch and the filtered network; planner and await reach nothing: {said:?}"
    );
    let (code, said) = rules(&tree("granted", "allow-egress: [tools]\n", &[]));
    assert_eq!((code, said.len()), (0, 0), "{said:?}");
}
