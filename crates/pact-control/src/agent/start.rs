//! **confirm at start** (docs/102 §6.2, §6.4): a record is never trusted
//! alone. When a member starts, its engine reports what it is and what it
//! can do (`describe`, [`super::Describe`]); the pool was resolved under a
//! capability key against the engine's record, and every token it uses must
//! be borne out by that report — or the member does not take traffic.
//!
//! Owner: slice S3.
//!
//! What is held, each miss one [`Refusal`] under
//! `serving/a-record-the-engine-does-not-bear-out`, in this order:
//!
//! | Held | Against |
//! |---|---|
//! | the engine | the pool's `engine:` record name |
//! | the build | the key's build (the record's `build.version`) |
//! | the platform | the key's platform, name and (when the key knows it) version |
//! | each token the pool uses | listed by the report under its section (`work-kinds`, `settings`, …) |
//! | each verb a change names | listed by the report under `verbs` |
//!
//! This is docs/102 §10's "a new engine build breaks a plugin's ABI": the
//! record (or a plugin's `versions:`) says a token is there, the build that
//! started does not list it, and the pool is refused rather than run on a
//! record the engine does not bear out.

use pact_loader::serving::resolved::{PoolNode, ResolvedDeployment};

use super::Describe;
use crate::Refusal;

/// The rule every refusal of [`confirm`] is under.
pub const DOES_NOT_BEAR_OUT: &str = "serving/a-record-the-engine-does-not-bear-out";

fn listing(names: &[String]) -> String {
    if names.is_empty() {
        "nothing".to_string()
    } else {
        names.iter().map(|n| format!("'{n}'")).collect::<Vec<_>>().join(", ")
    }
}

/// Whether `describe` bears out the engine, build, platform and every token
/// of `pool` (see the module notes). The verbs its changes name are held by
/// [`confirm_verbs`].
pub fn confirm(pool: &PoolNode, describe: &Describe) -> Result<(), Vec<Refusal>> {
    confirm_verbs(pool, &[], describe)
}

/// [`confirm`], and every verb of `verbs` listed by the report.
pub fn confirm_verbs(pool: &PoolNode, verbs: &[String], describe: &Describe) -> Result<(), Vec<Refusal>> {
    let p = &pool.name;
    let e = &pool.engine;
    let at = format!("pools.{p}.engine");
    let mut out: Vec<Refusal> = Vec::new();
    let refuse = |fact: String, wanted: String, available: String, action: &str| {
        Refusal::new(DOES_NOT_BEAR_OUT, fact, wanted, available, action).on(at.clone())
    };
    let rebuild = "Start the build the record describes, or write the record of the build that started \
                   (its tokens, read from that build's own documentation) and check the deployment against it as a new revision";
    if describe.engine != e.name {
        out.push(refuse(
            format!("Pool '{p}' was resolved against the record of engine '{}', and the engine that started reports itself as '{}'", e.name, describe.engine),
            format!("engine '{}'", e.name),
            format!("it reports '{}'", describe.engine),
            "Start the engine the pool names, or name the engine that started in the pool's `engine:` and check the deployment again",
        ));
    }
    if let Some(build) = &e.key.build
        && describe.build != *build
    {
        out.push(refuse(
            format!("Pool '{p}' was resolved under build {build} of engine '{}', and the engine reports build {}", e.name, describe.build),
            format!("build {build}"),
            format!("it reports build {}", describe.build),
            rebuild,
        ));
    }
    if let Some(platform) = &e.key.platform {
        let reported = describe.platform.as_ref();
        let name_ok = reported.is_some_and(|(n, _)| *n == platform.name);
        let version_ok = match (&platform.version, reported) {
            (Some(v), Some((_, rv))) => v == rv,
            (None, _) => true,
            (Some(_), None) => false,
        };
        if !(name_ok && version_ok) {
            let wanted = match &platform.version {
                Some(v) => format!("platform {} {v}", platform.name),
                None => format!("platform {}", platform.name),
            };
            let available = match reported {
                Some((n, v)) => format!("it reports platform {n} {v}"),
                None => "it reports no platform".to_string(),
            };
            out.push(refuse(
                format!("Pool '{p}' was resolved on {wanted}, the platform of its device class, and the engine that started does not say so"),
                wanted,
                available,
                "Start the member where the device class says, or correct the class's `platform:` in the cluster record and check the deployment again",
            ));
        }
    }
    for t in &e.tokens {
        let listed = describe.tokens.get(&t.section).map(Vec::as_slice).unwrap_or_default();
        if listed.contains(&t.name) {
            continue;
        }
        let whose = match &t.plugin {
            Some(plugin) => format!("the engine plugin '{plugin}' says"),
            None => format!("the record of engine '{}' says", e.name),
        };
        out.push(refuse(
            format!("Pool '{p}' uses {} '{}', which {whose} build {} has, and the engine that started does not list it", t.section, t.name, describe.build),
            format!("'{}' listed under `{}`", t.name, t.section),
            format!("it lists {} there", listing(listed)),
            rebuild,
        ));
    }
    let mut named: Vec<&String> = verbs.iter().collect();
    named.sort();
    named.dedup();
    for v in named {
        if describe.verbs.contains(v) {
            continue;
        }
        out.push(refuse(
            format!("A change of the deployment names the verb '{v}' on pool '{p}', and the engine that started does not list it"),
            format!("'{v}' listed under `verbs`"),
            format!("it lists {}", listing(&describe.verbs)),
            "Start a build that makes the verb, or take the change out of the deployment (a change it cannot make is made by replacing the unit)",
        ));
    }
    if out.is_empty() { Ok(()) } else { Err(out) }
}

/// The verbs the changes of `rd` name on pool `pool`: a change whose
/// `writes:` names the pool (`pools.<p>.…`, `replicas.pools.<p>.…`), or
/// names no pool at all. Sorted, each once.
pub fn verbs_named(rd: &ResolvedDeployment, pool: &str) -> Vec<String> {
    let mut out: Vec<String> = rd
        .changes
        .iter()
        .filter(|c| {
            let writes = c.writes.as_deref().unwrap_or_default();
            let segments: Vec<&str> = writes.split('.').collect();
            let named = match segments.as_slice() {
                ["pools", p, ..] | ["replicas", "pools", p, ..] => rd.pool(p).map(|_| *p),
                _ => None,
            };
            named.is_none_or(|p| p == pool)
        })
        .map(|c| c.does.clone())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// [`confirm_verbs`] for pool `pool` of `rd`, with the verbs its changes
/// name ([`verbs_named`]). A pool `rd` does not have is refused.
pub fn confirm_in(rd: &ResolvedDeployment, pool: &str, describe: &Describe) -> Result<(), Vec<Refusal>> {
    let Some(p) = rd.pool(pool) else {
        return Err(vec![Refusal::new(
            DOES_NOT_BEAR_OUT,
            format!("Deployment '{}' has no pool '{pool}' to confirm", rd.deployment),
            format!("pool '{pool}'"),
            format!("it has {}", listing(&rd.pools.iter().map(|p| p.name.clone()).collect::<Vec<_>>())),
            "Name a pool of the deployment",
        )]);
    };
    confirm_verbs(p, &verbs_named(rd, pool), describe)
}
