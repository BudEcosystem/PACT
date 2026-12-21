//! **Stable ids, content signatures and DNS-safe names** (docs/102 §7.2).
//!
//! ```text
//! id      := <deployment> "#" <segment> ( "/" <segment> )*
//! segment := <kind> "/" <key>
//! key     := the authored map key, after role binding, percent-encoded
//! ```
//!
//! A key is the map key as it stands in the merged deployment: a package's
//! role is already replaced by the pool or work it is bound to. Every byte of
//! it outside `[A-Za-z0-9._-]` is written `%XX`, in upper-case hex of its
//! UTF-8 bytes, so a key can never forge a `/`, a `#` or an edge's `->`.
//!
//! An id is never made of a list position, a value, a file, a line, a package
//! name or a version: renaming one work leaves every other id as it was, and
//! reordering a map or a keyed list changes nothing. What a node holds is
//! [`sig`]: a changed value changes the signature and never the id.

use sha2::{Digest, Sha256};

/// `key` with every byte outside `[A-Za-z0-9._-]` written `%XX`.
pub fn encode(key: &str) -> String {
    let mut out = String::with_capacity(key.len());
    for b in key.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The id of a node reached through `segments`, each `(kind, key)`.
pub fn node(deployment: &str, segments: &[(&str, &str)]) -> String {
    let path: Vec<String> = segments
        .iter()
        .map(|(kind, key)| format!("{kind}/{}", encode(key)))
        .collect();
    format!("{}#{}", encode(deployment), path.join("/"))
}

pub fn work(d: &str, w: &str) -> String {
    node(d, &[("work", w)])
}

/// `<d>#work/<w>:in/<payload>` or `:out/<payload>`.
pub fn port(d: &str, w: &str, direction: &str, payload: &str) -> String {
    format!("{}:{direction}/{}", work(d, w), encode(payload))
}

pub fn pool(d: &str, p: &str) -> String {
    node(d, &[("pool", p)])
}

/// The engine instance template of a pool (L4).
pub fn engine(d: &str, p: &str) -> String {
    format!("{}/engine", pool(d, p))
}

/// The unit of a pool: what `disturbs:` names.
pub fn unit(d: &str, p: &str) -> String {
    format!("{}/unit", pool(d, p))
}

pub fn member(d: &str, p: &str, m: &str) -> String {
    format!("{}/member/{}", unit(d, p), encode(m))
}

pub fn setting(d: &str, p: &str, neutral: &str) -> String {
    node(d, &[("pool", p), ("setting", neutral)])
}

pub fn assignment(d: &str, p: &str, class: &str) -> String {
    node(d, &[("pool", p), ("assign", class)])
}

pub fn keep(d: &str, k: &str) -> String {
    node(d, &[("keep", k)])
}

pub fn tier(d: &str, k: &str, t: &str) -> String {
    node(d, &[("keep", k), ("tier", t)])
}

pub fn hand_off(d: &str, h: &str) -> String {
    node(d, &[("hand-off", h)])
}

/// `<d>#edge/<family>/<from-kind>.<from-key>-><to-kind>.<to-key>[/<payload>]`.
/// A kind never holds a dot, so the first dot of each end splits it.
pub fn edge(d: &str, family: &str, from: (&str, &str), to: (&str, &str), payload: Option<&str>) -> String {
    let mut id = format!(
        "{}#edge/{}/{}.{}->{}.{}",
        encode(d),
        encode(family),
        from.0,
        encode(from.1),
        to.0,
        encode(to.1)
    );
    if let Some(p) = payload {
        id.push('/');
        id.push_str(&encode(p));
    }
    id
}

pub fn route(d: &str) -> String {
    format!("{}#route", encode(d))
}

/// `<d>#route/then/<from>-><to>`.
pub fn step(d: &str, from: &str, to: &str) -> String {
    format!("{}/then/{}->{}", route(d), encode(from), encode(to))
}

pub fn chooser(d: &str, scorer: &str) -> String {
    format!("{}/chooser/{}", route(d), encode(scorer))
}

pub fn admission(d: &str) -> String {
    format!("{}/admission", route(d))
}

pub fn round(d: &str, w: &str) -> String {
    format!("{}/round/{}", route(d), encode(w))
}

pub fn change(d: &str, does: &str) -> String {
    node(d, &[("change", does)])
}

pub fn decision(d: &str, path: &str) -> String {
    node(d, &[("decision", path)])
}

pub fn cluster(d: &str, c: &str) -> String {
    node(d, &[("cluster", c)])
}

pub fn class(d: &str, c: &str, class: &str) -> String {
    node(d, &[("cluster", c), ("class", class)])
}

pub fn level(d: &str, c: &str, level: &str) -> String {
    node(d, &[("cluster", c), ("level", level)])
}

pub fn storage(d: &str, c: &str, s: &str) -> String {
    node(d, &[("cluster", c), ("storage", s)])
}

pub fn machine(d: &str, c: &str, m: &str) -> String {
    node(d, &[("cluster", c), ("machine", m)])
}

/// The content signature of a node: `sha256:` over the canonical JSON of
/// `value` with every `id`, `sig` and `provenance` key removed, at any depth.
/// Where a line was written, and what a node is called, never move it.
pub fn sig(value: &serde_json::Value) -> String {
    let mut bare = value.clone();
    strip(&mut bare);
    format!("sha256:{}", hex(super::json::canonical(&bare).as_bytes()))
}

fn strip(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            map.retain(|k, _| !matches!(k.as_str(), "id" | "sig" | "provenance"));
            for v in map.values_mut() {
                strip(v);
            }
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(strip),
        _ => {}
    }
}

/// Lower-case hex of sha256 of `bytes`.
pub fn hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

/// A name a target accepts as an object name: lower case, every run of
/// characters outside `[a-z0-9-]` one `-`, no `-` at either end. Longer than
/// `limit`, it is the first `limit − 9` characters, `-`, and the first eight
/// hex digits of sha256 of `id` — so two long names that share a beginning
/// stay apart, and the same id always gives the same name.
pub fn dns(text: &str, id: &str, limit: usize) -> String {
    let mut out = String::with_capacity(text.len());
    let mut dash = false;
    for c in text.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
            dash = false;
        } else if !dash {
            out.push('-');
            dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.len() <= limit {
        return trimmed;
    }
    let keep = limit.saturating_sub(9);
    let head = trimmed[..keep].trim_end_matches('-');
    format!("{head}-{}", &hex(id.as_bytes())[..8])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_percent_encoded_outside_its_safe_bytes() {
        assert_eq!(encode("read-prompt"), "read-prompt");
        assert_eq!(encode("memory.device-fraction"), "memory.device-fraction");
        assert_eq!(encode("kv/connector-a"), "kv%2Fconnector-a");
        assert_eq!(encode("a b#c>"), "a%20b%23c%3E");
        assert_eq!(encode("é"), "%C3%A9");
    }

    #[test]
    fn ids_are_formed_from_kinds_and_keys() {
        assert_eq!(work("chat-b-pd", "read-prompt"), "chat-b-pd#work/read-prompt");
        assert_eq!(port("d", "w", "in", "kv"), "d#work/w:in/kv");
        assert_eq!(member("d", "p", "m"), "d#pool/p/unit/member/m");
        assert_eq!(setting("d", "p", "a.b"), "d#pool/p/setting/a.b");
        assert_eq!(tier("d", "k", "host"), "d#keep/k/tier/host");
        assert_eq!(
            edge("chat-b-pd", "cut", ("pool", "readers"), ("pool", "writers"), Some("kv")),
            "chat-b-pd#edge/cut/pool.readers->pool.writers/kv"
        );
        assert_eq!(edge("d", "unit", ("pool", "p"), ("pool", "p"), None), "d#edge/unit/pool.p->pool.p");
        assert_eq!(step("d", "a", "b"), "d#route/then/a->b");
        assert_eq!(chooser("d", "load"), "d#route/chooser/load");
        assert_eq!(class("d", "site-a", "gpu-80g"), "d#cluster/site-a/class/gpu-80g");
        // A key cannot forge the edge's arrow or a segment.
        assert_eq!(step("d", "a->b", "c"), "d#route/then/a-%3Eb->c");
    }

    #[test]
    fn a_signature_ignores_ids_and_provenance_at_any_depth() {
        let a = serde_json::json!({"id": "x", "sig": "s", "v": 1, "inner": [{"id": "y", "provenance": {"at": "a:1:1"}, "w": 2}]});
        let b = serde_json::json!({"inner": [{"w": 2, "provenance": {"at": "b:9:9"}, "id": "z"}], "v": 1, "id": "q"});
        assert_eq!(sig(&a), sig(&b));
        let c = serde_json::json!({"id": "x", "v": 2, "inner": [{"w": 2}]});
        assert_ne!(sig(&a), sig(&c));
        assert!(sig(&a).starts_with("sha256:"));
    }

    #[test]
    fn a_dns_name_is_lower_case_and_bounded() {
        assert_eq!(dns("Chat-B-PD--readers", "id", 63), "chat-b-pd-readers");
        assert_eq!(dns("a_b.c", "id", 63), "a-b-c");
        let long = "x".repeat(80);
        let name = dns(&long, "some-id", 63);
        assert_eq!(name.len(), 63);
        assert!(name.starts_with(&"x".repeat(54)));
        assert_eq!(&name[55..], &hex(b"some-id")[..8]);
        assert_ne!(dns(&long, "other-id", 63), name);
    }
}
