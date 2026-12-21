//! **The YAML emitter** (plan §5.8): what `pact render --to` and the golden
//! files write.
//!
//! Block style; keys in the value's own order; every string double-quoted
//! with JSON's escapes (which YAML 1.2 reads the same way); whole numbers,
//! numbers and yes/no bare; nothing as `null`; an empty list `[]` and an
//! empty map `{}`. Several documents are joined by `---`.

use serde_json::Value;

/// One document.
pub fn emit(value: &Value) -> String {
    let mut out = String::new();
    match value {
        Value::Object(m) if !m.is_empty() => map(&mut out, m, 0),
        Value::Array(a) if !a.is_empty() => list(&mut out, a, 0),
        other => {
            out.push_str(&scalar(other));
            out.push('\n');
        }
    }
    out
}

/// Several documents, joined by `---`.
pub fn emit_all(values: &[Value]) -> String {
    values.iter().map(emit).collect::<Vec<_>>().join("---\n")
}

fn scalar(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => Value::String(s.clone()).to_string(),
        Value::Array(_) => "[]".to_string(),
        Value::Object(_) => "{}".to_string(),
    }
}

fn is_block(v: &Value) -> bool {
    match v {
        Value::Object(m) => !m.is_empty(),
        Value::Array(a) => !a.is_empty(),
        _ => false,
    }
}

fn key(k: &str) -> String {
    Value::String(k.to_string()).to_string()
}

fn map(out: &mut String, m: &serde_json::Map<String, Value>, indent: usize) {
    let pad = " ".repeat(indent);
    for (k, v) in m {
        if is_block(v) {
            out.push_str(&format!("{pad}{}:\n", key(k)));
            block(out, v, indent + 2);
        } else {
            out.push_str(&format!("{pad}{}: {}\n", key(k), scalar(v)));
        }
    }
}

fn list(out: &mut String, items: &[Value], indent: usize) {
    let pad = " ".repeat(indent);
    for item in items {
        match item {
            Value::Object(m) if !m.is_empty() => {
                // The first key on the dash's line, the rest under it.
                let mut first = String::new();
                map(&mut first, m, indent + 2);
                let body = first.strip_prefix(&" ".repeat(indent + 2)).unwrap_or(&first);
                out.push_str(&format!("{pad}- {body}"));
            }
            Value::Array(a) if !a.is_empty() => {
                out.push_str(&format!("{pad}-\n"));
                list(out, a, indent + 2);
            }
            other => out.push_str(&format!("{pad}- {}\n", scalar(other))),
        }
    }
}

fn block(out: &mut String, v: &Value, indent: usize) {
    match v {
        Value::Object(m) => map(out, m, indent),
        Value::Array(a) => list(out, a, indent),
        _ => {}
    }
}
