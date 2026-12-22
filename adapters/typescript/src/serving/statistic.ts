// Whether a figure measured at one statistic keeps a promise held at another:
// `Coverage` in `crates/pact-loader/src/serving/exposure.rs`, and the `speeds:` of
// `spec/accept-when.yaml`.
//
// A decider takes one case and answers one JSON object. A number in a case may
// arrive as a number or as its text, and both mean the same; an answer's numbers
// are numbers, a yes or no is a boolean, and something unknown is `null`.

import { milliseconds, seconds } from "../limits.ts";
import { SPACE, trimmed } from "./amounts.ts";
import type { Answer, Case } from "./index.ts";

export type Held = {
  holds: boolean;
  coverage: "covers" | "below" | "unstated" | "not-a-percentile";
  says: string;
};

// The share of requests a statistic word names: `p95` is 95. `null` for a word that
// is no percentile (`mean`, `max`).
export function quantile(word: string): number | null {
  const read = /^p\+?([0-9]+)$/.exec(trimmed(word));
  const share = read ? Number(read[1]) : 0;
  return share >= 1 && share <= 99 ? share : null;
}

// Whether a figure held at `measured` (`null` or blank when it does not say) keeps a
// promise held at `promised`.
export function held(measured: string | null, promised: string): Held {
  const stated = measured !== null && trimmed(measured) ? measured : null;
  const wanted = quantile(promised);
  if (wanted === null) {
    const over = trimmed(promised) === "mean"
      ? "mean, which is the typical value and never the worst case"
      : "worst case";
    return {
      holds: false, coverage: "not-a-percentile",
      says: `measured at ${stated ?? "no stated statistic"}, promised at ${promised}: ` +
        `no percentile figure keeps a promise over the ${over}`,
    };
  }
  if (stated === null) {
    return {
      holds: false, coverage: "unstated",
      says: `promised at ${promised}, and the measurement says nowhere which share of ` +
        "requests its figures hold for (`statistic:`)",
    };
  }
  const have = quantile(stated);
  if (have !== null && have >= wanted) {
    return {
      holds: true, coverage: "covers",
      says: `measured at ${stated}, promised at ${promised}: the figure holds for at ` +
        "least the share promised",
    };
  }
  return {
    holds: false, coverage: "below",
    says: `measured at ${stated}, promised at ${promised}: a figure that holds for fewer ` +
      "requests than promised says nothing of the slowest ones the promise covers",
  };
}

const text = (written: unknown): string | null =>
  written === null || written === undefined ? null : String(written);

// `{measured, promised}` → `{holds, coverage, says}`; `coverage` is `covers`, `below`,
// `unstated` or `not-a-percentile`.
export function decideStatistic(c: Case): Answer {
  return held(text(c["measured"]), String(c["promised"]));
}

const LINE = new RegExp(`^${SPACE}*first-words-within${SPACE}*(>=|<=|==|>|<|=)${SPACE}*(.+?)${SPACE}*$`, "i");

// A length of time in the whole milliseconds the schema counts it in, so that two
// spellings of one (`700ms`, `0.7s`) are one figure. An endless one is left as it is.
const counted = (s: number): number => (Number.isFinite(s) ? milliseconds(s) / 1000 : s);

// How close two figures are when a line says `=`, as the reference port reads it.
const SAME = 1e-9;

const HOLDS: Record<string, (have: number, want: number) => boolean> = {
  ">": (have, want) => have > want,
  ">=": (have, want) => have >= want,
  "<": (have, want) => have < want,
  "<=": (have, want) => have <= want,
  "=": (have, want) => Math.abs(have - want) < SAME,
  "==": (have, want) => Math.abs(have - want) < SAME,
};

// A figure in six digits with no trailing zeros, as the reference port prints one: a
// figure half way between two goes to the even one, where `toExponential` goes up.
// Sixty places after the first digit are all a double of whole milliseconds has.
function shown(figure: number): string {
  const [, half] = /^(-?[0-9]\.[0-9]{4}[02468])50*e/.exec(figure.toExponential(60)) ?? [];
  let [digits, power] = figure.toExponential(5).split("e");
  if (half !== undefined) digits = half;
  const exponent = Number(power);
  if (exponent >= -4 && exponent < 6) return String(Number(`${digits}e${power}`));
  const sign = exponent < 0 ? "-" : "+";
  return `${Number(digits)}e${sign}${String(Math.abs(exponent)).padStart(2, "0")}`;
}

// `{written, value, statistic, measured-at}` → `{holds, says}`: the value is judged
// first, then the statistic.
export function decideSpeedLine(c: Case): Answer {
  const written = String(c["written"]);
  const read = LINE.exec(written);
  const bar = read && seconds(read[2]);
  if (!read || bar === null) throw new Error(`\`${written}\` is not a line on a recorded speed`);
  const value = seconds(c["value"]);
  if (value === null) {
    return { holds: false, says: `has no recorded speed, so \`${written}\` cannot be shown to hold` };
  }
  const have = counted(value);
  if (!HOLDS[read[1]](have, counted(bar))) {
    return { holds: false, says: `has first-words-within ${shown(have)}, so \`${written}\` does not hold` };
  }
  const kept = held(text(c["statistic"]), String(c["measured-at"]));
  return kept.holds
    ? { holds: true, says: "" }
    : { holds: false, says: `cannot be shown to keep \`${written}\` — ${kept.says}` };
}
