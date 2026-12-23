// What a call costs on a catalogue row, from the row's own `cost:` block, and
// whether every call of a transport can be billed on it. The twin of
// `pact_adapters/serving/prices.py`, where the rules are written in full; both
// are held to `tests/conformance/prices.json`, the reasons word for word.
//
// Unknown is never zero. A call that cannot be priced answers why, and the first
// reason found is the one said: the row, its text, then its other quantities in
// the schema's order.

import { spend } from "../limits.ts";
import { hasSpace, trimmed } from "./amounts.ts";
import { type Counted, QUANTITIES, countedFrom } from "./counted.ts";
import { wholeOf } from "./curve.ts";
import type { Answer, Case } from "./index.ts";

export type Bill = { money: number; currency: string } | { unpriced: string };
export type CanPrice = { prices: boolean; unpriced: string | null };

type Written = Record<string, unknown>;

const INPUT = "input-per-mtok";
const OUTPUT = "output-per-mtok";
const CACHE_READ = "cache-read-per-mtok";
const CACHE_WRITE = "cache-write-per-mtok";
const PER_MILLION = [INPUT, OUTPUT, CACHE_READ, CACHE_WRITE];
const LONG_PROMPT = "long-prompt";
// Text, told by a call's token figures and never by an entry of `quantities`.
const TEXT = "text-tokens";
const CACHED = "cached-text-tokens";

// Why nothing can be billed. Thrown inside this file and answered at its doors.
class Unpriced extends Error {}

const has = (block: Written, key: string): boolean => Object.hasOwn(block, key);

function blockOf(written: unknown): Written {
  return written !== null && typeof written === "object" && !Array.isArray(written)
    ? (written as Written)
    : {};
}

// `0.003 USD`, `USD 0.003`, `$0.003`, or a number alone, which is in USD: the
// amount and its currency, or `null` for a price nobody knows. The whole line or
// nothing, since a price read off the front of a longer one is one nobody wrote:
// `spend` drops a second word that is no currency, which costs a cap only its
// noun and would change what a price says.
function priceOf(written: unknown): [number, string] | null {
  if (typeof written !== "string" && typeof written !== "number") return null;
  const text = trimmed(written);
  const [amount, currency] = spend(text);
  if (amount === null || !Number.isFinite(amount) || amount < 0) return null;
  if (!currency && hasSpace(text)) return null;
  return [amount, currency || "USD"];
}

function known(block: Written, key: string, shown = ""): number {
  const read = has(block, key) ? priceOf(block[key]) : null;
  if (read === null) throw new Unpriced(`no price is known for \`${shown}${key}\``);
  return read[0];
}

function isCounted(name: string, counts: string[]): void {
  if (!counts.includes(name)) throw new Unpriced(`the row prices \`${name}\`, which is not counted`);
}

// In the schema's order of quantities, any it does not know last.
function inOrder(names: string[]): string[] {
  const at = (name: string): number => {
    const i = (QUANTITIES as readonly string[]).indexOf(name);
    return i < 0 ? QUANTITIES.length : i;
  };
  return [...names].sort((a, b) => at(a) - at(b) || (a < b ? -1 : 1));
}

type Row = {
  cost: Written;
  per: Written;
  tier: Written;
  perMillion: boolean;
  // Whether something `per` does not write is covered: the row has a price of text.
  pricesText: boolean;
  currency: string;
};

// A `cost:` block, its parts told apart; refused when nothing on it can be billed.
function rowOf(written: unknown): Row {
  const cost = blockOf(written);
  const per = blockOf(cost["per"]);
  const tier = blockOf(cost[LONG_PROMPT]);
  const prices = [
    ...[cost, tier].flatMap((block) => PER_MILLION.map((key) => block[key])),
    ...Object.values(per),
  ].map(priceOf);
  const currencies = [...new Set(prices.flatMap((p) => (p === null ? [] : [p[1]])))].sort();
  if (currencies.length === 0) throw new Unpriced("the row writes no price");
  if (currencies.length > 1) throw new Unpriced(`the row is priced in ${currencies.join(" and ")}`);
  const perMillion = [...PER_MILLION, LONG_PROMPT].some((key) => has(cost, key));
  return { cost, per, tier, perMillion, pricesText: perMillion || has(per, TEXT), currency: currencies[0] };
}

// Whether `name` is something this row has no price for, of its own or of text.
function goesUnpriced(row: Row, name: string): boolean {
  return !row.pricesText && !has(row.per, name) && name !== TEXT && name !== CACHED;
}

// The prompt length a tier starts after, written as a number or as its text;
// `Infinity` for a tier that names none.
const startsAfter = (tier: Written): number => wholeOf(tier["above-tokens"]) || Infinity;

// What the tokens cost, cache and all.
function textCosts({ cost, per, tier, perMillion }: Row, counted: Counted): number {
  const prompt = Math.max(0, counted.prompt);
  const completion = Math.max(0, counted.completion);
  // A cache nobody spoke of is billed as plain input, not as one that served none.
  const read = Math.max(0, counted.cacheRead ?? 0);
  const written = Math.max(0, counted.cacheWrite ?? 0);
  const plain = Math.max(0, prompt - read - written);

  let into = 0;
  let outOf = 0;
  let reading: number | null = null;
  let writing: number | null = null;
  let cachedByUnit = has(per, CACHED);
  if (perMillion) {
    // The whole call at the tier's prices, never only the tokens past its length.
    const long = prompt > startsAfter(tier);
    const [block, shown] = long ? [tier, `${LONG_PROMPT}.`] : [cost, ""];
    into = known(block, INPUT, shown) / 1e6;
    outOf = known(block, OUTPUT, shown) / 1e6;
    if (read && has(block, CACHE_READ)) reading = known(block, CACHE_READ, shown) / 1e6;
    if (written && has(block, CACHE_WRITE)) writing = known(block, CACHE_WRITE, shown) / 1e6;
    cachedByUnit &&= !long && !has(block, CACHE_READ);
  } else if (has(per, TEXT)) {
    isCounted(TEXT, counted.counts);
    if (prompt + completion > 0) into = outOf = known(per, TEXT, "per.");
  }
  if (cachedByUnit) {
    isCounted(CACHED, counted.counts);
    if (read) reading = known(per, CACHED, "per.");
  }
  return plain * into + completion * outOf + read * (reading ?? into) + written * (writing ?? into);
}

export function bill(cost: unknown, counted: Counted): Bill {
  try {
    const row = rowOf(cost);
    let money = textCosts(row, counted);
    for (const name of inOrder(Object.keys(row.per))) {
      if (name === TEXT || name === CACHED) continue;
      isCounted(name, counted.counts);
      const count = counted.quantities[name] ?? 0;
      if (count > 0) money += known(row.per, name, "per.") * count;
    }
    for (const name of inOrder(Object.keys(counted.quantities))) {
      if (goesUnpriced(row, name) && counted.quantities[name] > 0) {
        throw new Unpriced(`the call carried \`${name}\`, which the row writes no price for`);
      }
    }
    return { money, currency: row.currency };
  } catch (why) {
    if (why instanceof Unpriced) return { unpriced: why.message };
    throw why;
  }
}

// Whether the calls of a transport that counts `counts` can be billed on `cost`.
// A price for something nobody counts answers no: metering the rest would be an
// undercount that reads as a kept cap. So does something counted that no price
// covers, because a call that carried it would have no bill at all.
export function canPrice(cost: unknown, counts: string[]): CanPrice {
  try {
    const row = rowOf(cost);
    const blocks: [Written, string][] = row.perMillion ? [[row.cost, ""], [row.tier, `${LONG_PROMPT}.`]] : [];
    for (const [block, shown] of blocks) {
      if (Object.keys(block).length === 0) continue;
      for (const key of PER_MILLION) {
        if (key === INPUT || key === OUTPUT || has(block, key)) known(block, key, shown);
      }
    }
    for (const name of inOrder(Object.keys(row.per))) {
      isCounted(name, counts);
      known(row.per, name, "per.");
    }
    for (const name of inOrder(counts)) {
      if (goesUnpriced(row, name)) {
        throw new Unpriced(`a call may carry \`${name}\`, which the row writes no price for`);
      }
    }
    return { prices: true, unpriced: null };
  } catch (why) {
    if (why instanceof Unpriced) return { prices: false, unpriced: why.message };
    throw why;
  }
}

// `{cost, counted}` → `{money, currency}`, or `{unpriced: <why>}`.
export function decideBill(c: Case): Answer {
  return { ...bill(c["cost"], countedFrom(c["counted"] as Written)) };
}

// `{cost, counts}` → `{prices, unpriced}`; `unpriced` is `null` when it prices.
export function decideCanPrice(c: Case): Answer {
  return { ...canPrice(c["cost"], c["counts"] as string[]) };
}
