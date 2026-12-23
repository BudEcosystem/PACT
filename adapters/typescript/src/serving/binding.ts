// Whether a demand binds to a catalogue row, against that row's measured
// figures: `crates/pact-control/src/figures/bind.rs`, and the report
// `figures::report_json` prints, key for key.
//
// The run summed is the one the demand's spreads bound: as many steps as the p95 of
// a session's turns, rounded up; prompts that grow in a straight line from the
// smallest to the largest; every answer the p95 answer. A prompt longer than the
// longest one measured has no figure, and neither has a row whose measurement does
// not name its harness and sample size; a promise on an unknown figure is refused.
//
// A decider takes one case and answers one JSON object. A number in a case may
// arrive as a number or as its text, and both mean the same; an answer's numbers
// are numbers, a yes or no is a boolean, and something unknown is `null`.

import { milliseconds, seconds } from "../limits.ts";
import { trimmed } from "./amounts.ts";
import { type Curve, curveAt, readCurve, secondsText, textOf, wholeOf } from "./curve.ts";
import type { Answer, Case } from "./index.ts";
import { held } from "./statistic.ts";
import { decideVersion } from "./versions.ts";

// The promises the sums are held to, in the order they are checked.
const CHECKED = ["per-word-under", "first-reply-within", "finishes-within"];
// How far requests that share a start reuse it, in the words a host says it.
const REUSE = ["guaranteed", "opportunistic", "none"];
// What a promise is held at when the demand does not say.
const PROMISED_WHEN_UNSAID = "p95";

type Spread = { "at-least": unknown; typical: unknown; p95: unknown; "at-most": unknown };
type Demand = {
  workspace: string;
  agent?: string | null;
  model: string;
  promises: Record<string, string>;
  implied: string[];
  requests: { in: Spread; out: Spread }[];
  turns?: { "per-session": Spread } | null;
  reuse?: Spread | null;
};
type Reuse = Record<string, { reuse: string; because: string; revision?: string }>;

type Run = { steps: number; smallest: number; largest: number; p95: number; answer: number; reuse: number };

function runOf(demand: Demand): Run | null {
  const shapes = demand.requests ?? [];
  if (shapes.length === 0) return null;
  const smallest = Math.min(...shapes.map(({ in: i }) =>
    Number(i["at-least"]) > 0 ? Number(i["at-least"]) : Number(i.typical)));
  const turns = demand.turns?.["per-session"];
  return {
    steps: turns ? Math.max(1, Math.ceil(Math.max(Number(turns.p95), Number(turns.typical)))) : 1,
    smallest,
    largest: Math.max(smallest, ...shapes.map(({ in: i }) => Math.max(Number(i["at-most"]), Number(i.p95)))),
    p95: Math.max(...shapes.map(({ in: i }) => Math.max(Number(i.p95), Number(i.typical)))),
    answer: Math.max(...shapes.map(({ out: o }) => Math.max(Number(o.p95), Number(o.typical)))),
    reuse: demand.reuse ? Math.max(Number(demand.reuse.typical), 0) : 0,
  };
}

// The prompt of a run's `step`, counted from nothing.
function promptOf(run: Run, step: number): number {
  if (run.steps <= 1) return run.p95;
  return run.smallest + (run.largest - run.smallest) * step / (run.steps - 1);
}

// The three sums of one bound, each `null` when a figure it needs is unknown.
type Bound = { first: number | null; run: number | null; perWord: number | null };
const UNKNOWN: Bound = { first: null, run: null, perWord: null };

function sums(run: Run, reads: Curve, writes: Curve, withReuse: boolean): Bound {
  const fresh = (prompt: number) => (withReuse ? Math.max(prompt - run.reuse, 1) : prompt);
  const rate = (prompt: number) => {
    const said = curveAt(writes, prompt);
    return said !== null && said > 0 ? said : null;
  };
  const taken = (prompt: number, read: number, words: number) => {
    const reading = curveAt(reads, read), writing = rate(prompt);
    return reading === null || writing === null ? null : reading + words / writing;
  };
  let total: number | null = 0, largest = 0;
  for (let step = 0; step < run.steps; step += 1) {
    const prompt = promptOf(run, step);
    largest = Math.max(largest, prompt);
    const one = taken(prompt, step === 0 ? prompt : fresh(prompt), run.answer);
    total = total === null || one === null ? null : total + one;
  }
  const slowest = rate(largest);
  let first = taken(run.p95, fresh(run.p95), 1);
  if (withReuse && first !== null) {
    // A run's first request has nothing to reuse, so it is read whole.
    const prompt = promptOf(run, 0), cold = taken(prompt, prompt, 1);
    first = cold === null ? null : Math.max(cold, first);
  }
  return {
    first,
    run: total,
    perWord: slowest === null ? null : 1 / slowest,
  };
}

function boundOf(bound: Bound, word: string): number | null {
  if (word === "per-word-under") return bound.perWord;
  return word === "first-reply-within" ? bound.first : bound.run;
}

// A promised length of time in seconds, whole milliseconds as `pact` counts them;
// `null` for one that does not read.
function limitOf(promised: string): number | null {
  const read = seconds(promised);
  if (read === null || !(read * 1000 < 2 ** 64)) return null;
  const ms = milliseconds(read);
  return Math.floor(ms / 1000) + (ms % 1000) * 1e6 / 1e9;
}

const said = (sum: number | null) => (sum === null ? "unknown" : secondsText(sum));

// The verdicts of one bound, the words it refuses, and the words whose sum holds on
// figures at a statistic that does not keep the promise's.
type Judged = { verdicts: Record<string, unknown>; refused: string[]; provisional: string[] };

function judge(demand: Demand, bound: Bound, measured: string | null): Judged {
  const { promises } = demand;
  const promised = trimmed(promises.statistic ?? "") || PROMISED_WHEN_UNSAID;
  const kept = held(measured, promised);
  const out: Judged = { verdicts: {}, refused: [], provisional: [] };
  for (const word of CHECKED) {
    const limit = Object.hasOwn(promises, word) ? limitOf(promises[word]) : null;
    if (limit === null) continue;
    const predicted = boundOf(bound, word);
    const holds = predicted === null ? null : predicted <= limit;
    if (holds !== true) out.refused.push(word);
    else if (!kept.holds) out.provisional.push(word);
    out.verdicts[word] = {
      promised: promises[word],
      predicted: said(predicted),
      holds,
      implied: demand.implied.includes(word),
      statistic: { measured, promised, keeps: kept.holds, says: kept.says },
    };
  }
  return out;
}

function boundJson(run: Run | null, bound: Bound, decides: boolean, judged: Judged, says: string): Answer {
  return {
    decides,
    steps: run === null ? null : run.steps,
    "first-reply": said(bound.first),
    run: said(bound.run),
    "per-word": said(bound.perWord),
    verdicts: judged.verdicts,
    says,
  };
}

// ── what the catalogue says ─────────────────────────────────────────────────

const isMap = (node: unknown): node is Record<string, unknown> =>
  typeof node === "object" && node !== null && !Array.isArray(node);

// The value under `path`, one key at a time; `undefined` where a step is not there.
function get(node: unknown, ...path: string[]): unknown {
  for (const key of path) {
    if (!isMap(node) || !Object.hasOwn(node, key)) return undefined;
    node = node[key];
  }
  return node ?? undefined;
}

const items = (node: unknown): [string, unknown][] => (isMap(node) ? Object.entries(node) : []);
const list = (node: unknown): unknown[] => (Array.isArray(node) ? node : []);
const text = (node: unknown): string => textOf(node) ?? "";

// The words of a list, or one word written alone.
const words = (node: unknown): string[] =>
  (Array.isArray(node) ? node : [node]).map(textOf).filter((w) => w !== null);

// Names in the order of their characters, as the other ports sort them. The default
// order compares halves of a character, and puts a rare one before a common one.
function inOrder(a: string, b: string): number {
  const x = [...a], y = [...b];
  for (let i = 0; i < Math.min(x.length, y.length); i += 1) {
    const by = x[i].codePointAt(0)! - y[i].codePointAt(0)!;
    if (by !== 0) return by;
  }
  return x.length - y.length;
}

// The deployments a row's `served-by` lines name, in the order written.
const servedBy = (catalogue: unknown, row: string): string[] =>
  list(get(catalogue, "models", row, "served-by"))
    .map((line) => textOf(get(line, "deployment"))).filter((d) => d !== null);

type Measured = { deployment: string; statistic: string | null; reads: Curve; writes: Curve };

// What a row is bound on: the first of its deployments that may be bound and whose
// measurement names its harness and sample size and has both tables.
function measuredOf(catalogue: unknown, row: string, reuse: Reuse): Measured | null {
  for (const deployment of servedBy(catalogue, row)) {
    if (!bindable(catalogue, deployment)) continue;
    const record = get(catalogue, "measurements", deployment);
    if (!text(get(record, "provenance", "harness"))) continue;
    if (wholeOf(get(record, "provenance", "sample-size")) === null) continue;
    if (takenElsewhere(record, Object.hasOwn(reuse, deployment) ? reuse[deployment].revision : undefined)) continue;
    const reads = readCurve(get(record, "input-seconds") as Record<string, unknown> | undefined);
    const writes = readCurve(get(record, "output-per-second") as Record<string, unknown> | undefined);
    if (reads === null || writes === null) continue;
    return { deployment, statistic: text(get(record, "statistic")) || null, reads, writes };
  }
  return null;
}

// Whether a measurement was taken at another revision than `revision`, the digest of the
// deployment as it stands, or names none: `revision:` is that digest, or twelve or more of
// its first hex digits. Undefined, where the host says no digest, decides nothing.
function takenElsewhere(record: unknown, revision: string | undefined): boolean {
  if (revision === undefined) return false;
  const digits = (written: string) => written.trim().replace(/^sha256:/, "").toLowerCase();
  const taken = digits(text(get(record, "revision")) || "");
  return taken.length < 12 || !digits(revision).startsWith(taken);
}

// ── research, which nothing binds ───────────────────────────────────────────
//
// `crates/pact-loader/src/serving/research.rs`. A research package's gate lifts when
// every capability it requires is listed, at an exposure anybody may use, by the engine
// of each pool its roles stand for or by a plugin installed into it.

const LIFTS_AT = ["stable", "plugin"];

// The one part of an engine record that is one capability and not a map of them, and
// the one whose maps of capabilities are a level down.
const ONE_CAPABILITY = "stage-contract";
const CAPABILITIES_BELOW: Record<string, string[]> = { parsers: ["tool-calls", "reasoning"] };

// Whether the catalogue has this deployment and nothing makes it research.
function bindable(catalogue: unknown, deployment: string): boolean {
  const written = get(catalogue, "deployments", deployment);
  return written !== undefined && !waitsForResearch(catalogue, written);
}

function waitsForResearch(catalogue: unknown, deployment: unknown): boolean {
  for (const use of list(get(deployment, "uses"))) {
    const held = get(catalogue, "packages", text(get(use, "package")), text(get(use, "version")));
    if (text(get(held, "status")) === "research" && !lifted(catalogue, deployment, use, held)) return true;
  }
  return items(get(deployment, "pools")).some(([, pool]) =>
    text(get(catalogue, "engines", text(get(pool, "engine")), "kind")) === "research");
}

// Whether every token the package requires is there, on every pool that needs it. One
// that requires nothing never is: nothing listed could show an engine runs it.
function lifted(catalogue: unknown, deployment: unknown, use: unknown, held: unknown): boolean {
  const needed = items(get(held, "requires")).flatMap(([role, tokens]) =>
    poolsOf(deployment, words(get(use, "roles", role))).flatMap((pool) =>
      words(tokens).map((token) => exposureOf(catalogue, text(get(pool, "engine")), token))));
  return needed.length > 0 && needed.every((at) => at !== null && LIFTS_AT.includes(at));
}

// The pools a role stands for: those it is bound to, and those that run the work it is.
function poolsOf(deployment: unknown, boundTo: string[]): unknown[] {
  const pools = new Map(items(get(deployment, "pools")));
  return boundTo.flatMap((name) => pools.has(name)
    ? [pools.get(name)]
    : [...pools.values()].filter((pool) => words(get(pool, "runs")).includes(name)));
}

// `text` cut at its first `mark`; the second part is empty when it holds none.
function cut(whole: string, mark: string): [string, string] {
  const i = whole.indexOf(mark);
  return i < 0 ? [whole, ""] : [whole.slice(0, i), whole.slice(i + 1)];
}

// How exposed `<section>.<name>` is on an engine; `null` when nothing lists it.
function exposureOf(catalogue: unknown, engine: string, token: string): string | null {
  let [section, name] = cut(trimmed(token), ".");
  const [below, rest] = cut(name, ".");
  if (rest && Object.hasOwn(CAPABILITIES_BELOW, section) && CAPABILITIES_BELOW[section].includes(below)) {
    [section, name] = [`${section}.${below}`, rest];
  }
  const whole = listed(catalogue, engine, section, name);
  if (whole !== null) return whole.exposure;
  // `keeps.kv.found-by.prefix`: the token `kv`, whose `found-by:` holds `prefix`.
  const [first, deeper] = cut(name, ".");
  const found = deeper ? listed(catalogue, engine, section, first) : null;
  if (found === null) return null;
  const last = deeper.lastIndexOf(".");
  const holds = at(found.node, deeper) !== undefined
    || words(last < 0 ? found.node : at(found.node, deeper.slice(0, last))).includes(deeper.slice(last + 1));
  return holds ? found.exposure : null;
}

// The capability and its exposure, from the engine's own record or, after it, from a
// plugin installed into it, in name order.
function listed(
  catalogue: unknown, engine: string, section: string, name: string,
): { node: unknown; exposure: string } | null {
  const record = get(catalogue, "engines", engine);
  if (record === undefined) return null;
  const plugins = installed(catalogue, engine);
  const sources: [unknown, string][] = [
    [record, "stable"], ...plugins.map(([, p]): [unknown, string] => [get(p, "tokens"), "plugin"]),
  ];
  for (const [source, unsaid] of sources) {
    const node = entryOf(at(source, section), section, name);
    if (node === undefined || !tokenHolds(catalogue, engine, plugins, node)) continue;
    const written = get(node, "exposure");
    return { node, exposure: typeof written === "string" ? trimmed(written) : unsaid };
  }
  return null;
}

function entryOf(node: unknown, section: string, name: string): unknown {
  if (node === undefined || section === ONE_CAPABILITY) return node;
  const own = get(node, name);
  if (own !== undefined || name.includes("/")) return own;
  // `hand-off-protocol.kv` is any `kv/<connector>`.
  return items(node).find(([key]) => key.includes("/") && cut(key, "/")[0] === name)?.[1];
}

// The value at a dotted path, where a key may itself hold dots.
function at(node: unknown, path: string): unknown {
  const parts = path.split(".").filter((p) => p !== "");
  if (parts.length === 0) return node;
  if (Array.isArray(node)) {
    const index = wholeOf(parts[0]);
    return index === null || index >= node.length ? undefined : at(node[index], parts.slice(1).join("."));
  }
  for (let take = 1; take <= parts.length; take += 1) {
    const below = get(node, parts.slice(0, take).join("."));
    const found = below === undefined ? undefined : at(below, parts.slice(take).join("."));
    if (found !== undefined) return found;
  }
  return undefined;
}

// What kind of thing each version range written is of, its name, and the range.
type Range = { kind: string; of: string; range: unknown };

function ranges(written: unknown): Range[] {
  return (Array.isArray(written) ? written : [written]).flatMap((entry) => {
    const kind = ["engine", "platform", "plugin"].find((k) => typeof get(entry, k) === "string");
    return kind === undefined ? [] : [{ kind, of: text(get(entry, kind)), range: get(entry, "range") }];
  });
}

// Whether any range admits the record's build. A range or a build that does not read
// decides nothing, so it admits.
function admits(written: Range[], record: unknown): boolean {
  const build = text(get(record, "build", "version"));
  if (!/^[0-9]+(\.[0-9]+)*$/.test(build)) return true;
  return written.some(({ range }) => {
    const one = textOf(range);
    const answer = one === null ? {} : decideVersion({ written: one, against: [build] }) as { admits?: boolean[] };
    return answer.admits === undefined || answer.admits[0];
  });
}

// The plugins whose `versions:` name the engine and admit its build, in name order.
function installed(catalogue: unknown, engine: string): [string, unknown][] {
  const record = get(catalogue, "engines", engine);
  return items(get(catalogue, "records", "engine-plugins"))
    .filter(([, plugin]) => {
      const mine = ranges(get(plugin, "versions")).filter((r) => r.kind === "engine" && r.of === engine);
      return mine.length > 0 && admits(mine, record);
    })
    .sort(([a], [b]) => inOrder(a, b));
}

// Whether a capability's own `versions:` hold. A platform's range is not decided here:
// nothing in a deployment names a platform's version.
function tokenHolds(catalogue: unknown, engine: string, plugins: [string, unknown][], token: unknown): boolean {
  const written = ranges(get(token, "versions"));
  return written.every(({ kind, of }) => {
    const same = written.filter((r) => r.kind === kind && r.of === of);
    if (kind === "engine" && of === engine) return admits(same, get(catalogue, "engines", engine));
    if (kind !== "plugin") return true;
    const plugin = plugins.find(([name]) => name === of);
    return plugin !== undefined && admits(same, plugin[1]);
  });
}

// ── the report ──────────────────────────────────────────────────────────────

function reuseOf(reuse: Reuse, deployment: string): { reuse: string; because: string } {
  if (!Object.hasOwn(reuse, deployment)) {
    return {
      reuse: "none",
      because: `nothing says how '${deployment}' reuses a prefix, so no reuse is counted on`,
    };
  }
  const given = reuse[deployment];
  if (!REUSE.includes(given.reuse)) {
    throw new Error(`'${deployment}' reuses a prefix '${given.reuse}', which is none of ${REUSE.join(", ")}`);
  }
  return given;
}

// The report on `row` alone, naming no other.
function bindOne(demand: Demand, catalogue: unknown, row: string, reuse: Reuse): Answer {
  const run = runOf(demand);
  const measured = measuredOf(catalogue, row, reuse);
  if (measured === null) {
    const judged = judge(demand, UNKNOWN, null);
    const served = servedBy(catalogue, row);
    const research = served.length > 0 && !served.some((d) => bindable(catalogue, d));
    let why = `'${row}' has no measurement naming its harness and sample size and `
      + "taken at the revision serving it: every figure is unknown";
    if (research) {
      why = `'${row}' is served only by ${served.map((d) => `'${d}'`).join(" and ")}, which nothing `
        + "may bind until the research that keeps it from being bound is lifted";
      judged.refused = CHECKED.filter((w) => Object.hasOwn(demand.promises, w));
    }
    const answer = report(
      demand, row, judged,
      boundJson(run, UNKNOWN, true, judged, why), boundJson(run, UNKNOWN, false, judged, why),
    );
    return research ? { ...answer, binds: false } : answer;
  }
  const { reuse: word, because } = reuseOf(reuse, measured.deployment);
  const guaranteed = word === "guaranteed";
  const [whole, past] = [false, true].map((withReuse) =>
    run === null ? UNKNOWN : sums(run, measured.reads, measured.writes, withReuse));
  const onWhole = judge(demand, whole, measured.statistic);
  const onPast = judge(demand, past, measured.statistic);
  return report(
    demand, row, guaranteed ? onPast : onWhole,
    boundJson(run, whole, !guaranteed, onWhole,
      `every prompt read whole, on the figures of measurements/${measured.deployment}.yaml`),
    boundJson(run, past, guaranteed, onPast,
      "each prompt after the first read only past what repeats the one before; "
      + `reuse is ${word}: ${because}`),
  );
}

function report(demand: Demand, row: string, decides: Judged, pessimistic: Answer, optimistic: Answer): Answer {
  const { implied, promises } = demand;
  const compared = CHECKED.some((w) => Object.hasOwn(promises, w) && implied.includes(w));
  return {
    agent: demand.agent ?? demand.workspace,
    row,
    binds: decides.refused.every((w) => implied.includes(w)),
    provisional: compared || decides.provisional.length > 0,
    "provisional-on": [...decides.provisional].sort(),
    "refused-on": [...decides.refused].sort(),
    "would-bind": null,
    pessimistic,
    optimistic,
  };
}

// `{demand, catalogue, row, reuse}` → `{agent, row, binds, provisional, provisional-on,
// refused-on, would-bind, pessimistic, optimistic}`. `row` is the demand's own model when
// `null`. `reuse` is `{<deployment>: {reuse, because, revision?}}`, for every measured
// deployment: only a host that can resolve one knows it, and one not there is `none`.
export function decideBind(asked: Case): Answer {
  const demand = asked.demand as Demand;
  const reuse = asked.reuse as Reuse;
  const { catalogue } = asked;
  const row = (asked.row as string | null | undefined) ?? demand.model;
  const answer = bindOne(demand, catalogue, row, reuse);
  if (answer.binds === true) return answer;
  for (const other of items(get(catalogue, "models")).map(([name]) => name).sort(inOrder)) {
    if (other === row || measuredOf(catalogue, other, reuse) === null) continue;
    const one = bindOne(demand, catalogue, other, reuse);
    // A row named as one that would bind keeps every promise at its statistic.
    if (one.binds === true && (one["provisional-on"] as string[]).length === 0) {
      return { ...answer, "would-bind": other };
    }
  }
  return answer;
}
