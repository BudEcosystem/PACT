// What a unit's weights and engine come to, and whether its devices hold them:
// `spec/hardware-fit.yaml` `budget:`, `weights:`, `units:` and `fits:`. Amounts of
// memory are whole bytes. This port has no machine reader, so sizes and amounts
// of memory are read here too.
//
// A decider takes one case and answers one JSON object. A number in a case may
// arrive as a number or as its text, and both mean the same; an answer's numbers
// are numbers, a yes or no is a boolean, and something unknown is `null`.

import { numberFrom, proportionFrom, refused, trimmed, wholeFrom } from "./amounts.ts";
import type { Proportion, Refused } from "./amounts.ts";
import type { Answer, Case } from "./index.ts";

const COUNTS: Record<string, bigint> = { "": 1n, K: 10n ** 3n, M: 10n ** 6n, B: 10n ** 9n, T: 10n ** 12n };
const AMOUNTS: Record<string, bigint> = {
  KB: 10n ** 3n, MB: 10n ** 6n, GB: 10n ** 9n, TB: 10n ** 12n,
  KiB: 2n ** 10n, MiB: 2n ** 20n, GiB: 2n ** 30n, TiB: 2n ** 40n,
};

// Nothing here is rounded until a rule says to.
const times = (a: Proportion, by: bigint, over = 1n): Proportion => ({ of: a.of * by, to: a.to * over });
const nearest = ({ of, to }: Proportion): bigint => (2n * of + to) / (2n * to);

// `7` or `7.6`: digits with an optional fraction, and no sign or exponent.
function decimalFrom(text: string): Proportion | null {
  const [, whole, after = ""] = /^([0-9]+)(?:\.([0-9]+))?$/.exec(text) ?? [];
  return whole === undefined ? null : { of: BigInt(whole + after), to: 10n ** BigInt(after.length) };
}

// The figure in front, and the unit after it.
function split(text: string): [string, string] {
  const at = text.search(/[A-Za-z]/);
  return at < 0 ? [text, ""] : [trimmed(text.slice(0, at)), text.slice(at)];
}

const isRefused = (v: unknown): v is Refused => typeof v === "object" && v !== null && "refused" in v;

// A number of parameters (`sizes:`); `null` when it is `unknown`.
export function sizeFrom(written: unknown): Proportion | Refused | null {
  const text = trimmed(written);
  if (text === "unknown") return null;
  const [figure, unit] = split(text);
  const scale = Object.hasOwn(COUNTS, unit.toUpperCase()) ? COUNTS[unit.toUpperCase()] : undefined;
  if (scale === undefined) {
    if (/^[KMGT]i?B$/i.test(unit)) return refused("a size counts parameters, not bytes");
    const [, letter] = /^([TMB])(?:housand|illion|rillion)s?$/i.exec(unit) ?? [];
    if (letter !== undefined && decimalFrom(figure)) {
      const short = /^thousand/i.test(unit) ? "K" : letter.toUpperCase();
      return refused(`the unit is one letter: \`${figure}${short}\``);
    }
    return refused("not a count");
  }
  if (figure.startsWith("-") && decimalFrom(figure.slice(1))) return refused("a count is not negative");
  const count = decimalFrom(figure);
  if (count === null) return refused("not a count");
  return count.of === 0n ? refused("a model has at least one parameter") : times(count, scale);
}

// An amount of memory in whole bytes (`memories:`); `null` when it is `unknown`.
export function bytesFrom(written: unknown): bigint | Refused | null {
  const text = trimmed(written);
  if (text === "unknown") return null;
  const [figure, unit] = split(text);
  const amount = decimalFrom(figure);
  if (amount === null) return refused("not an amount of memory");
  if (unit === "") return refused("a bare number could be bytes or gigabytes");
  if (!Object.hasOwn(AMOUNTS, unit)) {
    if (/^B$/i.test(unit)) return refused("a memory figure is an amount of memory, not a parameter count");
    if (/^[KMGT]i?$/i.test(unit)) return refused("the unit is `GB` or `GiB`");
    if (/^[KMGT]i?B$/i.test(unit)) return refused("units are written `GB`, `GiB`, as a datasheet writes them");
    return refused("not an amount of memory");
  }
  const bytes = nearest(times(amount, AMOUNTS[unit]));
  return bytes === 0n ? refused("running a model takes some memory") : bytes;
}

// `{parameters, bits}` → `{bytes}`, to the nearest whole byte; `null` for a size
// that is `unknown`.
export function decideWeights(c: Case): Answer {
  const size = sizeFrom(c["parameters"]);
  if (size === null) return { bytes: null };
  return isRefused(size) ? size : { bytes: Number(nearest(times(size, wholeFrom(c["bits"]) as bigint, 8n))) };
}

// Bytes as a sentence prints them: GB to one decimal place, `.0` dropped.
export function shown(bytes: bigint): string {
  const tenths = nearest({ of: bytes, to: 10n ** 8n });
  return `${tenths / 10n}${tenths % 10n === 0n ? "" : `.${tenths % 10n}`} GB`;
}

type Term = { what: string; amount: unknown; "lives-on"?: string };
type Side = { on: "device" | "host"; terms: [string, bigint | null][]; holds: bigint; counted: string };

const plural = (n: bigint, one: string): string => `${n} ${one}${n === 1n ? "" : "s"}`;

// A fraction as written, exact and as a sentence prints it. All of it when it is
// not written, or is no part of one.
function partOf(written: unknown): { exact: Proportion; text: string | null } {
  const x = numberFrom(trimmed(written ?? 1));
  if (x === null || !(x > 0 && x < 1)) return { exact: { of: 1n, to: 1n }, text: null };
  const exact = proportionFrom(x);
  // Never `5e-7`, which is how `String` writes a very small one.
  return { exact, text: `0.${String(exact.of).padStart(String(exact.to).length - 1, "0")}` };
}

// `{unit, terms}` → `{fits, on, says}`; `fits` is true, false, `null` for an unknown term,
// or `"undecided"` where the class does not say what it holds.
export function decideUnit(c: Case): Answer {
  const terms: { what: string; bytes: bigint | null; host: boolean }[] = [];
  for (const term of c["terms"] as Term[]) {
    const bytes = bytesFrom(term.amount);
    if (isRefused(bytes)) return bytes;
    terms.push({ what: term.what, bytes, host: term["lives-on"] === "host" });
  }
  let open = false;
  const sides = sidesOf(c["unit"] as Record<string, unknown>, terms);
  for (const { on, terms: held, holds, counted } of sides) {
    const needs = held.reduce((all, [, bytes]) => all + (bytes ?? 0n), 0n);
    // An unknown term only adds to what is already too much.
    if (needs > holds) {
      const place = on === "device" ? "device memory" : "the machine's memory";
      const each = held.map(([what, bytes]) => `${what} ${bytes === null ? "unknown" : shown(bytes)}`);
      return {
        fits: false,
        on,
        says: `Pool 'p' needs ${shown(needs)} of ${place} on 'c' — ${each.join(" + ")} — and one member has ${shown(holds)}: ${counted}.`,
      };
    }
    open ||= held.some(([, bytes]) => bytes === null);
  }
  return { fits: sides.length === 0 ? "undecided" : open ? null : true, on: null, says: null };
}

// The sides of a unit that have both terms and a capacity, the devices first. A
// CPU class has one: its machines' memory, for every term.
function sidesOf(
  unit: Record<string, unknown>,
  terms: { what: string; bytes: bigint | null; host: boolean }[],
): Side[] {
  const read = (key: string): bigint | null => {
    const bytes = unit[key] === undefined ? null : bytesFrom(unit[key]);
    return isRefused(bytes) ? null : bytes;
  };
  const cpu = unit["kind"] === "cpu";
  const [devices, pods] = [wholeFrom(unit["devices"] ?? 1) as bigint, wholeFrom(unit["pods"] ?? 1) as bigint];
  const [memory, host] = [read("memory"), read("host-memory")];
  const [fraction, share] = [partOf(unit["device-fraction"]), partOf(unit["share"])];
  const sides: Side[] = [];
  const add = (on: Side["on"], holds: bigint, counted: string): void => {
    const held = terms.filter((t) => cpu || t.host === (on === "host"));
    if (held.length) sides.push({ on, holds, counted, terms: held.map((t) => [t.what, t.bytes]) });
  };
  if (!cpu && memory !== null) {
    // Multiplied out before anything is rounded: 0.7 of 24 GB is 16.8 GB.
    const of = devices * memory * fraction.exact.of * share.exact.of;
    add("device", of / (fraction.exact.to * share.exact.to), [
      `${plural(devices, "device")} × ${shown(memory)}`,
      fraction.text === null ? "" : ` × ${fraction.text} of each`,
      share.text === null ? "" : ` × a share of ${share.text}`,
    ].join(""));
  }
  if (host !== null) add("host", pods * host, `${plural(pods, "machine")} × ${shown(host)}`);
  else if (cpu && memory !== null) add("host", devices * memory, `${devices} × ${shown(memory)}`);
  return sides;
}

// `{memory, accelerator, machine, served-elsewhere}` → `{fits, says}`. What a row does
// not record, or the runtime does not know of its machine, leaves nothing out.
export function decideHardware(c: Case): Answer {
  const fits = { fits: true, says: null };
  if (["yes", "true"].includes(trimmed(c["served-elsewhere"]))) return fits;
  const machine = (c["machine"] ?? {}) as Record<string, unknown>;
  const accelerated = trimmed(c["accelerator"] ?? "none") === "gpu";
  const written = machine[accelerated ? "accelerator-memory" : "memory"] ?? "unknown";
  const needs = bytesFrom(c["memory"] ?? "unknown");
  if (isRefused(needs)) return needs;
  if (accelerated && trimmed(written) === "none") {
    return { fits: false, says: "runs only on an accelerator, and this machine has none" };
  }
  const has = bytesFrom(written);
  if (isRefused(has)) return has;
  if (needs === null || has === null || needs <= has) return fits;
  const place = accelerated ? "accelerator memory" : "memory";
  return { fits: false, says: `needs ${trimmed(c["memory"])} of ${place}, and this machine has ${shown(has)}` };
}
