// Whether pools that share a device fit on it together:
// `spec/serving-fit.yaml` `shares:`.
//
// A decider takes one case and answers one JSON object. A number in a case may
// arrive as a number or as its text, and both mean the same; an answer's numbers
// are numbers, a yes or no is a boolean, and something unknown is `null`.

import { inWrittenOrder, numberFrom, trimmed } from "./amounts.ts";
import type { Answer, Case } from "./index.ts";

type Pool = { name: string; sharing: string | null; share: number; with: string[] };
type Fault = { word: string; pool: string; says: string };

// Three tenths and seven tenths are one device, whatever their binary sum.
const NEARLY = 1e-9;

// A figure as a reader would write it, to three decimal places.
function shown(x: number): string {
  const rounded = (Math.sign(x) * Math.round(Math.abs(x) * 1000)) / 1000;
  return String(rounded === 0 ? 0 : rounded);
}

// `'a'`, `'a' and 'b'`, `'a', 'b' and 'c'`.
function listed(names: string[]): string {
  const quoted = names.map((name) => `'${name}'`);
  const last = quoted.pop();
  return quoted.length ? `${quoted.join(", ")} and ${last}` : String(last);
}

// A row of `shares:` without its expectations → `{faults, fits, says}`. `says` is
// the first fault's sentence, for a cluster called `site-a`. `pools` is a map or a list
// of `[name, pool]` (`inWrittenOrder`).
export function decideShare(c: Case): Answer {
  const written = [c["cluster"] ?? []].flat() as string[];
  const allows = written.length ? written : ["exclusive"];
  const pools = inWrittenOrder<Record<string, unknown>>(c["pools"]).map(([name, p]): Pool => ({
    name,
    sharing: p["sharing"] === undefined ? null : trimmed(p["sharing"]),
    share: numberFrom(trimmed(p["share"] ?? 1)) ?? 1,
    with: [p["with"] ?? []].flat() as string[],
  }));
  const faults: Fault[] = [];
  for (const pool of pools) {
    const fault = ownFault(pool, allows);
    if (fault) faults.push(fault);
  }
  const wrong = new Set(faults.map((f) => f.pool));
  for (const together of groupsOf(pools)) {
    // Adding up shares that are themselves refused would say one thing twice.
    if (together.length < 2 || together.some((p) => wrong.has(p.name))) continue;
    const fault = groupFault(together);
    if (fault) faults.push(fault);
  }
  return { faults: faults.map((f) => f.word), fits: faults.length === 0, says: faults[0]?.says ?? null };
}

const isExclusive = (pool: Pool): boolean => (pool.sharing ?? "exclusive") === "exclusive";

// The one thing wrong with what a pool says of itself, or `null`.
function ownFault({ name, sharing, share }: Pool, allows: string[]): Fault | null {
  if (sharing !== null && !allows.includes(sharing)) {
    return {
      word: "not-allowed",
      pool: name,
      says: `Pool '${name}' shares its devices by '${sharing}', and cluster 'site-a' lets a device be shared only by ${listed(allows)}.`,
    };
  }
  if (!(share > 0 && share <= 1 + NEARLY)) {
    return {
      word: "not-a-fraction",
      pool: name,
      says: `Pool '${name}' takes ${shown(share)} of a device, and a share is more than nothing and at most the whole device.`,
    };
  }
  if (share < 1 - NEARLY && (sharing ?? "exclusive") === "exclusive") {
    return {
      word: "share-of-an-exclusive-device",
      pool: name,
      says: `Pool '${name}' takes ${shown(share)} of a device, and shares its devices with nothing (\`sharing: exclusive\`), so the rest of the device sits idle.`,
    };
  }
  return null;
}

// What is wrong with two or more pools on one device, or `null`.
function groupFault(together: Pool[]): Fault | null {
  const alone = together.find(isExclusive);
  if (alone) {
    const others = together.filter((p) => p !== alone).map((p) => p.name);
    return {
      word: "shared-yet-exclusive",
      pool: alone.name,
      says: `Pool '${alone.name}' shares its devices with ${listed(others)}, and says it shares them with nothing (\`sharing: exclusive\`).`,
    };
  }
  const sum = together.reduce((all, p) => all + p.share, 0);
  if (sum <= 1 + NEARLY) return null;
  return {
    word: "over",
    pool: together[0].name,
    says: `Pools ${listed(together.map((p) => p.name))} share their devices and take ${together.map((p) => shown(p.share)).join(" + ")} = ${shown(sum)} of each, which is more than all of it.`,
  };
}

// The pools on one device each, joined by `with` directly or through another. A
// group stands where the pool it was last joined to stands, which is the order
// the checker reports them in.
function groupsOf(pools: Pool[]): Pool[][] {
  const at = new Map(pools.map((p, i) => [p.name, i]));
  const joinedTo = pools.map((_, i) => i);
  const root = (i: number): number => (joinedTo[i] === i ? i : root(joinedTo[i]));
  pools.forEach((pool, i) => {
    for (const other of pool.with) {
      const j = at.get(other);
      if (j !== undefined) joinedTo[root(i)] = root(j);
    }
  });
  return pools.map((_, r) => pools.filter((_, i) => root(i) === r)).filter((group) => group.length > 0);
}
