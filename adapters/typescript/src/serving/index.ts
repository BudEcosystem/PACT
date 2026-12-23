// The serving tables as this port decides them: a decider's name to its function.
//
// PACT's serving tables (`spec/serving-*.yaml`, `spec/hardware-fit.yaml`) are data
// decided by three ports, and `tests/conformance/` holds all three to one answer.
// This port has no YAML reader and is not to gain one: `read-serving.mts` is
// handed JSON, and so is any host that calls these.

import { decideAdmission, decidePace, decideQuantity, decideRate } from "./amounts.ts";
import { decideBind } from "./binding.ts";
import { decideHardware, decideUnit, decideWeights } from "./budget.ts";
import { decideCadence } from "./cadences.ts";
import { decideDevice } from "./devices.ts";
import { decideLayout } from "./layouts.ts";
import {
  decideBackoff, decideCeiling, decideChangeClass, decideDiffed, decideDriftFamily,
  decideGateNeed, decideIrRow, decideLockInput, decideMinimumCases, decidePlatformInput, decideProposalTarget, decideStartsNothing,
  decideTopology, decideWorthItOver, decideWriter,
} from "./planner.ts";
import { decideBill, decideCanPrice } from "./prices.ts";
import { decideReplicas } from "./replicas.ts";
import { decideShare } from "./shares.ts";
import { decideSpeedLine, decideStatistic } from "./statistic.ts";
import { decideTrace } from "./trace.ts";
import { decideVersion } from "./versions.ts";

// One case and one answer, as JSON holds them.
export type Case = Record<string, unknown>;
export type Answer = Record<string, unknown>;

export const DECIDERS: Record<string, (c: Case) => Answer | null> = {
  quantity: decideQuantity,
  rate: decideRate,
  admission: decideAdmission,
  pace: decidePace,
  version: decideVersion,
  cadence: decideCadence,
  layout: decideLayout,
  share: decideShare,
  replicas: decideReplicas,
  device: decideDevice,
  weights: decideWeights,
  unit: decideUnit,
  hardware: decideHardware,
  statistic: decideStatistic,
  "speed-line": decideSpeedLine,
  bill: decideBill,
  "can-price": decideCanPrice,
  trace: decideTrace,
  bind: decideBind,
  "change-class": decideChangeClass,
  topology: decideTopology,
  "platform-input": decidePlatformInput,
  "lock-input": decideLockInput,
  "starts-nothing": decideStartsNothing,
  diffed: decideDiffed,
  "drift-family": decideDriftFamily,
  writer: decideWriter,
  "gate-need": decideGateNeed,
  "ir-row": decideIrRow,
  backoff: decideBackoff,
  ceiling: decideCeiling,
  "minimum-cases": decideMinimumCases,
  "worth-it-over": decideWorthItOver,
  "proposal-target": decideProposalTarget,
};
