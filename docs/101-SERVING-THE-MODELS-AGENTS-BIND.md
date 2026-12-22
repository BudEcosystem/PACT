# 101 — Serving the models agents bind: from the machine to the agent

*How a PACT catalogue comes to say not only which models exist, but how each one
is served — the pools, the hand-offs between them, the caches, the scaling —
for every kind of model, language, decision, embedding, reranking, image and
speech alike,
so that one set of checked documents runs from the machines up to the agent,
without an agent's tree ever naming a machine.*

**Date:** 2026-12-15. **Status: design, third draft.** The first draft was
revised against what a simulator and a serving runtime use (§4.11), then made
engine-family neutral (§4.12). Phases 0 and 1 are built (2026-12-21; doc 102
§17 records what building them changed), and so are phases 2 to 4
(2026-12-21; doc 102 §17.12) and phase 5 (2026-12-22; doc 102 §17.13), as
pure functions and data: each command prints a plan, a report, a patch or a
recommendation, and nothing applies anything (§11's statuses). The Python and
TypeScript ports read the same tables (2026-12-22; doc 102 §17.15), and a review of
the whole range is recorded in doc 102 §17.16.
Where this document and `spec/schema.yaml` disagree, the schema is what PACT
is. §13 separates what ships, what was designed elsewhere and never built, and
what is new.

> **Amended, 2026-12-21.** This document's closed list of groups is amended by
> `102-ONE-SPEC-FROM-SILICON-TO-AGENT-GRAPH.md` §2 (the catalogue also holds
> `packages:`, `records:` and `rewrites:`) and §17 (what building phases 0–1
> changed: name-keyed hand-offs and tiers, the record sections, neutral names,
> and the rules brought forward). Where they differ, doc 102 is the later word.

**Reads with:** `26-BINDING-ACROSS-MODELS-AND-MACHINES.md` (the machine as a
report, `measurements/` as host records, measure-don't-predict),
`25-ARCHITECTURE-DECISIONS.md` (AD-10, AD-101), `50-NOT-COPIED.md` (R21, R61).

**Takes from:** the inference-primitives research
(`inference-primitives-research-round3`, private, rounds 1–20, closed
2026-12-10). Only its vocabulary, its validator rules, its measured findings
and its theory's conclusions are taken. Its third-party corpus (`papers/`,
`blogs/`, `repos/`) is not copied, quoted or linked from this repository, and
must not be. Every research figure below names the research file it was read
from; none was re-measured here.

**Checked against:** the fields a deployment simulator (`simulator`:
`llm-memory-calculator`, `BudSimulator`) and a serving runtime need. Read
2026-12-15. §4.11 adds what they use and §4 lacked.

---

## 0. The question

> *Extend PACT to support a model deployment spec as well, so it is a full end
> to end spec from deployment to agent. Take the research learning and the
> details from the inference primitives; keep PACT's structure and format.*

Today the bottom of a PACT tree is one catalogue row:

```yaml
# models/catalog.yaml — what PACT knows about how a model is served, in full
qwen2.5-14b-instruct:
  served-by:
    - { runtime: vllm, endpoint: local }      # spec/schema.yaml:1895 — runtime, endpoint, region
  requires: { memory: { value: "29.6 GB", provenance: { source: … } } }
  speed:    { first-words-within: { value: unknown } }
```

Three fields say *where*. Nothing says *how*: one GPU or sixteen, prompts and
answers on the same engines or on two pools, whether a conversation's cache
outlives a tool call, what scales, what happens on a fault. And so nothing
underneath an agent's `first-reply-within:` can be planned, checked or
measured against the thing that will have to keep it.

The research answers the *how* with ten primitives, 44 validator rules,
capability records with per-figure sources, a planner, a renderer onto AIBrix,
and a Lean model behind all of it. The question this document answers is where
that belongs in PACT, in PACT's own words, and what the two halves owe each
other at the seam.

---

## 1. The finding, in three layers

### Layer 1 — the two halves already agree on the rule

The research was written without reference to PACT and arrived at the same
discipline, point for point:

| PACT | The research | Where the research says it |
|---|---|---|
| contract / strategy / substrate | objective + workload / the graph / engine + cluster records | `primitives/schema.py` header |
| open names checked against the catalogue (`names:`) | open vocabularies checked against capability records, *"never against a fixed list"* | `schema.py` |
| a figure carries `provenance:` or is `unknown` | every engine capability carries a `provenance` checked against its pinned source | `records/engines.yaml` |
| a new field never changes an old tree's meaning (E-3) | *"every addition has a default that leaves every v3 spec valid and unchanged in meaning"* | `schema.py` v4 note |
| one setting, one meaning (R21, R61) | one writer per field (rule 5) | `validate.py` |
| every ceiling has an action; nothing loops unbounded (AD-101) | every cycle of the flow is bounded (rule 8) | `validate.py` |
| honest-and-inert is a defect: `RunResult.unmetered` | the router *"refuses, with a reason, any request that depends on a semantics it does not execute"* | `HANDOVER.md`, V4 deploy path |
| `test_every_field_has_a_reader` | the carry audit: *57 field paths set in some spec without changing the deployment* | `_report/round5/CARRY_AUDIT.md` |
| "the author declares, the resolver measures" (doc 26 §3) | `decisions: pinned / derived / tuned / free` (v7) | `_report/round9/V7_PROPOSAL.md` |
| fail, then recommend | the planner ranks candidates and exports the winner as a graph | `System architecture.md` §3.1 |

The two do not need reconciling. They need to share one loader.

### Layer 2 — PACT's machine facts are inert because nobody publishes them

Doc 26 designed `measurements/*.yaml` as host records written by
`pact slo probe` (§5–§6) and neither exists:
`grep -rn 'slo probe\|measurements/' crates adapters/python/src` finds only
unrelated uses of the word. `speed:` has one field. `requires.memory:` is typed
by hand. Every one of these is a fact the **serving layer already has**: the
research's observability component fits iteration time per
`(stage, device, layout)` and writes Calibration records
(`System architecture.md` §3.4). The publisher doc 26 is missing exists one
layer down.

### Layer 3 — what neither half has is the seam

PACT knows the **shape** of the demand and not its volume: per-step prompt and
answer tokens from eval traces (doc 26 §6b), turns per run (`steps-at-most`),
the gap between turns (tool latency), the latency promise. The research knows
the **supply** and not what it is for: its `workload:` and `objective:` are
typed in by whoever writes the spec. Nothing turns an agent into a workload,
and nothing turns a deployment into a catalogue row. That seam is the new work,
and §5 is it.

---

## 2. Where it lives — and the designs refused

### Refused

1. **A `deployments/` folder in the workspace.** AD-10 closes the kinds at
   eleven, and doc 26 §5 already refused `machines/` for five reasons, every
   one of which applies harder here: a pool names a device class, a hand-off
   names a transport, a placement names a rack. *"The tree never names a
   machine."*
2. **A second format beside PACT.** Two loaders, two error dialects, two ideas
   of what `unknown` means. PACT's one promise is one reader for values
   (`README` — *"Why the two cannot drift"*).
3. **The research schema, copied in.** Its field names are Python identifiers
   (`max_batch_tokens`, `colocate_with`), three of its primitive names collide
   with PACT groups that mean something else (`stage`, `loop`, `release`), and
   its v8 run-time rule is a closed expression grammar, which Y4 and AC-3.2
   refuse (§10, price 4).

### Adopted: the catalogue grows its serving half

**ModelCatalog is already one of AD-10's eleven kinds, already
distribution-supplied rather than authored, already where `served-by:`,
`region:` and `requires:` live.** It is the host's record of what can be
served, and a deployment is the most complete answer to that question. So:

- The `catalog` group gains three host-only maps: **`deployments:`**,
  **`engines:`** and **`clusters:`**.
- A `served-by` entry gains **`deployment:`**, naming one of them.
- A catalogue may be a folder — the Expansion Rule gives it that for free —
  whose top file is `catalog.yaml`:

```
catalogue/                         # the platform team's; no agent tree contains it
├── catalog.yaml                   # models, as today, + served-by.deployment
├── engines/vllm.yaml              # what this build of an engine can do, with sources
├── clusters/site-a.yaml           # what these machines are
└── deployments/qwen-14b-pd/
    └── deployment.yaml            # how one model is served here
```

- **A new field attribute, `host-only: yes`**, on those three maps and on
  `served-by.deployment`. A host-only field is refused in a workspace's own
  `models/catalog.yaml` and in `workspace.models:`, with
  `schema/a-machine-in-the-tree`. It is an attribute, not a Rust `if`, for the
  same reason R6's four attributes are (F-1).
- `pact check catalogue/` reads a catalogue tree with the same loader, the same
  rules engine and the same diagnostics. Its digest is its own and is never
  folded into a workspace's.

The agent's tree is unchanged and stays portable: it binds a **model**, and the
model's row says how this host serves it. The same refund desk binds
`qwen2.5-14b-instruct` on the shop-floor box and on the H100 rack; two
catalogues, one tree, one digest.

---

## 3. The rule that carries over

> **The platform team declares the shape. The checker refuses what cannot run.
> The planner proposes; measurement decides; the agents' own evals decide
> whether a change to serving changed an answer.**

This is doc 26 §3, one layer down, and every clause of it was earned by the
research the hard way:

- **The checker refuses what cannot run.** Forty-four rules, every one
  static against the records except where the rule names a calibration
  (`validate.py`, closing note: *"Rules needing Workload and Calibration … are
  checked by the planner, not here"*). PACT keeps that line exactly: `pact
  check` is static, and anything quantitative is a report (§8).
- **The planner proposes.** The research's theory derives 70.61% of the
  decision values in its technique set, with a measured ceiling of 82.9% if
  every missing number were published, and 0 of 94 hand-set thresholds
  bounded (`HANDOVER.md`, rounds 8, 18, 20). A planner that right seven times
  in ten is a recommender, never a binder — the same verdict doc 26 reached
  for `_cheapest_passing`.
- **Measurement decides.** No source publishes signal variability (round 8:
  *"the hysteresis-band law is blocked because no source publishes signal
  variability"*), and on one GPU prefill/decode disaggregation was measured
  slower than one engine, as the cost law predicts when a split buys no freedom
  (`HANDOVER.md` §6.6). A deployment's figures are therefore measured on it and
  published with that provenance, or they are `unknown`.

---

## 4. The vocabulary: ten primitives in PACT's words

Ten groups, one per research primitive, plus the two records and three things
the research attaches by reference. **The group list is closed in the same
sense as AD-10**: the research swept 708 sources and 374 techniques, and its
last 22 sources needed fields, never an eleventh primitive (`HANDOVER.md`,
v6). Growth is fields with defaults.

| Research | PACT group | Field on `deployment` | Why the name changed |
|---|---|---|---|
| Stage | `work` | `work:` (map) | `stage` is a workflow step in PACT |
| Role | `pool` | `pools:` (map) | the research's own definition: *"a pool of identical engines"* |
| Unit | `unit` | `pools.<p>.unit:` | — |
| Placement | `placement` | `pools.<p>.runs-on:` | says what it does |
| Store | `kept` | `keeps:` (map) | *"state that outlives a request"* |
| Link | `hand-off` | `hand-offs:` (list) | a link carries a hand-off; PACT already says hand-over |
| Flow | `route` | `route:` | `flow.*` is a kernel-op family in PACT |
| Scale | `replicas` | `replicas:` | — |
| Action | `change` | `changes:` (list) | `action` is a tool's action in PACT |
| Revision | `revision` | `revision:` | `release` is workflow governance in PACT, and §7 joins the two rather than merging them |
| EngineRecord | `engine` | catalogue `engines:` | — |
| ClusterRecord | `cluster` | catalogue `clusters:` | — |
| Objective | `serving-promise` | `promises:` | — |
| Workload | `serving-load` | `expects:` | — |
| `decisions` (v7) | `decision` | `decided:` (map) | — |

Every field is `tier: expert`, as every catalogue field is today. Surfaces:
pools, work and hand-offs are `S-TOPO`; the route is `S-ROUTE`; replicas and
changes `S-CTRL`; engines and clusters `S-CAP`; promises, revision and
decisions `S-GOV`; `expects:` and everything a deployment publishes `S-GEN`.

**Engine-facing names stay as the engine spells them.** `tp`, `ep`, `rdma`,
`kv`, `prefill` are open text, checked against the named engine's record
(rule 2) and never enumerated in `schema.yaml`. This is the research's central
finding about expressiveness: *"That is what lets a spec describe an
architecture nobody has named yet"* (`schema.py`). Closed choices
(`sharing`, `answers`, `medium`) are `one-of`, as in PACT today.

### 4.1 `deployment`

| Field | Type | Help (abridged) |
|---|---|---|
| `description` | text | what this way of serving is, in one line |
| `cluster` | text, `names: clusters`, required | the one cluster this is checked against (research: `Spec.cluster`) |
| `work` | map of group:work, required | the kinds of work a request needs |
| `pools` | map of group:pool, required | the pools of engines that do it |
| `keeps` | map of group:kept | state that outlives one request |
| `hand-offs` | list of group:hand-off | what moves between pools, and how |
| `route` | group:route, required | the way a request goes through the work |
| `replicas` | group:replicas | how many of each pool, and what moves the count |
| `changes` | list of group:change | what may change while it serves, who changes it, what it costs |
| `revision` | group:revision | which version this is and what it was planned for |
| `promises` | group:serving-promise | what it must keep — the same words as an agent's `limits:` |
| `expects` | group:serving-load | the load it was planned for |
| `decided` | map of group:decision; each key a field path of this deployment (rule 37) | how each value was chosen |

### 4.2 `work` (Stage)

| Field | Type | Research field |
|---|---|---|
| `kind` | text, required — checked against every engine that runs it | `kind` |
| `counted-in` | one-of `tokens`, `items`, `steps`, `seconds`, `characters` (§4.12a) | `work_unit` |
| `hands-on-every` | one-of `request`, `phase`, `step`, `layer` | `granularity` |
| `answers` | one-of `exact`, `verified`, `approximate` | `quality` (`lossless`, `acceptance`, `lossy`) |
| `model` | text, `names: models` | `model` (cascades, drafters) |
| `uses-part` | text — a part of the model's row (§4.12f) | `Unit.components` |

`answers:` is the field the whole of §7 turns on. `exact` means the output is
what one engine running the model alone would produce; `verified` means a
check keeps the output distribution (speculative decoding with acceptance);
`approximate` means answers may change. Research rule 15: *every lossy
conversion, lossy cache hit, staleness bound or quantised reduction must reach
a stage marked lossy.*

### 4.3 `pool` (Role), with `unit` and `placement`

| Field | Type | Research field |
|---|---|---|
| `engine` | text, `names: engines`, required | `engine` |
| `can-run` | list of text, `names: ^work` | `capabilities` — fixed for the pod's life |
| `runs` | list of text, `names: ^work` | `assignment` — what a change may move |
| `models` | list of text, `names: models` | `artefacts` |
| `settings` | map of text; keys are **engine-neutral names** (`memory.device-fraction`, `kv.dtype`, `batch.prefill-chunk-tokens`, …) the engine record maps to its own flags (§4.11e) | `settings` |
| `batching.policy` / `.tokens-at-most` / `.requests-at-most` / `.chunk` / `.when-full` | text / integer / integer / integer / one-of `recompute`, `swap`, `none`, `retain` | `Batching` |
| `unit.pods` / `.devices-per-pod` | integer, `at-least: 1` | `Unit.pods`, `devices_per_pod` |
| `unit.parallel` | map of integer, keys checked against the engine's `parallel-axes:` | `Unit.parallelism` |
| `unit.in-step` | one-of `none`, `request`, `stage`, `step`, `layer`, `sublayer`, `async`, `static` | `Unit.sync` |
| `unit.fails-as` | one-of `rank`, `pod`, `unit` | `Unit.atomic` |
| `unit.may-change-live` | list of text | `Unit.mutable` |
| `runs-on.devices` | list of `{class, count, share}`, `class` checked against the cluster | `Placement.devices` — ordered; the first that fits wins |
| `runs-on.sharing` | one-of `exclusive`, `fraction`, `time-slice`, `sm-partition` | `Placement.sharing` |
| `runs-on.keep-together` | `{level, mode: pack \| spread \| exclusive}` | `Placement.topology` |
| `runs-on.shares-devices-with` | list of text, `names: ^pools` | `colocate_with` |
| `runs-on.spread-over` | text, a cluster level | `failure_domain.spread_over` |
| `outside` | yes-no | `external` — a pool this deployment does not run |

### 4.4 `kept` (Store)

| Field | Type | Research field |
|---|---|---|
| `kind` | text — checked against the engines that read it | `kind` (`kv`, `weights`, `adapter`, `embedding`, …) |
| `tiers` | list of `{medium, scope, holds, reads-at, writes-at}`; `medium` one-of `device`, `host`, `cxl`, `nvme`, `object`, `remote-pool`; `holds` an amount of memory read by `spec/hardware-fit.yaml`'s `memories:` | `tiers` |
| `forgets` | `{by: lru \| ttl \| lease \| refcount \| value, after: duration}` | `retention` |
| `found-by` | text | `hit_rule` (`session-prefix`, `prefix`, …) |
| `valid-while` | list of text, default `[weights, tokenizer]` | `validity_key` |
| `shared-as` | one-of `private`, `dedup`, `copy-on-write`, `base-plus-delta`, `sharded`, `shared-live` | `sharing` |
| `packed-as` | text | `transform` (a codec; one that loses anything makes a hit `approximate`) |

### 4.5 `hand-off` (Link)

| Field | Type | Research field |
|---|---|---|
| `from`, `to` | text, `names: [^pools, ^keeps]` | `src`, `dst` |
| `carries` | text — checked against both ends' engines | `payload` |
| `every` | text — checked against both ends' engines | `cadence` (`request`, `turn`, `step`, `layer`, …) |
| `over` | text — checked against both engines and the cluster | `transport` |
| `protocol` | text; `needed-when:` `carries` is engine state | `protocol` (rule 6) |
| `how` | one-of `push`, `pull`, `query`, `in-place` | `mode` |

### 4.6 `route` (Flow)

| Field | Type | Research field |
|---|---|---|
| `starts-at` | text, `names: ^work`, required | `entry` |
| `also-starts-at` | list of text, `names: ^work` | `entries` |
| `then` | list of `{from, to, when, likely, decided-at, carries, together, waits-for}` | `edges` (`when`, `prob`, `binding_time`, `payload`, `fork`, `join`) |
| `chooses-by` | list of `{scorer, weight, keeps}` | `select.scorers` |
| `admits` | `{memory-under, sheds-when, queued-at-most, sessions-at-most}`; `memory-under` a fraction in (0, 1], required where an engine keeps a growing cache (§4.12d) | `admission` (rule 9) |
| `turns-at-most` | integer | `max_turns` |
| `rounds` | list of `{work, at-most, counted-in}` | `loops` |

`together:` and `waits-for:` are the words PACT's workflows already use for a
fork and a join; the research's fork–join rules (14) are the ones
`crates/pact-loader/src/workflows.rs` already holds for a workflow's `together`,
one level down.

### 4.7 `replicas`, `change`, `revision`

| Field | Type | Research field |
|---|---|---|
| `replicas.pools.<p>` | `{at-least, at-most, follows, yields-first}` | `ScaleRole` (`min`, `max`, `signal`, `priority`) |
| `replicas.ratio` | list of `{of, to, at-least, at-most}` | `ratio_bounds` — *"ratios are bounds, not targets"* (R3-5) |
| `replicas.devices-at-most` | integer | `total` |
| `replicas.kept-warm` | map of integer | `warm` |
| `change.does` | text — checked against the engine's `changes:` or a controller | `Action.type` |
| `change.writes` | text, a field path in this deployment | `target` |
| `change.written-by` | text | `writer` — one per field (rule 5) |
| `change.needs-engine` | text | `requires` |
| `change.costs` | `{pauses-for, capacity-lost, state-lost, reversible}` | `cost` |
| `change.on` | one-of `signal`, `clock`, `fault` | `trigger` |
| `change.worth-it-over` | duration | the guard's horizon *H* |
| `change.steered-by` | `{signal, law, between, starts-at, band}` | `control` (v7 C3) |
| `revision.id` | text | `id` |
| `revision.rolls-out` | one-of `all-at-once`, `in-lockstep`, `pool-by-pool` | `strategy` |
| `revision.planned-for` | group:serving-load | `envelope` (R3-10) |
| `revision.forgets` | list of text, `names: ^keeps` | `invalidates` |
| `revision.splits-traffic` | map of number, keys are revision ids | `mix` |

### 4.8 `engine` and `cluster` — the records

The research's single most useful habit: **every capability of an engine
carries its source, and a checker verifies it.** PACT already has the group
for that, `provenance` (required `source:`), so a capability list is a map from
the name to its provenance, which also gives `names:` something to point at:

```yaml
# catalogue/engines/vllm.yaml
description: vLLM, as built and run at this site.
kind: released                  # released | service | research
build: vllm 0.21 at 60bd6dd2
work-kinds:
  prefill: { source: "vllm/config/kv_transfer.py — kv_producer" }
  decode:  { source: "vllm/config/kv_transfer.py — kv_consumer" }
  draft:   { source: "vllm/config/speculative.py — SpeculativeConfig" }
parallel-axes:
  tp: { source: "vllm/engine/arg_utils.py — tensor_parallel_size" }
  ep: { source: "vllm/engine/arg_utils.py — enable_expert_parallel" }
carries:
  kv: { source: "vllm/engine/arg_utils.py — kv_transfer_config" }
every:
  request: { source: "vllm/engine/arg_utils.py — kv_transfer_config" }
  turn:    { source: "the OpenAI-compatible completions endpoint" }
over:
  rdma: { source: "docs/features/nixl_connector_usage.md" }
  tcp:  { source: "docs/features/nixl_connector_usage.md — falls back to TCP" }
keeps: { kv: { source: "the engine's own paged KV cache" } }
changes:
  sleep: { source: "vllm sleep mode" }
  wake:  { source: "vllm sleep mode" }
returns: [output, finish, tokens, logprobs]
cannot-combine: []
```

```yaml
# catalogue/clusters/site-a.yaml
description: The air-gapped rack in building A.
region: eu-site-a
devices:
  H100-SXM: { per-node: 8, scale-up: 8, memory: 80 GB }
sharing: [exclusive]
levels: { node: kubernetes.io/hostname, rack: topology.example/rack }
over: [rdma, tcp, nvlink]
```

`kind: research` is the research's own distinction and it matters: a deployment
whose engine is a paper's system **can be checked and can never be bound**. Of
the research's 142 catalogue specs, its router executes 95 on stock engines and
refuses 47 with a named reason, about 24 of them because the hand-off needs an
engine-internal API no released engine exposes (`HANDOVER.md` §2). A row whose
deployment is in the second group is reported, never bound.

### 4.9 `serving-promise` and `serving-load`

`promises:` takes **the words an agent's `limits:` already uses**, so one
duration means one thing at both ends. §4.12d says what each word means for
work that is not text: `first-reply-within`, `per-word-under`,
`statistic` (`p50`, `p95`, `p99`), plus `cost-per-hour-under`,
`answers-at-least` (a benchmark name from `benchmarks:` and a threshold, in the
`map of threshold` dialect of `needs.scores:`), and `same-answer-twice`
(`required`, `preferred`, `none` — the research's `determinism`).

`expects:` is never authored by an agent author. It is written by `pact demand`
(§5.1) plus one figure only the host has, the volume:

| Field | What it is |
|---|---|
| `arrivals` | `{per-second}` for an open load, or `{at-once}` for a closed one — the protocol doc 26 §6(a) requires |
| `requests` | request shapes, each a `share`, `in:` and `out:` maps from a quantity to a distribution, and `reuse:` — §4.12c. A chat agent's shape has `text-tokens` in and out; an image deployment's has `images`, `image-size` and `steps` out |
| `turns` | `{per-session, gap}` — how many requests one agent run makes, and the time between them |
| `reuse` | `{shared-prefix-tokens}` — what every request of one agent begins with |

### 4.10 `decision` — how each value was chosen

From v7, unchanged in meaning: a field path maps to one of

| `how:` | Means | Needs |
|---|---|---|
| `pinned` | fixed by something outside — a sweep, a default, a contract; nothing may change it | `source:` |
| `derived` | computed from inputs when planned | `law:`, `inputs:` |
| `tuned` | set while serving by one change, within bounds | `by:` naming a change that writes exactly this field |
| `free` | any value within ε of the best plan | `within:` (0 < ε ≤ 0.25), `for:` a promise |

A field with no entry is a literal the platform team set. The point of the
group is §6.7: a deployment that freezes a number chosen for other hardware
cannot be moved without someone choosing it again, and this says which numbers
those are.

### 4.11 What a simulator and a serving runtime use, and the research did not

The research describes the **shape** of a deployment. A simulator
(`simulator`: `llm-memory-calculator`, `BudSimulator`) **sizes** one, and a
serving runtime **boots, exposes and scales** one. Both carry fields the shape has no home for. Each
addition below joins a group of §4; none is a new group, so §4's closed list
holds. Paths are into the simulator's repository.

**(a) Precision** — a pool gains `precision:`.

| Field | Type | Used today as |
|---|---|---|
| `precision.weights` | text — a format the engine's `precisions:` lists (`bf16`, `fp8`, `awq-int4`, …) | simulator `weight_precision`, `bits` |
| `precision.kv` | text, the same check | simulator `kv_bits` |
| `precision.activations` | text, the same check | simulator `runtime_precision` |

Rule 15 gets a typed input instead of reading engine flags: a precision
narrower than the checkpoint the model row publishes makes every work the pool
runs `answers: approximate`, and writing `exact` beside it is
`serving/a-narrower-precision-unmarked`. The engine record gains `precisions:`,
a map with provenance per format.

**(b) Memory** — a pool gains `memory.device-fraction`, a number in (0, 1]:
the share of each device the engine reserves (simulator
`gpu_memory_utilization`). It is not
`route.admits.memory-under`, which is an admission line *inside* that share.

The budget itself is **never authored.** Weights, KV cache, activations,
recurrent state, adapter scratch, sampler logits and framework overhead
(simulator `MemoryReport` — a language model's list; §4.12e gives every family's) are computed, and
`loader/a-unit-that-cannot-hold-its-model` (§8.1) refuses a unit whose sum
exceeds `devices × device memory × device-fraction`, printing every term. The
terms, their order and their rounding go into `spec/hardware-fit.yaml` as a new
`budget:` section, so both ports sum the same things. What a given engine adds
— its activation model, whether it can hold mixed KV layouts (simulator
`InferenceEngine.activation_bytes`, `heterogeneous_kv_layout`) — is a sourced
fact on the engine record, `memory-traits:`, because one model costs different
memory on two engines.

**(c) The machine's speed, price and power** — the cluster record's
`devices.<class>` grows from three figures to these, each a `figure` with
`provenance`, as on a model row:

| Field | Used today as |
|---|---|
| `kind` — one-of `gpu`, `cpu`, `accelerator`, `asic` | simulator `HardwareCreate.type` |
| `compute` — a map from precision to a figure | simulator `Flops` |
| `memory-bandwidth` | simulator `Memory_BW` |
| `power` | simulator `tdp_watts` |
| `cores`, `sockets`, `numa-nodes`, `instructions` (CPU classes) | simulator `cpu_system` |
| `price` — a map from quota (`on-demand`, `spot`, `reserved`) to money per hour, and `bought-for` | simulator `cost.*`, `purchase_price_usd` |

The cluster also gains `link-classes:` — name to `{bandwidth, latency,
between}`, the research's `ClusterRecord.link_classes`, the simulator's
ICI/DCN figures — and `storage:` — name to
`{reads-at, holds, reachable-from: node | cluster}`. A hand-off gains `link-class:`,
naming one, so a prefill/decode hand-off's speed (simulator
`kv_transfer_bw_gbps`) is a fact and not a transport's name.

**What a probe finds is not typed.** The facts of a node, from its
virtualization to its driver version, each with the time it was probed, and the
simulator's calibration factors (`inference_calibration.{eta_mem,
eta_compute, t_launch_ms}`) are host records written by a probe, `S-GEN`:
`clusters/<name>/probed.yaml` and `measurements/`, as doc 26 §5 rules for
`measurements/`. Nobody writes a driver version by hand.

**(d) The shape of the load** — `expects:` gains

| Field | Used today as |
|---|---|
| `arrivals.pattern` — one-of `poisson`, `gamma`, `bursty`, `constant`, `diurnal`, `weibull` | simulator `WorkloadConfig.arrival_pattern` |
| `arrivals.shape` — `{gamma, burst-every, burst-height, period, peak-to-valley, weibull}`, each `needed-when:` its pattern | simulator `gamma_shape`, `burst_period_s`, … |
| a distribution — `typical`, `p95`, `at-least`, `at-most`, `spread` (`lognormal`, `exponential`, `normal`, `fixed`) — for every quantity of a request shape (§4.12c) | simulator `*_length_distribution` |
| `images`, `image-size` among a shape's `in:` quantities | simulator `num_images`, `image_resolution` |

`pact demand` fills the shapes from traces. The pattern is the host's, like
the volume.

**(e) The engine record's running half** — these go on the engine record:

| Field | What it is for |
|---|---|
| `image`, `launch`, `ports`, `env` | what starts the engine |
| `probes` — `{starting, ready, alive}`, each `{path, every, gives-up-after}` | when it is up, ready and still alive |
| `metrics` — a map from signal to the engine's metric name | what `replicas.follows` names |
| `settings` — a map from an **engine-neutral name** to `{flag, source}` | one deployment, written once for any engine |
| `parsers` — `{tool-calls, reasoning}`, each a map of parser names with sources | how its output is read as calls and reasoning |
| `boot-failures` — a map from a log pattern to what it means | why it did not start |
| `record-basis` — one-of `exact`, `inherited`, `baseline` | how far the record can be trusted |

Health checks are facts about an engine build, so they come from the record
and never from a deployment. A `baseline` record — written for a build nobody
has characterised — decides no check: what it would have decided is reported,
not enforced.

The `settings` row changes §4.3: a pool's settings are written in the neutral
names and the record maps them to flags. That is PACT's portability rule one
layer down, and what lets one deployment move between vLLM and SGLang without
being rewritten.

A pool gains `speaks: {tool-calls, reasoning, template}`, naming the parsers.
It is the engine's half of `needs.tool-calling` (§5.1). Parsers cannot be
dropped when a deployment is rendered again, because they are fields of it.

**(f) If it will not start** — a deployment gains `if-it-will-not-start:`, an
ordered list of `{when, then, because}`. `when` names a check the cluster
record lists; `then` is a partial
deployment, merged and checked as a whole deployment before anything runs;
the last rung must use engine defaults alone (`stock: yes`). This
is PACT's `variants:` one layer down — ordered, tried in turn, and **a rung may
change how, never what**: `promises:`, `keeps.<k>.kept-apart-by` and the
pools' `models` may not change in a rung, and `precision` may change only
under §7.1's gate (`serving/a-fallback-that-changes-the-promise`).

**(g) Adapters** — a pool gains `adapters:`.

| Field | Used today as |
|---|---|
| `slots` — how many at once | — |
| `rank-at-most` | — |
| `applied` — one-of `on-the-fly`, `merged` | simulator `LoraConfig.strategy` (`dynamic`, `merge`) |
| `loaded` — a map from a name to `{model}`, `names: models` | — |

An adapter is a model row of its own — the registry already records
`base_model_relation: adapter` — served by the base model's deployment. An
agent binds an adapter by name exactly as it binds a model, and the gateway's
adapter alias is that row's `served-by`. Loading and unloading one is a
`change` on `adapters.loaded`.

**(h) Speculation** — a `draft` work gains `drafts-per-round` (simulator
`num_parallel_tokens`). The acceptance rate
is the simulator's input and is a measurement here, published with the rest
(§5.2).

**(i) How replicas move** — each `replicas.pools.<p>` gains

| Field | What it is for |
|---|---|
| `settles-for` — `{up, down}` durations | not chasing noise |
| `grows-by-at-most`, `shrinks-by-at-most` — `{count or share, every}` | the pace of a change |
| `sleeps-after` — a duration; needs `at-least: 0` | scaling to zero |
| `wakes-with` — whole number | the first step up from zero |
| `on-schedule` — list of `{at, at-least, for}`; `at` is PACT's `moment` group | load known in advance |
| `spends-at-most` with `resets-every` and `when-it-runs-out` | a money ceiling |

`spends-at-most` is a ceiling in AD-101's family: it carries the author's own
action, and one with no `when-it-runs-out` is refused. Spot capacity is
`runs-on.devices[].quota: spot | on-demand` (the research's `DeviceAlt.quota`).
Whether HPA, KPA or another scaler carries it
out is a renderer's choice; what the deployment declares is the signal, the
law and the bounds.

**Several clusters are not a field.** A model row's `served-by` is already a
list. Two deployments on two clusters are two entries, and moving callers from
one to the other is (j).

**(j) How callers reach it** — `served-by` gains `called-as` (the name a
caller sends) and `serves`, a list of one-of `chat`,
`completions`, `responses`, `embeddings`, `rerank`, `classify`, `moderation`,
`decisions`, `images`, `transcriptions`, `speech`, `realtime`. A deployment gains
`callers:`:

| Field | What it is for |
|---|---|
| `rate` — `{per-second, per-minute, per-hour, burst, at-once-at-most, counted-by: token-bucket \| fixed-window \| sliding-window}` | how much one caller may ask |
| `retries` — `{at-most, waits-at-most}` | a call that failed |
| `falls-back-to` — list of text, `names: models`, at most five | a model that is down |
| `screened-by` — a guardrail profile the host publishes, bound by the host and not by `names:`, like `port.through` | what is checked on the way in and out |

**A fallback to another model is a second binding.** A workspace bound to
model A, whose deployment falls back to model B, gets B's answers whenever A is
down. So the resolver counts B as bound too, and B must pass the workspace's
evals. Where it has not, that workspace's calls are not sent to B
(`serving/a-fallback-the-evals-never-saw`).

Per-call limits a gateway might keep — tool calls, nesting — are an agent's `limits:`
(`tool-calls-at-most`, `nests-at-most`). Writing them again on the deployment
would be R61, so they are not fields here.

**(k) Tenants and answer caches** — a kept store gains `kept-apart-by`, one-of
`tenant`, `project`, `caller`, `nothing`, default `tenant`. A cache shared
across tenants is a timing side channel, so `nothing` needs a `because:`. It also bounds §5.2:
`prefix-reuse: guaranteed` holds inside one partition, never across two.

A response cache is a kept store of `kind: answers`, with `mode` (`off`,
`shadow`, `reads`, `writes`, `reads-and-writes`) and `skips-when`
(`{temperature-above, tools: yes}`). `found-by:
same-request` is exact. `found-by: similar-meaning` makes answers
`approximate` (rule 15), and §7.1's gate applies.

**(l) Promises** — `promises:` gains

| Field | Used today as |
|---|---|
| `finishes-within` — the word an agent's `limits:` already uses | simulator `e2e_target_ns` |
| `tokens-per-second-at-least` — `{per-stream, overall}` | the simulator's throughput target |
| `power-at-most` | simulator `max_power_w` |
| `prefer` — one-of `cheapest`, `fastest`, `balanced`, the word `needs.prefer` uses | simulator `optimization_mode` |
| `measured-at` — `typical` or `worst-case`, as on `limits:` | — |

**A mean is not a promise.** Doc 26 §6 says a mean cannot back a promise its reader takes as *always*. So `statistic:
mean` loads only with `measured-at: typical`, a target checked
against a mean imports as exactly that, and the report says it is not a p95 promise.

**(m) What the planner predicted** — `revision` gains `predicted:` — bands
`{low, high}` for `first-reply-within`, `per-word-under`,
`tokens-per-second` and `starts-within`, with `by:` (the predictor's version)
and `grounded:`. It is `S-GEN`, it is
**never copied onto the row** (§5.2), and it is kept so the measurement can be
read against it and the predictor scored. `revision` also gains
`inputs-digest` and `needs-renderer`: a renderer without a primitive refuses the revision rather than
half-rendering it (§6.6).

A `decision` gains `instead-of:`, a list of `{value, because}`. The planner says what it considered and why it lost.

**(n) Mixed hardware.** `runs-on.alternatives: mix` (the research's
`Placement.alternatives`, rule 27) lets one pool run on several device classes
at once, and one rule comes with it: **a mix promises what
its slowest group can keep** — concurrency `replicas × min(cᵢ)` — and its route
chooses by load, not by prefix (`serving/a-mix-promises-its-slowest`). This
brings research rule 27 forward into phase 1.

**(o) Smaller ones.** `unit.nesting`, an ordered list of axes, because the
order of tp, ep and pp changes performance (simulator `parallelism_heirarchy`);
`forgets.by` gains `lfu` (simulator `EvictionPolicy`).

**Not taken, and why.** The price charged to a caller and its publication
history are the platform's, but see §5.2: the price is what an agent's spend cap
meters. Licences, security scans and model geometry are facts of the model
row. Credentials never appear in a spec. Tenant and project ownership, pod
policy allowlists, sidecars, schedulers and runtime classes belong to the host
and the renderer. A use case's identity is the agent itself. The simulation
kind, collective strategy, random seed and request count belong to a
simulation run. The load of a decision model is **taken**, as a
request shape (§4.12c), along with every other load that is not a chat.

### 4.12 One spec for every kind of engine

Nothing in §4 is about language models, and it must stay that way. One platform
may serve seven families on as many engines: language models on vLLM and
SGLang; decision models; embeddings; rerankers; images on
stable-diffusion.cpp's `sd-server` (the simulator's `diffusion_runtime`); and
speech, both ways, behind realtime sessions. The first
draft of this document only reached the first family. It said "prompt tokens"
where it meant *what a request brings*, and "per word" where it meant *how fast
output comes*.

**The rule: nothing in the format names a family.** A family is a set of facts
in an engine record and a model row. A new family — video, 3D, a protein
folder — arrives as a new engine record and new work kinds, with no schema
change. This is E-3 and the research's open vocabulary (§6.2), applied to the
one axis the first draft left closed.

**(a) Work is counted in one of five units.** `work.counted-in` is one-of
`tokens`, `items`, `steps`, `seconds`, `characters`. An embedding text, a
rerank pair, a decision question and an image are all `items`. A denoising
step is a `step`. Audio is `seconds`. Text-to-speech input is `characters`. The
unit is closed because every check that compares two quantities needs to know
they are the same kind of thing. The *work kind* stays open, and the engine
record lists its own:

| Family | Engine (today) | Work kinds a record might list | Counted in |
|---|---|---|---|
| language | vLLM, SGLang | `prefill`, `decode`, `draft`, `verify` | tokens |
| decision | a decision engine; vLLM | `read-state`, `answer-questions` | tokens, items |
| embedding | an embedding engine | `embed` | items |
| reranking | a reranking engine; vLLM | `rerank` | items |
| image | `sd-server` | `encode-prompt`, `denoise`, `decode-image`, `edit` | tokens, steps, items |
| transcription | a speech-to-text engine | `listen`, `transcribe` | seconds |
| speech | a text-to-speech engine | `synthesize` | characters, seconds |

The names in the third column are the records' and are only examples. The
checker knows none of them.

**(b) An engine record says what sizes each kind of work.** The record's
`work-kinds:` value becomes a group, not a bare provenance:

| Field | Type | Example |
|---|---|---|
| `source` | text, required | as before |
| `counted-in` | one-of the five units | `denoise`: `steps` |
| `sized-by` | list of quantities, from (c) | `denoise`: `[images, image-size, steps]` |
| `streams` | one-of `nothing`, `tokens`, `audio`, `partial-images` | `decode`: `tokens`; `synthesize`: `audio` |
| `per-call-at-most` | map of quantity to whole number | `answer-questions`: `{questions: 64, choices: 26}` (over the limit, a call is refused); `denoise`: `{images: 1}` |
| `at-once-per-process` | whole number | `sd-server`: `1` — one image at a time per process |

`serving/work-counted-in-another-unit` refuses a work whose `counted-in` is not
the one its engine's record gives that kind of work; where either is left out
there is nothing to compare *(added 2026-12-22, doc 102 §17.15)*.

`serving/a-load-that-does-not-say-what-sizes-it` refuses a deployment whose
`expects:` leaves out a quantity that some work it runs is `sized-by`. A
planner cannot size a denoiser without the image size and the step count. It
also refuses a deployment that `expects` more per call than `per-call-at-most`
allows, unless a `route` step splits the call. A gateway can split a decision call
that asks more questions than the engine takes.

**(c) One vocabulary of quantities, used for load, price and metering.** A
request is described by what it brings in and what it takes out, from a closed
list. The list is closed so that the load a planner sized, the price a caller
pays and the meter an agent's spend cap reads are counted in the same terms:

| Quantity | Means |
|---|---|
| `text-tokens` | tokens of text, in or out |
| `cached-text-tokens` | tokens of text read from a cache, in |
| `images`, `image-size` | how many, and `W×H` pixels |
| `steps`, `guidance` | denoising steps per image, and the guidance scale (`cfg`) |
| `audio-seconds`, `video-seconds` | duration of media, in or out |
| `characters` | characters of text to speak |
| `items`, `item-tokens` | embedding texts, rerank pairs, or anything else counted per item, and tokens per item |
| `questions`, `choices` | per decision call |
| `state-tokens` | the text a decision model reads once and asks every question of |
| `sessions`, `session-seconds` | open duplex sessions, and how long one lasts |

`expects.requests:` is a list of **request shapes**, each with `share` (of the
arrivals), `in:` and `out:` maps from a quantity to a distribution, and
`reuse:` (what repeats between requests). A distribution is the same small group
everywhere: `typical`, `p95`, `at-least`, `at-most` and `spread` (§4.11d). A
chat request, a decision call, an image and a minute of transcription are all
one shape each:

```yaml
expects:
  arrivals: { per-minute: 20, pattern: bursty, shape: { burst-every: 10m, burst-height: 3 } }
  requests:
    - share: 1
      in:  { text-tokens: { typical: 60, at-most: 300 } }
      out: { images: { typical: 1 }, image-size: { typical: 1024x1024 }, steps: { typical: 4, at-most: 8 } }
```

```yaml
expects:
  arrivals: { at-once: 40 }                       # decision calls in flight at peak
  requests:
    - share: 1
      in:
        state-tokens:  { typical: 1024 }
        questions:     { typical: 16, at-most: 64 }
        text-tokens:   { typical: 48 }            # what each question adds
      reuse: { state: repeated }
```

A decision model's load is the second shape. The simulator's `DiffusionPlan` inputs (`width`, `height`, `steps`, `cfg`,
`images_per_minute`) are the first. Neither needs a group of its own.

**(d) Promises are about output, not about words.** The promise words keep
their PACT spelling and widen their meaning, as `model-speed.first-words-within`
already does — *"the first words (or the first sound)"*:

| Promise | Means for every family |
|---|---|
| `first-reply-within` | the first unit of output the engine `streams`: a token, an audio frame, a partial image. Where the work streams `nothing` it is the whole answer, and the checker says so |
| `per-word-under` | the gap between streamed tokens. Refused on work that does not stream `tokens` (`serving/a-promise-this-work-cannot-be-measured-by`) |
| `finishes-within` | the whole request: a decision call, an image, a transcription |
| `keeps-pace` | for work that streams `audio` or consumes it live: media seconds handled per wall-clock second, at least `1.0` (research rule 25, isochronous sessions, comes forward for it) |
| `rate-at-least` | a map from a quantity to a rate — `{images: 20 per minute}`, `{text-tokens: 30 per second per stream}` |
| `sessions-at-once-at-least` | duplex sessions held at once, each keeping pace |

`route.admits` gains `queued-at-most` (the simulator's `max_queued_requests`
for `sd-server`) and `sessions-at-most` (connection slots).
Admission by memory stays required only where the engine holds a growing
cache. A deployment with no kept `kv` or `state` store has no memory line to
draw.

**(e) The memory budget is the engine's list, not a language model's.**
§4.11b's terms are what a decoder engine reserves. The engine record now names
its own terms in `memory-traits.terms`, each with a source:

| Family | Terms |
|---|---|
| language | weights, kv, activations, state, adapter scratch, sampler logits, overhead |
| decision, embedding, reranking | weights, activations, state cache, overhead — **no kv term** |
| image | weights per part (text encoder, denoiser, decoder), working context (`ctx`), decoder tiling, **host memory** (`host_memory_mib`), and the offload level chosen |

A CPU class's capacity is host memory, and a GPU class's capacity is device
memory plus host memory for the terms that live on the host. So the image
family's `peak_vram_mib` and `host_memory_mib` are two sums, and both are
checked. The *offload level* (the simulator's `memory.LEVELS`) is a ladder of
where each part lives. It is written as `if-it-will-not-start:` rungs (§4.11f)
whose `then:` moves a part to `host`, so it needs no new field.

**(f) A model can be made of parts.** A diffusion checkpoint is a text encoder,
a denoiser and an image decoder, and the planner places them separately (the
simulator's `components`, `ComponentFacts`; `TAESD` on CPU). The model row
gains `parts:`, a map from a part name to `{does, size, requires}`, the same
`figure`s as the row itself. A `work` gains `uses-part:`, naming one. This is
the research's `Unit.components`, with the parts declared once on the row
rather than on every deployment.

**(g) One price vocabulary, on the existing row.** PACT's `model-cost` prices
only per million tokens (`input-per-mtok`, `output-per-mtok`,
`cache-read-per-mtok`, `cache-write-per-mtok`). That cannot price a picture, a
question or a second of audio. A platform that serves every family has to price all of them.

`model-cost` gains `per:`, a map from a quantity in (c) to money per unit —
`{images: 0.02 USD, questions: 0.0001 USD, audio-seconds: 0.0002 USD}`. The four
token fields stay, unchanged in meaning (E-3). Writing the same quantity
in both places is R61 (`loader/two-prices-for-one-thing`). A price that is not
written is `unknown`, and an agent's `cost-per-request-under` against it goes on
`RunResult.unmetered`, as T7 already requires.

**(h) A kind for images.** The model `kind` choices gain `image-generation`.
Doc 96 rejected it: *"no use case in the asks; `modality-out: [image]` already
covers a language model that draws."* The first half no longer holds, because
diffusion models are served. The second half was right about a language model and
does not cover a diffusion model. That model is called at a different endpoint
(`/v1/images/generations`), takes steps and a size rather than a prompt
template, and computes a different function, which is the schema's own test
for a kind. The reversal is recorded in §10.

Voice needs no kind: `transcription` and `speech` exist, and a duplex model is
`language` with `sessions: [duplex]` (doc 96). A cascade — speech-to-text, an
agent turn, text-to-speech — is **three deployments and one agent**.
The agent's `voice:` block names the two speech models, and each is served by
its own deployment. Serving does not compose them; the agent does, and so its
evals cover the whole cascade.

**(i) The rules that change.** Research rules written for decoders keep their
meaning by reading the engine record instead of assuming a decoder:

- Rule 9 (admission) becomes "a deployment whose engines keep a growing cache
  draws a memory line".
- Rule 3 (hand-offs) holds for any `carries:`, including `image-latents`,
  `audio-frames` and `embedding`.
- Rule 15 (approximation) adds two causes. A distilled sampler or fewer
  steps than the model row's own is `answers: approximate`, and so is a
  quantised part. The simulator already treats `q8_0` at load and `TAESD` as
  changes to the output.
- Rule 25 (isochronous sessions) comes forward to phase 1 for any work that
  `streams: audio`.

---

## 5. The seam: demand goes down, figures come up

### 5.1 Down — `pact demand <workspace>`

A new verb. It reads the tree and, where they exist, the traces of its last
eval run, and prints what serving would have to provide. It writes nothing into
the tree; with `--into <deployment>` it writes that deployment's `expects:`.

*Built, 2026-12-22.* `pact-eval PATH --traces-to FILE` writes the trace of the
agent it scored, and `pact demand PATH --traces FILE` reads it. A run with a
step nobody could count is left out and named, never written as zeros. A
teammate's calls are not in the trace until that agent is scored itself with
`--agent`. With `--against <catalogue>` as well, each demand says what a traced
run costs on the row: `costs: {typical, most, currency}`, or `{unknown: <why>}`.
`typical` is the median run, and every prompt token is billed at the input
price, because a trace says what repeats and not what a provider's cache
billed. It is a report; nothing is refused for it.

| From the agent | Becomes | How |
|---|---|---|
| `first-reply-within`, `per-word-under`, or `feel:` | `promises.first-reply-within`, `.per-word-under` | as written; from `feel:` it is marked **implied**, and every verdict resting on it is provisional (doc 26 §6) |
| per-step prompt and answer tokens from the eval traces, and any images or audio a step sends | `expects.requests` — `text-tokens` in and out, and the media quantities (§4.12c) | the trace split doc 26 §6(b) asks for: `(prompt_tokens, completion_tokens)` per step |
| `steps-at-most`, and steps per run in the traces | `expects.turns.per-session` | the bound, and the measured distribution under it |
| time between steps in the traces (tool calls, people) | `expects.turns.gap` | **this is what sizes the conversation cache** (below) |
| `instructions`, skills, tool descriptions | `expects.reuse.shared-prefix-tokens` | the prefix every step of every run repeats |
| `needs.tool-calling`, `.context-at-least`, modalities | engine requirements | `parallel` tool calls needs the engine to parse them; `context-at-least` against the served window |
| `data-stays-in`, `allow-egress` | the cluster's `region`; whether an `outside` pool is allowed | unchanged meaning; one fact, one place (R61) |
| `team:` members on different models, `model-for-checking`, `knowledge:` | several deployments drawing on one cluster; an embedding work kind | one demand per model, named by agent |

**The one number that is not in the tree is volume.** How many people will
open the refund desk at nine on a Monday is not a fact about the agent, and
putting it in the tree would make two hosts' trees differ. It is the host's,
written under `expects.arrivals`. `pact demand` says so in its output rather
than guessing.

**Why the gap matters most.** An agent run is not one request; it is up to
`steps-at-most` requests with a growing prompt, separated by tool calls
(doc 26 §6: 100,800 prefill tokens over 12 steps without reuse, not 4,000).
Whether step *k+1* re-reads step *k*'s cache depends on one comparison: the
cache's `forgets.after` against the turn gap. That is the research's P1,
*held = rate × residence*, applied to a session (`Theory v4` §1), and it is
the research's agent-loop spec in one line (`catalog/32_agent_loop_tools.yaml`:
a session KV store with `lease, ttl: 120s`, chosen by `session_affinity`). In
PACT terms: a deployment serving an agent whose p95 tool gap is 40 s and whose
cache forgets after 30 s serves every step cold, and the agent's
`first-reply-within` is measured against the cold figure. `forgets.after`
therefore wants a `decided:` entry of `how: derived`, with `expects.turns.gap`
as its input.

### 5.2 Up — a deployment publishes its row

A runtime that serves a deployment writes, into the host's records and never
into a tree, the figures doc 26 needed and could not get:

| Row field | Published as | Provenance |
|---|---|---|
| `served-by.deployment`, `.endpoint` | the deployment's name and address | the runtime that applied it |
| `capabilities.context-window` | the window **as served** (the engine's maximum model length), not the model card's | the applied engine settings |
| `capabilities.tool-calling`, `ignores` | from the engine record and its settings | the engine record's own `source:` |
| `speed.first-words-within` | measured | `harness:` names the measurement, `sample-size:` how many |
| `measurements/<deployment>.yaml` | doc 26 §6(a)'s table: prefill seconds at four lengths, one-stream decode rate at a stated `driven-at-concurrency`, `statistic: p95`, `prefix-reuse` | the calibration that produced it |
| `cost.input-per-mtok`, `.output-per-mtok`, `.cache-read-per-mtok`, and `cost.per` for every other quantity (§4.12g) | **the price a caller is charged** — because that is what an agent's `cost-per-request-under` meters | the published pricing; `unknown` until published |
| `measurements/<deployment>.yaml`, cost half | what it costs to serve: device `price` × devices ÷ measured throughput at the planned load. A report, never a row price | `harness:` names the load |
| `measurements/<deployment>.yaml`, the rest | throughput, queueing time, error rate and cache hit rate; acceptance rate on a `draft` work | the metrics store that produced them |
| `served-by.called-as`, `.serves` | the name a caller sends and the API surfaces served (§4.11j) | the applied deployment |

A measurement names the revision it was taken at (`revision:`, the `digest`
`pact compile` prints). Taken at another revision, or naming none, it is no
figure of this one: nothing is published from it and nothing binds on it.

`prefix-reuse` stops being a guess. Doc 26 had three values and no way to
choose one. A deployment can: a kept `kv` with `found-by: session-prefix`,
chosen by a `session-affinity` scorer and with `forgets.after` at least
`expects.turns.gap`, is `guaranteed` within its admission line;
the same cache without the affinity scorer is `opportunistic`; no kept `kv` is
`none`. The research's `hit_model.depends_on_routing` is the reason the
scorer has to be part of the test. And it is guaranteed only inside one
`kept-apart-by` partition (§4.11k): two agents in two tenants never share a
prefix, however alike their instructions.

With these rows published, doc 26 §6's arithmetic runs on real figures:
`predicted-run = Σ_k [prefill(prompt_k) + completion_k / decode(prompt_k)]`,
refused on the pessimistic bound, with `per-word-under` checked first.

---

## 6. What the research learned, and what each finding forces here

1. **Ten primitives were enough.** 708 sources, 374 techniques, 142 catalogue
   specs; the last sweep of 22 sources needed 7 fields and no primitive
   (`HANDOVER.md`). *Forces:* the ten groups of §4 are closed, and new serving
   ideas arrive as fields with defaults — E-3 as it already stands.
2. **Open names, checked against records with sources.** *Forces:* engine and
   cluster vocabularies are text in `schema.yaml` and maps with provenance in
   the records (§4.8). A name no record lists is refused where it is written.
3. **Hand-offs are determined, not chosen.** The Lean kernel proves links
   depend only on work and assignment (`links_determined`), and that a change
   to resources, retention or routing cannot change them
   (`step_preserves_links`). What is chosen is only *how* — transport,
   protocol, push or pull. *Forces:* `pact check` derives the hand-offs a
   route needs and refuses a missing one (rule 3); a written hand-off nothing
   needs is a warning; a `change` whose target is a pool's `runs:` is the only
   change that can make a new hand-off necessary, and is checked as one.
4. **One writer per field.** The research found AIBrix letting two autoscalers
   write the same replica count (`AIBrix extension design.md` §1). *Forces:*
   rule 5 as `serving/two-writers-for-one-field`; `replicas` counts have
   exactly one writer, the scaler, named once.
5. **Every cycle is bounded.** *Forces:* rule 8 is AD-101 one layer down, and
   uses the same checkers (`reachability.rs` already refuses a loop no path
   leaves, and `termination.rs` an unbounded one nobody owns).
6. **Fields that change nothing are the common defect.** The carry audit found
   57 field paths set in some spec without changing the deployment.
   *Forces:* every serving field has a reader — a renderer, a router or a
   controller — or a runtime reports it on an `unrendered` list, the same door
   as `RunResult.unmetered`. `test_every_field_has_a_reader` is extended to the
   new groups.
7. **Most numbers are choices, and a third cannot be derived.** 70.61%
   derived; 82.9% the ceiling with every missing measurement; 51 thresholds
   hand-set and 0 of 94 bounded by theory (rounds 8, 18, 20). *Forces:*
   `decided:` (§4.10), and the planner is a recommender (§3). A threshold is
   `pinned` with its source or `tuned` by one change with bounds; it is never
   presented as derived.
8. **No new architecture wins robustly, and splits need freedom.** The
   overlap–freedom law: a split pays only when the freedom it buys (device
   class, layout, batch per phase) exceeds the overlap it loses, plus the
   hand-offs it creates (`Theory v4` §3). Measured: on one GPU, prefill/decode
   disaggregation is slower than one engine. *Forces:* `pact plan`, when it
   exists, recommends the aggregated deployment unless the split's freedom is
   named in the report; no shape is "best practice" in the format.
9. **Approximation must be visible.** Rule 15. *Forces:* §7's eval gate, the
   one rule that only an end-to-end format can have.
10. **Consistency holds only inside an envelope.** *Forces:*
    `revision.planned-for` records the load a revision was planned and
    measured at; a run outside it is reported, as production concurrency above
    the probe's is in doc 26 §6(a) — not refused, and not promised.
11. **Changes have costs and a guard.** Role switching in place measured at
    0.7–6.2 s where the engine supports it, against 666–831 s for a relaunch; the executor acts only when
    `(J(D) − J(D′))·H − lost capacity > kσ`. *Forces:* `change.costs` and
    `change.worth-it-over` are required together (`needs-also:`); a change
    with no cost record is refused at check time.
12. **Running on real engines exposed undeclared semantics.** Three catalogue
    specs needed run-time rules the schema had no field for (v8,
    `_report/round12/V8_PREDICATE.md`). *Forces:* nothing in phase 1 — see
    §10, price 4 — but it is why `kind: research` engines are never bound.

---

## 7. What only an end-to-end format can do

### 7.1 Agents' evals gate approximate serving

Quantising weights, compressing the KV cache, a lossy cache hit, speculative
decoding with relaxed acceptance: each makes a work kind `answers: approximate`
(rule 15). Today nobody can say whether an FP8 swap broke the refund desk.

**A revision that makes any work `approximate` that was not before, or that
changes a pool's `models:`, is not applied until the eval suite of every
workspace bound to that model has passed against it.** "Bound" is known: the
resolver records each workspace's binding, and the catalogue row names the
deployment. The workspace's `must-pass:` and `these-must-pass:` (doc 26 §7c)
decide, unchanged. A workspace that fails is named in the refusal with the
cases that failed — *fail, then recommend*, one layer down: the recommendation
is the previous revision, or `splits-traffic:` with the new revision held at
the share the passing workspaces may take.

A revision that changes only counts, placement or transports changes no answer
(the Lean `step_preserves_links` result, and `answers: exact` throughout) and
needs no eval run.

A cache of whole answers (`keeps.<k>.kind: answers`, §4.11k) found by
`similar-meaning` and answered from (`mode` `reads` or `reads-and-writes`)
makes the works it answers `approximate`, so adding one is gated like a
quantised pool; in `off`, `shadow` or `writes` it answers nothing and changes
no class.

*Amended 2026-12-21, as built (doc 102 §17.12).* Reports are scoped: a held
workspace's owner sees its own failed cases; everyone else sees that it is
held. A workspace with no suite, or fewer cases than its site asks, cannot
vouch: it holds the revision, or a `splits-traffic: {by: workspace}` keeps its
callers on the previous one — "your agent is served by a model that may
change answers; add `must-pass:` to take part". The refusal above therefore
names a failed workspace to everyone and its cases only to its owner.

### 7.2 One release story

`revision.splits-traffic:` (the research's `mix`) is the mechanism by which a
workflow `release` shadows and shares runs — the schema's `release.asks` help
already says shadowing and shares are *"the release service's state for each
version, set by the rollout control, never lines in the document."* So a
serving revision is rolled out by the same release service, and a person is
asked through the same Wait. The catalogue cannot name a workspace's
questions; the host's release service holds the approval, and the format says
only that one is required when §7.1 applies.

### 7.3 One trace, top to bottom

PACT emits its own spans over one identity spine (AD-100). The research's
router stamps each stage with its revision and pool. One request id from the
agent's step to the pool's engine means a slow `first-reply-within` names the
pool, the hand-off and the cache miss that made it slow — and `pact explain`,
when it exists, can print that chain with `file:line` at both ends.

### 7.4 Pushing work down, later

PACT's thesis calls itself a cost-based query planner. The serving layer is
where pushdown happens: `pact:loop/answer-more-than-once` is a fork and a vote
the router can run with a shared prefix and early cancellation; `model-for-
checking:` is a cascade. Both stay **agent-level semantics**, lowered only when
the engine record supports it and only when the evals pass on the lowered
form. This is phase 5 (§11) and needs §10's price 4 paid first.

> **Status, 2026-12-22: built as a plan.** The fork and the vote are built
> (`served-vote@1`, and `confidence-vote@1` for early cancellation from a
> threshold), and an agent opts in through its binding's `served-as:`,
> which the agent's owner merges; the loop's text stays the source of
> meaning. The lowering keeps the agent's ceilings and the model's origin
> label (doc 102 §7.4's V14 and V15); only a stage that forks and calls no
> tool is served; the gate keys the same suite on both forms and a bound set
> that holds the served form, so the served form is chosen only once a
> passing verdict of it is filed (lowered only when the evals pass on the
> lowered form, as above); the rewrite `served-vote` proposes the binding
> patch, which checks once its owner merges it. Price 4 is not yet paid:
> step speculation's fixture does not check and serve (§10's status, doc
> 102 §17.14). `model-for-checking:` as a served cascade is not built.

---

## 8. The checks

Static checks live in the loader and run in `pact check`. Anything that needs a
load or a calibration is a report.

### 8.1 Phase 1 — the research's rules 1–15 and 37

| Research rule | PACT rule | Lives in |
|---|---|---|
| 1 closure | `serving/a-name-for-nothing`; `serving/work-nothing-reaches` | `names:` attributes (data), and an artefact's `found-at:` against the clusters' storage; reachability in `reachability.rs`, extended |
| 2 capability | `serving/an-engine-that-cannot` | `serving.rs` (a cross-record lookup `names:` cannot express) |
| 3 hand-off | `serving/a-hand-off-nobody-carries` | `serving.rs` |
| 4 stores | `serving/a-cache-carrying-the-wrong-thing` | `serving.rs` |
| 5 single writer | `serving/two-writers-for-one-field` | `serving.rs` |
| 6 pairing | `serving/engine-state-with-no-protocol` | `needed-when:` (data) |
| 7 bounds | `serving/replicas-that-cannot-all-hold` | `serving.rs` + `spec/serving-fit.yaml` |
| 8 cycles | `serving/a-route-that-can-go-round-forever` | `reachability.rs` and `termination.rs`, extended |
| 9 admission | `serving/admission-with-no-memory-line`, where an engine keeps a growing cache (§4.12d) | `serving.rs` + `spec/serving-fit.yaml` |
| 10 unit | `serving/a-layout-that-does-not-fill-its-unit` | `serving.rs` + `spec/serving-fit.yaml` |
| 11 assignment | `serving/work-nobody-runs`; `serving/a-pool-runs-what-it-cannot` | `names: ^work` (data); subset in `serving.rs` |
| 12 fields | the shipped `schema/*` rules | types, `one-of`, `at-least` (data) |
| 13 co-residence | `serving/shares-over-one-device` | `spec/serving-fit.yaml` |
| 14 fork–join | the shipped `together` / `waits-for` rules, reused | `workflows.rs`, `reachability.rs` |
| 15 quality | `serving/approximate-answers-unmarked` | `serving.rs` |
| 37 decisions | `serving/a-decision-for-nothing` | `serving.rs` |
| R3-9.3 memory fit | `loader/a-unit-that-cannot-hold-its-model` | `hardware.rs` + `spec/hardware-fit.yaml`, one new `fits:` row kind |

Plus two that are PACT's own:

- `schema/a-machine-in-the-tree` — a host-only field in a workspace.
- `loader/two-regions-for-one-deployment` — a `served-by` entry that names a
  `deployment:` and also writes `region:`. The region is the cluster's; two
  places for one fact is R61.

And six from §4.11:

- `serving/a-narrower-precision-unmarked`
- `loader/a-unit-that-cannot-hold-its-model`, summing every term
- `serving/a-fallback-that-changes-the-promise`
- `serving/a-fallback-the-evals-never-saw`
- `serving/a-mix-promises-its-slowest` (research rule 27)
- `serving/a-cache-shared-across-tenants` (warning without `because:`)

And four from §4.12, which make every rule above hold for every family:

- `serving/a-load-that-does-not-say-what-sizes-it`
- `serving/a-promise-this-work-cannot-be-measured-by`
- `loader/two-prices-for-one-thing`
- `serving/more-per-call-than-the-engine-takes`

**`spec/serving-fit.yaml`** is a conformance table in the shape of
`spec/hardware-fit.yaml`: readings (`parallel: {tp: 4, pp: 2}` multiplies to
8), and decisions (`fits: no`, `says:` word for word) for layouts, shares,
admission fractions and integer bound systems. Both ports read it; neither
port may decide a row differently. Rule 7's solver is the research's least
fixed point of a monotone constraint system, and the table holds the cases
that pin it.

A diagnostic reads the way every PACT diagnostic reads:

```
error: 'write-answer' runs on 'writers' and 'read-prompt' runs on 'readers', and
  nothing carries 'kv' from one to the other.
  --> catalogue/deployments/qwen-14b-pd/deployment.yaml:33:7
   |
33 |     - { from: read-prompt, to: write-answer, carries: kv }
   |       ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
  fix: Add a hand-off: `- { from: readers, to: writers, carries: kv, every: request, over: rdma, protocol: … }`
  rule: serving/a-hand-off-nobody-carries
```

```
error: 'parallel' multiplies to 4, and this unit has 2 devices.
  --> catalogue/deployments/qwen-14b-pd/deployment.yaml:13:13
  fix: Make 'devices-per-pod' × 'pods' equal tp × pp × … — here, write `tp: 2`.
  rule: serving/a-layout-that-does-not-fill-its-unit
```

### 8.2 Deferred, each with the fixture that admits it

Rules 16–26, 28–36 and 38–44 cover cross-model KV translation, stale reads, delayed
batching, optical circuit set-up, store media endurance, thermal limits,
isochronous sessions, carbon and site factors, rewinds, taps, orbital link
schedules and the v8 run-time rule. **None enters without a catalogue fixture
that needs it**, by the H6 discipline doc 26 §3 applies to atoms. Two will
come first, and the fixture is known for each: isochronous sessions (rule 25)
for a `feel: voice` agent with `sessions: duplex`, and site factors (rule 23)
for `data-stays-in:` across more than one cluster.

---

## 9. A worked example

The refund desk, served on site A by the platform team. Every figure below is
**illustrative**; none was measured.

```yaml
# catalogue/catalog.yaml — the host's records
version: 1
models:
  qwen2.5-14b-instruct:
    family: qwen2.5
    served-by:
      - runtime: vllm
        endpoint: http://qwen-14b.serving.site-a.internal
        deployment: qwen-14b-pd          # host-only; refused in an agent's tree
```

```yaml
# catalogue/deployments/qwen-14b-pd/deployment.yaml
description: Qwen 2.5 14B, prompts and answers on separate pools, with a conversation cache.
cluster: site-a

work:
  read-prompt:  { kind: prefill }
  write-answer: { kind: decode, counted-in: tokens, hands-on-every: step, answers: exact }

pools:
  readers:
    engine: vllm
    can-run: [read-prompt]
    runs: [read-prompt]
    models: [qwen2.5-14b-instruct]
    unit: { devices-per-pod: 2, parallel: { tp: 2 } }
    runs-on: { devices: [{ class: H100-SXM }] }
  writers:
    engine: vllm
    can-run: [write-answer]
    runs: [write-answer]
    models: [qwen2.5-14b-instruct]
    unit: { devices-per-pod: 1, parallel: { tp: 1 } }
    runs-on: { devices: [{ class: H100-SXM }] }

keeps:
  conversations:
    kind: kv
    tiers:
      - { medium: device, scope: unit }
      - { medium: host, scope: node, holds: 512 GiB }
    forgets: { by: lease, after: 60s }
    found-by: session-prefix

hand-offs:
  - { from: readers, to: writers, carries: kv, every: request, over: rdma, protocol: nixl-v1 }
  - { from: conversations, to: readers, carries: kv, every: turn }

route:
  starts-at: read-prompt
  then:
    - { from: read-prompt, to: write-answer, carries: kv }
  chooses-by:
    - { scorer: session-affinity, keeps: conversations, weight: 4 }
    - { scorer: load, weight: 1 }
  admits: { memory-under: 0.9 }

replicas:
  pools:
    readers: { at-least: 1, at-most: 8,  follows: uncached-prompt-tokens }
    writers: { at-least: 1, at-most: 16, follows: running-requests }
  ratio:
    - { of: readers, to: writers, at-least: 0.25, at-most: 2 }
  devices-at-most: 32

promises:
  first-reply-within: 1s
  per-word-under: 50ms
  statistic: p95

decided:
  keeps.conversations.forgets.after:
    how: derived
    law: a session's cache outlives the gap between its turns
    inputs: [expects.turns.gap]
  pools.readers.unit.parallel.tp:
    how: free
    within: 0.05
    for: first-reply-within
```

The agent's tree does not change by one line. What the platform team runs:

```bash
pact check catalogue/
pact demand examples/refund-desk --into catalogue/deployments/qwen-14b-pd
```

```
demand: refund-desk → qwen2.5-14b-instruct
  first-reply-within 1.0s   implied by feel: interactive — write it to make it yours
  turns per run             at most 12 (steps-at-most); traces: p50 5, p95 9 over 18 cases
  prompt at turn k (p95)    3,900 + 610·k tokens
  gap between turns (p95)   41s — inside conversations.forgets.after (60s): the cache is kept
  shared prefix             3,100 tokens (instructions, skills, tool descriptions)
  engine must               parse parallel tool calls; serve a 32k window
  volume                    not in the tree — write expects.arrivals on the deployment
```

And once the deployment is serving, the runtime writes
`measurements/qwen-14b-pd.yaml` and the row's figures; `pact check
examples/refund-desk` on site A then decides the latency promise against them,
by doc 26 §6's trace sum.

**The `.pact` form** needs nothing: a catalogue tree is printed and read by
`pact write` and `pact build` as any tree is (`deployment qwen-14b-pd` as a
block), and a `deployment` block in a workspace's `.pact` file is refused by
the same `schema/a-machine-in-the-tree`.

**The same format, for a picture.** An image deployment on `sd-server` puts the
denoiser on a GPU slice and decodes on the CPU. Again, every figure is
illustrative.

```yaml
# catalogue/catalog.yaml — the row
models:
  flux.1-schnell:
    kind: image-generation
    parts:
      text-encoder: { does: encode-prompt, size: { value: 4.7B } }
      denoiser:     { does: denoise,       size: { value: 12B } }
      decoder:      { does: decode-image,  size: { value: unknown } }
    served-by:
      - { runtime: sd-server, deployment: flux-schnell-a, called-as: flux-schnell, serves: [images] }
    cost:
      per: { images: 0.003 USD }
```

```yaml
# catalogue/deployments/flux-schnell-a/deployment.yaml
description: FLUX.1-schnell, one image at a time per process, two processes to a GPU.
cluster: site-a
work:
  encode-prompt: { kind: encode-prompt, counted-in: tokens, uses-part: text-encoder }
  denoise:       { kind: denoise, counted-in: steps, uses-part: denoiser, answers: approximate }
  decode-image:  { kind: decode-image, counted-in: items, uses-part: decoder }
pools:
  painters:
    engine: sd-server
    can-run: [encode-prompt, denoise, decode-image]
    runs: [encode-prompt, denoise, decode-image]
    models: [flux.1-schnell]
    precision: { weights: q8_0 }
    unit: { devices-per-pod: 1 }
    runs-on: { devices: [{ class: H100-SXM, share: 0.5 }], sharing: fraction }
route:
  starts-at: encode-prompt
  then:
    - { from: encode-prompt, to: denoise }
    - { from: denoise, to: decode-image }
  admits: { queued-at-most: 6 }
replicas:
  pools:
    painters: { at-least: 1, at-most: 8, follows: queue-depth }
promises:
  finishes-within: 4s
  rate-at-least: { images: 20 per minute }
  statistic: p95
if-it-will-not-start:
  - when: node-memory
    then: { pools: { painters: { settings: { decode.tiling: "on" } } } }
    because: decode in tiles when the slice cannot hold the whole image at once
expects:
  arrivals: { per-minute: 20, pattern: bursty, shape: { burst-every: 10m, burst-height: 3 } }
  requests:
    - share: 1
      in:  { text-tokens: { typical: 60, at-most: 300 } }
      out: { images: { typical: 1 }, image-size: { typical: 1024x1024 }, steps: { typical: 4, at-most: 8 } }
```

The format has no image-specific group. What makes this an image deployment
is the engine record (`denoise` is `sized-by: [images, image-size, steps]` and
`at-once-per-process: 1`) and the model row (`kind: image-generation`,
`parts:`). `denoise` is `approximate` because the weights are `q8_0` and the
checkpoint is not (rule 15). `per-word-under` here would be refused:
`denoise` streams nothing.

---

## 10. What is refused, and the price

1. **No machine in an agent's tree.** *Price:* an author cannot see, in their
   own files, how the model they bind is served. They read it through
   `pact demand` and the report. Accepted: doc 26 §5.
2. **No planner verdict is a binding.** *Price:* nothing is promised about a
   deployment until it has been measured, so the first failure lands at
   measurement time on the platform team, not at check time on the author.
3. **No Kubernetes in the format.** `StormService`, `PodSet` and AIBrix's
   gateway are how one runtime renders a deployment, as LangGraph is how one
   adapter runs an agent. Rendering is a runtime's job — the research's
   `render_aibrix.py` and `aibrix-extension/` are the reference — and the format
   never names it. *Price:* a field a renderer cannot carry is discovered when
   it renders, and reported `unrendered` (§6.6).
4. **No expression language, so no v8 run-time rule.** The research's
   `Edge.rule` is a closed grammar over engine signals (`primitives/rule.py`),
   which is a language with operators — Y4 and AC-3.2 refuse it. *Price:*
   adaptive-width forks, confidence-vote cancellation and step-speculation
   accept rules cannot be written, so §7.4's pushdown waits. The readmission
   trigger is H6's: a fixture no typed atom covers, answered with one typed
   atom (`stop-when-confidence-below:`), not a grammar.
   *Status, 2026-12-22:* not yet paid. Adaptive width and confidence-vote
   cancellation are written as names in closed route slots (`width:
   let:<name>`, `warmup`, `stops-when` set from a `let`), each name an
   operator pool's or an engine plugin's answer, and four run-time-rule
   fixtures check and serve (votes, answer extraction, a confidence
   threshold, a width allocator). A step-speculation accept rule is not
   built — no record read lists the engine-plugin token it needs — so the
   fixture doc 102 §12 price 4 names for it does not check and serve, and
   by that price's own rule the scoped exception is reopened as
   `25-ARCHITECTURE-DECISIONS.md` AD-R15 (doc 102 §17.14).
5. **Twenty-seven research rules deferred** (§8.2; rule 27 came forward with §4.11n). *Price:* the research's
   specs that need them do not load as PACT deployments yet; the list is
   recorded so nobody believes they do.
6. **No second spelling.** Region, latency words and money keep PACT's existing
   fields (`served-by.region` defers to the cluster; `first-reply-within`,
   `per-word-under`; `0.05 USD` money). *Price:* the research's spellings
   (`ttft`, `tpot`) do not load, and anything converted from the research goes
   through an importer that reports every loss, as `importing.py` already
   must (`test_importing_reports_every_drop.py`).
7. **Nothing a probe finds is typed by hand** (§4.11c). *Price:* a cluster
   record is incomplete until a probe has run on it, and its checks report
   rather than decide until then.
8. **No per-call limit at the gateway that an agent already has** (§4.11j).
   *Price:* a caller that is not a PACT agent gets no `max_tool_calls` from
   this format, and the host sets it elsewhere.
9. **A mean is not a promise** (§4.11l). *Price:* a check against a
   mean imports as `typical`, and moving it to p95 is a change to whatever
   checks it, not to this format.
10. **A kind for images, against doc 96** (§4.12h). *Price:* the model `kind`
   list grows by one, and doc 96's rejection is reversed on its own stated
   condition, a use case.
11. **`model-cost` grows `per:`** (§4.12g). This is a change to a shipped
   group, not only a catalogue addition. *Price:* both ports' meters learn the
   quantity vocabulary, and a transport that cannot count images or questions
   reports the cap unmetered until it can. *Paid, 2026-12-22:*
   `serving/prices.py`, `serving/prices.ts` and `figures/bill.rs` bill one row
   alike, held to `tests/conformance/prices.json`. No live transport counts
   pictures, questions, sound or characters yet, so a real run on such a row
   reports its cap unmetered. The ports hold `accept-when:
   first-words-within` to `speed.statistic` too.
12. **No family is named in the schema** (§4.12). *Price:* the checker cannot
   say "a diffusion model needs a step count". It can only say "this work is
   sized by `steps`, and the load does not give them", and the engine record
   has to be right for that sentence to fire.


---

## 11. Phases

Each phase lands only when its tests exist and fail first.

> **Status, 2026-12-21.** Phases 0 and 1 are built, together with doc 102's
> phase 1 (records, packages, derived edges). Three things moved: rule 37 is
> brought forward to phase 1, because `decided:` is the one writer of bind
> time from phase 0 (doc 102 §17.4); `model-cost.per` and `image-generation`
> are declared in phase 1 with the quantity vocabulary, so
> `loader/two-prices-for-one-thing` holds from the start; and the
> fixtures are the worked catalogue `examples/serving/` and the trees under
> `tests/trees/serving-*`, one deployment per family, not converted research
> folders. Not built: the per-step token trace (the Python harness, with the
> adapters), and §4.11's round trip through a rendered runtime spec, which
> needs the renderers of phase 2. The intermediate form phase 2 builds is the
> resolved deployment of doc 102 §17.9.
>
> *Amended 2026-12-22: the per-step token trace is built — `pact-eval
> --traces-to` writes it and `pact demand --traces` reads it (doc 102 §17.15).*

> **Amendment, 2026-12-21: fields this section puts in phase 1 that are not
> declared yet.** Strict decoding refuses a field the schema does not
> declare, so each field below is refused today rather than read by nothing.
> None has a reader in phases 0–1: declared now, each would load, be checked
> by no rule, and read as if it were. Each lands with the first phase whose
> code reads it (doc 102 §17.7 points here).
>
> | Field | Lands in | Read by |
> |---|---|---|
> | `pools.<p>.batching` | 2 | the renderers, which write the engine's batching flags |
> | route-edge `when`, `decided-at` | 2 | the renderers of the gateway's routing rules |
> | `request-shape.reuse` | 2 | `pact demand` and §5.1's agent-loop cache comparison — read since phase 2 (demand) |
> | tier `reads-at`, `writes-at` | 2 | the same cache comparison — read since phase 2 (demand) |
> | `rounds[].counted-in` | 2 | `pact demand`, which counts a round's load — read since phase 2 (demand) |
> | `cluster.storage` | 2 | the renderers (volumes, where weights are read from) |
> | device-class `cores`, `sockets`, `numa-nodes`, `instructions` | 2 | the renderers' CPU placement |
> | engine `image`, `launch`, `ports`, `env`, `probes` | 2 | the renderers (doc 102 §4.5's `launch`) |
> | device-class `compute`, `memory-bandwidth`, `power`, `price` | 3 | published figures and prices, then the planner (5) |
> | `admits.sheds-when` | 4 | change and revision, with (i)'s replica behaviour |
> | `replicas.kept-warm`, `replica-bounds.yields-first` | 4 | (i), replica behaviour |
> | engine `boot-failures` | 4 | (f), the start-up ladder |
>
> The phase-1 checks of (c) and (e) that need these are therefore not built:
> the memory fit reads a class's `memory` and `host-memory` and an engine's
> `memory.terms` (doc 102 §17.3 records that shape), and nothing in phase 1
> reads speed, price or power.

> **Status, 2026-12-21: what doc 102's phase 2 landed from the table above.**
> The renderers of doc 102's phase 2 read, and so declare: `cluster.storage`
> (the volumes a pod mounts, where weights are read from); a device class's
> `cores`, `sockets`, `numa-nodes` and `instructions` (CPU placement), with
> `platform` and `requested-as` (how each substrate asks for the device); and
> the engine record's `image`, `launch`, `ports`, `env` and `probes`. The
> engine's batching flags do **not** land as `pools.<p>.batching`: they are
> the engine record's neutral settings (`batch.max-running`,
> `batch.max-wait`), written under `pools.<p>.settings` and mapped to the
> engine's own flag by the record, as every other setting is (test 30), so
> a second field saying the same thing would be a second writer of one flag.
> Route-edge `when` and `decided-at` do not land either: what reads them is
> the walker, in doc 102's phase 3, not a renderer. `request-shape.reuse`,
> tier `reads-at` and `writes-at`, and `rounds[].counted-in` stay with
> `pact demand`, this document's phase 2, which is not built. The rows of
> phases 3 and 4 are unchanged. Doc 102 §17.11 records the rest.

> **Status, 2026-12-21: phases 2 (demand), 3 (figures) and 4 (change and
> revision) are built as pure functions and data**, with doc 102's phases 3,
> 3b and 4; doc 102 §17.12 records where the build departed. Nothing applies
> anything: each command prints, or writes a file it is told to.
>
> *Phase 2, demand.* `pact demand <workspace> --traces <trace>` derives, per
> agent and the model it binds, the promises (written, or implied by `feel:`
> through `spec/serving-fit.yaml` `feels:` and marked so), one request shape
> whose figures are values the trace measured, turns per session under
> `steps-at-most`, the gap between turns written as its p95 (the spread and
> the mean printed beside it), the prefix every step repeats (`unknown`
> unless every step says it), and doc 26 §6's totals with and without reuse.
> It never writes the volume: `arrivals:` is the host's, kept as written in
> `deployments/<d>/expects.yaml`, which `--into` writes and which a
> `deployment.yaml` writing its own `expects:` refuses. `--against` a
> deployment holds each kept cache's `forgets.after` to the p95 gap (test 13)
> and says how long the shared prefix takes to read back from each tier;
> `--against` a catalogue binds each demand there. `pact check` warns of a
> sticky route's session cache that forgets before the p95 gap
> (`serving/a-cache-that-forgets-before-the-next-turn`). Fixture:
> `tests/trees/serving-demand` (the refund desk's six cases as one trace;
> mean gap 15s, p95 45s) against `examples/serving`'s `chat-b-pd`. Not
> derived: `knowledge:` as an embedding work kind.
>
> *Phase 3, figures come up.* `pact publish <deployment>` prints a
> deployment's row as a patch for the host's `catalog.yaml`: `served-by` with
> `called-as` and `serves`, the context window as served, tool calling from
> the engine's readers, and `first-words-within` read off
> `measurements/<d>.yaml` at the load's typical input — every figure naming
> its file, harness, sample size and date, none extrapolated past the longest
> input measured, and a measurement with no harness or sample size publishing
> nothing. The price is the row's own `cost:`; the cost to serve (devices at
> their floor × the class's price per hour ÷ measured throughput) is printed
> beside it as a report (test 28). A planner's `predicted:` is never read
> (test 15). Prefix reuse is read off the deployment, and a measurement may
> not claim `guaranteed` beyond it (test 14). The resolver's binding sums
> doc 26 §6 over measured rows, prints both bounds, decides on the
> pessimistic one unless reuse is guaranteed, makes a `feel:` promise
> provisional, and names the first row that would bind. §4.11c's device
> figures and prices, (j)'s `callers` and (l)'s promises are checked; (m)'s
> predictions are read and never published; a mean is only ever typical
> (test 27). The edge profile and the air-gapped bundle of doc 102's phase
> 3b are built: a site with no way out refuses an engine or plugin that may
> fetch at start, and approximate work unless the eval gate runs at the site
> with its judges in the bundle. Not built: a runtime that writes rows
> (nothing is written into a tree), calibration fitting, and this phase's
> fixture as written — no figure in this repository was measured on real
> hardware; `tests/trees/serving-figures` carries `harness:` and
> `sample-size:` on illustrative figures.
>
> *Phase 4, change and revision.* `revision:` is planned (`plan`, `ramp`,
> `holds-if`, `at-least-samples`, `when-unknown`, `on-stall`,
> `finish-within`, `when-superseded`, `restores`, `sessions`) by `pact
> plan-change`; `keeps-previous-for`, `migrate`, `planned-for` and
> `predicted` are checked and read by no planner yet; `splits-traffic` by
> workspace is read by the gate (a workspace kept on the previous revision
> is out of its key) and by the planner only to refuse it
> (`serving/a-split-the-planner-cannot-carry`): no op routes by caller
> identity yet, so a plan would move that workspace onto the new revision. Rule
> 5 is built: `serving/two-writers-for-one-field` refuses a change that
> writes a count the controller's count lane writes (`follows:`), a change
> writing a `tuned` value other than the one its `by:` names, and two changes
> writing one path (test 8); at run time `serving/two-writers-at-run-time`
> stops the count lane where a target's own controller writes a count.
> Replica behaviour (i) is read by the count lane — `kept-warm`,
> `yields-first`, `settles-for`, step limits, `sleeps-after`/`wakes-with`,
> `spends-at-most` with `when-it-runs-out`, `on-signal-loss` — and checked
> where it cannot happen; `on-schedule` is not built. `decided.<path>.instead-of`
> is held to values that were not chosen and say why. The start-up ladder
> (f) is built: each rung is merged over the deployment as an RFC 7386 patch
> and the whole deployment checked with it; a rung that changes `promises:`,
> a `kept-apart-by` or a pool's `models` is refused, a precision change is
> noted and held by §7.1's gate, and the last rung is `stock: yes` (test 23).
> Adapters (g) are built, with slots and rank as the neutral settings
> `adapters.slots` and `adapters.rank-at-most`; an adapter row's `served-by`
> names the deployment that loads it as an adapter. A change with no
> `costs:` is refused (test 20). Answer caches (k) derive `approximate`.
> The observed state and drift are data (`pact observe`). The eval gate of
> §7.1 is built with `spec/serving-gate.yaml`: the bound set (directly and
> through a caller's fallback), verdict keys by digest, full / smoke / none,
> cannot vouch, the judge outside the change, scoped reports; bindings and
> verdicts are host records checked by `pact check` (tests 10, 11, 24). The
> fixture `tests/trees/serving-gate` holds a revision that quantises the
> writers' weights at its dark gate, naming the refund desk, until a verdict
> under its key says the suite passed. Not built: rendering a pool's
> non-checkpoint number format on any target, so that revision is planned
> with no render target (doc 102 §17.12, an owner's question).

> **Status, 2026-12-22: phase 5 (planning and pushdown) is built as pure
> functions and data**, with doc 102's phases 5 and 6, in the crate
> `pact-ir`; doc 102 §17.13 records where the build departed, and §17.14
> what the review of these phases changed. As before, nothing runs and
> nothing is applied.
>
> *`pact plan`.* Recommends a deployment for a demand and never binds
> (§10 price 2): every package × engine × cluster × device class at the
> smallest layout that fits is composed from the catalogue's packages and
> records, checked in memory as `pact check` checks it, predicted by two
> named predictors (`measured-elsewhere@1`, `memory-bandwidth-bound@1`,
> listed as data in `spec/serving-ir.yaml`), and ranked by `--prefer`
> (`cheapest`, `fastest`, `balanced`). Every candidate that lost says why
> (§4.10 `instead-of`), and every figure shown is a prediction naming its
> model and fidelity, or a recorded price naming its record. The draft
> holds the demand's promises at the statistic the agent's
> `limits.measured-at` names (a p90 at the p95, the next one up; `max` at
> the p99, said to be less than asked), else at the p95. The arrival volume
> is the host's and never read or written; `--to` writes only the draft's
> `deployment.yaml`. Fixture: `tests/trees/serving-plan`. Not built:
> composing add-on packages into one candidate, layouts beyond
> tensor-parallel on one machine, and predictions beyond the first reply and
> the time per word.
>
> *Proposals.* `pact propose` builds a deployment's optimiser IR, matches the
> catalogue's rewrite records (`rewrites/`, checked by `pact check`: a match
> narrower than its operation, one-atom conditions, a patch of literals and
> bound names onto a field its target has) against it, ranks the proposals
> by a typed objective, evaluates each in memory, and lands one only by
> compare-and-swap on its base; auto-accept touches only `tuned` and `free`
> fields (doc 102 §15 tests 37 and 38). The worked catalogue holds two
> rewrites (`decode-to-wide-ep`, `capture-graphs`).
>
> *Pushdown (§7.4).* An agent's `answer-more-than-once` loop with `forks:
> yes` is served as one forked request when its binding says so
> (`served-as:`, host data the agent's owner merges; no workspace field is
> added) and the deployment serves the agent's model and forks where its
> route starts; the loop's text stays the agent's. The run-time rules are
> names in closed route slots (`warmup`, `let`, `cancel`, admitted as
> route-kernel words), answered by operator pools and engine plugins, and
> four run-time-rule fixtures check and serve; §10 price 4 is still not
> paid, because step speculation's fixture does not (§10's status). This
> phase's fixture is built as far as PACT owns it:
> `tests/trees/serving-pushdown-desk` bound to `tests/trees/serving-pushdown`'s
> `votes` keys the same suite on both forms and a bound set that holds the
> served form, the served form is chosen only once a passing verdict of it
> is filed, and each of the agent's ceilings trips at the same attempt on
> both (`answer_more_than_once_serves_as_a_fork_with_the_same_suite_and_ceilings`);
> nothing runs the suite.
>
> *Phase 3's last deferrals.* A measurement's statistic is published and
> bound: a p50 figure never keeps a p95 promise, the binding is provisional
> and `pact demand` says why, word by word; an agent's `limits.measured-at`
> reaches the binding as the promises' statistic. A deployment that scales
> to zero is priced while it serves. Caller classes derive `served-first`
> from an agent's feel and mirror calls only to a deployment that keeps
> tenants apart as finely and in the same region. `blocks` and `meters`
> wait for a definition (doc 102 §17.13, owner questions).

> **Status, 2026-12-22: the ports.** The Python and TypeScript ports decide
> every row of `spec/serving-fit.yaml`, `spec/hardware-fit.yaml`,
> `spec/serving-change.yaml`, `spec/serving-gate.yaml` and
> `spec/serving-ir.yaml` that decides something, bill prices per unit, write
> the per-step trace, and bind a demand on measured rows as `pact demand`
> does. Shared cases under `tests/conformance/` hold the three to one answer.
> Doc 102 §17.15 records what was built, what it changed and what was not
> built.

| Phase | What lands | Fixture |
|---|---|---|
| **0 — the seam on what exists** | `served-by.deployment`; `host-only:`; `schema/a-machine-in-the-tree`; doc 26's `measurements/` host records and the per-step token trace (its prerequisites, and nothing here works without them) | a workspace catalogue with `deployment:` is refused; the shipped catalogue still loads |
| **1 — a deployment that checks** | `engine`, `cluster`, `deployment` and the structural groups (`work`, `pool`, `kept`, `hand-off`, `route`, `replicas`); rules of §8.1 except 5, 37 and 15's gate; `spec/serving-fit.yaml` | four catalogue folders converted from the research: aggregated on one GPU, aggregated with `tp`, prefill/decode with a hand-off, prefill/decode with a shared cache |
| **2 — demand** | `pact demand`; `serving-load`; the agent-loop cache comparison of §5.1 | `examples/refund-desk` against fixture 4 |
| **3 — figures come up** | a runtime writes rows and `measurements/` from a serving deployment; the resolver binds against them | one deployment measured on real hardware, with `harness:` and `sample-size:` on every figure |
| **4 — change and revision** | `change`, `revision`, `decision`; rules 5 and 37; the eval gate of §7.1 | a revision that quantises the writers' weights is held until the refund desk's suite passes |
| **5 — planning and pushdown** | `pact plan` (recommends, never binds); §7.4 after §10 price 4 is paid | an agent whose `answer-more-than-once` loop runs as a served fork and passes the same suite |

§4.11's additions land in these phases:
- **Phase 1** gets the checks that need no load: precision (a), `device-fraction`
  and the budget terms (b), the cluster's figures, link classes and storage (c),
  the engine record's running half and `speaks` (e), `kept-apart-by` (k), mix (n)
  and `nesting` (o). The fixture is a rendered runtime spec
  converted, loaded, and rendered back identical.
- **Phase 2** gets the load's shape (d).
- **Phase 3** gets exposure, `callers`, published prices and the published
  metrics (j, §5.2).
- **§4.12 lands with phase 1, not after it.** The unit list, the quantity
  vocabulary, the engine record's work-kind group, `parts:`, the engine's own
  budget terms and the generic promise words are all phase 1. A format that
  checks a language model first and generalises later would bake the decoder
  into the rules. Phase 1's fixtures are therefore one per family: a vLLM
  and an SGLang language deployment, a decision deployment, an embedding
  deployment, an `sd-server` image deployment, and a
  speech-to-text and a text-to-speech deployment behind one voice agent.
  `model-cost.per` and `image-generation` land with phase 3, where prices are
  published.
- **Phase 4** gets the start-up ladder (f), adapters (g), drafts per round (h),
  replica behaviour (i), answer caches (k), predictions, `instead-of`, the
  digest (m) and the new promises (l).

---

## 12. Acceptance

| # | Test | Mutation that must kill it |
|---|---|---|
| 1 | `a_deployment_in_an_agent_tree_is_refused` — in `models/catalog.yaml`, in `workspace.models`, and as a `.pact` block | drop `host-only:` from the schema |
| 2 | `the_tree_binds_the_same_model_on_two_catalogues` — one digest, two hosts | fold the catalogue's digest into the workspace's |
| 3 | `a_name_no_engine_lists_is_refused_where_it_is_written` (rule 2) | check engine vocabularies at render time only |
| 4 | `a_hand_off_the_route_needs_is_written_or_refused` (rule 3) | accept a route whose consecutive work runs on two pools with no hand-off |
| 5 | `a_layout_multiplies_to_its_devices`, in both ports from `spec/serving-fit.yaml` | let the Python side read a row differently |
| 6 | `replica_bounds_hold_together_over_whole_numbers` (rule 7) | check each pool's bounds alone |
| 7 | `every_cycle_of_a_route_is_bounded` (rule 8) | let a route loop with no `turns-at-most` or `rounds:` |
| 8 | `one_field_one_writer` (rule 5) | allow a scaler and a change both to write a pool's count |
| 9 | `approximate_answers_reach_work_marked_approximate` (rule 15) | let a `packed-as` codec that loses bits sit under `answers: exact` |
| 10 | `an_approximate_revision_waits_for_every_bound_workspaces_evals` | apply it when the catalogue checks |
| 11 | `a_revision_that_only_moves_counts_needs_no_eval_run` | run the suites on every revision |
| 12 | `demand_is_derived_and_never_authored` — `expects:` written by `pact demand`, volume flagged as the host's | let `pact demand` invent an arrival rate |
| 13 | `a_cache_that_forgets_before_the_next_turn_is_reported` | compare `forgets.after` to the mean gap, not p95 |
| 14 | `prefix_reuse_is_read_off_the_deployment` — guaranteed, opportunistic, none | publish `guaranteed` without the affinity scorer |
| 15 | `a_published_figure_names_its_measurement` — `harness:`, `sample-size:`, or `unknown` | publish a planner prediction as a figure |
| 16 | `a_field_no_renderer_carries_is_reported_unrendered` | let a renderer drop a field silently |
| 17 | `a_research_engine_is_checked_and_never_bound` | bind a row whose deployment uses `kind: research` |
| 18 | `two_regions_for_one_deployment_is_refused` (R61) | accept `served-by.region` beside `deployment:` |
| 19 | `the_latency_words_mean_one_thing_at_both_ends` — `promises.first-reply-within` and `limits.first-reply-within` read by one parser | give `promises:` its own duration reader |
| 20 | `a_change_with_no_cost_is_refused` | make `costs:` optional |
| 21 | `a_quantised_pool_is_marked_approximate` | read precision from engine flags only |
| 22 | `a_unit_is_refused_on_the_sum_of_its_memory_terms`, both ports, from `budget:` | leave out the adapter scratch term |
| 23 | `a_rung_of_the_ladder_may_not_change_the_promise`, and the last rung is stock | let a rung change `promises:` or `kept-apart-by` |
| 24 | `a_fallback_model_must_pass_the_bound_workspaces_evals` | send a workspace's calls to a fallback it never passed on |
| 25 | `a_mix_promises_its_slowest_group` | promise the fastest group's concurrency |
| 26 | `a_cache_shared_across_tenants_says_why` | let `kept-apart-by: nothing` load silently |
| 27 | `a_mean_is_typical_never_a_promise` | accept `statistic: mean` with `measured-at: worst-case` |
| 28 | `a_row_price_is_what_callers_are_charged` | publish the cost to serve as the row's price |
| 29 | `a_probed_fact_is_never_authored` | let a cluster record carry a hand-typed `driver-version` |
| 30 | `settings_are_written_in_neutral_names_and_mapped_by_the_record` | accept a raw engine flag as a setting key |
| 31 | `no_family_is_named_in_the_schema` — `grep` the serving groups for `prefill`, `decode`, `denoise`, `embed` | put a family's work kind into a `one-of` |
| 32 | `every_family_bud_serves_loads_and_checks` — the seven phase-1 fixtures | load only the language fixtures |
| 33 | `a_load_says_every_quantity_its_work_is_sized_by` | let an image deployment load without `steps` |
| 34 | `per_word_under_is_refused_on_work_that_streams_no_tokens` | accept a TPOT target on `denoise` |
| 35 | `a_decision_call_over_the_engines_limit_is_split_or_refused` | let `questions: { at-most: 100 }` load against a limit of 64 |
| 36 | `an_engine_with_no_growing_cache_has_no_kv_term_and_no_memory_line` | require `admits.memory-under` on an embedding engine |
| 37 | `an_image_part_is_checked_against_device_and_host_memory` | sum only device memory |
| 38 | `a_price_per_image_meters_an_agents_spend_cap` | meter `cost-per-request-under` on tokens only |
| 39 | `one_quantity_one_price` | accept `per: {text-tokens: …}` beside `input-per-mtok` |
| 40 | `a_voice_cascade_is_three_deployments_and_one_agent` | add a cascade group to the deployment |

> **Amended, 2026-12-22: which of these are built.** Every test above is
> built, under the name in the table, except four, which are built under
> other names (doc 102 §17.8): test 17 is
> `a_research_deployment_is_checked_and_never_bound`, test 18
> `a_catalogue_row_names_one_deployment_and_one_region`, test 32
> `every_family_loads_and_checks`, and test 36 is two files,
> `an_engine_with_a_growing_cache_draws_a_memory_line` (admission) and
> `an_image_part_is_checked_against_device_and_host_memory::an_engine_with_no_growing_cache_lists_no_kv_term`
> (the budget). Test 38, `a_price_per_image_meters_an_agents_spend_cap`, is
> built in the ports phase, in the Python suite
> (`test_a_price_per_image_meters_an_agents_spend_cap.py`), and
> `test_the_second_port_bills_as_the_first.py` runs one agent on one price
> list in both ports. The "both ports" halves of tests 5 and 22 are
> `test_the_serving_tables_mean_one_thing.py` (Python) and
> `test_the_second_port_reads_the_serving_tables.py` (TypeScript), which
> replay every row of `layouts:`, `budget:` and `units:`, beside
> `crates/pact-loader/tests/serving_fit_cases.rs`. Phase 5's fixture (§11) is
> `answer_more_than_once_serves_as_a_fork_with_the_same_suite_and_ceilings`,
> and `pact plan` is held by `pact_plan_recommends_and_never_binds`,
> `pact_plan_names_what_lost_and_why`,
> `every_figure_pact_plan_shows_is_a_prediction_naming_its_model` and
> `a_prediction_never_reaches_a_published_row`.

---

## 13. What was built here, and what was not

**Built: phases 0 and 1** (2026-12-21); doc 102 §17 lists what, and where the
build departed from this draft. **Phases 2, 3 and 4** followed the same day,
as pure functions and data (§11's status; doc 102 §17.12): `pact demand`,
`pact publish` and the eval gate, with live change planned and never
applied. **Phase 5** followed (2026-12-22; §11's status; doc 102 §17.13):
`pact plan`, which recommends and never binds, the optimiser's proposals
landed only by compare-and-swap, and §7.4's pushdown planned as a served
fork. **The ports** followed (2026-12-22; doc 102 §17.15). The rest of this
section describes the draft.

**Ships today, and is used here unchanged:** the `catalog`, `model`,
`served-by`, `provenance`, `figure` and `benchmark` groups; `requires.memory`
and `spec/hardware-fit.yaml`; `needs.scores` in the `map of threshold`
dialect; `limits.first-reply-within` and `per-word-under`; workflow
`together:` and `waits-for:` with their checks; `reachability.rs` and
`termination.rs`; the
Expansion Rule; `pact write` and `pact build`.

**Designed elsewhere and never built, and required here:** doc 26's
`measurements/` host records, `pact slo probe`, the per-step
`(prompt_tokens, completion_tokens)` trace, `these-must-pass:`, `pact explain`.
Phase 0 is mostly these.

**Taken from the research, renamed, not yet in PACT:** the ten primitives as
groups (§4), the engine and cluster records with sourced capabilities, the
validator's rules 1–15 and 37 (§8.1), `decisions` (§4.10), the envelope, the
cost-guarded change, and the findings of §6.

**Taken from what a simulator and a serving runtime use, renamed, not yet in PACT:** typed
precision, the device share and the memory budget's terms, the cluster's
speed, price, power and link figures, the load's shape, the engine record's
running half and neutral settings, parsers, the start-up ladder, adapters,
replica behaviour, exposure and caller settings, tenant isolation, answer
caches, predictions and the inputs digest, and mixed hardware (§4.11).

**Made engine-neutral here (§4.12):** the five work units, the engine
record's per-work-kind group, the quantity vocabulary shared by load, price and
meter, request shapes, generic promise words, the engine's own budget terms,
model `parts:`, `model-cost.per`, and the `image-generation` kind.

**New here:** the catalogue as the home of serving; `host-only:`;
`served-by.deployment`; `pact demand`; publishing rows and measurements from a
serving deployment; reading `prefix-reuse` off the deployment; the cache
against turn-gap comparison; the eval gate on approximate revisions; one
release story across serving and workflows; `spec/serving-fit.yaml`.

**A reader must not believe** that PACT can serve a deployment today (since
phases 0 and 1 it can describe and check one, since phases 2–4 derive its
demand, publish its row and plan its changes, and since phase 5 recommend one
and propose changes to it, none of which applies anything); that a figure
`pact plan` shows was measured for the deployment it recommends (each is a
prediction naming its model, or a recorded price); that the research's figures quoted here were re-measured in
this repository; that any figure in §9 was measured at all; or that the
research's third-party material has any place in this tree.
