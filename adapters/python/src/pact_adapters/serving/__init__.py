"""The serving tables, as this port reads and decides them (docs/101, docs/102).

A model an agent binds is served by a deployment, and what a deployment's lines
mean is written once, as rows of data: `spec/serving-fit.yaml`,
`spec/hardware-fit.yaml`, `spec/serving-change.yaml`, `spec/serving-gate.yaml`
and `spec/serving-ir.yaml`. Rust, Python and TypeScript each decide those rows
for themselves and are held to one answer, row by row, by
`tests/conformance/` and by the rows themselves.

Two kinds of module live here:

* **What a run asks.** `counted` (what one model call carried), `prices` (what
  that costs on a catalogue row), `statistic` (whether a figure measured at one
  percentile keeps a promise made at another) and `trace` (what each step of a
  run asked of its model). `resolve`, `selection`, `harness` and the transports
  call these.
* **What a host asks.** `amounts`, `versions`, `cadences`, `layouts`, `shares`,
  `replicas`, `devices`, `budget`, `planner`, `curve` and `binding`. PACT's
  harness serves no model, so nothing on a run's path calls them: a host in
  Python that runs or reviews deployments does.

Everything here is a function of what it is handed. Nothing applies anything,
calls a cluster or touches the network, and nothing branches on the name of an
engine. Only `tables` opens a file, and only one that ships with the package.
"""

from __future__ import annotations

from .counted import Counted
from .tables import cadence_order, change, fit, gate, hardware, ir, quantity_order

__all__ = [
    "Counted",
    "cadence_order",
    "change",
    "fit",
    "gate",
    "hardware",
    "ir",
    "quantity_order",
]
