//! Composing one candidate deployment from a package, and writing it as
//! `deployment.yaml` text (S5).
//!
//! The draft is a document in the order a person reads one — `description`,
//! `cluster`, `uses`, `pools`, `route`, `replicas`, `promises`, `decided`,
//! `revision` — written by [`Y`], a small ordered tree whose text is the same
//! every time it is written: block maps, a leaf map or list in flow style
//! when it is short, a word plain when YAML reads it as that word and quoted
//! otherwise, and comment lines where the draft says something a field
//! cannot.

/// One value of the draft.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Y {
    /// Written as is: a number, `yes`, `no`.
    Word(String),
    /// A string, plain where YAML reads it back as the same string.
    Text(String),
    Map(Vec<Item>),
    List(Vec<Y>),
}

/// One line of a map: a key and its value, or a comment.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Item {
    Pair(String, Y),
    Note(String),
}

impl Y {
    pub(super) fn text(s: impl Into<String>) -> Y {
        Y::Text(s.into())
    }

    pub(super) fn word(s: impl Into<String>) -> Y {
        Y::Word(s.into())
    }

    pub(super) fn map(pairs: Vec<(&str, Y)>) -> Y {
        Y::Map(pairs.into_iter().map(|(k, v)| Item::Pair(k.to_string(), v)).collect())
    }

    /// The value at `key` of a map, made a map when it is not there.
    pub(super) fn child(&mut self, key: &str) -> &mut Y {
        let Y::Map(items) = self else {
            panic!("a child of a value that is not a map");
        };
        let i = match items.iter().position(|it| matches!(it, Item::Pair(k, _) if k == key)) {
            Some(i) => i,
            None => {
                items.push(Item::Pair(key.to_string(), Y::Map(Vec::new())));
                items.len() - 1
            }
        };
        match &mut items[i] {
            Item::Pair(_, v) => v,
            Item::Note(_) => unreachable!("found a pair"),
        }
    }

    /// Set `key` of a map to `value`, replacing what was there.
    pub(super) fn set(&mut self, key: &str, value: Y) {
        *self.child(key) = value;
    }

    /// Add a comment line to a map.
    pub(super) fn note(&mut self, line: impl Into<String>) {
        if let Y::Map(items) = self {
            items.push(Item::Note(line.into()));
        }
    }

    fn has_notes(&self) -> bool {
        match self {
            Y::Map(items) => items.iter().any(|it| match it {
                Item::Note(_) => true,
                Item::Pair(_, v) => v.has_notes(),
            }),
            Y::List(items) => items.iter().any(Y::has_notes),
            _ => false,
        }
    }

    fn is_scalar(&self) -> bool {
        matches!(self, Y::Word(_) | Y::Text(_))
    }

    /// Flow style: `{a: 1, b: [x, y]}`.
    fn flow(&self) -> String {
        match self {
            Y::Word(w) => w.clone(),
            Y::Text(t) => scalar(t),
            Y::Map(items) => {
                let inner: Vec<String> = items
                    .iter()
                    .filter_map(|it| match it {
                        Item::Pair(k, v) => Some(format!("{}: {}", scalar(k), v.flow())),
                        Item::Note(_) => None,
                    })
                    .collect();
                format!("{{{}}}", inner.join(", "))
            }
            Y::List(items) => format!("[{}]", items.iter().map(Y::flow).collect::<Vec<_>>().join(", ")),
        }
    }

    /// Whether a value is written in flow style where it stands.
    fn flows(&self) -> bool {
        self.is_scalar() || (!self.has_notes() && self.flow().len() <= 72 && self.depth() <= 3)
    }

    fn depth(&self) -> usize {
        match self {
            Y::Map(items) => 1 + items.iter().filter_map(|it| match it {
                Item::Pair(_, v) => Some(v.depth()),
                Item::Note(_) => None,
            }).max().unwrap_or(0),
            Y::List(items) => 1 + items.iter().map(Y::depth).max().unwrap_or(0),
            _ => 0,
        }
    }

    /// Block style, every line indented by `indent` spaces.
    pub(super) fn block(&self, indent: usize) -> String {
        let pad = " ".repeat(indent);
        let mut out = String::new();
        match self {
            Y::Map(items) => {
                for it in items {
                    match it {
                        Item::Note(line) => out.push_str(&format!("{pad}# {line}\n")),
                        Item::Pair(k, v) if v.flows() => out.push_str(&format!("{pad}{}: {}\n", scalar(k), v.flow())),
                        Item::Pair(k, v) => out.push_str(&format!("{pad}{}:\n{}", scalar(k), v.block(indent + 2))),
                    }
                }
            }
            Y::List(items) => {
                for v in items {
                    if v.flows() {
                        out.push_str(&format!("{pad}- {}\n", v.flow()));
                    } else {
                        let inner = v.block(indent + 2);
                        let rest = inner.strip_prefix(&" ".repeat(indent + 2)).unwrap_or(&inner);
                        out.push_str(&format!("{pad}- {rest}"));
                    }
                }
            }
            other => out.push_str(&format!("{pad}{}\n", other.flow())),
        }
        out
    }
}

/// A string as YAML reads it back: plain when it is a name, a number-like
/// word YAML keeps as text, or a length of time; quoted otherwise.
pub(super) fn scalar(s: &str) -> String {
    const READ_AS_OTHER: &[&str] = &["yes", "no", "true", "false", "null", "on", "off", "y", "n", "~"];
    let plain = !s.is_empty()
        && s.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '@' | '/'))
        && !READ_AS_OTHER.contains(&s.to_ascii_lowercase().as_str())
        && s.parse::<f64>().is_err();
    if plain { s.to_string() } else { serde_json::to_string(s).unwrap_or_default() }
}

/// A length of time as a draft writes it: whole milliseconds, at least one
/// (the schema's lengths of time are whole milliseconds).
pub(super) fn draft_duration(seconds: f64) -> String {
    format!("{}ms", ((seconds * 1000.0).round() as i64).max(1))
}

/// A length of time as `pact plan` shows it: milliseconds to a tenth below
/// a second, seconds to a thousandth above.
pub fn shown_duration(seconds: f64) -> String {
    let trim = |s: String| {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s
        }
    };
    if seconds < 1.0 {
        format!("{}ms", trim(format!("{:.1}", seconds * 1000.0)))
    } else {
        format!("{}s", trim(format!("{seconds:.3}")))
    }
}

/// A prediction's `low` and `high` as `pact plan` shows them: one figure
/// when they are equal, `at least <low>` for a floor, `unknown` for neither.
pub fn shown_range(low: Option<f64>, high: Option<f64>) -> String {
    match (low, high) {
        (Some(l), Some(h)) if l == h => shown_duration(l),
        (Some(l), Some(h)) => format!("{} to {}", shown_duration(l), shown_duration(h)),
        (Some(l), None) => format!("at least {}", shown_duration(l)),
        (None, Some(h)) => format!("at most {}", shown_duration(h)),
        (None, None) => "unknown".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The draft's text reads back as the values written.
    ///
    /// Mutation, measured: writing `scalar` plain always (no quotes) fails
    /// the read-back (the digest's colon, `yes` as text).
    #[test]
    fn a_draft_reads_back_as_what_was_written() {
        let mut y = Y::map(vec![
            ("description", Y::text("one: two")),
            ("version", Y::word("1")),
            ("digest", Y::text("sha256:ab")),
            ("word", Y::text("yes")),
            ("list", Y::List(vec![Y::map(vec![("class", Y::text("c-1"))])])),
        ]);
        y.note("a comment");
        y.child("pools").child("p").set("models", Y::List(vec![Y::text("m")]));
        let text = y.block(0);
        let back = pact_doc::parse_yaml(&text, camino::Utf8Path::new("d.yaml")).unwrap().to_json();
        assert_eq!(back["description"], "one: two", "{text}");
        assert_eq!(back["version"], 1, "{text}");
        assert_eq!(back["digest"], "sha256:ab", "{text}");
        assert_eq!(back["word"], "yes", "{text}");
        assert_eq!(back["list"][0]["class"], "c-1", "{text}");
        assert_eq!(back["pools"]["p"]["models"][0], "m", "{text}");
        assert!(text.contains("# a comment\n"), "{text}");
    }

    #[test]
    fn lengths_of_time_are_written_in_whole_milliseconds_and_shown_to_a_tenth() {
        assert_eq!(draft_duration(0.0214), "21ms");
        assert_eq!(draft_duration(0.0000001), "1ms");
        assert_eq!(shown_duration(0.008358), "8.4ms");
        assert_eq!(shown_duration(0.02), "20ms");
        assert_eq!(shown_duration(1.25), "1.25s");
    }
}
