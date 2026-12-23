//! What a target is written holds only what it can do there, and says the
//! rest: a health check where something answers it, the program an image
//! starts where the target names it, one line per value, whole devices where
//! a share cannot be asked for, and what another deployment on the same
//! gateway or machine takes.

mod serving_support;
use serving_support::*;

use std::collections::BTreeMap;
use std::path::Path;

const ENGINE: &str = "engines/token-engine-a.yaml";
const IMAGE: &str = "image: {ref: \"registry.example/token-engine-a:1.4\", command: [/usr/bin/token-engine-a]}";

/// Render `deployment` of the catalogue at `root`; the run and every file
/// written, by its path below the folder.
fn files(root: &str, deployment: &str, targets: &[&str]) -> (Run, BTreeMap<String, String>) {
    let to = fresh("rendered").join("out");
    let (dep, out) = (format!("{root}/deployments/{deployment}"), to.to_string_lossy().into_owned());
    let mut args = vec!["render", dep.as_str(), "--to", out.as_str()];
    for t in targets {
        args.extend(["--target", t]);
    }
    let r = run_in(None, &args);
    let mut held = BTreeMap::new();
    fn walk(at: &Path, root: &Path, out: &mut BTreeMap<String, String>) {
        for e in std::fs::read_dir(at).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, root, out);
            } else {
                let name = p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
                out.insert(name, std::fs::read_to_string(&p).unwrap());
            }
        }
    }
    walk(&to, &to, &mut held);
    (r, held)
}

/// Only the first machine of a unit answers on the API's port, so only it
/// has a check that would restart it when nothing answers there.
///
/// Mutation, measured: `watchdog` written whatever `answers` says gives
/// rank 1 a check nothing can pass.
#[test]
fn a_machine_nobody_calls_has_no_health_check() {
    let (r, held) = files(&example().to_string_lossy(), "chat-pp2", &["bare-metal"]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    let unit = |rank: &str| held.iter().find(|(f, _)| f.ends_with(&format!("rank{rank}.service"))).map(|(_, t)| t.clone()).unwrap();
    assert!(unit("0").contains("--health-cmd"), "{}", unit("0"));
    assert!(!unit("1").contains("--health"), "{}", unit("1"));
}

/// Mutation, measured: the job script written with no program when the
/// engine names none fails the second half; the program left out fails the
/// first.
#[test]
fn a_job_starts_the_program_its_image_holds() {
    let (r, held) = files(&example().to_string_lossy(), "chat-pp2", &["slurm"]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(held.values().any(|t| t.contains("/usr/bin/token-engine-a")), "{:?}", held.keys());
    let none = edited_example(&[(ENGINE, IMAGE, "image: {ref: \"registry.example/token-engine-a:1.4\"}")]);
    let (r, _) = files(&none, "chat-pp2", &["slurm"]);
    assert_eq!(r.code, 1, "{}", r.stdout);
    assert!(r.stderr.contains("names no program its build starts"), "{}", r.stderr);
}

/// Mutations, measured: `breaks_a_line` answering `false` writes the second
/// line; `image` taking any text writes the semicolon.
#[test]
fn a_value_stays_on_its_own_line() {
    let text = std::fs::read_to_string(example().join(ENGINE)).unwrap();
    let env = if text.contains("\nenv:\n") {
        (ENGINE, "\nenv:\n", "\nenv:\n  NOTE: \"one\\nExecStartPre=/bin/true\"\n")
    } else {
        (ENGINE, "\nimage:", "\nenv: {NOTE: \"one\\nExecStartPre=/bin/true\"}\nimage:")
    };
    let (r, _) = files(&edited_example(&[env]), "chat-pp2", &["bare-metal"]);
    assert_eq!(r.code, 1, "{}", r.stdout);
    assert!(r.stderr.contains("serving/a-value-that-would-write-a-second-line"), "{}", r.stderr);

    let shell = edited_example(&[(ENGINE, "token-engine-a:1.4\"", "token-engine-a:1.4;reboot\"")]);
    let (r, _) = files(&shell, "chat-pp2", &["bare-metal"]);
    assert_eq!(r.code, 1, "{}", r.stdout);
    assert!(r.stderr.contains("which is no image reference"), "{}", r.stderr);
}

/// A target that hands out whole devices says the share is not asked for,
/// and refuses where whole ones pass the most the deployment may take.
///
/// Mutation, measured: `shares` returning at once says nothing and refuses
/// nothing.
#[test]
fn a_share_nobody_asks_for_is_said() {
    const D: &str = "deployments/rerank-items/deployment.yaml";
    const SHARE: (&str, &str, &str) = ("clusters/site-a/cluster.yaml", "    on-system:\n      kubernetes: {share-memory-as: example.com/accelerator-memory, share-memory-in: MiB}\n", "");
    let whole = edited_example(&[SHARE]);
    for target in ["lws", "kserve", "slurm", "bare-metal"] {
        let r = run_in(None, &["render", &format!("{whole}/deployments/rerank-items"), "--target", target]);
        assert!(r.stdout.contains("a share of a device is not asked for"), "{target}: {}\n{}", r.stdout, r.stderr);
    }
    let four = edited_example(&[SHARE, (D, "rankers: {at-least: 1, at-most: 4, follows: queue-depth}", "rankers: {at-least: 4, at-most: 4, follows: queue-depth}\n  devices-at-most: 1")]);
    let (r, _) = files(&four, "rerank-items", &["lws"]);
    assert_eq!(r.code, 1, "{}", r.stdout);
    assert!(r.stderr.contains("take 4 devices"), "{}", r.stderr);
}

/// Two deployments of one cluster and one API write the same match on one
/// gateway: said on stderr and in what the target `loses`.
///
/// Mutation, measured: `same_route` answering `None` says neither.
#[test]
fn two_routes_that_take_the_same_calls_are_said() {
    let route = |root: &str| run_in(None, &["render", &format!("{root}/deployments/chat-b-pd"), "--target", "lws", "--target", "llm-d"]);
    // The example's record says how a caller names the one it wants.
    let apart = route(&example().to_string_lossy());
    assert!(apart.code == 0 && !apart.stderr.contains("note:"), "{}", apart.stderr);
    let r = route(&edited_example(&[("records/render-targets/llm-d.yaml", "    match: {header: x-deployment}\n", "")]));
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(r.stderr.contains("note: the route 'chat-b-pd' writes takes every call"), "{}", r.stderr);
    assert!(r.stderr.contains("'moe-pd'"), "{}", r.stderr);
    let loses = r.json()["targets"].as_array().unwrap().iter().find(|t| t["target"] == "llm-d").unwrap()["loses"].to_string();
    assert!(loses.contains("so would the route of"), "{loses}");
}

/// Placement by machine and port is for one deployment alone, and the
/// render says so. Mutation, measured: the records' line taken out fails it.
#[test]
fn a_placement_says_it_knows_no_other_deployment() {
    for (target, says) in [("bare-metal", "placed for this deployment alone"), ("slurm", "this deployment alone")] {
        let r = run_in(None, &["render", &format!("{}/deployments/chat-pp2", example().display()), "--target", target]);
        assert_eq!(r.code, 0, "{}", r.stderr);
        assert!(r.json()["targets"][0]["loses"].to_string().contains(says), "{target}: {}", r.json()["targets"][0]["loses"]);
    }
}

/// The folder a render wrote is what it is read back from.
///
/// Mutation, measured: not knowing the endpoints file refuses the folder.
#[test]
fn a_rendered_folder_reads_back() {
    for target in ["bare-metal", "slurm"] {
        let root = example().to_string_lossy().into_owned();
        let to = fresh("rendered").join("out");
        let dep = format!("{root}/deployments/chat-pp2");
        let r = run_in(None, &["render", &dep, "--target", target, "--to", &to.to_string_lossy()]);
        assert_eq!(r.code, 0, "{}", r.stderr);
        let r = run_in(None, &["observe", &dep, "--target", target, "--objects", &to.join(target).to_string_lossy(), "--json"]);
        assert_eq!(r.code, 0, "{target}: {}", r.stderr);
        assert!(!r.json()["units"].as_array().unwrap().is_empty() || target == "slurm", "{target}: {}", r.stdout);
    }
}
