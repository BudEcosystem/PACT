// Whether replica bounds and ratios can all hold at once, and what they narrow
// to: `spec/serving-fit.yaml` `replicas:`. Ratios are decided exactly, in whole
// proportions (`BigInt`), never in floating point.
//
// A decider takes one case and answers one JSON object. A number in a case may
// arrive as a number or as its text, and both mean the same; an answer's numbers
// are numbers, a yes or no is a boolean, and something unknown is `null`.

import { isYes, numberFrom, proportionFrom, trimmed, wholeFrom } from "./amounts.ts";
import type { Proportion } from "./amounts.ts";
import type { Answer, Case } from "./index.ts";

// A count, and the bounds as written that brought it there.
type Bound = { at: bigint; because: Set<string> };
type Pool = { low: Bound; high: Bound | null; devices: Proportion };
type Ratio = { of: string; to: string; least: Proportion | null; most: Proportion | null; line: string };

// A least count that reaches this is growing without end. It is above every count
// an author can write.
const ENDLESS = 2n ** 63n;

// How many times the walk goes over the ratios before it says the bounds do not
// settle. The checker and every port have the same number, so all say the same.
const PASSES = 10_000;

const floor = (a: bigint, b: bigint): bigint => a / b;
const ceil = (a: bigint, b: bigint): bigint => (a + b - 1n) / b;
const least = (a: bigint, b: bigint): bigint => (a < b ? a : b);

// A ratio or a number of devices; `null` when it is not written as a number.
const ratioOf = (written: unknown): Proportion | null => {
  const x = written === undefined || written === null ? null : numberFrom(trimmed(written));
  return x === null ? null : proportionFrom(x);
};

const countOf = (written: unknown): bigint | null => {
  const n = written === undefined || written === null ? null : wholeFrom(written);
  return n !== null && n < 0n ? 0n : n;
};

const byName = (a: string, b: string): number => {
  const [left, right] = [[...a], [...b]];
  const i = left.findIndex((ch, at) => ch !== right[at]);
  if (i < 0) return left.length - right.length;
  return i >= right.length ? 1 : (left[i].codePointAt(0) as number) - (right[i].codePointAt(0) as number);
};

// A row of `replicas:` without its expectations → `{holds, narrows-to, conflict}`.
// A conflict lists its bounds pool by pool, then ratio by ratio, then the devices.
export function decideReplicas(c: Case): Answer {
  const written = c["pools"] as Record<string, Record<string, unknown>>;
  // By name, never in the order the object came in.
  const pools = new Map(Object.keys(written).sort(byName).map((name) => [name, poolOf(name, written[name] ?? {})]));
  const ratios = ((c["ratio"] ?? []) as Record<string, unknown>[]).map((r, i): Ratio => ({
    of: String(r["of"]),
    to: String(r["to"]),
    least: ratioOf(r["at-least"]),
    most: ratioOf(r["at-most"]),
    line: `ratio.${i}`,
  }));
  const conflict = narrow(pools, ratios, countOf(c["devices-at-most"]));
  if (conflict === null) {
    const bounds = [...pools].map(([name, p]) => [name, [Number(p.low.at), p.high && Number(p.high.at)]]);
    return { holds: true, "narrows-to": Object.fromEntries(bounds), conflict: null };
  }
  const order = [
    ...[...pools.keys()].flatMap((p) => [`${p}.at-least`, `${p}.at-most`, `${p}.one`]),
    ...ratios.flatMap((r) => [`${r.line}.at-least`, `${r.line}.at-most`]),
    "devices-at-most",
  ];
  return { holds: false, "narrows-to": null, conflict: order.filter((bound) => conflict.has(bound)) };
}

function poolOf(name: string, line: Record<string, unknown>): Pool {
  const devices = ratioOf(line["devices"]) ?? { of: 1n, to: 1n };
  if (isYes(line["unlisted"])) {
    const one: Bound = { at: 1n, because: new Set([`${name}.one`]) };
    return { low: one, high: one, devices };
  }
  const most = countOf(line["at-most"]);
  return {
    // A least count left out is one, and is named as if it were written.
    low: { at: countOf(line["at-least"]) ?? 1n, because: new Set([`${name}.at-least`]) },
    high: most === null ? null : { at: most, because: new Set([`${name}.at-most`]) },
    devices,
  };
}

// Narrow every count to the least fixed point, in place; the bounds that meet when
// no count is left. Each step only raises a least or lowers a most; two ratios
// nearly each other's opposite raise the counts by one a pass, so the walk is held
// to `PASSES`, and past it the bounds still moving a count are the ones that meet.
function narrow(pools: Map<string, Pool>, ratios: Ratio[], devicesAtMost: bigint | null): Set<string> | null {
  let changed = true;
  const raise = (pool: Pool, at: bigint, because: Iterable<string>): void => {
    if (at <= pool.low.at) return;
    pool.low = { at: least(at, ENDLESS), because: new Set(because) };
    changed = true;
  };
  const lower = (pool: Pool, at: bigint, because: Iterable<string>): void => {
    if (pool.high !== null && at >= pool.high.at) return;
    pool.high = { at, because: new Set(because) };
    changed = true;
  };
  const meet = (): Set<string> | null => {
    for (const { low, high } of pools.values()) {
      if (high !== null && low.at > high.at) return new Set([...low.because, ...high.because]);
      if (low.at >= ENDLESS) return low.because;
    }
    return null;
  };
  for (let pass = 1; changed; pass++) {
    const met = meet();
    if (met !== null) return met;
    const was = pass === PASSES ? new Map([...pools].map(([name, p]) => [name, [p.low.at, p.high?.at]])) : null;
    changed = false;
    for (const ratio of ratios) {
      const [of, to] = [pools.get(ratio.of), pools.get(ratio.to)];
      if (!of || !to) continue;
      // Both ends as they stood before this line moved either.
      const [ofLow, ofHigh, toLow, toHigh] = [of.low, of.high, to.low, to.high];
      if (ratio.least) {
        const { of: n, to: d } = ratio.least;
        const line = `${ratio.line}.at-least`;
        raise(of, ceil(toLow.at * n, d), [...toLow.because, line]);
        if (ofHigh !== null && n > 0n) lower(to, floor(ofHigh.at * d, n), [...ofHigh.because, line]);
      }
      if (ratio.most) {
        const { of: n, to: d } = ratio.most;
        const line = `${ratio.line}.at-most`;
        if (toHigh !== null) lower(of, floor(toHigh.at * n, d), [...toHigh.because, line]);
        if (n > 0n) raise(to, ceil(ofLow.at * d, n), [...ofLow.because, line]);
        else lower(of, 0n, [line]);
      }
    }
    if (devicesAtMost !== null) {
      const over = holdDevices([...pools.values()], devicesAtMost, lower);
      if (over !== null) return over;
    }
    if (changed && was !== null) {
      const now = meet();
      if (now !== null) return now;
      const moved = [...pools].filter(([name, p]) => {
        const [low, high] = was.get(name) as [bigint, bigint | undefined];
        return p.low.at !== low || p.high?.at !== high;
      });
      return new Set(moved.flatMap(([, p]) => [...p.low.because, ...(p.high?.because ?? [])]));
    }
  }
  return null;
}

// Hold the members of every pool, times the devices one takes, to the ceiling.
function holdDevices(
  pools: Pool[],
  atMost: bigint,
  lower: (pool: Pool, at: bigint, because: Iterable<string>) => void,
): Set<string> | null {
  // Everything over one denominator, so the sum is exact.
  const over = pools.reduce((all, p) => (p.devices.to > all ? p.devices.to : all), 1n);
  const each = (p: Pool): bigint => p.devices.of * (over / p.devices.to);
  const takes = (p: Pool): bigint => each(p) * p.low.at;
  const why = (of: Pool[]): string[] => [
    ...of.filter((p) => takes(p) > 0n).flatMap((p) => [...p.low.because]),
    "devices-at-most",
  ];
  const [room, taken] = [atMost * over, pools.reduce((all, p) => all + takes(p), 0n)];
  if (taken > room) return new Set(why(pools));
  for (const pool of pools) {
    if (each(pool) === 0n) continue;
    const free = room - (taken - takes(pool));
    lower(pool, floor(free, each(pool)), why(pools.filter((p) => p !== pool)));
  }
  return null;
}
