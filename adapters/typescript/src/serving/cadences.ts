// Whether a hand-off may cross two pools, by how often each side hands on:
// `spec/serving-fit.yaml` `cadences:`, against the schema's order, coarsest first.
//
// A decider takes one case and answers one JSON object. A number in a case may
// arrive as a number or as its text, and both mean the same; an answer's numbers
// are numbers, a yes or no is a boolean, and something unknown is `null`.

import type { Answer, Case } from "./index.ts";

// `{from, to, order}` → `{crosses, coarser}`. An end that is left out is once a
// `request`; both answers are `null` for a word the order does not have.
export function decideCadence(c: Case): Answer {
  const order = c["order"] as string[];
  const [from, to] = [c["from"], c["to"]].map((word) => order.indexOf(String(word ?? "request")));
  if (from < 0 || to < 0) return { crosses: null, coarser: null };
  const coarser = Math.min(from, to);
  return { crosses: coarser <= order.indexOf("chunk"), coarser: order[coarser] };
}
