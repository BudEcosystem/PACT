//! **A sentence restarts nothing** (docs/102 §8.1): a revision is written on
//! every object, so an edit that changes nothing of what runs — a `description:`,
//! the load a deployment `expects:` — leaves the revision, the lock and every
//! rendered object as they were. An edit of what runs moves all three.

mod serving_support;

use serving_support::*;

const CHAT_A: &str = "deployments/chat-a/deployment.yaml";

fn printed(root: &str, args: &[&str]) -> String {
    let path = format!("{root}/deployments/chat-a");
    let mut all = vec![args[0], path.as_str()];
    all.extend(&args[1..]);
    let r = run_in(None, &all);
    assert_eq!(r.code, 0, "{}", r.stderr);
    r.stdout
}

fn rendered(root: &str) -> String {
    printed(root, &["render", "--target", "lws", "--target", "llm-d"])
}

#[test]
fn a_description_and_the_expected_load_move_no_pod() {
    let was = rendered(&edited_example(&[]));
    let reworded = edited_example(&[
        (CHAT_A, "description: chat-model-a on one pool", "description: One pool, said another way, holds chat-model-a on one"),
        (CHAT_A, "arrivals: {per-second: 5", "arrivals: {per-second: 6"),
        ("engines/token-engine-a.yaml", "description: A token engine", "description: An engine for tokens"),
        ("clusters/site-a/cluster.yaml", "description: ", "description: Reworded. "),
    ]);
    assert_eq!(rendered(&reworded), was);
    let started = edited_example(&[(CHAT_A, "batch.max-running: \"128\"", "batch.max-running: \"64\"")]);
    assert_ne!(rendered(&started), was, "what the engine starts with is another revision");
}

#[test]
fn a_lock_stays_fresh_over_a_reworded_sentence() {
    let root = edited_example(&[]);
    let locked = run_in(None, &["check", "--lock", &format!("{root}/deployments/chat-a")]);
    assert_eq!(locked.code, 0, "{}", locked.stderr);
    let edit = |from: &str, to: &str| {
        let file = format!("{root}/{CHAT_A}");
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains(from));
        std::fs::write(&file, text.replacen(from, to, 1)).unwrap();
    };
    edit("description: chat-model-a", "description: Reworded, chat-model-a");
    rendered(&root);
    edit("batch.max-running: \"128\"", "batch.max-running: \"64\"");
    let r = run_in(None, &["render", &format!("{root}/deployments/chat-a"), "--target", "lws"]);
    assert_ne!(r.code, 0, "a lock over other settings is stale");
    assert!(r.stderr.contains("serving/a-stale-lock"), "{}", r.stderr);
}
