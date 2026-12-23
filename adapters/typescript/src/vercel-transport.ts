// Vercel AI SDK as a transport (harness lowering).
//
// The seam is a `LanguageModelV2` provider — the interface every real provider
// implements. `generateText` is called with `stopWhen` disabled so the SDK
// performs exactly one model call and its own step loop never engages. That is
// the same trick Eve uses (`stopWhen: isStepCount(1)`), arrived at independently
// by the strongest prior art in this space.

import { generateText, stepCountIs } from "ai";
import type { ToolCall, Transport } from "./harness.ts";
import { type Counted, countedOf } from "./serving/counted.ts";
import { bill, canPrice } from "./serving/prices.ts";

export type Script = {
  turns: {
    text: string;
    toolCalls?: ToolCall[];
    // What else this call is said to carry, by the schema's quantity names:
    // `{"images": 2}` is a scripted model that made two pictures. Naming one at
    // all, on any turn, is what lets the script count it: `{"images": 0}` is
    // "none, and counted", where leaving it out everywhere is "nobody counts".
    uses?: Record<string, number>;
  }[];
};

// The call in hand, as the scripted model needs to see it: the SDK hands a
// model its own rendering of the messages, and a count is taken over what PACT
// sent. `used` is what the turn last replayed said it uses.
type Call = { system: string; history: any[]; used: Record<string, number> };

function scriptedModel(script: Script, call: Call) {
  return {
    specificationVersion: "v2" as const,
    provider: "pact",
    modelId: "scripted",
    supportedUrls: {},
    async doGenerate() {
      const turned = call.history.filter(
        (m: any) => m.role === "assistant",
      ).length;
      const turn = script.turns[Math.min(turned, script.turns.length - 1)];
      call.used = turn.uses ?? {};
      const inputTokens = tokensSent(call.system, call.history);
      const outputTokens = tokensIn(
        (turn.text ?? "") + (turn.toolCalls ?? []).map((c) => c.name + shown(c.args ?? {})).join(""),
      );
      const content: any[] = [];
      if (turn.text) content.push({ type: "text", text: turn.text });
      for (const [i, c] of (turn.toolCalls ?? []).entries()) {
        content.push({
          type: "tool-call",
          toolCallId: `c${i}`,
          toolName: c.name,
          input: JSON.stringify(c.args ?? {}),
        });
      }
      return {
        content,
        finishReason: (turn.toolCalls?.length ? "tool-calls" : "stop") as any,
        // Counted, not zeroed. `harness.run` only meters when `usage()` exists,
        // and it did not exist on this transport at all — so `tokens-at-most`
        // and `cost-per-request-under` were unenforceable on the seventh target
        // while README said "SLOs are enforced during the run" without
        // qualification. Measured, same spec and script:
        // PydanticAI/LangGraph `halted='token-limit'`, Node `halted='step-limit'`
        // with both ceilings on `unmetered`.
        usage: { inputTokens, outputTokens, totalTokens: inputTokens + outputTokens },
        warnings: [],
      };
    },
    async doStream() {
      throw new Error("PACT does not stream through this seam");
    },
  };
}

//: The count `pact_adapters.transports._metering` takes on the Python side: four
//: characters to a token, over the text and nothing of its wrapping. A scripted
//: seam has no tokeniser and a real provider returns its own numbers, so this is
//: what makes a scripted run METERABLE rather than accurate. It has to be the
//: SAME count, because one script on one price list is one bill: this used to
//: measure the history's JSON, brackets and role names and all.
function tokensIn(text: string): number {
  // By character and not by UTF-16 unit, which is what `len` counts there.
  return Math.floor([...text].length / 4);
}

function tokensSent(system: string, history: any[]): number {
  return tokensIn(system) + tokensIn(history.map((m) => String(m.content || "")).join(""));
}

// A call's arguments as long as the Python side writes them: a space after each
// comma and colon, which `JSON.stringify` leaves out. That is all it makes equal: the
// two languages spell some values at different lengths (Python writes `1.0` and `1e-07`
// where this writes `1` and `1e-7`, and the two escape control characters differently),
// so a scripted count with one of those in it can be a token or two apart. A live
// provider counts its own tokens and never comes here.
function shown(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(shown).join(", ")}]`;
  if (v !== null && typeof v === "object") {
    return `{${Object.entries(v).map(([k, x]) => `${JSON.stringify(k)}: ${shown(x)}`).join(", ")}}`;
  }
  return JSON.stringify(v) ?? "";
}

export class VercelAITransport implements Transport {
  name = "vercel-ai";
  //: Whether the row this transport was handed prices every call it counts
  //: (`serving/prices.ts` `canPrice`). `false` with no row at all: a scripted
  //: model bound to nothing has no price, and the money half of `usage()` below
  //: is then `null`.
  //:
  //: Declared rather than left to the default, and `false` for the reason B6
  //: records: reading the money answer off the TOKEN answer told an author their
  //: spend cap was enforced against a meter that never left zero. So
  //: `cost-per-request-under` is on `unmetered` for every run without a row, and
  //: for every row that prices something nobody here counts.
  pricesMoney: boolean;
  //: What this transport can count on every call: the text, and whatever its
  //: script says anything about.
  counts: string[];
  private call: Call = { system: "", history: [], used: {} };
  private lastTokens = 0;
  private lastCounted: Counted | null = null;

  private script: Script;
  private cost: Record<string, unknown> | null;

  //: `cost` is the bound catalogue row's `cost:` block, as written. Handed in,
  //: because this port has no YAML reader and opens no catalogue.
  constructor(script: Script, cost: Record<string, unknown> | null = null) {
    this.script = script;
    this.cost = cost;
    this.counts = [
      ...new Set(["text-tokens", ...script.turns.flatMap((t) => Object.keys(t.uses ?? {}))]),
    ].sort();
    this.pricesMoney = cost !== null && canPrice(cost, this.counts).prices;
  }

  lattice(): Record<string, string> {
    return {
      model_call: "native",
      tool_calls: "native",
      text_with_tool_calls: "native",
      parallel_tool_calls: "native",
      streaming: "emulated",
      durable_resume: "unsupported",
      // Whether a tool's `connect:` line — the reach kind that names a SYSTEM
      // in `resources:` — becomes a call that leaves this process.
      //
      // `unsupported`, and it is the sharpest thing this column records. Every
      // harness-driven PYTHON target says `emulated`, because PACT's own MCP
      // client (`pact_adapters/mcp/`) reaches the server through the tool-impl
      // seam the loop already has. That client is Python and this port is Node,
      // so there is nothing here for a `connect:` line to become: the tool
      // arrives at the model as a name and reaches the system never. The AI SDK
      // does ship an MCP client of its own, and binding it would mean binding
      // the SDK's loop, which PACT owns.
      //
      // This is the second thing this port is smaller by, beside the ten
      // governance keys on `unenforced` — declared here rather than discovered
      // by whoever ships a refund desk on Node. The key must be present at all
      // or the two ports cannot be compared (P-2), which is what
      // `test_all_seven_targets_publish_the_same_lattice_features` holds.
      connected_tools: "unsupported",
      plugins: "unsupported",
    };
  }

  async modelCall(
    system: string,
    history: Array<Record<string, unknown>>,
    _tools: Array<Record<string, unknown>>,
  ): Promise<[string, ToolCall[]]> {
    this.call = { system, history: history as any[], used: {} };
    this.lastCounted = null;
    this.lastTokens = 0;
    const messages = history.flatMap((m: any) => {
      if (m.role === "user") return [{ role: "user", content: m.content }];
      if (m.role === "assistant")
        return [{ role: "assistant", content: m.content || "." }];
      return [{ role: "user", content: `[tool ${m.name}] ${m.content}` }];
    });

    const result = await generateText({
      model: scriptedModel(this.script, this.call) as any,
      system: system || undefined,
      messages: messages as any,
      // Disable the SDK's own loop: PACT owns it.
      stopWhen: stepCountIs(1),
    });

    const u: any = result.usage ?? {};
    this.lastTokens = Number(u.totalTokens ?? (u.inputTokens ?? 0) + (u.outputTokens ?? 0)) || 0;
    this.lastCounted = countedOf(u, this.call.used, this.counts);

    const calls: ToolCall[] = (result.toolCalls ?? []).map((c: any) => ({
      name: c.toolName,
      args: c.input ?? {},
    }));
    return [result.text ?? "", calls];
  }

  //: The last call told apart (`harness.ts` `Transport.counted`), or `null` when
  //: the SDK's usage block did not say what went in and what came out.
  counted(): Counted | null {
    return this.lastCounted;
  }

  //: What the last call carried, and what it cost on the row's own `cost:` block.
  //:
  //: The money half is `null` when there is no row, or when this one call cannot
  //: be priced on it. `tokens-at-most` keeps its count either way, and only the
  //: money cap is given up.
  usage(): [number, number | null] {
    const said = this.cost && this.lastCounted ? bill(this.cost, this.lastCounted) : null;
    return [this.lastTokens, said !== null && "money" in said ? said.money : null];
  }
}
