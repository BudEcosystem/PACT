// The tables a live change, the eval gate and the optimiser IR are read from:
// `spec/serving-change.yaml`, `spec/serving-gate.yaml` and `spec/serving-ir.yaml`.
// A case carries the whole parsed table as `table`, so no copy of it is here.
//
// There are two pattern languages here and they stay two functions. A pattern of a
// live change (`holds`) has `*` for one segment and `**` for any number, and the
// first row that holds a path wins. A pattern of the IR (`begins`) has `*` alone,
// and the longest row wins.
//
// A decider takes one case and answers one JSON object. A number in a case may
// arrive as a number or as its text, and both mean the same; an answer's numbers
// are numbers, a yes or no is a boolean, and something unknown is `null`.

import { seconds } from "../limits.ts";
import { trimmed } from "./amounts.ts";
import { wholeOf } from "./curve.ts";
import type { Answer, Case } from "./index.ts";

type Row = Record<string, unknown>;

// The gates a change may need, lightest first, and the one each row's word asks
// for: a `key` row's own run is the whole of the suites bound now.
const GATES = ["none", "smoke", "full"];
const ASKS_FOR = new Map([["none", "none"], ["smoke", "smoke"], ["full", "full"], ["key", "full"]]);

// A section of the case's table: its rows, or the words it lists.
function section<T>(c: Case, name: string): T[] {
  const written = (c.table as Row)[name];
  return Array.isArray(written) ? (written as T[]) : [];
}

// What a row writes under `key`, or null where it writes nothing.
function word(row: Row, key: string): string | null {
  const written = Object.hasOwn(row, key) ? row[key] : null;
  return written === null || written === undefined ? null : trimmed(written);
}

// A whole number written as a number or as its text.
function whole(written: unknown): number {
  const count = wholeOf(written);
  if (count === null) throw new Error(`\`${written}\` is not a whole number`);
  return count;
}

// --------------------------------------------------------------------------
// A live change: `spec/serving-change.yaml`.

// Whether a live-change pattern holds `path`: `*` is one segment, `**` any number of
// them, none included, and a pattern that ends first holds everything below it.
function holds(pattern: string, path: string, by = "."): boolean {
  const go = (p: string[], s: string[]): boolean => {
    if (p.length === 0) return true;
    const [head, ...rest] = p;
    if (head === "**") {
      for (let k = 0; k <= s.length; k += 1) if (go(rest, s.slice(k))) return true;
      return false;
    }
    return s.length > 0 && (head === "*" || head === s[0]) && go(rest, s.slice(1));
  };
  const parts = (text: string) => text.split(by).filter((x) => x !== "");
  return go(parts(trimmed(pattern)), parts(path));
}

function anyHolds(c: Case, name: string, by = "."): boolean {
  return section<string>(c, name).some((pattern) => holds(pattern, c.path as string, by));
}

// `{path, bound-at, table}` → `{is}`. A path of `topology:` is `T` whenever it is bound.
// Otherwise the first row that holds it, by its path or by when it is bound; where none
// does, `U`: replacing a unit is never wrong, only dearer.
export function decideChangeClass(c: Case): Answer {
  if (anyHolds(c, "topology")) return { is: "T" };
  for (const row of section<Row>(c, "classes")) {
    const pattern = word(row, "path"), when = word(row, "bound-at");
    if ((pattern !== null && holds(pattern, c.path as string)) || (when !== null && when === c["bound-at"])) {
      return { is: word(row, "class") };
    }
  }
  return { is: "U" };
}

// `{path, table}` → `{is}`: whether a change of `path` is a change of topology.
export function decideTopology(c: Case): Answer {
  return { is: anyHolds(c, "topology") };
}

// `{path, table}` → `{is}`: whether a lock input (`engines/<name>`) is the platform's.
export function decidePlatformInput(c: Case): Answer {
  return { is: anyHolds(c, "platform-inputs", "/") };
}

// `{path, table}` → `{class, pools}`: what a moved lock input does to what runs. The
// platform's is `P` on the pools whose `engine` it is; otherwise the first row of
// `lock-inputs:` that holds it (a `no-change:` row has no class and touches `none`), and
// where none does `P` on `every` pool: never wrong, only dearer.
export function decideLockInput(c: Case): Answer {
  if (anyHolds(c, "platform-inputs", "/")) return { class: "P", pools: "engine" };
  for (const row of section<Row>(c, "lock-inputs")) {
    if (holds(row.key as string, c.path as string, "/")) {
      return { class: word(row, "class"), pools: word(row, "pools") ?? "none" };
    }
  }
  return { class: "P", pools: "every" };
}

// `{path, table}` → `{is}`: whether a field bound at start starts no unit, so that a
// change to it, which names no pool, replaces none.
export function decideStartsNothing(c: Case): Answer {
  return { is: anyHolds(c, "starts-nothing") };
}

// `{path, table}` → `{is}`: whether a diff of two revisions compares it at all.
export function decideDiffed(c: Case): Answer {
  return { is: !anyHolds(c, "not-diffed") };
}

// `{path, table}` → `{family, default}`: the first row that holds the path; where none
// does, what the path means has changed, and it is put back.
export function decideDriftFamily(c: Case): Answer {
  for (const row of section<Row>(c, "drift-families")) {
    if (holds(row.path as string, c.path as string)) {
      return { family: word(row, "family"), default: word(row, "default") };
    }
  }
  return { family: "meaning", default: "revert" };
}

// `{path, how, table}` → `{is}`: the one writer of a field while it serves. `how` is what
// `decided:` says of the field, when it says. A row with a `how:` holds only a field
// chosen that way, and is written against the field's line in `decided:`. Where no row
// holds the field, the revision writes it.
export function decideWriter(c: Case): Answer {
  for (const row of section<Row>(c, "writers")) {
    const only = word(row, "how"), pattern = row.path as string;
    const held = only === null
      ? holds(pattern, c.path as string)
      : c.how === only && holds(pattern, `decided.${c.path}`);
    if (held) return { is: word(row, "writer") };
  }
  return { is: "revision" };
}

// --------------------------------------------------------------------------
// The eval gate: `spec/serving-gate.yaml`.

// `{facts, table}` → `{gate, dark, reasons}`: the heaviest gate a matched row asks for;
// dark when a matched row of that weight says so; and every matched row as
// `<when>: <says>`, in the table's order. A fact no row is about is refused: passed
// over, a misspelt one would ask for no gate.
export function decideGateNeed(c: Case): Answer {
  const rows = section<Record<string, string>>(c, "triggers");
  const facts = new Set((c.facts as unknown[]).map((f) => trimmed(f)));
  const unknown = [...facts].filter((f) => !rows.some((row) => row.when === f)).sort();
  if (unknown.length > 0) throw new Error(`\`${unknown[0]}\` is no fact the gate table has a row for`);
  let weight = 0;
  const matched = rows.filter((row) => facts.has(row.when)).map((row) => {
    const asks = GATES.indexOf(ASKS_FOR.get(row.gate) ?? "");
    if (asks < 0) throw new Error(`\`gate: ${row.gate}\` is no gate`);
    weight = Math.max(weight, asks);
    return { row, asks };
  });
  return {
    gate: GATES[weight],
    dark: weight > 0 && matched.some(({ row, asks }) => asks === weight && row.dark === "yes"),
    reasons: matched.map(({ row }) => `${row.when}: ${row.says}`),
  };
}

// `{table}` → `{cases}`: the fewest cases a suite needs to vouch for a change, where the
// site names no figure of its own.
export function decideMinimumCases(c: Case): Answer {
  return { cases: whole((c.table as Row)["minimum-cases"]) };
}

// --------------------------------------------------------------------------
// The optimiser's IR: `spec/serving-ir.yaml`.

// Whether an IR pattern is a prefix of `path`, segment by segment, `*` being any one.
function begins(pattern: string[], path: string[]): boolean {
  return pattern.length <= path.length && pattern.every((p, i) => p === "*" || p === path[i]);
}

// `{path, table}` → `{spec}`: the longest pattern wins, then the first written; null when
// none reads it.
export function decideIrRow(c: Case): Answer {
  const path = (c.path as string).split(".");
  let best: string | null = null, longest = 0;
  for (const row of section<Record<string, string>>(c, "spec-to-ir")) {
    const spec = trimmed(row.spec), pattern = spec.split(".");
    if (pattern.length > longest && begins(pattern, path)) {
      best = spec;
      longest = pattern.length;
    }
  }
  return { spec: best };
}

// `{attempts, table}` → `{seconds}`: `first` × `factor` for each attempt after the first,
// and never more than `at-most`.
export function decideBackoff(c: Case): Answer {
  const attempts = whole(c.attempts), written = (c.table as Row).backoff as Row;
  if (attempts < 1 || attempts >= 2 ** 32) {
    throw new Error("a patch that was turned down was tried at least once, and fewer than 2^32 times");
  }
  const first = seconds(written.first), atMost = seconds(written["at-most"]);
  if (first === null || atMost === null) {
    throw new Error("`backoff:` is written with a length of time that does not read");
  }
  const factor = whole(written.factor), cap = Math.trunc(atMost);
  let wait = Math.trunc(first);
  // A factor of nothing or one never reaches the cap, so it is not counted out.
  const times = factor > 1 ? attempts - 1 : Math.min(attempts - 1, 1);
  for (let i = 0; i < times && wait > 0 && wait < cap; i += 1) wait *= factor;
  return { seconds: Math.min(wait, cap) };
}

// `{word, table}` → `{reads}`: the measured quantity an agent's ceiling word is held on,
// or null for a word that is no ceiling.
export function decideCeiling(c: Case): Answer {
  return { reads: word(((c.table as Row).ceilings ?? {}) as Row, c.word as string) };
}

// `{table}` → `{share}`: the least share of the objective a proposal has to improve by,
// where a deployment names none of its own.
export function decideWorthItOver(c: Case): Answer {
  const text = trimmed((c.table as Row)["worth-it-over-default"]), share = Number(text);
  if (text === "" || Number.isNaN(share)) throw new Error("`worth-it-over-default:` is not a number");
  return { share };
}

// `{level, into, table}` → `{merged-by, auto-accept}`: who merges a proposal at a level
// written into a deployment, a record, a binding or a workspace, and when it may land
// without them (`no`, or `tuned-and-free`). The row of that level and that target. Where
// there is none, the first row of that target says whose it is, since what a patch is
// written into says who owns it, and a person always merges it.
export function decideProposalTarget(c: Case): Answer {
  const rows = section<Row>(c, "proposal-targets").filter((r) => (r.into as unknown[]).includes(c.into));
  const exact = rows.find((r) => (r.levels as unknown[]).includes(c.level));
  return {
    "merged-by": word(exact ?? rows[0] ?? {}, "merged-by") || "field-owner",
    "auto-accept": (exact && word(exact, "auto-accept")) || "no",
  };
}
