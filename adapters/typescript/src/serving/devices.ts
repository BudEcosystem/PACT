// Which device classes have everything a pool asks for:
// `spec/serving-fit.yaml` `devices:`.
//
// A decider takes one case and answers one JSON object. A number in a case may
// arrive as a number or as its text, and both mean the same; an answer's numbers
// are numbers, a yes or no is a boolean, and something unknown is `null`.

import { inWrittenOrder, numberFrom, trimmed } from "./amounts.ts";
import { bytesFrom } from "./budget.ts";
import type { Answer, Case } from "./index.ts";

type Class = Record<string, unknown>;

// What a class says of itself; any other fact is under its `facts:`.
const ITS_OWN = ["kind", "memory", "host-memory", "per-node", "scale-up"];

const COMPARED: Record<string, (have: number | bigint | string, want: number | bigint | string) => boolean> = {
  ">=": (have, want) => have >= want,
  "<=": (have, want) => have <= want,
  "==": (have, want) => have === want,
  "!=": (have, want) => have !== want,
  ">": (have, want) => have > want,
  "<": (have, want) => have < want,
  "=": (have, want) => have === want,
};

// `{needs, classes}` → `{matches: [class]}` in the cluster's order, or `{unreadable: true}`.
// `classes` is a map or a list of `[name, class]` (`inWrittenOrder`).
export function decideDevice(c: Case): Answer {
  const asks: ((has: Class) => boolean)[] = [];
  for (const [fact, written] of Object.entries((c["needs"] ?? {}) as Record<string, unknown>)) {
    const ask = askOf(fact, trimmed(written));
    if (ask === null) return { unreadable: true };
    asks.push(ask);
  }
  const classes = inWrittenOrder<Class>(c["classes"]);
  return { matches: classes.filter(([, has]) => asks.every((ask) => ask(has))).map(([name]) => name) };
}

// One line of `needs:` as a question to put to a class, or `null` when it does not
// read. A class that does not say a fact does not have it, whatever is asked.
function askOf(fact: string, text: string): ((has: Class) => boolean) | null {
  const how = Object.keys(COMPARED).find((written) => text.startsWith(written)) ?? "";
  const want = trimmed(text.slice(how.length));
  const holds = COMPARED[how || "="];
  if (want === "") return null;
  const said = (has: Class): string | null => {
    const facts = (ITS_OWN.includes(fact) ? has : (has["facts"] ?? {})) as Class;
    // Its own, not one every object has: a fact may be called `constructor`.
    const value = Object.hasOwn(facts, fact) ? facts[fact] : null;
    return value === null ? null : trimmed(value);
  };
  // An amount against an amount, and a number against a number.
  const read = fact === "memory" || fact === "host-memory"
    ? (figure: string): bigint | null => {
        const bytes = bytesFrom(figure);
        return typeof bytes === "bigint" ? bytes : null;
      }
    : numberFrom;
  const figure = read(want);
  if (figure !== null) {
    return (has) => {
      const value = said(has);
      const have = value === null ? null : read(value);
      return have !== null && holds(have, figure);
    };
  }
  if (read !== numberFrom || !["", "=", "==", "!="].includes(how)) return null;
  return (has) => {
    const value = said(has);
    return value !== null && holds(value, want);
  };
}
