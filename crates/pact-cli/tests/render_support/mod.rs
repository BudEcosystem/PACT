//! Shared helpers for phase 2's cross-target acceptance tests (docs/102 §15,
//! plan §11): every render goes through the `pact` binary.
//!
//! The catalogue they render is the worked one, `examples/serving`, copied to
//! a fresh folder with the edge-case overlay `tests/trees/serving-render-edges`
//! laid over it ([`overlay`]): a unit of two kinds of member, a pool on two
//! kinds of device, prompts and answers on two engines, an operator pool, an
//! edge box with processors only, two more site profiles and `pd-split@3`.
//!
//! No target is named here. The targets are the record files the catalogue
//! holds (`records/render-targets/*.yaml`), read by [`targets`]; a test that
//! wants one by name asks [`target`], which fails when the record is not
//! there, so a name is only ever a string passed to `--target`.
//!
//! Each test file uses it with `mod serving_support; mod render_support;`.
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

use crate::serving_support::{copy_tree, fresh, repo, run_in};

/// The overlay laid over `examples/serving`.
pub fn overlay_tree() -> PathBuf {
    repo().join("tests/trees/serving-render-edges")
}

/// A fresh copy of `examples/serving` with the overlay laid over it.
pub fn overlay() -> PathBuf {
    overlay_edited(&[])
}

/// [`overlay`], then each `(file, from, to)` applied in order: the first
/// `from` in `file` becomes `to`. Fails when `from` is not there, so a drifted
/// fixture is caught here rather than passing for the wrong reason.
pub fn overlay_edited(changes: &[(&str, &str, &str)]) -> PathBuf {
    let dst = fresh("render");
    copy_tree(&repo().join("examples/serving"), &dst);
    copy_tree(&overlay_tree(), &dst);
    for (file, from, to) in changes {
        let p = dst.join(file);
        let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        assert!(text.contains(from), "the catalogue drifted: {from:?} is not in {file}");
        std::fs::write(&p, text.replacen(from, to, 1)).unwrap();
    }
    dst
}

/// Every render-target record of the catalogue at `root`, by file stem,
/// sorted: the names `--target` takes.
pub fn targets(root: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(root.join("records/render-targets"))
        .map(|d| {
            d.flatten()
                .filter_map(|e| {
                    let p = e.path();
                    (p.extension().is_some_and(|x| x == "yaml"))
                        .then(|| p.file_stem().unwrap().to_string_lossy().into_owned())
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// The target `name`, which must be a record of the catalogue at `root`.
pub fn target(root: &Path, name: &str) -> String {
    assert!(
        targets(root).iter().any(|t| t == name),
        "no record records/render-targets/{name}.yaml in {}; the targets there are {:?}",
        root.display(),
        targets(root)
    );
    name.to_string()
}

/// The record `records/render-targets/<name>.yaml`, as text.
pub fn record_text(root: &Path, name: &str) -> String {
    let p = root.join(format!("records/render-targets/{name}.yaml"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// Every deployment of the catalogue at `root`, sorted.
pub fn deployments(root: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(root.join("deployments"))
        .unwrap()
        .flatten()
        .filter(|e| e.path().join("deployment.yaml").is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

/// A deployment's folder, as text.
pub fn folder(root: &Path, deployment: &str) -> String {
    root.join("deployments").join(deployment).to_string_lossy().into_owned()
}

/// One row of `pact compile`'s fields table.
#[derive(Debug, Clone)]
pub struct Field {
    pub path: String,
    pub value: Value,
    pub origin: String,
    pub never: bool,
    pub consumed: bool,
}

/// What `pact compile` printed for one deployment: the JSON and its fields.
#[derive(Debug, Clone)]
pub struct Compiled {
    pub json: Value,
    pub fields: Vec<Field>,
}

impl Compiled {
    /// Every pool's name.
    pub fn pools(&self) -> Vec<String> {
        self.json["pools"]
            .as_array()
            .map(|a| a.iter().filter_map(|p| p["name"].as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    }
}

/// `pact compile <deployment>`; it must compile.
pub fn compile(root: &Path, deployment: &str) -> Compiled {
    let run = run_in(None, &["compile", &folder(root, deployment)]);
    assert_eq!(run.code, 0, "{deployment} does not compile:\n{}", run.stderr);
    let json = run.json();
    let fields = json["fields"]
        .as_array()
        .expect("a fields table")
        .iter()
        .map(|f| Field {
            path: f["path"].as_str().unwrap().to_string(),
            value: f["value"].clone(),
            origin: f["origin"].as_str().unwrap_or_default().to_string(),
            never: f["unrendered-allowed"].as_str() == Some("never"),
            consumed: f["consumed-by-compiler"].as_bool() == Some(true),
        })
        .collect();
    Compiled { json, fields }
}

/// One refusal, as `pact render` prints it.
#[derive(Debug, Clone)]
pub struct Refused {
    pub rule: String,
    pub fact: String,
    pub wanted: String,
    pub available: String,
    pub action: String,
    pub path: Option<String>,
}

fn refused(v: &Value) -> Refused {
    let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    Refused {
        rule: s("rule"),
        fact: s("fact"),
        wanted: s("wanted"),
        available: s("available"),
        action: s("action"),
        path: v["path"].as_str().map(str::to_string),
    }
}

/// What one target of a render said.
#[derive(Debug, Clone)]
pub struct Said {
    pub target: String,
    pub renderer: String,
    pub mode: String,
    pub reads: Vec<String>,
    pub unrendered: Vec<(String, String)>,
    /// `(path, piece, why)`.
    pub carried: Vec<(String, String, String)>,
    pub refusals: Vec<Refused>,
    /// Every refusal of a mode tried before the one chosen.
    pub why_not: Vec<Refused>,
    pub disabled: Vec<String>,
    pub loses: Vec<String>,
    pub objects: Vec<Value>,
}

impl Said {
    /// Every rendered object, as one text, to look for a name in.
    pub fn objects_text(&self) -> String {
        serde_json::to_string(&self.objects).unwrap()
    }

    /// Whether `field` is refused by this target: a refusal names it or a
    /// field above it.
    pub fn refuses(&self, field: &str) -> bool {
        self.refusals.iter().any(|r| r.path.as_deref().is_some_and(|p| matches(p, field)))
    }
}

/// What one `pact render` said.
#[derive(Debug, Clone)]
pub struct Rendered {
    pub deployment: String,
    pub targets_asked: Vec<String>,
    pub code: i32,
    pub stderr: String,
    pub json: Value,
    pub said: Vec<Said>,
}

impl Rendered {
    pub fn ok(&self) -> bool {
        self.code == 0
    }

    pub fn target(&self, name: &str) -> &Said {
        self.said
            .iter()
            .find(|s| s.target == name)
            .unwrap_or_else(|| panic!("{} said nothing for {name}", self.deployment))
    }

    /// Every refusal of every target.
    pub fn refusals(&self) -> impl Iterator<Item = &Refused> {
        self.said.iter().flat_map(|s| s.refusals.iter())
    }

    pub fn label(&self) -> String {
        format!("{} on {}", self.deployment, self.targets_asked.join(" + "))
    }
}

/// `pact render <deployment> --target <t>…`. A render that is refused still
/// prints its render set; one that prints none (a refusal before rendering)
/// fails here.
pub fn render(root: &Path, deployment: &str, targets: &[&str]) -> Rendered {
    let path = folder(root, deployment);
    let mut args = vec!["render", path.as_str()];
    for t in targets {
        args.push("--target");
        args.push(t);
    }
    let run = run_in(None, &args);
    assert!(
        run.code == 0 || run.code == 1,
        "pact render {deployment} {targets:?} exited {}:\n{}",
        run.code,
        run.stderr
    );
    let json = run.json();
    let said = json["targets"]
        .as_array()
        .expect("a render set")
        .iter()
        .map(|t| {
            let strings = |k: &str| -> Vec<String> {
                t[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
            };
            let list = |k: &str| t[k].as_array().cloned().unwrap_or_default();
            Said {
                target: t["target"].as_str().unwrap_or_default().to_string(),
                renderer: t["renderer"].as_str().unwrap_or_default().to_string(),
                mode: t["mode"].as_str().unwrap_or_default().to_string(),
                reads: strings("reads"),
                unrendered: list("unrendered")
                    .iter()
                    .map(|u| (u["path"].as_str().unwrap_or_default().to_string(), u["why"].as_str().unwrap_or_default().to_string()))
                    .collect(),
                carried: list("carried-by")
                    .iter()
                    .map(|c| {
                        (
                            c["path"].as_str().unwrap_or_default().to_string(),
                            c["by"].as_str().unwrap_or_default().to_string(),
                            c["why"].as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .collect(),
                refusals: list("refusals").iter().map(refused).collect(),
                why_not: list("why-not")
                    .iter()
                    .flat_map(|w| w["refusals"].as_array().cloned().unwrap_or_default())
                    .map(|r| refused(&r))
                    .collect(),
                disabled: list("disabled-co-writers").iter().filter_map(|c| c["name"].as_str().map(str::to_string)).collect(),
                loses: strings("loses"),
                objects: list("objects"),
            }
        })
        .collect();
    Rendered {
        deployment: deployment.to_string(),
        targets_asked: targets.iter().map(|t| t.to_string()).collect(),
        code: run.code,
        stderr: run.stderr,
        json,
        said,
    }
}

/// Every deployment of `root` rendered on every target of `root`, one target
/// at a time, sorted by (deployment, target). The renders run on several
/// threads; the order of the answer never depends on which finished first.
pub fn sweep(root: &Path) -> Vec<Rendered> {
    let mut jobs: Vec<(String, String)> = Vec::new();
    for d in deployments(root) {
        for t in targets(root) {
            jobs.push((d.clone(), t));
        }
    }
    let out: Mutex<Vec<(usize, Rendered)>> = Mutex::new(Vec::new());
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                let Some((d, t)) = jobs.get(i) else { break };
                let r = render(root, d, &[t.as_str()]);
                out.lock().unwrap().push((i, r));
            });
        }
    });
    let mut all = out.into_inner().unwrap();
    all.sort_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, r)| r).collect()
}

/// The field pattern grammar the harness uses (`*` one segment, `**` any
/// number, a pattern naming everything below it).
pub fn matches(pattern: &str, path: &str) -> bool {
    pact_render::harness::matches(pattern, path)
}

/// How one field came out of one render.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cover {
    Consumed,
    Read(String),
    Unrendered(String),
    Carried(String, String),
    Refused(String),
}

/// Every way `field` was covered by `r`: consumed by the compiler, read by a
/// target, left unrendered by one, carried by a piece for one, or refused by
/// one (a refusal naming the field or a field above it).
pub fn covers(field: &Field, r: &Rendered) -> Vec<Cover> {
    let mut out = Vec::new();
    if field.consumed {
        out.push(Cover::Consumed);
    }
    for s in &r.said {
        if s.reads.iter().any(|p| p == &field.path) {
            out.push(Cover::Read(s.target.clone()));
        }
        for (p, _) in &s.unrendered {
            if matches(p, &field.path) {
                out.push(Cover::Unrendered(s.target.clone()));
            }
        }
        for (p, by, _) in &s.carried {
            if matches(p, &field.path) {
                out.push(Cover::Carried(s.target.clone(), by.clone()));
            }
        }
        if s.refuses(&field.path) {
            out.push(Cover::Refused(s.target.clone()));
        }
    }
    out
}

/// Whether the outcome of `field` in `r` is one and only one thing: refused
/// (a refusal is the field's outcome, whatever the renderer marked before it
/// refused), or else exactly one of consumed, read, unrendered and carried.
pub fn covered_once(field: &Field, r: &Rendered) -> Result<(), String> {
    let c = covers(field, r);
    let refusers: BTreeSet<&String> = c
        .iter()
        .filter_map(|x| match x {
            Cover::Refused(t) => Some(t),
            _ => None,
        })
        .collect();
    let rest: Vec<&Cover> = c.iter().filter(|x| !matches!(x, Cover::Refused(_))).collect();
    if !refusers.is_empty() {
        // A refusing target speaks for the field; no OTHER target may also
        // have read, left or carried it.
        let elsewhere: Vec<&&Cover> = rest
            .iter()
            .filter(|x| match x {
                Cover::Read(t) | Cover::Unrendered(t) | Cover::Carried(t, _) => !refusers.contains(t),
                _ => false,
            })
            .collect();
        return if elsewhere.is_empty() {
            Ok(())
        } else {
            Err(format!("{} is refused and also {elsewhere:?}", field.path))
        };
    }
    match rest.len() {
        1 => Ok(()),
        0 => Err(format!("{} is not covered at all: no target read, left, carried or refused it", field.path)),
        _ => Err(format!("{} is covered {} times: {rest:?}", field.path, rest.len())),
    }
}
