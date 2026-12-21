//! **`spec/serving-gate.yaml`, read** (docs/102 §6.11): the closed list of
//! facts the gate computes about a change, the row each fact matches, and the
//! gate the matched rows ask for together.
//!
//! The heaviest gate any matching row asks for is run (`none` < `smoke` <
//! `full`); a `key` row asks for that verdict key's own run, which is a full
//! run of the suites bound now, not dark. `dark` is said when a matched row
//! whose gate is the one chosen says `dark: yes`.
//!
//! Owner: slice S9.

use std::collections::BTreeSet;

use pact_doc::Node;
use pact_loader::serving::text_of;

use super::GateNeed;

/// One fact the gate computes about a change: the closed list
/// `spec/serving-gate.yaml` names under `when:`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Fact {
    ClassWorsens,
    ModelsChange,
    ComputePrecisionChanges,
    FallbackAdded,
    ReachableModelsChange,
    NumericsChange,
    TopologyChanges,
    FirstBindingOfPackage,
    NewlyBoundOrSuiteChanged,
    Unpinned,
    CountsOrPlacementOnly,
}

impl Fact {
    pub const ALL: [Fact; 11] = [
        Fact::ClassWorsens,
        Fact::ModelsChange,
        Fact::ComputePrecisionChanges,
        Fact::FallbackAdded,
        Fact::ReachableModelsChange,
        Fact::NumericsChange,
        Fact::TopologyChanges,
        Fact::FirstBindingOfPackage,
        Fact::NewlyBoundOrSuiteChanged,
        Fact::Unpinned,
        Fact::CountsOrPlacementOnly,
    ];
    pub const WORDS: &'static [&'static str] = &[
        "class-worsens",
        "models-change",
        "compute-precision-changes",
        "fallback-added",
        "reachable-models-change",
        "numerics-change",
        "topology-changes",
        "first-binding-of-package",
        "newly-bound-or-suite-changed",
        "unpinned",
        "counts-or-placement-only",
    ];

    pub fn word(self) -> &'static str {
        match self {
            Fact::ClassWorsens => "class-worsens",
            Fact::ModelsChange => "models-change",
            Fact::ComputePrecisionChanges => "compute-precision-changes",
            Fact::FallbackAdded => "fallback-added",
            Fact::ReachableModelsChange => "reachable-models-change",
            Fact::NumericsChange => "numerics-change",
            Fact::TopologyChanges => "topology-changes",
            Fact::FirstBindingOfPackage => "first-binding-of-package",
            Fact::NewlyBoundOrSuiteChanged => "newly-bound-or-suite-changed",
            Fact::Unpinned => "unpinned",
            Fact::CountsOrPlacementOnly => "counts-or-placement-only",
        }
    }

    pub fn from_word(word: &str) -> Option<Fact> {
        Fact::ALL.into_iter().find(|f| f.word() == word.trim())
    }
}

/// What one row asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowGate {
    None,
    Smoke,
    Full,
    /// That verdict key's own run.
    Key,
}

impl RowGate {
    pub const WORDS: &'static [&'static str] = &["none", "smoke", "full", "key"];

    pub fn from_word(word: &str) -> Option<RowGate> {
        match word.trim() {
            "none" => Some(RowGate::None),
            "smoke" => Some(RowGate::Smoke),
            "full" => Some(RowGate::Full),
            "key" => Some(RowGate::Key),
            _ => None,
        }
    }

    /// The gate run for it: a key's run is a full run of the suites bound now.
    pub fn need(self) -> GateNeed {
        match self {
            RowGate::None => GateNeed::None,
            RowGate::Smoke => GateNeed::Smoke,
            RowGate::Full | RowGate::Key => GateNeed::Full,
        }
    }
}

/// One row of `triggers:`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub when: Fact,
    pub gate: RowGate,
    pub dark: bool,
    pub says: String,
}

/// The table: its rows in file order, and the site default for the fewest
/// cases a suite needs to vouch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub rows: Vec<Row>,
    pub minimum_cases: u64,
}

impl Table {
    /// The table compiled into `pact`. A table that does not read is a
    /// defect of this build, held by a test, so it reads as one that asks for
    /// the full suite, dark, on every fact (never as one that asks for none).
    pub fn compiled() -> Table {
        pact_loader::serving::lock::serving_gate()
            .and_then(|n| Table::read(&n).ok())
            .unwrap_or_else(|| Table {
                rows: Fact::ALL
                    .into_iter()
                    .map(|when| Row {
                        when,
                        gate: RowGate::Full,
                        dark: true,
                        says: "the gate table does not read, so every suite runs".to_string(),
                    })
                    .collect(),
                minimum_cases: 1,
            })
    }

    /// The table written in `node`: every row's `when` a fact of the closed
    /// list, once; every fact a row; `gate` one of four words.
    pub fn read(node: &Node) -> Result<Table, String> {
        let mut rows = Vec::new();
        let mut seen = BTreeSet::new();
        for r in node
            .get("triggers")
            .and_then(Node::as_list)
            .unwrap_or_default()
        {
            let word = r.get("when").and_then(text_of).unwrap_or_default();
            let when = Fact::from_word(&word)
                .ok_or_else(|| format!("`when: {word}` is no fact the gate computes"))?;
            if !seen.insert(when) {
                return Err(format!("`when: {word}` is written twice"));
            }
            let g = r.get("gate").and_then(text_of).unwrap_or_default();
            let gate = RowGate::from_word(&g)
                .ok_or_else(|| format!("`gate: {g}` is none of {}", RowGate::WORDS.join(", ")))?;
            let dark = r
                .get("dark")
                .and_then(text_of)
                .is_some_and(|d| d == "yes" || d == "true");
            let says = r.get("says").and_then(text_of).unwrap_or_default();
            rows.push(Row {
                when,
                gate,
                dark,
                says,
            });
        }
        if let Some(missing) = Fact::ALL.into_iter().find(|f| !seen.contains(f)) {
            return Err(format!("no row says `when: {}`", missing.word()));
        }
        let minimum_cases = node
            .get("minimum-cases")
            .and_then(text_of)
            .and_then(|m| m.parse().ok())
            .ok_or_else(|| "`minimum-cases:` is not a whole number".to_string())?;
        Ok(Table {
            rows,
            minimum_cases,
        })
    }

    pub fn row(&self, fact: Fact) -> Option<&Row> {
        self.rows.iter().find(|r| r.when == fact)
    }

    /// The gate the facts ask for together: the heaviest; dark when a
    /// matched row at that weight says so; each matched row as
    /// `<when>: <says>`, in the table's order.
    pub fn need(&self, facts: &BTreeSet<Fact>) -> (GateNeed, bool, Vec<String>) {
        let matched: Vec<&Row> = self
            .rows
            .iter()
            .filter(|r| facts.contains(&r.when))
            .collect();
        let need = matched
            .iter()
            .map(|r| r.gate.need())
            .max()
            .unwrap_or(GateNeed::None);
        let dark =
            need != GateNeed::None && matched.iter().any(|r| r.gate.need() == need && r.dark);
        let reasons = matched
            .iter()
            .map(|r| format!("{}: {}", r.when.word(), r.says))
            .collect();
        (need, dark, reasons)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table compiled into `pact` reads, names every fact once, and
    /// holds docs/102 §6.11's gates. Mutation measured: dropping a row from
    /// `spec/serving-gate.yaml`, or turning `class-worsens` to `smoke`, fails
    /// this.
    #[test]
    fn the_compiled_table_reads_and_is_docs_102s() {
        let node =
            pact_loader::serving::lock::serving_gate().expect("spec/serving-gate.yaml parses");
        let t = Table::read(&node).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            t.rows.iter().map(|r| r.when.word()).collect::<Vec<_>>(),
            Fact::WORDS.to_vec()
        );
        assert_eq!(Fact::ALL.map(Fact::word).to_vec(), Fact::WORDS.to_vec());
        let gate = |f: Fact| t.row(f).map(|r| (r.gate, r.dark)).unwrap();
        for f in [
            Fact::ClassWorsens,
            Fact::ModelsChange,
            Fact::ComputePrecisionChanges,
            Fact::FallbackAdded,
        ] {
            assert_eq!(gate(f), (RowGate::Full, true), "{}", f.word());
        }
        assert_eq!(gate(Fact::ReachableModelsChange).0, RowGate::Full);
        assert_eq!(gate(Fact::NumericsChange).0, RowGate::Smoke);
        assert_eq!(gate(Fact::FirstBindingOfPackage).0, RowGate::Smoke);
        assert_eq!(gate(Fact::NewlyBoundOrSuiteChanged).0, RowGate::Key);
        assert_eq!(gate(Fact::CountsOrPlacementOnly), (RowGate::None, false));
        assert_eq!(t.minimum_cases, 1);
        assert_eq!(Table::compiled(), t);
    }

    /// Mutation measured: taking the lightest gate instead of the heaviest,
    /// or saying `dark` from a lighter row, fails this.
    #[test]
    fn the_heaviest_gate_wins_and_dark_is_its_rows() {
        let t = Table::compiled();
        let facts = |fs: &[Fact]| fs.iter().copied().collect::<BTreeSet<_>>();
        assert_eq!(t.need(&facts(&[])).0, GateNeed::None);
        let (need, dark, reasons) = t.need(&facts(&[Fact::NumericsChange, Fact::ClassWorsens]));
        assert_eq!((need, dark), (GateNeed::Full, true));
        assert_eq!(reasons.len(), 2);
        assert!(reasons[0].starts_with("class-worsens: "));
        // A full gate on the new mix is not dark, though a lighter row is.
        let (need, dark, _) = t.need(&facts(&[Fact::NumericsChange, Fact::ReachableModelsChange]));
        assert_eq!((need, dark), (GateNeed::Full, false));
        let (need, dark, _) = t.need(&facts(&[Fact::NumericsChange]));
        assert_eq!((need, dark), (GateNeed::Smoke, true));
        assert_eq!(
            t.need(&facts(&[Fact::NewlyBoundOrSuiteChanged])).0,
            GateNeed::Full
        );
        assert_eq!(
            t.need(&facts(&[Fact::CountsOrPlacementOnly])),
            (
                GateNeed::None,
                false,
                vec![format!(
                    "counts-or-placement-only: {}",
                    t.row(Fact::CountsOrPlacementOnly).unwrap().says
                )]
            )
        );
    }

    /// Mutation measured: accepting a `when:` outside the closed list fails
    /// this.
    #[test]
    fn a_table_with_an_unknown_fact_or_a_missing_row_does_not_read() {
        let parse =
            |s: &str| pact_doc::parse_yaml(s, camino::Utf8Path::new("serving-gate.yaml")).unwrap();
        let bad = parse("triggers:\n  - {when: the-moon-is-full, gate: none}\nminimum-cases: 1\n");
        assert!(Table::read(&bad).unwrap_err().contains("the-moon-is-full"));
        let short = parse(
            "triggers:\n  - {when: class-worsens, gate: full, dark: yes}\nminimum-cases: 1\n",
        );
        assert!(Table::read(&short).unwrap_err().contains("models-change"));
    }
}
