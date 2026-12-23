// Decide every case read from stdin with the TypeScript port (`src/serving/`), for
// `adapters/python/tests/serving_kit.py` to compare with the other two.
//
//   {"decider": <name>, "cases": [...], "data": {...}}  →  [<answer>, ...]
//
// `data` is what every case shares (a parsed table, a catalogue), so it crosses
// once; a case's own entry of the same name wins.
import { readFileSync } from "node:fs";
import { DECIDERS } from "./src/serving/index.ts";

const { decider, cases, data } = JSON.parse(readFileSync(0, "utf8"));
const decide = Object.hasOwn(DECIDERS, decider) ? DECIDERS[decider] : undefined;
if (decide === undefined) throw new Error(`nothing here decides '${decider}'`);
process.stdout.write(JSON.stringify(cases.map((c: object) => decide({ ...data, ...c }))));
