//! Shared by the eval gate's tests (slice S9): the refund desk bound to
//! `chat-model-b` (`tests/trees/serving-gate`), revision r1 of `chat-b-pd`
//! running (`examples/serving` itself, compiled and stored in an observed
//! state), a target revision laid over the tree, and the gate's decision,
//! report and key over them; verdicts written into the catalogue as a gate
//! run would file them (simulated: nothing is run).
//!
//! A test that includes this module includes `support` beside it
//! (`crates/pact-control/tests/support/mod.rs`).
#![allow(dead_code)]

use camino::Utf8PathBuf;
use pact_control::change::plan::{Options, plan_with};
use pact_control::change::{self, Diff, Plan, PlanInput};
use pact_control::gate::{self, GateDecision, GateInput, VerdictKey};
use pact_control::observed::Observed;
use pact_doc::Node;
use pact_loader::serving::Checked;
use pact_loader::serving::lock::Lock;
use pact_loader::serving::resolved::ResolvedDeployment;

use super::support;

/// The deployment every scene changes.
pub const DEPLOYMENT: &str = "chat-b-pd";
/// The fixture tree.
pub const TREE: &str = "serving-gate";
/// The binding the tree commits.
pub const BINDING: &str = "bindings/refund-desk.yaml";
/// The target revision's file in a scene.
pub const TARGET: &str = "deployments/chat-b-pd/deployment.yaml";
/// The targets a plan is rendered on: none. Where the gate goes in the plan
/// does not depend on a target, and no render target of the worked
/// catalogue carries a number format other than the checkpoint's yet
/// (every renderer refuses `pools.<p>.precision.weights: fp8` with
/// `serving/a-target-that-cannot-carry-it`), so a rendered r2 would be refused
/// before its gate (S9-done, "left").
pub const TARGETS: [&str; 0] = [];

/// `examples/refund-desk`, loaded as `pact` loads a tree; clean.
pub fn refund_desk() -> Node {
    let root = Utf8PathBuf::from_path_buf(support::repo().join("examples/refund-desk")).unwrap();
    let mut d = pact_diag::Diagnostics::new();
    let node = pact_loader::Loader::new(root.clone())
        .load(&root, &mut d)
        .expect("the refund desk loads");
    assert!(!d.has_errors(), "{}", d.render());
    node
}

/// The revision written in the tree (r2, the writers in fp8) put back to
/// the worked deployment's own lines: r1.
pub const FP8: (&str, &str, &str) = (TARGET, "    precision: {weights: fp8}\n", "");

/// One change of `chat-b-pd`: what runs, the target, and the catalogue the
/// target is checked in.
pub struct Scene {
    pub deployment: String,
    pub dir: Utf8PathBuf,
    pub checked: Checked,
    pub rd: ResolvedDeployment,
    pub lock: Lock,
    pub observed: Observed,
    /// What runs, as compiled.
    pub running: (ResolvedDeployment, Lock),
}

/// Compile `deployment` of the tree laid over `examples/serving` with
/// `changes`; it must check clean.
fn compiled(
    deployment: &str,
    changes: &[(&str, &str, &str)],
) -> (Utf8PathBuf, Checked, ResolvedDeployment, Lock) {
    let dir = support::overlay(TREE, changes);
    let checked = support::checked(&dir);
    assert!(!checked.diags.has_errors(), "{}", checked.diags.render());
    let (rd, lock) = support::compile(&checked, deployment);
    (dir, checked, rd, lock)
}

impl Scene {
    /// r1 is the tree with `running` applied (with [`FP8`], the worked
    /// deployment), observed at its floor; the target is the tree with
    /// `target` applied.
    pub fn new(running: &[(&str, &str, &str)], target: &[(&str, &str, &str)]) -> Scene {
        Scene::of(DEPLOYMENT, running, target)
    }

    /// [`Scene::new`] for another deployment of the catalogue.
    pub fn of(
        deployment: &str,
        running: &[(&str, &str, &str)],
        target: &[(&str, &str, &str)],
    ) -> Scene {
        let (_, _, r1, l1) = compiled(deployment, running);
        let observed = support::running(&r1, &l1, &[("gpu-80g", 16, 32)]);
        let (dir, checked, rd, lock) = compiled(deployment, target);
        Scene {
            deployment: deployment.to_string(),
            dir,
            checked,
            rd,
            lock,
            observed,
            running: (r1, l1),
        }
    }

    /// r1 (the worked deployment) running, r2 (the tree: fp8 writers) the
    /// target: doc 101 phase 4's acceptance.
    pub fn fp8() -> Scene {
        Scene::new(&[FP8], &[])
    }

    /// Write `text` as the catalogue file `file` and check the catalogue
    /// again (it must stay clean); the target is compiled again.
    pub fn write(&mut self, file: &str, text: &str) {
        let path = self.dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        self.reload();
    }

    /// Replace `from` by `to` in the catalogue file `file`, and reload.
    pub fn edit(&mut self, file: &str, from: &str, to: &str) {
        let path = self.dir.join(file);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(from), "{file} holds {from:?}");
        std::fs::write(&path, text.replacen(from, to, 1)).unwrap();
        self.reload();
    }

    pub fn reload(&mut self) {
        self.checked = support::checked(&self.dir);
        assert!(
            !self.checked.diags.has_errors(),
            "{}",
            self.checked.diags.render()
        );
        let (rd, lock) = support::compile(&self.checked, &self.deployment);
        self.rd = rd;
        self.lock = lock;
    }

    /// The diff over what is observed (the foundation's signature).
    pub fn diff(&self) -> Diff {
        change::diff(&self.rd, &self.lock, &self.observed)
    }

    fn with_input<T>(&self, restores: Option<&str>, f: impl FnOnce(&GateInput) -> T) -> T {
        let cat = self.checked.catalogue();
        let diff = self.diff();
        let input = GateInput {
            cat: &cat,
            target: &self.rd,
            lock: &self.lock,
            diff: &diff,
            observed: &self.observed,
            restores,
        };
        f(&input)
    }

    /// The decision anyone may read.
    pub fn decide(&self) -> GateDecision {
        self.with_input(None, gate::decide::decide)
    }

    /// The decision `workspace`'s owner reads.
    pub fn report(&self, workspace: &str) -> GateDecision {
        self.with_input(None, |i| gate::decide::report(i, workspace))
    }

    /// The key the target's run is filed under.
    pub fn key(&self) -> VerdictKey {
        self.with_input(None, gate::decide::key)
            .expect("a workspace is in play")
    }

    /// The key the revision running now was gated under, in this catalogue
    /// as it is now.
    pub fn running_key(&self) -> VerdictKey {
        let cat = self.checked.catalogue();
        let diff = self.diff();
        let input = GateInput {
            cat: &cat,
            target: &self.running.0,
            lock: &self.running.1,
            diff: &diff,
            observed: &self.observed,
            restores: None,
        };
        gate::decide::key(&input).expect("a workspace is in play")
    }

    /// File a passing full, dark verdict of the revision running now for
    /// every workspace bound now: what runs was gated, so a fact of the
    /// change, not a binding nobody ran, decides the gate.
    pub fn pass_running(&mut self) {
        let key = self.running_key();
        let ws: Vec<String> = key.suites.keys().cloned().collect();
        let results: Vec<(&str, bool, &[&str])> =
            ws.iter().map(|w| (w.as_str(), true, &[][..])).collect();
        self.verdict("running", &key, "full", true, &results);
    }

    /// The key computed for a rollback that restores `restores`.
    pub fn key_restoring(&self, restores: &str) -> Option<VerdictKey> {
        self.with_input(Some(restores), gate::decide::key)
    }

    /// File a verdict `verdicts/<name>.yaml` under `key`: `gate` (`full` or
    /// `smoke`), `dark`, and per workspace `(name, passed, failed cases)`.
    pub fn verdict(
        &mut self,
        name: &str,
        key: &VerdictKey,
        gate: &str,
        dark: bool,
        results: &[(&str, bool, &[&str])],
    ) {
        let text = verdict_yaml(key, gate, dark, results);
        self.write(&format!("verdicts/{name}.yaml"), &text);
    }

    /// The plan of the change with `decision` as its gate, rendered on
    /// [`TARGETS`] at the generation above the observed one.
    pub fn plan(&mut self, decision: &GateDecision) -> Plan {
        self.rd.revision.generation = Some(change::plan::generation_of(&self.observed));
        let renders = support::render(&self.rd, &self.lock, &self.checked, &TARGETS);
        let diff = self.diff();
        let input = PlanInput {
            target: &self.rd,
            lock: &self.lock,
            renders: &renders,
            observed: &self.observed,
            diff: &diff,
            gate: decision,
        };
        plan_with(&input, &Options::default())
    }
}

/// A verdict record's text.
pub fn verdict_yaml(
    key: &VerdictKey,
    gate: &str,
    dark: bool,
    results: &[(&str, bool, &[&str])],
) -> String {
    let mut out = String::from("# A simulated gate run, filed by a test.\nkey:\n");
    out.push_str(&format!(
        "  revision: \"{}\"\n  bound-set: \"{}\"\n",
        key.revision, key.bound_set
    ));
    if !key.suites.is_empty() {
        out.push_str("  suites:\n");
        for (w, d) in &key.suites {
            out.push_str(&format!("    {w}: \"{d}\"\n"));
        }
    }
    if !key.judges.is_empty() {
        out.push_str("  judges:\n");
        for (m, d) in &key.judges {
            out.push_str(&format!("    {m}: \"{d}\"\n"));
        }
    }
    out.push_str(&format!(
        "  digest: \"{}\"\ngate: {gate}\ndark: {}\nresults:\n",
        key.digest,
        if dark { "yes" } else { "no" }
    ));
    for (w, passed, failed) in results {
        out.push_str(&format!(
            "  {w}:\n    passed: {}\n    cases-run: 6\n",
            if *passed { "yes" } else { "no" }
        ));
        if !failed.is_empty() {
            out.push_str(&format!("    failed: [{}]\n", failed.join(", ")));
        }
    }
    out
}

/// A binding record's text for `workspace`, its agents bound to `model`.
pub fn binding_yaml(
    workspace: &str,
    digest: &str,
    agents: &[&str],
    model: &str,
    suite: Option<(&str, u64)>,
    judges: &[&str],
) -> String {
    let mut out = format!("workspace: {workspace}\ndigest: \"{digest}\"\nbinds:\n");
    for a in agents {
        out.push_str(&format!("  - {{agent: {a}, model: {model}}}\n"));
    }
    if let Some((d, cases)) = suite {
        out.push_str(&format!(
            "suite: {{digest: \"{d}\", cases: {cases}, must-pass: 100%}}\n"
        ));
    }
    if !judges.is_empty() {
        out.push_str(&format!("judges: [{}]\n", judges.join(", ")));
    }
    out
}

/// `sha256:` and 64 copies of `c`.
pub fn digest(c: char) -> String {
    format!("sha256:{}", c.to_string().repeat(64))
}

/// The refund desk's suite as its binding records it.
pub const SUITE: &str = "suite:\n  digest: \"sha256:5dec8ae42163d2ffef8ffb604364155b08bc192bff2940f2ce1ec56ad7e40b1a\"\n  cases: 6\n  must-pass: 70%\n";

/// `chat-a`: chat-model-a on one pool.
pub const CHAT_A: &str = "deployments/chat-a/deployment.yaml";

/// The help desk: a second workspace, bound to `model`, with a suite of
/// `cases` cases (by digest; the workspace itself is not in the tree).
pub fn help_desk(model: &str, cases: u64) -> String {
    binding_yaml(
        "help-desk",
        &digest('a'),
        &["help-desk"],
        model,
        Some((&digest('b'), cases)),
        &[],
    )
}

/// `chat-a`'s callers fall back to `chat-model-b` when more than `share` of
/// their calls fail.
pub fn falls_back(share: &str) -> String {
    format!(
        "callers:\n  standard:\n    falls-back-to: [chat-model-b]\n    falls-back-when: {{statistic: share, over: 1m, more-than: \"{share}\"}}\nroute:\n"
    )
}
