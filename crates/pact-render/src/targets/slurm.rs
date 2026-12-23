//! **Slurm** (docs/102 §6.7, §9.3): a batch scheduler that runs each unit of
//! a pool as one job of whole machines.
//!
//! What it writes, all of it text:
//!
//! - **One batch script per (pool, device-class group) unit**, one per
//!   replica: the count is fixed at `at-least` (`follows`, `at-most` and the
//!   ratios are the controller's where the site runs one, and otherwise left
//!   unrendered). Its directives come from the record's slots: machines =
//!   the unit's pods, one task per machine, devices per machine,
//!   `keep-together` as the record's switch spelling of the level, the
//!   walltime from the record's `walltime` limit, and the machines the job is
//!   pinned to, placed first-fit on the probed machines as bare metal places
//!   them. A **heterogeneous job** (one component per member) is written
//!   only when the unit has members that must start together.
//! - **One rank script per member**, started once on every machine of the
//!   job: one launch line per machine rank — the runner, the image, the program the engine's
//!   build starts (`image.command`, refused when the engine names none) and
//!   the launch's arguments — chosen by the rank the scheduler
//!   gives the process. Dynamic launch variables are the scheduler's own
//!   environment, as the record `supplies:` them (or a line of the record
//!   that defines one, `define-<variable>`); static ones are literals the
//!   resolved deployment computed. A variable the engine needs that the
//!   record does not supply is refused by name (`launch::assemble`).
//! - **An endpoints file** for discovery, with the probed addresses of the
//!   machines the jobs are pinned to; with no probed machines the render is
//!   refused, naming the missing file.
//!
//! No line it writes computes with `$((`: a record line that does is
//! refused, and so is any object that would hold one.
//!
//! **Before a job's walltime** (docs/102 §6.7) the reconciler replaces it at
//! its own revision (`pact_control::substrate::rotate`): the replacement is
//! submitted from the same render, its job name suffixed with the rotation
//! count and its pin to the old job's machines dropped ([`rotated`]); the
//! endpoints file is then rewritten with where the replacement landed. Every object's header carries
//! `pact/generation` when the planner set a fence generation, and `observe`
//! reads it and `pact/drained` back.

use pact_loader::serving::resolved::{PoolNode, ResolvedDeployment};

use super::bare_metal::{
    Group, MEMBER, Part, Placed, REPLICA, Reading, account, arithmetic_in_record, describe_text, emit, endpoints, groups, header, image, instance_name, launch_files, parts, place, placed_at, pods,
    put, supplied_used, write_endpoints,
};
use crate::contract::{Description, Lock, Mode, Object, ObservedSlice, Phase, Refusal, Renderer, Slice};
use crate::launch::{self, NOT_SUPPLIED};
use crate::record::{CANNOT_CARRY, TargetRecord};
use crate::write::Writer;

/// The renderer `slurm` records name.
pub struct Slurm;

const REQUIRED: [&str; 23] = [
    "interpreter",
    "label",
    "job-name",
    "nodes",
    "tasks-per-node",
    "devices-per-node",
    "machines",
    "launch",
    "script-name",
    "rank-script-name",
    "export",
    "run-image",
    "run-image-with",
    "files-folder",
    "file-begin",
    "file-end",
    "run-file",
    "rank-switch",
    "rank-line",
    "rank-switch-end",
    "endpoint-name",
    "endpoint-address",
    "endpoint-port",
];

/// Spelled where the record has them: a walltime, a switch count, a
/// variable defined by a line, and the heterogeneous job.
fn optional(slot: &str) -> bool {
    ["walltime", "keep-together", "het-separator", "het-launch", "het-wait", "endpoint-label"].contains(&slot) || slot.starts_with("define-")
}

const OBJECTS: [&str; 3] = ["batch-script", "rank-script", "endpoints"];

/// A word of a shell command line: a supplied variable in double quotes (so
/// the shell expands it as one word), a plain word as it stands, anything
/// else in single quotes.
fn shell_word(arg: &str, supplied: &[&str]) -> String {
    if supplied.contains(&arg) {
        return format!("\"{arg}\"");
    }
    if !arg.is_empty() && arg.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:=,@+%".contains(c)) {
        return arg.to_string();
    }
    format!("'{}'", arg.replace('\'', "'\\''"))
}

/// The level `pool` keeps its machines together inside, if it says one.
fn keep_level(rd: &ResolvedDeployment, pool: &PoolNode, g: &Group) -> Option<String> {
    pool.assignment
        .iter()
        .find(|a| a.class == g.class)
        .and_then(|a| a.keep_together.clone())
        .or_else(|| {
            rd.field(&format!("pools.{}.runs-on.keep-together.level", pool.name))
                .and_then(|f| f.value.as_str().map(str::to_string))
        })
}

fn is_cpu(rd: &ResolvedDeployment, class: &str) -> bool {
    rd.cluster.classes.iter().any(|c| c.name == class && c.kind.as_deref() == Some("cpu"))
}

impl Slurm {
    /// The rank script of one member of one replica: its environment, the
    /// lines that define what the scheduler does not give, and one launch
    /// line per machine rank.
    #[allow(clippy::too_many_arguments)]
    fn rank_script(&self, s: &Slice, lock: &Lock, w: &mut Writer, pool: &PoolNode, replica: u64, part: &Part, a: &launch::Assembled, name: &str) -> Option<String> {
        let rd = s.resolved;
        let record = s.record;
        let mut text = String::new();
        put(w, &mut text, "interpreter", &[], "");
        let mut extra: Vec<(&str, String)> = vec![(REPLICA, replica.to_string())];
        if let Some(m) = &part.member {
            extra.push((MEMBER, m.clone()));
        }
        header(w, &mut text, rd, lock, pool, &extra);
        let mut used = supplied_used(record, a, true);
        for x in supplied_used(record, a, false) {
            if !used.contains(&x) {
                used.push(x);
            }
        }
        used.sort();
        let supplied: Vec<&str> = used.iter().map(|(_, v)| *v).collect();
        for (k, v) in &a.env {
            put(w, &mut text, "export", &[k], &shell_word(v, &supplied));
        }
        for (var, _) in &used {
            let slot = format!("define-{var}");
            if w.has_slot(&slot) {
                let value = record.limit(var).and_then(|l| l.value.clone()).unwrap_or_default();
                put(w, &mut text, &slot, &[], &value);
            }
        }
        let Some(rank) = record.supplies.get("node-rank").map(|x| x.reads_as.clone()) else {
            w.refuse(
                Refusal::new(
                    NOT_SUPPLIED,
                    format!("{} starts one process on each machine of a job and does not supply 'node-rank' to tell them apart", record.file),
                    "'node-rank' given to every process of a member".to_string(),
                    format!("the variables it supplies are {}", record.supplies.keys().cloned().collect::<Vec<_>>().join(", ")),
                    format!("Add `node-rank:` under `supplies:` in {} with where it was read.", record.file),
                )
                .at(record.file.clone()),
            );
            return None;
        };
        // The files the engine reads its settings from are written by each
        // process into a folder of its own on its machine, and given to the
        // container at their own paths.
        // The runner takes the image, then the program to start in it: with
        // the program left out it would run the first argument as one.
        let files = launch_files(w, pool, a);
        let mut options: Vec<String> = Vec::new();
        if !files.is_empty() {
            put(w, &mut text, "files-folder", &[], "");
        }
        for (key, path, held) in &files {
            put(w, &mut text, "file-begin", &[key], "");
            text.push_str(held);
            put(w, &mut text, "file-end", &[], "");
            options.extend(w.line("run-file", &[key, path], ""));
        }
        put(w, &mut text, "rank-switch", &[], &rank);
        let mut runner = image(w, pool).and_then(|i| {
            if options.is_empty() { w.line("run-image", &[&i], "") } else { w.line("run-image-with", &[&i], &options.join(" ")) }
        });
        match pool.engine.image.as_ref().map(|i| &i.command) {
            Some(program) if program.is_empty() => w.refuse(
                Refusal::new(
                    CANNOT_CARRY,
                    format!("engine '{}' of pool '{}' names no program its build starts, and a job starts one by name inside the image", pool.engine.name, pool.name),
                    "the program the engine's build starts, `image.command`, to write before the launch's arguments".to_string(),
                    format!("engines/{}.yaml gives none", pool.engine.name),
                    format!("Add `command:` to `image:` in engines/{}.yaml.", pool.engine.name),
                )
                .on(format!("pools.{}.engine", pool.name)),
            ),
            Some(program) => {
                if let Some(r) = &mut runner {
                    for word in program {
                        r.push(' ');
                        r.push_str(&shell_word(word, &[]));
                    }
                }
            }
            // No image at all: refused above.
            None => {}
        }
        for r in 0..pods(part) {
            let args = if r == 0 { &a.leader } else { &a.workers };
            let mut command = runner.clone().unwrap_or_default();
            for arg in args {
                if !command.is_empty() {
                    command.push(' ');
                }
                command.push_str(&shell_word(arg, &supplied));
            }
            put(w, &mut text, "rank-line", &[&r.to_string()], &command);
        }
        put(w, &mut text, "rank-switch-end", &[], "");
        let file = w.line("rank-script-name", &[name], "").unwrap_or_else(|| name.to_string());
        let id = emit(w, "rank-script", name, &file, "text/x-shellscript", text)?;
        w.op(&id, Phase::Build, vec![pool.unit.id.clone()]);
        Some(file)
    }

    /// The batch script of one replica of one group of `pool`.
    #[allow(clippy::too_many_arguments)]
    fn batch_script(&self, s: &Slice, lock: &Lock, w: &mut Writer, pool: &PoolNode, g: &Group, replica: u64, placed: Option<&[Placed]>) {
        let rd = s.resolved;
        let record = s.record;
        let d = &rd.deployment;
        let name = instance_name(record, d, &pool.name, g, replica, None, None);
        let members = parts(pool);
        let several = members.len() > 1;

        // The rank scripts first: the batch script names their files.
        let mut files: Vec<String> = Vec::new();
        for part in &members {
            let a = launch::assemble(rd, &part.pool, record, None);
            for refusal in &a.refusals {
                w.refuse(refusal.clone());
            }
            let part_name = if several {
                instance_name(record, d, &pool.name, g, replica, part.member.as_deref(), None)
            } else {
                name.clone()
            };
            files.push(self.rank_script(s, lock, w, pool, replica, part, &a, &part_name).unwrap_or_default());
        }

        let mut text = String::new();
        put(w, &mut text, "interpreter", &[], "");
        header(w, &mut text, rd, lock, pool, &[(REPLICA, replica.to_string())]);
        for (i, part) in members.iter().enumerate() {
            if i > 0 {
                put(w, &mut text, "het-separator", &[], "");
            } else {
                put(w, &mut text, "job-name", &[], &name);
                if let Some(limit) = record.limit("walltime").and_then(|l| l.value.clone()) {
                    put(w, &mut text, "walltime", &[], &limit);
                }
            }
            put(w, &mut text, "nodes", &[], &pods(part).to_string());
            put(w, &mut text, "tasks-per-node", &[], "1");
            if !is_cpu(rd, &g.class) {
                put(w, &mut text, "devices-per-node", &[], &part.pool.unit.devices_per_pod.max(1).to_string());
            }
            if let Some(level) = keep_level(rd, pool, g)
                && let Some(switches) = record.spelling("levels", &level, "switches")
            {
                let switches = switches.to_string();
                put(w, &mut text, "keep-together", &[], &switches);
            }
            if let Some(placed) = placed {
                let machines: Vec<String> = (0..pods(part))
                    .filter_map(|r| placed_at(placed, &pool.name, &g.class, replica, part.member.as_deref(), r).map(|p| p.machine.clone()))
                    .collect();
                if !machines.is_empty() {
                    put(w, &mut text, "machines", &[], &machines.join(","));
                }
            }
        }
        if several {
            for (i, file) in files.iter().enumerate() {
                put(w, &mut text, "het-launch", &[&i.to_string()], file);
            }
            put(w, &mut text, "het-wait", &[], "");
        } else {
            put(w, &mut text, "launch", &[], files.first().map_or("", String::as_str));
        }
        let file = w.line("script-name", &[&name], "").unwrap_or_else(|| name.clone());
        if let Some(id) = emit(w, "batch-script", &name, &file, "text/x-shellscript", text) {
            w.op(&id, Phase::Build, vec![pool.unit.id.clone()]);
        }
    }
}

impl Renderer for Slurm {
    fn id(&self) -> &'static str {
        "slurm"
    }

    fn version(&self) -> u32 {
        2
    }

    fn modes(&self) -> &'static [Mode] {
        &[Mode::Native]
    }

    fn describe(&self, record: &TargetRecord) -> Result<Description, Vec<Refusal>> {
        describe_text(record, &REQUIRED, &optional, &OBJECTS)
    }

    fn render(&self, s: &Slice, lock: &Lock, _mode: Mode, w: &mut Writer) {
        let rd = s.resolved;
        arithmetic_in_record(w, s.record);
        let pools: Vec<&PoolNode> = rd.pools.iter().filter(|p| s.starts(p)).collect();
        let placed = match place(rd, &pools, "the endpoints file has no address to send a request to, and no job a machine to be pinned to") {
            Ok(p) => Some(p),
            Err(r) => {
                w.refuse(*r);
                None
            }
        };
        // With nowhere to place them the render is refused already: one
        // replica of each group is written, for what its launch says, and not
        // the thousands a count may ask for.
        for pool in &pools {
            for g in groups(rd, pool) {
                let written = if placed.is_some() { g.replicas } else { g.replicas.min(1) };
                for replica in 0..written {
                    self.batch_script(s, lock, w, pool, &g, replica, placed.as_deref());
                }
            }
        }
        if let Some(placed) = &placed {
            let list = endpoints(s.record, rd, &pools, placed);
            write_endpoints(w, rd, lock, &list);
        }
        let record = s.record;
        account(s, w, &|f| {
            let segs: Vec<&str> = f.path.split('.').collect();
            match segs.as_slice() {
                ["pools", p, "runs-on", "keep-together", ..] => {
                    let level = rd.field(&format!("pools.{p}.runs-on.keep-together.level")).and_then(|x| x.value.as_str().map(str::to_string));
                    match level {
                        Some(l) if record.spelling("levels", &l, "switches").is_some() => Some(Reading::Read),
                        Some(l) => Some(Reading::Leave(format!("{} spells no switch count for level '{l}'", record.file))),
                        None => Some(Reading::Leave("no level is named to keep the machines inside".to_string())),
                    }
                }
                ["pools", _, "restarts", ..] => Some(Reading::Leave(
                    "the scheduler restarts no process of a job in place: a job that fails ends, and the unit is replaced by a new one".to_string(),
                )),
                _ => None,
            }
        });
    }

    fn observe(&self, objects: &[Object], _record: &TargetRecord) -> ObservedSlice {
        super::bare_metal::observe_text(objects)
    }
}

/// The suffix the `n`th replacement of a job is named with.
pub fn rotation_suffix(n: u64) -> String {
    format!("r{n}")
}

/// The batch script that replaces a job before its walltime, for the `n`th
/// time: the same render, but for two lines. Its job name gains
/// [`rotation_suffix`], so the scheduler holds the old job and its
/// replacement apart while both run; and it is not pinned to the machines the
/// render placed the job on (the `machines` slot's line), which the old job
/// still holds for the overlap — the scheduler places it on what the
/// rotation reserved, and the endpoints file is rewritten with where it
/// landed. `None` when `script` has no job-name line the record's `job-name`
/// slot wrote, or `n` is zero (the job itself).
pub fn rotated(script: &str, record: &TargetRecord, n: u64) -> Option<String> {
    if n == 0 {
        return None;
    }
    let around = |slot: &str| {
        let s = record.slot(slot).ok()?;
        s.full().split_once("{}").map(|(a, b)| (a.to_string(), b.to_string()))
    };
    let (before, after) = around("job-name")?;
    let pinned = around("machines");
    let mut found = false;
    let mut out = String::with_capacity(script.len() + 4);
    for line in script.split_inclusive('\n') {
        let (body, end) = line.strip_suffix('\n').map_or((line, ""), |b| (b, "\n"));
        if pinned.as_ref().is_some_and(|(a, b)| body.starts_with(a.as_str()) && body.ends_with(b.as_str())) {
            continue;
        }
        match body.strip_prefix(before.as_str()).and_then(|x| x.strip_suffix(after.as_str())) {
            Some(name) if !found && !name.is_empty() => {
                found = true;
                out.push_str(&format!("{before}{name}-{}{after}{end}", rotation_suffix(n)));
            }
            _ => out.push_str(line),
        }
    }
    found.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_word_is_quoted_only_where_it_must_be() {
        assert_eq!(shell_word("serve", &[]), "serve");
        assert_eq!(shell_word("$SOME_RANK", &["$SOME_RANK"]), "\"$SOME_RANK\"");
        assert_eq!(shell_word("$HOME", &[]), "'$HOME'");
        assert_eq!(shell_word("it's", &[]), "'it'\\''s'");
        assert_eq!(shell_word(r#"{"k":"v"}"#, &[]), r#"'{"k":"v"}'"#);
    }
}
