// Whether a parallel layout fills the devices of its unit:
// `spec/serving-fit.yaml` `layouts:`. `says` and `fix` are the checker's words.
//
// A decider takes one case and answers one JSON object. A number in a case may
// arrive as a number or as its text, and both mean the same; an answer's numbers
// are numbers, a yes or no is a boolean, and something unknown is `null`.

import { inWrittenOrder, wholeFrom } from "./amounts.ts";
import type { Answer, Case } from "./index.ts";

type Relation = { occupies: "within" | "same-ranks-as"; of: string };

// The largest count the schema reads: a whole number of at most fifteen digits.
const COUNTABLE = 10 ** 15 - 1;

// A row of `layouts:` without its expectations → `{fills, faults, fits, says, fix}`.
// `says` is always the count; `fix` is `null` when the count is right. What comes to
// more than anybody can count fills `null`, and never fits. An axis that is not split at
// least one way is one the schema refuses, so it is not part of the count. `parallel` is
// a map or a list of `[axis, size]` (`inWrittenOrder`).
export function decideLayout(c: Case): Answer {
  const parallel: [string, number][] = [];
  for (const [axis, written] of inWrittenOrder(c["parallel"])) {
    const size = wholeFrom(written);
    if (size !== null && size >= 1n) parallel.push([axis, Number(size)]);
  }
  const sizes = new Map(parallel);
  const relations = new Map(Object.entries((c["relations"] ?? {}) as Record<string, Partial<Relation>>));
  const nesting = [c["nesting"] ?? []].flat() as string[];
  const [pods, perPod] = [Number(wholeFrom(c["pods"] ?? 1)), Number(wholeFrom(c["devices-per-pod"] ?? 1))];
  const devices = pods * perPod;

  // The axis `axis` uses the devices of, or `null` when it takes its own: it is
  // not related to another, or the layout does not split by that other.
  const sharesWith = (axis: string): Relation | null => {
    const { occupies, of } = relations.get(axis) ?? {};
    if ((occupies !== "within" && occupies !== "same-ranks-as") || of === undefined) return null;
    return of !== axis && sizes.has(of) ? { occupies, of } : null;
  };
  // Relations that go round in a loop multiply, so that no devices vanish.
  const takesItsOwn = (axis: string): boolean => {
    const seen = new Set<string>();
    for (let at = axis; !seen.has(at);) {
      seen.add(at);
      const next = sharesWith(at);
      if (next === null) return at === axis;
      at = next.of;
    }
    return true;
  };
  const multiplying = parallel.filter(([axis]) => takesItsOwn(axis));
  const sharing = parallel
    .filter(([axis]) => !takesItsOwn(axis))
    .map(([axis, size]) => ({ axis, size, ...(sharesWith(axis) as Relation) }));
  const fills = multiplying.reduce((all, [, size]) => all * size, 1);

  const faults: string[] = [];
  for (const { size, occupies, of } of sharing) {
    if (occupies === "within" && (sizes.get(of) as number) % size !== 0) faults.push("does-not-divide");
    if (occupies === "same-ranks-as" && size > fills) faults.push("more-ranks-than-the-layout");
  }
  for (const axis of nesting) if (!sizes.has(axis)) faults.push("nesting-names-nothing");
  for (const { axis, occupies, of } of sharing) {
    const inner = nesting.indexOf(axis);
    if (occupies === "within" && inner >= 0 && inner < nesting.indexOf(of)) faults.push("nested-outside");
  }

  if (fills > COUNTABLE || devices > COUNTABLE) {
    const what = devices > COUNTABLE ? "'devices-per-pod' × 'pods'" : "'parallel'";
    return {
      fills: null,
      faults,
      fits: false,
      says: `${what} multiplies to more devices than can be counted (more than ${COUNTABLE}), so no layout can be held to this unit.`,
      fix: "Write the unit's real size: 'devices-per-pod' × 'pods' is the devices one member holds, and 'parallel' multiplies to the same number.",
    };
  }
  const how = sharing.map(({ axis, occupies, of }) =>
    occupies === "within" ? `'${axis}' splits within '${of}'` : `'${axis}' uses the same devices as '${of}'`);
  const unit = `${pods > 1 ? `${pods} × ${perPod} = ` : ""}${devices} device${devices === 1 ? "" : "s"}`;
  return {
    fills,
    faults,
    fits: fills === devices && faults.length === 0,
    says: `'parallel' multiplies to ${fills}${how.length ? ` (${how.join("; ")})` : ""}, and this unit has ${unit}.`,
    fix: fills === devices ? null : fixOf(multiplying, fills, pods, devices),
  };
}

// What to type: the innermost axis that takes devices, when the others divide the
// unit's; else the devices of each machine, when the machines divide the layout's.
function fixOf(multiplying: [string, number][], fills: number, pods: number, devices: number): string {
  const equal = multiplying.length
    ? multiplying.map(([axis]) => axis).join(" × ")
    : "the sizes of its ways of splitting";
  let write = "";
  if (multiplying.length) {
    const [axis, size] = multiplying[multiplying.length - 1];
    const others = fills / size;
    if (devices % others === 0) write = `\`${axis}: ${devices / others}\``;
  }
  if (write === "" && fills % pods === 0) write = `\`devices-per-pod: ${fills / pods}\``;
  return `Make 'devices-per-pod' × 'pods' equal ${equal}${write && ` — here, write ${write}`}.`;
}
