// How the figures of a request's size, a rate, a memory line and a pace read:
// `spec/serving-fit.yaml` `quantities:`, `rates:`, `admission:` and `pace:`. A
// value that does not read answers `{refused: <why, word for word>}`.
//
// A decider takes one case and answers one JSON object. A number in a case may
// arrive as a number or as its text, and both mean the same; an answer's numbers
// are numbers, a yes or no is a boolean, and something unknown is `null`.

import type { Answer, Case } from "./index.ts";

// What Unicode calls white space. JavaScript's own `trim` and `\s` also take a
// byte order mark, and leave U+0085.
export const SPACE = "[\\t-\\r \\u0085\\u00a0\\u1680\\u2000-\\u200a\\u2028\\u2029\\u202f\\u205f\\u3000]";
const AROUND = new RegExp(`^${SPACE}+|${SPACE}+$`, "g");
const BETWEEN = new RegExp(`${SPACE}+`);

export const trimmed = (written: unknown): string => String(written).replace(AROUND, "");
export const hasSpace = (text: string): boolean => BETWEEN.test(text);
export const wordsOf = (written: unknown): string[] => trimmed(written).split(BETWEEN);

const DECIMAL = /^[+-]?(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][+-]?[0-9]+)?$/;
const ENDLESS = /^[+-]?inf(?:inity)?$/i;

// The number `text` is, or `null` when it is not one. `Number` alone reads `""`
// as 0 and `0x5` as 5; `parseFloat` reads `30s` as 30. One too big to hold is an
// infinity, and so is the word for one, so that each rule says why it refuses it.
// `nan` is what it says: not a number.
export function numberFrom(text: string): number | null {
  if (DECIMAL.test(text)) return Number(text);
  if (!ENDLESS.test(text)) return null;
  return text.startsWith("-") ? -Infinity : Infinity;
}

// A whole number as a count is written, or `null`: `4`, never `4.0` or `4e0`.
export function wholeFrom(written: unknown): bigint | null {
  const text = trimmed(written);
  return /^[+-]?[0-9]+$/.test(text) ? BigInt(text.replace("+", "")) : null;
}

// A map's entries in the order it was written. JavaScript lists names that look like
// whole numbers first, whatever order they were written in, and `JSON.parse` keeps no
// other record of it. So where the order is part of an answer, a caller may hand the
// same map over as a list of `[name, value]`, and must when a name is all digits.
export const inWrittenOrder = <T>(map: unknown): [string, T][] =>
  Array.isArray(map) ? (map as [string, T][]) : Object.entries((map ?? {}) as Record<string, T>);

// An exact proportion of two whole numbers.
export type Proportion = { of: bigint; to: bigint };
const PLACES = 18;

// A figure as the decimal it is shortest written as, cut at eighteen places: 0.25
// is a quarter, and 0.7 is seven tenths rather than the double nearest it. One
// below zero, or no figure, is nothing.
export function proportionFrom(x: number): Proportion {
  if (!Number.isFinite(x) || x <= 0) return { of: 0n, to: 1n };
  // JavaScript writes the very small and the very large as `1.5e-7` and `1e+21`.
  const [digits, power = "0"] = String(x).split("e");
  const [whole, after = ""] = digits.split(".");
  const [of, places] = [BigInt(whole + after), after.length - Number(power)];
  if (places <= 0) return { of: of * 10n ** BigInt(-places), to: 1n };
  const cut = Math.max(places - PLACES, 0);
  return { of: of / 10n ** BigInt(cut), to: 10n ** BigInt(places - cut) };
}

// Whether a flag is written as set: a JSON `true`, or its word.
export const isYes = (written: unknown): boolean => ["yes", "true"].includes(trimmed(written));

export type Refused = { refused: string };
export const refused = (why: string): Refused => ({ refused: why });

const PICTURE = "a picture's size is a width by a height: `1024x1024`";
const TOO_BIG = "a number too big to count with";

// `{quantity, written}` → `{reads}`: a number, or `[width, height]` for `image-size`.
export function decideQuantity(c: Case): Answer {
  const quantity = String(c["quantity"]);
  const text = trimmed(c["written"]);
  if (quantity === "image-size") return pictureSize(text);
  if (text.includes("x") && text.split("x").every((side) => numberFrom(side) !== null)) {
    return refused("only a picture's size is a width by a height");
  }
  const n = numberFrom(text);
  if (n === null) {
    return refused(/^[0-9]/.test(text)
      ? `a quantity is a bare number in its own unit; \`${quantity}\` already says what it counts`
      : "not a number");
  }
  if (!Number.isFinite(n)) return refused(TOO_BIG);
  if (n < 0) return refused("a request never carries less than nothing");
  return { reads: n };
}

function pictureSize(text: string): Answer {
  const at = text.indexOf("x");
  if (at < 0) return refused(text.includes("X") ? "written with a small `x`: `1024x1024`" : PICTURE);
  if (hasSpace(text)) return refused("written with no spaces: `1024x1024`");
  const sides: number[] = [];
  for (const side of [text.slice(0, at), text.slice(at + 1)]) {
    if (!/^[0-9]+$/.test(side)) {
      return refused(numberFrom(side) === null ? PICTURE : "a picture is a whole number of pixels each way");
    }
    const pixels = BigInt(side);
    if (pixels === 0n) return refused("a picture is at least one pixel each way");
    if (pixels >= 2n ** 64n) return refused(TOO_BIG);
    sides.push(Number(pixels));
  }
  return { reads: sides };
}

// `{written}` → `{count, per, per-stream}`.
export function decideRate(c: Case): Answer {
  const [first, per, length, ...after] = wordsOf(c["written"]);
  const shape = "a rate is a count per length of time: `20 per minute`";
  if (first.includes("/")) return refused("written with the word `per`: `20 per minute`");
  const count = numberFrom(first);
  if (count === null) return refused(shape);
  if (per === undefined) return refused("a rate says what it is counted over: `20 per minute`");
  if (per !== "per" || length === undefined) return refused(shape);
  if (["seconds", "minutes", "hours"].includes(length)) {
    return refused("the length of time is one word, singular: `per minute`");
  }
  if (!["second", "minute", "hour"].includes(length)) {
    return refused("counted per second, per minute or per hour");
  }
  const rest = after.join(" ");
  if (rest !== "" && rest !== "per stream") {
    return refused("the only thing a rate is counted per, after its length of time, is `per stream`");
  }
  if (count === Infinity) return refused(TOO_BIG);
  if (count <= 0) return refused("a rate of nothing promises nothing");
  return { count, per: length, "per-stream": rest !== "" };
}

// `{grows}` → `{needs-line}`, or `{written}` → `{reads}`.
export function decideAdmission(c: Case): Answer {
  if ("grows" in c) return { "needs-line": isYes(c["grows"]) };
  const share = numberFrom(trimmed(c["written"]));
  if (share === null) return refused("not a number");
  if (share > 1) return refused("a share of memory is no more than all of it");
  if (share < 0) return refused("a share of memory is never below nothing");
  if (share === 0) return refused("a line at nothing lets no request in");
  return { reads: share };
}

// `{written}` → `{reads}`, never below 1.0.
export function decidePace(c: Case): Answer {
  const pace = numberFrom(trimmed(c["written"]));
  if (pace === null) return refused("a pace is a ratio to real time, written as a number — `1.2`");
  if (pace === Infinity) return refused(TOO_BIG);
  if (pace < 1) {
    return refused("a pace below 1.0 handles sound slower than it arrives, so a live stream falls behind");
  }
  return { reads: pace };
}
