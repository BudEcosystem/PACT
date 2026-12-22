// What each step of a run asked of its model, and the eval trace made of it. The
// twin of `pact_adapters/serving/trace.py`: one entry per model call of the
// agent's own loop, the closing request after a ceiling included.

import type { Transport } from "../harness.ts";
import { type Counted, countedFrom } from "./counted.ts";
import type { Answer, Case } from "./index.ts";

export type StepCounts = {
  // From 1, in the order the calls were made.
  step: number;
  // `null` when the transport could not count the call, never a call of nothing.
  counted: Counted | null;
  // Milliseconds since this run's first call began.
  startedMs: number;
  endedMs: number;
};

// The steps so far, and the run's clock when the first of them began.
export type Asked = { firstAskedAt: number | null; steps: StepCounts[] };

export function newAsked(): Asked {
  return { firstAskedAt: null, steps: [] };
}

// Half rounds up, as the reference port's `_ms` does.
const ms = (seconds: number): number => Math.floor(seconds * 1000 + 0.5);

// Add the call `transport` has just answered. `started` and `ended` are readings
// of the run's own clock, in seconds. A clock that went backwards, which
// `Date.now` can, is held at the end of the step before.
export function record(
  asked: Asked,
  transport: Pick<Transport, "counted">,
  started: number,
  ended: number,
): void {
  asked.firstAskedAt ??= started;
  const last = asked.steps.length ? asked.steps[asked.steps.length - 1].endedMs : 0;
  const startedMs = Math.max(ms(started - asked.firstAskedAt), last);
  asked.steps.push({
    step: asked.steps.length + 1,
    counted: transport.counted ? transport.counted() : null,
    startedMs,
    endedMs: Math.max(ms(ended - asked.firstAskedAt), startedMs),
  });
}

// One run of the eval trace `pact demand --traces` reads
// (`crates/pact-control/src/demand/trace.rs`, `trace-version: 1`).
export type TracedRun = { case: string; agent: string; steps: Record<string, number>[] };

// The run, or why it has no trace. The format has a count for every step and no
// word for "nobody knows", so one step nobody counted leaves the whole run out:
// its other steps alone would be a shorter run than the one that happened. A picture
// is whole in the format, so a step said to carry part of one was not counted either.
export type Traced = { run: TracedRun } | { noTrace: string };

export function runOf(name: string, agent: string, asked: StepCounts[]): Traced {
  const steps: Record<string, number>[] = [];
  const unsaid: number[] = [], part: number[] = [];
  for (const s of asked) {
    if (s.counted === null) unsaid.push(s.step);
    else if (!isWhole(s.counted.quantities["images"] ?? 0)) part.push(s.step);
    else steps.push(stepOf(s, s.counted));
  }
  const which = (of: number[]) => `step${of.length > 1 ? "s" : ""} ${of.join(", ")} of ${asked.length}`;
  if (unsaid.length > 0) return { noTrace: `nothing counted the tokens of ${which(unsaid)}` };
  if (part.length > 0) return { noTrace: `the pictures of ${which(part)} are no whole number` };
  return { run: { case: name, agent, steps } };
}

const isWhole = (many: number): boolean => Number.isInteger(many) && many >= 0;

function stepOf(s: StepCounts, c: Counted): Record<string, number> {
  const step: Record<string, number> = {
    step: s.step,
    "prompt-tokens": c.prompt,
    "completion-tokens": c.completion,
  };
  // Said by the provider, or left out: a missing figure is not a cold cache. A
  // prefix is part of the prompt, so one said to be longer is all of it.
  if (c.cacheRead !== null) step["prefix-tokens"] = Math.min(c.cacheRead, c.prompt);
  // Counted and none of it is a real zero; not counted has no line at all.
  for (const name of ["images", "audio-seconds"]) {
    if (c.counts.includes(name) || name in c.quantities) step[name] = c.quantities[name] ?? 0;
  }
  step["started-at-ms"] = s.startedMs;
  step["ended-at-ms"] = s.endedMs;
  return step;
}

// `{case, agent, calls: [{counted, started, ended}]}` → `{case, agent, steps}`,
// one run of an eval trace; `null` when a call was not counted, or not in
// whole pictures. `started` and
// `ended` are seconds on the run's own clock, as `record` takes them.
export function decideTrace(c: Case): Answer | null {
  const asked = newAsked();
  for (const call of c["calls"] as { counted: Record<string, unknown> | null; started: number; ended: number }[]) {
    const counted = call.counted === null ? null : countedFrom(call.counted);
    record(asked, { counted: () => counted }, call.started, call.ended);
  }
  const traced = runOf(String(c["case"]), String(c["agent"]), asked.steps);
  return "run" in traced ? traced.run : null;
}
