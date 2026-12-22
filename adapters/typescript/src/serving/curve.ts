// A measured figure at several input lengths, and how a length of time is
// written: `crates/pact-control/src/figures/curve.rs`. Straight lines between the
// points, the lowest point's figure below them, and nothing above the top one.

import { trimmed } from "./amounts.ts";

// Points `[length, figure]`, sorted by length, every length distinct.
export type Curve = { points: [number, number][] };

// A value as an author writes it, trimmed; `null` for a list, a map or nothing.
export function textOf(written: unknown): string | null {
  if (typeof written === "boolean") return written ? "yes" : "no";
  if (typeof written === "string") return trimmed(written);
  return typeof written === "number" ? String(written) : null;
}

// One past the largest count a figure is kept in.
const TOP = 2n ** 64n;

// A whole number at or above nothing, from a number or its text.
export function wholeOf(written: unknown): number | null {
  const text = textOf(written);
  if (text === null || !/^\+?[0-9]+$/.test(text)) return null;
  const read = BigInt(text.replace("+", ""));
  return read < TOP ? Number(read) : null;
}

// A figure as text: digits, a point, an exponent. `Number` also takes `0x10` and
// the empty text, which no other port does.
function figureOf(written: unknown): number | null {
  const text = textOf(written);
  if (text === null || !/^[+-]?([0-9]+\.?[0-9]*|\.[0-9]+)([eE][+-]?[0-9]+)?$/.test(text)) return null;
  const read = Number(text);
  return Number.isFinite(read) && read >= 0 ? read : null;
}

// A measurement's map of figures keyed by input length; `null` when it is not
// written, any entry does not read, or one length is written twice (`"4000"` and
// `"04000"`): nothing says which of the two was measured.
export function readCurve(written: Record<string, unknown> | null | undefined): Curve | null {
  if (written === null || typeof written !== "object" || Array.isArray(written)) return null;
  const points = new Map<number, number>();
  for (const [key, entry] of Object.entries(written)) {
    const length = wholeOf(key), figure = figureOf(entry);
    if (length === null || figure === null || points.has(length)) return null;
    points.set(length, figure);
  }
  return points.size === 0 ? null : { points: [...points].sort((a, b) => a[0] - b[0]) };
}

// The figure at `length`; `null` above the top point, never extrapolated.
export function curveAt(curve: Curve, length: number): number | null {
  const { points } = curve;
  if (!Number.isFinite(length) || length > points[points.length - 1][0]) return null;
  if (length <= points[0][0]) return points[0][1];
  const i = points.findIndex(([x]) => x >= length);
  const [x1, y1] = points[i];
  if (x1 === length) return y1;
  const [x0, y0] = points[i - 1];
  return y0 + (y1 - y0) * (length - x0) / (x1 - x0);
}

// A length of time as a figure is written: up to the millisecond, `412ms`, `1.2s`.
// Held to the microsecond first, so arithmetic's last bit never adds a millisecond
// nobody measured.
export function secondsText(seconds: number): string {
  const scaled = seconds * 1e6;
  const low = Math.floor(scaled);
  const up = Math.ceil((low + (scaled - low >= 0.5 ? 1 : 0)) / 1e3);
  // Counted as a whole number of any size, so a very long one keeps its digits.
  let ms = Number.isFinite(up) ? BigInt(Math.max(up, 0)) : scaled > 0 ? TOP - 1n : 0n;
  if (ms >= TOP) ms = TOP - 1n;
  if (ms < 1000n) return `${ms}ms`;
  const text = `${ms / 1000n}.${String(ms % 1000n).padStart(3, "0")}`;
  return `${text.replace(/0+$/, "").replace(/\.$/, "")}s`;
}
