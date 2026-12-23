// How a version range reads, and which versions it admits:
// `spec/serving-fit.yaml` `versions:`. A range that does not read answers
// `{refused: <why, word for word>}`.
//
// A decider takes one case and answers one JSON object. A number in a case may
// arrive as a number or as its text, and both mean the same; an answer's numbers
// are numbers, a yes or no is a boolean, and something unknown is `null`.

import { hasSpace, refused, SPACE, trimmed, wordsOf } from "./amounts.ts";
import type { Answer, Case } from "./index.ts";

// The two-letter comparisons first, so `>=` is never read as `>`.
const COMPARISONS = [">=", "<=", "==", ">", "<"] as const;
type Comparison = (typeof COMPARISONS)[number];
type Version = bigint[];
type Part = { how: Comparison; than: Version };

const comparisonOf = (part: string) => COMPARISONS.find((how) => part.startsWith(how));

const DOTTED = /^[0-9]+(?:\.[0-9]+)*$/;

// Whole numbers joined by dots, or `null`: each is kept in 64 bits, as the checker
// keeps it. In `BigInt`: a build number may be a date and a time.
function versionFrom(text: string): Version | null {
  const numbers = DOTTED.test(text) ? text.split(".").map(BigInt) : null;
  return numbers?.every((n) => n < 2n ** 64n) ? numbers : null;
}

// Below 0, 0 or above 0: number by number from the left, a missing one being 0.
function compared(a: Version, b: Version): number {
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    const [left, right] = [a[i] ?? 0n, b[i] ?? 0n];
    if (left !== right) return left < right ? -1 : 1;
  }
  return 0;
}

const HOLDS: Record<Comparison, (order: number) => boolean> = {
  ">=": (order) => order >= 0,
  "<=": (order) => order <= 0,
  "==": (order) => order === 0,
  ">": (order) => order > 0,
  "<": (order) => order < 0,
};

// `{written, against: [version]}` → `{reads: [part], admits: [bool]}`, in `against`'s
// order; `null` for one that is not a version, which no range decides.
export function decideVersion(c: Case): Answer {
  const text = trimmed(c["written"]);
  if (text === "") return refused("an empty range says nothing");
  if (text === "*") return refused(EVERYTHING);
  const pieces = text.split(",").map(trimmed);
  if (pieces[pieces.length - 1] === "") return refused("a comma joins two parts, so it never ends a range");
  if (pieces.includes("")) return refused("a comma joins two parts, so there is one on each side of it");
  const parts: Part[] = [];
  for (const part of pieces) {
    const how = comparisonOf(part);
    const than = how && versionFrom(part.slice(how.length));
    if (!how || !than) return refused(whyNotAPart(part, how));
    parts.push({ how, than });
  }
  const why = whyItSaysNothing(parts);
  if (why !== null) return refused(why);
  const against = ((c["against"] ?? []) as unknown[]).map((v) => versionFrom(trimmed(v)));
  return {
    reads: parts.map(({ how, than }) => `${how} ${than.join(".")}`),
    admits: against.map((v) => v && parts.every(({ how, than }) => HOLDS[how](compared(v, than)))),
  };
}

const EVERYTHING = "a range that admits everything says nothing: leave `versions` out";
const NO_VERSION = "a range that admits no version says nothing: no build is ever in it";

// What stands in front of a version where a comparison goes.
const MARK = new RegExp(`^(?:(?!${SPACE})[^0-9A-Za-z.])*`);

function whyNotAPart(part: string, how: Comparison | undefined): string {
  if (how === undefined) {
    if (part[0] === "=") return `one \`=\` is not a comparison: write \`==${trimmed(part.slice(1))}\``;
    const [mark] = MARK.exec(part) as RegExpExecArray;
    if (mark !== "") return `\`${mark}\` is not one of \`>=\`, \`<=\`, \`>\`, \`<\`, \`==\`${instead(mark, part)}`;
    return versionFrom(part) ? `a bare version says no comparison: write \`==${part}\`` : whyNotAVersion(part);
  }
  const version = part.slice(how.length);
  if (version === "") return "a comparison needs a version after it";
  if (!hasSpace(version)) return whyNotAVersion(version);
  // A space before a comparison stands where a comma goes; any other is only a space.
  const words = wordsOf(part);
  const closed = words.map((word, i) => (i > 0 && /^[<>=~^!]/.test(word) && /[0-9A-Za-z.]$/.test(words[i - 1]) ? `,${word}` : word)).join("");
  return closed.includes(",")
    ? `parts are joined by a comma: write \`${closed}\``
    : `no space inside a part: write \`${closed}\``;
}

function whyNotAVersion(text: string): string {
  if (DOTTED.test(text)) return "a number too big to count with";
  return /[^0-9.]/.test(text)
    ? "a version is whole numbers joined by dots, with no letters"
    : "every part of a version between dots is a whole number";
}

// `~1.0` and `^1.0` as a range: up to the next second number, and up to the next
// of the first number that is not 0.
function instead(mark: string, part: string): string {
  const from = versionFrom(part.slice(mark.length));
  if ((mark !== "~" && mark !== "^") || from === null) return "";
  const first = from.findIndex((n) => n !== 0n);
  const at = mark === "~" ? Math.min(1, from.length - 1) : first < 0 ? from.length - 1 : first;
  return `: write \`>=${part.slice(1)},<${[...from.slice(0, at), from[at] + 1n].join(".")}\``;
}

// Whether the parts leave nothing out, or nothing in. A version lies between any
// two that differ, so only the two ends decide.
function whyItSaysNothing(parts: Part[]): string | null {
  const zero: Version = [0n];
  if (parts.every(({ how, than }) => how === ">=" && compared(than, zero) === 0)) return EVERYTHING;
  // Nothing is below 0, so a range with no lower end starts there.
  let [low, lowOut]: [Version, boolean] = [zero, false];
  let [high, highOut]: [Version | null, boolean] = [null, false];
  for (const { how, than } of parts) {
    if (how !== "<" && how !== "<=") {
      const order = compared(than, low);
      if (order > 0) [low, lowOut] = [than, how === ">"];
      else if (order === 0) lowOut ||= how === ">";
    }
    if (how !== ">" && how !== ">=") {
      const order = high === null ? -1 : compared(than, high);
      if (order < 0) [high, highOut] = [than, how === "<"];
      else if (order === 0) highOut ||= how === "<";
    }
  }
  if (high === null) return null;
  const order = compared(low, high);
  return order > 0 || (order === 0 && (lowOut || highOut)) ? NO_VERSION : null;
}
