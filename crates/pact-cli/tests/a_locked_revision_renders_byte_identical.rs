//! **A locked revision renders to the same bytes** (docs/102 §8.6, §6.3, plan
//! §4.2): for every render-target record of the worked catalogue
//! (`examples/serving/records/render-targets/`), every deployment rendered
//! from its lock prints the same render set — refusals included — and exits
//! the same way, run twice; from a copy in another folder named by a
//! relative path; from a copy written in reverse order; and from a copy whose
//! map keys were written in another order. The objects `--to` writes are the
//! same bytes too, no absolute path reaches what is printed, and a stale lock
//! refuses every render the way it refuses a compile.
//!
//! **Red until the renderer slices land**, as expected: with no
//! render-target record in the worked catalogue,
//! `there_is_a_render_target_to_render_on` fails and the rest have nothing
//! to hold. The reordered copy also waits for
//! `NOTES/requests-to-integration.md` R-S2-1 (places printed without line and
//! column), as `a_locked_revision_compiles_byte_identical` does: measured
//! with the seven records of the renderer slices, the only renders that
//! differ are `chat-b-pd`, `chat-pp2` and `moe-pd` on `llm-d` from the
//! reordered copy, each in a refusal's `at` line and column. Integration
//! step 6 makes this file green.
//!
//! The hole: a render is what an operator applies. Two renders of one
//! revision that differ — by folder, file order, key order, a hash map or the
//! clock — would be two different deployments under one name.
//!
//! Mutations: to be measured once a renderer exists — a renderer that
//! iterates a `HashMap` into an object, or writes the catalogue's folder
//! into a label, must fail `every_deployment_renders_to_the_same_bytes_everywhere`.

mod serving_support;

use std::path::{Path, PathBuf};

use serving_support::*;

const STALE: &str = "serving/a-stale-lock";

/// The render-target records of the worked catalogue, by name, sorted.
fn targets() -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(example().join("records/render-targets"))
        .map(|d| {
            d.flatten()
                .filter_map(|e| {
                    let p = e.path();
                    (p.extension().is_some_and(|x| x == "yaml")).then(|| p.file_stem().unwrap().to_string_lossy().into_owned())
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

fn deployments() -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(example().join("deployments"))
        .unwrap()
        .flatten()
        .filter(|e| e.path().join("deployment.yaml").is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

fn files_of(dir: &Path) -> Vec<PathBuf> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(root, &p, out);
            } else {
                out.push(p.strip_prefix(root).unwrap().to_path_buf());
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

fn swap(root: &Path, file: &str, first: &str, second: &str) {
    let p = root.join(file);
    let text = std::fs::read_to_string(&p).unwrap();
    let both = format!("{first}{second}");
    assert!(text.contains(&both), "example drifted: the blocks to swap are not in {file}");
    std::fs::write(&p, text.replacen(&both, &format!("{second}{first}"), 1)).unwrap();
}

/// One copy of the worked catalogue, locked: where `pact` runs from and the
/// path it is given.
struct Copy {
    cwd: Option<PathBuf>,
    path: String,
    root: PathBuf,
}

impl Copy {
    fn locked(cwd: Option<PathBuf>, path: String, root: PathBuf) -> Copy {
        let r = run_in(cwd.as_deref(), &["check", "--lock", &path]);
        assert!(r.ok(), "locking {path} was refused:\n{}", r.stderr);
        Copy { cwd, path, root }
    }

    fn render(&self, d: &str, args: &[&str]) -> Run {
        let p = format!("{}/deployments/{d}", self.path);
        let mut all = vec!["render", p.as_str()];
        all.extend_from_slice(args);
        run_in(self.cwd.as_deref(), &all)
    }
}

/// The base copy, then the same catalogue elsewhere, written in reverse, and
/// with its keys reordered — each locked where it lies.
fn copies() -> Vec<(&'static str, Copy)> {
    let base = PathBuf::from(edited_example(&[]));
    let mut out = vec![("base", Copy::locked(None, base.to_string_lossy().into_owned(), base))];

    let parent = fresh("render-elsewhere").join("a").join("longer").join("way");
    copy_tree(&example(), &parent.join("serving"));
    out.push(("elsewhere", Copy::locked(Some(parent.clone()), "serving".into(), parent.join("serving"))));

    let reversed = fresh("render-reversed").join("serving");
    let mut all = files_of(&example());
    all.reverse();
    for rel in all {
        let to = reversed.join(&rel);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(&to, std::fs::read(example().join(&rel)).unwrap()).unwrap();
    }
    out.push(("reversed", Copy::locked(None, reversed.to_string_lossy().into_owned(), reversed)));

    let reordered = fresh("render-reordered").join("serving");
    copy_tree(&example(), &reordered);
    let pool = |p: &str| {
        format!(
            "  {p}:\n    engine: token-engine-b\n    models: [chat-model-b]\n    unit: {{devices-per-pod: 2, parallel: {{tp: 2}}}}\n    runs-on: {{devices: [{{class: gpu-80g}}]}}\n"
        )
    };
    swap(&reordered, "deployments/chat-b-pd/deployment.yaml", &pool("readers"), &pool("writers"));
    let read = "  read-prompt: {kind: prefill, counted-in: tokens, hands-on-every: request}\n";
    let write = "  write-answer: {kind: decode, counted-in: tokens, hands-on-every: step}\n";
    swap(&reordered, "deployments/chat-pp2/deployment.yaml", read, write);
    swap(&reordered, "packages/pd-split/2/package.yaml", &format!("  {read}"), &format!("  {write}"));
    out.push(("reordered", Copy::locked(None, reordered.to_string_lossy().into_owned(), reordered)));
    out
}

#[test]
fn there_is_a_render_target_to_render_on() {
    assert!(
        !targets().is_empty(),
        "examples/serving/records/render-targets/ holds no record: nothing renders until the renderer slices land"
    );
}

#[test]
fn every_deployment_renders_to_the_same_bytes_everywhere() {
    let copies = copies();
    let targets = targets();
    // Every difference is gathered before failing, so one run names them all.
    let mut differ: Vec<String> = std::thread::scope(|s| {
        let running: Vec<_> = targets
            .iter()
            .map(|t| {
                let copies = &copies;
                s.spawn(move || {
                    let mut differ = Vec::new();
                    for d in deployments() {
                        let args = ["--target", t.as_str()];
                        let base = copies[0].1.render(&d, &args);
                        if d == "chat-b-pd" {
                            let again = copies[0].1.render(&d, &args);
                            if (base.code, &base.stdout) != (again.code, &again.stdout) {
                                differ.push(format!("{d} on {t}: two runs differ"));
                            }
                        }
                        for (label, c) in &copies[1..] {
                            let r = c.render(&d, &args);
                            if (base.code, &base.stdout) != (r.code, &r.stdout) {
                                let line = base.stdout.lines().zip(r.stdout.lines()).find(|(a, b)| a != b);
                                differ.push(format!("{d} on {t}: the {label} copy renders otherwise (exit {} and {}), first at {line:?}", base.code, r.code));
                            }
                        }
                        for (_, c) in copies.iter() {
                            for place in [c.root.to_string_lossy().into_owned(), std::env::temp_dir().to_string_lossy().trim_end_matches('/').to_string()] {
                                if base.stdout.contains(&place) {
                                    differ.push(format!("{d} on {t}: '{place}' is in the render"));
                                }
                            }
                        }
                    }
                    differ
                })
            })
            .collect();
        running.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    differ.sort();
    assert!(differ.is_empty(), "{} render(s) differ:\n{}", differ.len(), differ.join("\n"));
}

/// What `pact render --to` wrote: each file, by its path inside the folder,
/// with its bytes.
type Written = Vec<(PathBuf, Vec<u8>)>;

#[test]
fn the_objects_written_are_the_same_bytes_everywhere() {
    let copies = copies();
    for t in targets() {
        let args = ["--target", t.as_str()];
        let Some(d) = deployments().into_iter().find(|d| copies[0].1.render(d, &args).ok()) else {
            continue;
        };
        let mut written: Vec<(&str, Written)> = Vec::new();
        for (label, c) in &copies {
            let to = fresh("render-to").join("out");
            let to_s = to.to_string_lossy().into_owned();
            let r = c.render(&d, &["--target", t.as_str(), "--to", to_s.as_str()]);
            assert!(r.ok(), "{d} on {t} from the {label} copy:\n{}", r.stderr);
            let files = files_of(&to).into_iter().map(|f| {
                let bytes = std::fs::read(to.join(&f)).unwrap();
                (f, bytes)
            });
            written.push((label, files.collect()));
        }
        for (label, files) in &written[1..] {
            assert_eq!(&written[0].1, files, "{d} on {t}: the {label} copy writes other objects");
        }
    }
}

#[test]
fn a_stale_lock_refuses_every_render() {
    let targets = targets();
    assert!(!targets.is_empty(), "no render-target record to render on");
    let copy = edited_example(&[]);
    let r = run_in(None, &["check", "--lock", &format!("{copy}/deployments/chat-b-pd")]);
    assert!(r.ok(), "{}", r.stderr);
    let engine = format!("{copy}/engines/token-engine-b.yaml");
    let text = std::fs::read_to_string(&engine).unwrap();
    assert!(text.contains("queue-depth: requests_waiting"));
    std::fs::write(&engine, text.replacen("queue-depth: requests_waiting", "queue-depth: requests_queued", 1)).unwrap();
    for t in targets {
        let out = render(format!("{copy}/deployments/chat-b-pd"), &["--target", &t]);
        assert_eq!((out.code, out.stdout.as_str()), (1, ""), "rendered {t} from a stale lock:\n{}", out.stderr);
        assert_eq!(out.count(STALE), 1, "{t}:\n{}", out.stderr);
    }
}
