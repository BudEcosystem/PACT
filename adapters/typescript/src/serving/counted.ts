// What one model call carried, counted: the one shape every meter reads.
//
// The twin of `pact_adapters/serving/counted.py`. A transport that can count its
// last call answers `counted()` with one of these, and says in `counts` which
// quantities it can count at all: "no pictures" and "nobody counts pictures
// here" are different facts, and only the first keeps a cap over a row priced
// per picture.

export type Counted = {
  // Every token the request carried in: plain input, cache reads and cache writes.
  prompt: number;
  completion: number;
  // Prompt tokens served from the provider's cache, and written into it. `null`
  // when the provider did not say, which is not zero.
  cacheRead: number | null;
  cacheWrite: number | null;
  // What else the call carried, by the schema's quantity names. Tokens are the
  // four figures above, never entries here.
  quantities: Record<string, number>;
  // The quantity names this transport can count. One that is here and not in
  // `quantities` was counted, and there were none.
  counts: string[];
};

// Every quantity a request is sized and billed in, in the schema's own order
// (`spec/schema.yaml`, `work-kind-token.sized-by`). Written out because this port
// has no YAML reader; `test_the_second_port_bills_as_the_first.py` holds it to
// the schema's list. A bill is summed, and its first fault found, in this order.
export const QUANTITIES = [
  "text-tokens", "cached-text-tokens", "images", "image-size", "steps", "guidance",
  "audio-seconds", "video-seconds", "characters", "items", "item-tokens", "questions",
  "choices", "state-tokens", "sessions", "session-seconds",
] as const;

const wholeOrNull = (v: unknown): number | null => (v === null || v === undefined ? null : Number(v));

// The JSON shape both ports write, `Counted.as_json` on the Python side.
export function countedFrom(written: Record<string, unknown>): Counted {
  return {
    prompt: Number(written["prompt"]),
    completion: Number(written["completion"]),
    cacheRead: wholeOrNull(written["cache-read"]),
    cacheWrite: wholeOrNull(written["cache-write"]),
    quantities: { ...((written["quantities"] as Record<string, number>) ?? {}) },
    counts: [...((written["counts"] as string[]) ?? [])].sort(),
  };
}

export function countedJson(c: Counted): Record<string, unknown> {
  return {
    prompt: c.prompt,
    completion: c.completion,
    "cache-read": c.cacheRead,
    "cache-write": c.cacheWrite,
    quantities: Object.fromEntries(Object.entries(c.quantities).sort(([a], [b]) => (a < b ? -1 : 1))),
    counts: [...c.counts].sort(),
  };
}

// The SDK's own usage block, as `LanguageModelV2Usage` declares it. Every figure
// in it may be missing, and one that is was not said.
export type SdkUsage = {
  inputTokens?: number;
  outputTokens?: number;
  cachedInputTokens?: number;
};

// One call off the SDK's usage block, with what else it carried. `null` when the
// block does not say both what went in and what came out: half a count is not a
// count. The SDK has no figure for cache writes, so nobody here says one.
export function countedOf(
  usage: SdkUsage,
  quantities: Record<string, number>,
  counts: string[],
): Counted | null {
  const said = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);
  if (!said(usage.inputTokens) || !said(usage.outputTokens)) return null;
  return {
    prompt: usage.inputTokens,
    completion: usage.outputTokens,
    cacheRead: said(usage.cachedInputTokens) ? usage.cachedInputTokens : null,
    cacheWrite: null,
    quantities: { ...quantities },
    counts: [...counts],
  };
}
