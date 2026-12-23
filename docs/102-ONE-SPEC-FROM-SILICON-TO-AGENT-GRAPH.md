# 102 — One spec from silicon to the agent graph: every architecture is configuration

*How a PACT catalogue comes to carry not only how one model is served, but any
way of serving one — prefill and decode on two pools, attention and FFN in
one unit, a speculative drafter, a tiered cache, a vote run below the agent —
as a typed, checked, versioned entry that a fixed orchestrator, a fixed
gateway and a fixed control plane deploy, scale, change and roll back, on any
accelerator and any substrate; and how every layer from a captured kernel
graph to an agent's workflow becomes one graph an optimiser can later work
on, without an agent's tree ever naming a machine.*

**Date:** 2026-12-17. **Status: design, first draft. Phases 0 to 6 are
built as pure functions and data (§17 records what building them changed:
§17.11 phase 2's resolved deployment, revision lock and seven renderers;
§17.12 phases 3, 3b and 4's control plane as planning functions; §17.13
phases 5 and 6's optimiser IR, rewrites, proposals, `pact plan`, pushdown and
step-loop packages; §17.15 the Python and TypeScript ports). Nothing runs: no
component is built as a process.**
It extends doc 101 and does not repeat it: where doc 101 already says
something, this document names its section. Where this document and
`spec/schema.yaml` disagree, the schema is what PACT is. §16 separates what
ships, what was designed elsewhere and never built, and what is new.

**Reads with:** `101-SERVING-THE-MODELS-AGENTS-BIND.md` (doc 101: the
serving groups, the records, the seam, the eval gate),
`97-PRIMITIVES.md` (the seven primitives and the admission test, §0),
`25-ARCHITECTURE-DECISIONS.md` (AD-10, AD-16, AD-38, AD-101),
`26-BINDING-ACROSS-MODELS-AND-MACHINES.md` (the machine as a report),
`50-NOT-COPIED.md` (R21, R61), `01-DECISIONS.md` (D17), `spec/kernel.yaml`.

**Takes from:** a design study run for this document on 2026-12-16 and
2026-12-17: eight research notes (orchestrators, engines, hardware, gateways,
published architectures, PACT itself, graph IRs, live change), four analyses
(first principles, causal, reduction, failure) and four adversarial reviews
(config-only, failure, feasibility, spec-and-IR). Those notes are working
material and are not in this repository; what they found is carried here with
its evidence. The private inference-primitives research reaches this document
only through doc 101. Nothing from that research's third-party corpus is
copied, quoted or linked here, and must not be.

**Checked against:** shallow clones, read on 2026-12-16 and 2026-12-17 and
never run, of vLLM, SGLang, TensorRT-LLM, NVIDIA Dynamo, AIBrix, llm-d and its
inference scheduler, the Gateway API Inference Extension (GIE), KServe,
LeaderWorkerSet (LWS), OME, Envoy AI Gateway, KEDA, Mooncake, llama.cpp,
stable-diffusion.cpp, OpenVINO Model Server (OVMS), Triton, Text Embeddings
Inference (TEI), the vLLM production stack and Llumnix. A claim about one of
them is cited as *read from <project> `<file>:<line>`*, relative to that
project's root. Anything inferred rather than read is marked **INFERRED**.

**Vendor-neutral by rule.** Every product named here is a render target, an
engine, or evidence. None is the design centre, and no field is shaped to fit
one product's object model.

---

## 0. The question

> *Make one spec and a set of primitives that make agents portable across
> hardware and infrastructure, and make agent and model deployments
> declarative across runtime, orchestrator, gateway and every other component.
> Any inference architecture, optimisation, inference type or model type must
> be deployable, optimisable and scalable declaratively by a universal
> orchestrator with no source change: a newly discovered architecture is only
> a configuration change. Reach engines through their plugin APIs. Later,
> treat every layer — GPU execution, engine, routing, orchestration, agents —
> as a graph, so one graph or hypergraph can be optimised end to end. Compile
> to existing orchestrators such as Dynamo and AIBrix rather than replacing
> them.*

Doc 101 gave a deployment a shape: work, pools, keeps, hand-offs, a route,
replicas, changes, a revision, promises, a load and decisions, checked against
engine and cluster records with a source on every capability. It answers
*how is this model served here*. It does not answer three questions the
request turns on:

1. When someone publishes attention–FFN disaggregation next month, **what does
   a site have to change** to run it — a record, a package, an engine plugin,
   or the orchestrator?
2. When a running deployment moves from one engine pool to two, **who plans
   the move**, from what state, with what rollback, and which agents' evals
   decide whether answers changed?
3. When an optimiser later wants to fuse an agent's vote into the serving
   layer, or change CUDA-graph capture sizes, **what graph does it read, and
   what does it write back**?

This document answers those three in PACT's own words, and says plainly where
the answer is "a spec release" rather than "configuration".

---

## 1. The finding, in three layers

### Layer 1 — doc 101 says the shape of a deployment, not how a new shape arrives

Doc 101's groups describe every shape the design survey threw at them. The
survey composed 114 rows — published serving architectures and their
variants, model types, gateway policies, hardware scenarios and live-change
operations — out of doc 101's groups, and **no row needed a new group**.
Forty-seven rows needed new *fields* first (collected as fifteen field
families, §4.7). That is doc 101's own finding (§6.1, "growth is fields with
defaults") seen again from outside.

But a shape that checks is not a shape that runs. Between doc 101's
deployment and a serving process there is code that today is written per
architecture, per engine and per connector — and that code is where "a new
architecture needs a source change" actually lives.

### Layer 2 — every orchestrator keeps the architecture in its code

| Where the architecture lives today | Evidence |
|---|---|
| **Work kinds as a closed enum.** A component's role is one of a fixed list; a new kind of work is a CRD change | read from Dynamo `deploy/operator/api/v1beta1/common.go:30-42` (`frontend`, `worker`, `prefill`, `decode`, `planner`, `epp`, `lpx`) |
| **One engine per graph.** The engine family is graph-wide | read from Dynamo `deploy/operator/api/v1beta1/dynamographdeployment_types.go:77-80` (`backendFramework` ∈ sglang, vllm, trtllm) |
| **Routing keyed on role names.** Prefill/decode routing finds pods by three label values | read from AIBrix `pkg/cache/cache_metrics.go:780-785` (`prefill`, `decode`, `encode`) |
| **Route algorithms as compiled code registered by name** | read from AIBrix `pkg/plugins/gateway/algorithms/pd.go:26-30`; llm-d inference scheduler `pkg/epp/framework/interface/plugin/registry.go:57` |
| **One hand-off handler per engine and per transport** | read from AIBrix `pkg/plugins/gateway/algorithms/pd/engine/vllm.go` and `pd/transfer/{nixl,mooncake,shfs}.go` |
| **Hand-off fields threaded by the router** | read from llm-d inference scheduler `docs/coordinator_architecture.md:396-403` (`kv_transfer_params` for vLLM; `bootstrap_host`, `bootstrap_port`, `bootstrap_room` for SGLang) |
| **Launch arithmetic in shell** | read from Dynamo `deploy/operator/internal/dynamo/backend_vllm.go:899-900` (the data-parallel start rank as `$(( n * rank ))`) |
| **An external router can name one pod, not a pair** | read from AIBrix `pkg/plugins/gateway/algorithms/external/protocol.go:83-85` |
| **Change means rollout.** Live role switches are engine-specific and unsafe to assume | read from SGLang `python/sglang/srt/disaggregation/role_switch.py:48-51` (idle only; a failed rebuild is fatal); vLLM `vllm/distributed/kv_transfer/kv_connector/v1/nixl/connector.py:110-151` (`kv_role='kv_both'` deprecated) |

None of this is a defect in those projects. Each is an orchestrator built
around a small set of architectures it serves well. The consequence is the
one the request names: **a new architecture is a pull request to the
orchestrator.**

### Layer 3 — what is missing is a line between what is data and what is code

Three things are missing, and none of them is a new primitive:

1. **An architecture as a typed artefact.** Doc 101 has a deployment; it has
   no reusable, versioned, composable *way of serving* that a deployment
   instantiates. §5 adds it: the **architecture package**.
2. **An honest list of what the fixed code executes.** "Open vocabulary" was
   true for names an engine executes, and false for names a gateway or a
   control plane executes: a new hand-off protocol, a new scaling law or a new
   launch variable is code in someone's binary. §4.6 splits every vocabulary
   into **open** (an engine or an operator pool executes it, so a record edit
   adds it) and **closed kernels** (the fixed code executes it, so a spec
   release adds it, and the release is counted).
3. **A graph that every layer lowers into**, with stable identity and a way
   back to the spec, so an optimiser can propose patches instead of writing
   live state. §7 adds it: **PACT-IR**, a compiled artefact, not a kind.

With those three, the request's no-code line can be stated so that a test can
fail it (§3).

---

## 2. Where it lives — and the designs refused

### Refused

1. **A new kind for architectures, or for the IR.** AD-10 closes the kinds at
   eleven; doc 101 §2 already put all of serving under ModelCatalog. An
   architecture package is a host-only catalogue entry and the IR is a
   compiled artefact, as `canonical.json` is today.
2. **A second primitive set.** The design study first proposed six serving
   primitives with their own kernel table. That gives the IR two type systems.
   Refused: the six are **facets** — views of doc 97's seven at the serving
   layer (§4.1) — and serving operations are rows of the one
   `spec/kernel.yaml`, held by its existing two-way test
   (`crates/pact-schema/tests/every_kernel_operation_is_written_somewhere.rs`).
3. **A template language, or an RFC 7386 merge.** A merge patch lets a
   deployment null out what a package set, and a substitution language is an
   expression language by another name. Packages use roles, typed holes and a
   keyed merge (§5.2).
4. **A router plugin per connector.** A walker plugin per engine and transport
   is gateway code per architecture, which is the thing the request forbids.
   Hand-offs reach engines through a stage contract and a protocol map that is
   data (§6.6).
5. **A plugin registry for scaling laws, scorers or run-time rules in the
   control plane or gateway.** The same reason. Laws are a closed kernel;
   scorers and run-time rules run in **operator pools**, which are ordinary
   pools of engines (§4.6).
6. **One vendor's object model as the spec.** A DynamoGraphDeployment, a
   StormService and an InferencePool are render targets. Rendering is a
   renderer's job, and doc 101 §10 price 3 stands: no Kubernetes in the
   format.
7. **An expression language, again.** Y4, AC-3.2 and AD-16 stand. §12 price 4
   says how run-time rules are carried without one, and which fixtures decide
   whether that holds.

### Adopted: the catalogue grows three host-only groups, one field and two compiled artefacts

| Addition | What it is | Section |
|---|---|---|
| `catalog.packages:` | architecture packages, `packages/<name>/<version>/package.yaml` plus `fixtures/`, immutable once published | §5 |
| `catalog.records:` | one folder per record subject beyond doc 101's `engines:` and `clusters:` | §4.5 |
| `catalog.rewrites:` | rewrite records the planner and optimiser read | §7.5 |
| `deployment.uses:` | a list of package references with role bindings | §5.2 |
| the **revision lock** | the digests every revision was checked and compiled against | §8.6 |
| **PACT-IR** | the compiled graph, from agent references to kernels | §7 |

All three groups carry doc 101's `host-only: yes`, so
`schema/a-machine-in-the-tree` refuses them in a workspace. Doc 101 declared
its group list closed (doc 101 §4, opening paragraph). Adding three groups is
therefore an **amendment to doc 101, recorded here**, not a quiet extension.

```
catalogue/                               # the platform team's; no agent tree contains it
├── catalog.yaml                         # models, as today, + served-by.deployment (doc 101 §2)
├── engines/vllm.yaml                    # doc 101 §4.8, grown by §4.5 below
├── clusters/site-a.yaml                 # doc 101 §4.8; probed.yaml beside it
├── records/
│   ├── engine-plugins/afd-split.yaml    # a plugin for an engine
│   ├── substrates/slurm.yaml            # what a substrate driver can do
│   ├── gateways/envoy-gie.yaml          # an L1/L2 gateway pair and its walker build
│   ├── scorers/prefix-hit.yaml
│   ├── transports/rdma.yaml
│   ├── render-targets/dynamo.yaml
│   ├── artefacts/qwen-14b-weights.yaml
│   ├── stores/cluster-kv.yaml
│   └── profiles/edge.yaml
├── packages/pd-split/2/
│   ├── package.yaml
│   └── fixtures/
├── rewrites/decode-to-wide-ep.yaml
└── deployments/dsv3-pd/
    ├── deployment.yaml
    └── lock.yaml                        # written by pact check --lock; never by hand
```

The agent's tree is unchanged. It binds a model. The model's row names a
deployment; the deployment names packages; the packages name records; the
records name engines and plugins. Portability is the same sentence as in doc
101 §2: **one tree, two catalogues, one digest.**

---

## 3. The rule that carries over

> **An architecture is a package. A package names only what records list. The
> fixed code executes only the closed kernels. Measurement decides, and the
> bound agents' own evals decide whether a change to serving changed an
> answer.**

### 3.1 The no-code line, stated so a test can fail it

> For an architecture whose names resolve to installed **engine records**,
> **operator pools** (engines whose work is a route operator, a signal or a
> scorer) and members of the **closed kernels** of §4.6, no orchestrator,
> gateway, checker, compiler or control-plane **binary** changes. A new engine
> capability arrives once, as an engine plugin or a new engine image. A new
> member of a closed kernel is a spec release, and is counted and published
> as the **kernel-growth rate**.

The test is the **fresh-names fixture** (§15, test 1): a deployment that uses
only record names, operator pools and package names that did not exist when
the binaries were built must check, compile, render and serve with zero diffs
to the gateway, walker, checker, compiler and reconciler.

### 3.2 Where a new architecture's novelty lands, and what it costs

| Tier | Novelty | Example | What changes | Within the line? |
|---|---|---|---|---|
| T1 | shape, placement, counts, settings, retention tiers, routing weights, a scorer an existing gateway already has | PD split, wide expert parallel, KV tiering, graph capture, a staged diffusion pipeline | a package and records | yes |
| T2 | a step-loop, connector, kernel or payload behaviour | a new KV connector, an attention backend, a non-LLM engine, the stage contract for an engine | an engine plugin or engine image, once, plus its record | yes, by the request's own rule |
| T2-op | a run-time rule on the data path | a vote, answer extraction, a confidence threshold, a width allocator, a reward model, a new scorer process | an **operator image** served as a pool behind the stage contract, plus its record | yes: no gateway binary changes. **The owner accepted this reading (§13 Q1, closed 2026-12-21)** |
| T2' | a change to an engine's step loop that no plugin seam reaches today | attention–FFN disaggregation, live tensor-parallel re-shard, token pooling | an engine plugin once a seam exists; **a fork keeps the package `status: research`** | yes once the seam exists; until then the package checks and is never bound |
| T0 | a new member of a closed kernel | a fourth hand-off dispatch protocol, a new launch variable, a new scaling law, a new API surface, a new relation atom | a spec release | **no** — the honest residual, measured |
| T3 | a field no package can express | the 47 survey rows of §1 | a spec release, a new field with a default | **no** — measured |

**Design rule that keeps T3 small.** A new engine behaviour arrives first as
a **neutral setting** (doc 101 §4.11e, test 30), mapped by the engine record.
It becomes a field only when the orchestrator, checker or gateway must
interpret it.

### 3.3 What the line covers today

Of the 73 survey rows that are serving architectures (the rest are model
types, policies, hardware and live changes):

| Column | Config only | After one engine plugin | No public engine (`status: research`) |
|---|---|---|---|
| engine readiness | 55 | 11 | 7 |
| end to end, counting gateway and control plane (**INFERRED**) | at most 47 of the 73 (not the 47 rows that needed fields), plus up to 8 that need one operator image instead of gateway code (cascade, confidence-cancelled voting, tree-search width allocation, best-of-n, price or carbon signals) | 11 | 7 |

Three cautions travel with that table, and §16 repeats them:

- The config-only figures hold **after** the fifteen field families of §4.7
  ship. Before them, 47 of 114 rows do not compose.
- The composition test was administered by the same study that designed the
  fields. Phase 0 re-scores every row on four columns (engine, gateway,
  control plane, checker) per render target, and adds a hold-out set of
  architectures published after the freeze (§14).
- **The no-code line cannot be guaranteed for every future architecture.** An
  unknowable future cannot be pre-enumerated. The design makes the residual
  visible and small — the closed kernels are listed, and their growth is
  published — rather than claiming zero.

---

## 4. The vocabulary: doc 101's groups read as six facets

### 4.1 Six facets of PACT's seven primitives

Doc 97 admits seven primitives — Shape, Origin, Store, Actor, Flow, Check,
Allowance — by an admission test (doc 97 §0). The serving layer is designed
not to need an eighth; §13 R1 records the one doubt. Every doc 101 group is one of six **facets**: a name for how the
seven appear at that layer.

| Facet | What it says | Doc 101 groups | Primitive and `spec/kernel.yaml` ops it is written with |
|---|---|---|---|
| **work** | a typed graph of what a request needs done | `work`, the edges of `route` | Flow: `flow.then`, `flow.choose`, `flow.split`, `flow.join`, `flow.cancel` |
| **assignment** | which pool of identical engines can run, and does run, each work | `pool` | Actor: `actor.composite`, `actor.by-requirement`, `actor.signature` |
| **resources** | the unit, where it may be placed, how many | `unit`, `placement`, `replicas` | Actor `actor.instantiate`, `actor.location`; Allowance quantities |
| **retention** | what outlives a request, where, and when it is forgotten | `kept` | Store: `store.read`, `store.find`, `store.forget`, `store.scope`, `store.lifetime` |
| **routing** | how one request picks a member, and who is admitted | the choice half of `route`, `callers` | Flow `flow.choose`; Allowance per scope |
| **time** | what may change while serving, who changes it, at what cost, through which gate | `change`, `revision` | Store `store.version`, `store.pin`; Flow over revisions; Check `check.aggregate` |

**Why six and no fewer (INFERRED from the live-change taxonomy, §8.1).** Each
facet carries exactly one class of live change: topology changes touch work
and assignment; count and unit changes touch resources; state moves touch
retention; routing and admission changes touch routing; time is the change
itself. Merging two would mix changes that need different executors and
different gates. Deleting one leaves named architectures with no carrier.

Rules:

- About 26 serving operations join `spec/kernel.yaml`, each under one of the
  seven primitives, and the doc 101 field that is that operation carries
  `kernel-op:`. There is no second kernel table.
- **An operation that fits under none of the seven is a doc 97 §0 case.** It
  is written up as a candidate eighth primitive and decided by the admission
  test, never put in a side table.
- **Open risk, recorded (§13 R1).** That `resources` sits under Actor plus
  Allowance is **INFERRED**. Phase 0 runs the admission test on it before
  anything else lands. If it fails, `resources` is the candidate eighth, and
  one row of the table above changes.

### 4.2 Hand-offs are derived: three edge families, may and does

Doc 101 §6.3 says hand-offs are determined by work and assignment, and that a
written hand-off says only *how*. The survey's own packages broke that rule
twice: a cache that lives in a remote store has an edge no route draws, and
expert parallelism has an all-to-all no pool boundary cuts. So the checker
derives **three families**:

| Family | Derived from | Example |
|---|---|---|
| **cut** | a route edge whose two ends run on different pools | prefill on `readers` → decode on `writers` |
| **keep** | a keep's `home` and tiers, and the pools whose work reads it (`found-by`) | a remote conversation cache → `writers` |
| **unit** | `unit.parallel` axes and `unit.members`, mapped by the engine record to a collective shape | all-to-all over `ep`; attention ↔ FFN inside one unit |

Each comes in two strengths. A **may-edge** exists when two pools' `can-run`
allows it; a **does-edge** exists when `runs` and the route make it happen.
**Every may-edge needs a completion** — a written hand-off, or a default the
engine record gives with a source — or the checker refuses it
(`serving/a-derived-edge-with-no-completion`). Using may-edges, not
does-edges, is what makes a later change of `runs` safe: the hand-off it will
need was already checked.

The claim doc 101 §7.1 rests on is restated narrowly. **INFERRED, and covered
by fixtures:** a change to resources, retention values or routing weights
cannot add or remove a may-edge. It does not say such a change cannot alter an
answer (§4.4 says what can).

A route loop whose ends share a pool and whose cadence is finer than
`request` is **engine-internal**: the checker marks it `walked: no`, and the
walker never walks it (a speculative draft–verify loop is one).

### 4.3 One cadence type

Doc 101 used cadence words in four places with four lists. One closed
`one-of` replaces them, by a recorded decision, ordered *coarser than*:

`session > turn > request > phase > chunk > round > step > layer`

`chunk` is one piece of a streamed request (audio, video). The cadence of an
edge decides which component may carry it:

| Cadence | May sit on the data path | May cross pools as a route edge? |
|---|---|---|
| `session`, `turn`, `request`, `phase` | gateway, route walker, engine connectors, operator pools | yes |
| `chunk` | the walker's stream relay (a closed-kernel member) and engine connectors | yes, as a stream edge |
| `round`, `step`, `layer` | an engine plugin, **inside one unit** | **no** |

A finer cadence across pools is refused
(`serving/pools-joined-below-request-cadence`). Something that hands off every
step or every layer is one **heterogeneous unit** (`unit.members`, §5.4 (2)):
one failure domain, one rollout, one count. **The control plane is never on a
request path.**

### 4.4 Attributes that cut across

| Attribute | One writer | Values |
|---|---|---|
| `bound-at` | the schema's default per field, intersected with the engine record's capability. A deployment may only **narrow** it, in one place: `decided.<path>.bound-at`. It replaces doc 101's `unit.may-change-live` (an importer reports the drop; R21 holds) | `start`, `live`, `request`, `step` |
| cadence | §4.3 | eight values, closed |
| `answers` | **derived** by doc 101's rule 15 from work and record tokens; never written by a package | below |
| payload type | a record token with typed attributes, e.g. `kv{layout, dtype, block-size, model-fingerprint, tokenizer}` | open family |
| state fingerprint | derived, never written: `{model digest, tokenizer digest, kv dtype, block size, head layout, parallel layout, engine wire format, salt epoch}` | — |
| arity | every edge may join *n* pins: a collective is one edge over its members | — |

Doc 101's three answer classes become six, because two failure modes had no
name (a claim with no evidence; a managed model that moves under you):

| Class | Means | Set when | Gate (§6.11) |
|---|---|---|---|
| `exact` | what one engine running the model alone would produce (doc 101 §4.2) | only with evidence: `exact-by: batch-invariant \| bitwise-verified`, from a record token or an equivalence measurement | none |
| `exact-up-to-numerics` | the same function; floating-point order may differ | device class, platform, parallel layout, compute precision, kernel-relevant settings, engine build or batch composition change | smoke subset |
| `verified` | a check keeps the output distribution | speculation with strict acceptance | smoke subset on first use |
| `approximate` | answers may change | any token with `lossy: yes` on the path | full suite, dark |
| `unverified` | a claim without provenance; treated as `approximate` | a package or plugin claims `exact` with no record or measurement | full suite, dark |
| `unpinned` | a managed endpoint that cannot pin a dated model version | the managed-endpoint record | treated as `approximate` for binding, plus a drift watch |

**Port compatibility is derived.** Two ports connect when their payload types
and attributes are equal, or when a converter — an **enforcer** node a record
lists — sits between them. "Same tokenizer" and "compatible KV layout" stop
being things a package asserts; they are invariant V19 on every edge (§7.4).

### 4.5 One record shape for everything a deployment names

Doc 101 §4.8 gave engines and clusters records. Every other thing a
deployment names gets the same shape, and **the subject of a record is its
folder**; there is no `kind:` on a record:

| Folder under `catalogue/records/` | Subject |
|---|---|
| `engine-plugins/` | a plugin for an engine |
| `substrates/` | what a substrate driver can do (§6.7) |
| `gateways/` | an L1/L2 gateway pair, including the walker build |
| `scorers/` | a scorer: in-process with `rendered-as`, or an operator pool |
| `transports/` | a transport, with its wiring needs |
| `render-targets/` | a backend, with modes, co-writers and rollout coupling |
| `artefacts/` | weights, compile caches, images, tokenizer files, eval sets, judge models |
| `stores/` | a store shared by several deployments, with an owner and quotas |
| `profiles/` | which components a site runs (§6.7) |

`engines:` and `clusters:` keep doc 101's names and loaders.

```yaml
# catalogue/records/engine-plugins/afd-split.yaml — illustrative; none of the
# engines read for this document offers attention–FFN disaggregation (§5.4 (2))
description: Attention and FFN members inside one unit, activations handed off every layer.
build: { package: afd-split, version: 0.3.1, digest: "sha256:…", entry-point-group: vllm.general_plugins, name: afd }
versions: { engine: vllm, range: ">=0.21" }
platforms: [{ platform: cuda, range: ">=12.4" }]
tokens:
  work-kinds:
    attend: { source: "afd-split README §2", exposure: plugin }
    ffn:    { source: "afd-split README §2", exposure: plugin }
  unit-members:
    attend-ffn: { source: "afd_split/unit.py:20", exposure: plugin, cadence: layer }
  payloads:
    activations: { attributes: [dtype, hidden-size], source: "afd_split/transfer.py:40", exposure: plugin }
  settings:
    afd.ffn-ratio: { into: flag, name: --afd-ffn-ratio, source: "afd_split/args.py:12" }
record-basis: baseline
```

**Every token has the same fields:**

| Field | Meaning |
|---|---|
| `source` | where the capability is documented, or `unknown` |
| `versions` | one structured version-range type, `{engine \| platform \| plugin: <name>, range}` |
| `exposure` | `stable`, `dev-flag`, `plugin`, `internal-hook` (patches engine internals; bound to an exact build), or `deprecated`. A site may refuse any level below `stable` |
| `requires` | other tokens or builds it needs, optionally under a named condition from a closed list (`when-layout`, `when-device-class`) |
| `cannot-combine` | tokens or conditions it may not be used with |
| `costs` | what using it costs, every figure with `source:` or `unknown` |
| `lossy` | `yes` makes rule 15 class every path through it `approximate`. This replaces any closed list of "approximate if" cases |
| `rendered-as` | per render target, how it is written |

**The capability key.** A token resolves under
`(engine@build, platform-plugin@version, device-class, connector@version,
parallel-layout)`, not `(engine, platform)`. Two facts force the longer key:
vLLM reports sleep mode as available on every ROCm device while its own
comment says only one family supports it (read from vLLM
`vllm/platforms/interface.py:238-243`), and only one out-of-tree platform
plugin may be active at a time (read from vLLM
`vllm/platforms/__init__.py:271-274`). **A record alone never decides**: on
start, the engine's `describe` must confirm each resolved token (§6.4).

**Engine record sections that replace code written per engine.** Doc 101
§4.11e gave the record its running half. Six more sections each remove one
place where an orchestrator branches on an engine name:

| Section | Shape | Replaces |
|---|---|---|
| `settings` | `{neutral-name: {into: flag \| env \| file \| json-path-in(<flag>), name, path, values: {neutral: engine}, unit, versions, source}}`; several neutral settings may target one JSON flag, which the renderer assembles generically | a one-to-one flag map |
| `launch` | `{leader: […], workers: […], start-order: leader-first \| workers-first, ready: {call, expects}, serves-from: leader \| every-rank, needs-shell: no}`; values are literals or `var:<launch-variable>` | per-engine launch branches in drivers and renderers |
| `parallel-axes` | `{<axis>: {occupies: multiplies \| within: <axis> \| same-ranks-as: <axis>, divides: [model.<fact>], collective: <shape>}}` | per-axis device arithmetic in the checker |
| `memory` | demand per `(model part, work kind, precision)` and KV bytes per token, each with provenance | a memory-fit formula per architecture |
| `hand-off-protocol` | §6.6 | per-connector proxy code in routers |
| `verbs` | the closed verb kernel mapped to closed call shapes (§6.4) | per-engine adapters |
| `prefix-hash` | `{algo: <closed list>, block-size, extra-keys, salted-by}`; preferred source is engine-reported KV events | hashing re-implemented in the scorer |
| `offline` | `{fetches-at-start: [<artefact> …] \| none \| unknown, offline-env}` | engines hanging behind an air gap |
| `skew` | each connector's wire format; the versions a plugin pins | silent version skew |

**Launch variables, a closed kernel.** The substrate driver supplies `rank`,
`node-rank`, `nodes`, `devices-per-node`, `local-rank`, `world-size`,
`leader-address`, `leader-port(<name>)`, and the derived `dp-start-rank`,
`dp-local` and `dp-size`; and `own-address`, where the machine a process runs
on is itself reached. They are **named references**, like `model.layers`,
never arithmetic in the tree. The shell arithmetic of §1 Layer 2 is exactly
what `dp-start-rank` removes. A new engine whose bootstrap needs a variable
outside this set is kernel growth.

**Typed references.** A value that may be a reference comes from a closed set
of roots — `model.<fact>`, `settings.<neutral-name>`, `var:<launch-variable>`,
`role:<package-role>` — and is checked by `names:` like any other name. A
field that accepts one is typed `integer | reference`.

**Transports carry their wiring as data:** `requires: {ports, resources:
{<substrate key>: n}, capabilities, shm, nic-per-device: nearest | any}`,
with `rendered-as` per substrate. The probe publishes which NIC is nearest
which device, so `nearest` is a lookup, and drivers apply the fragments
without knowing what RDMA is.

**Shared stores.** A store several deployments use — a cluster-wide KV pool —
is its own `stores/` record with an owner, per-tenant quotas and an impact
list (who is flushed by a change). A deployment's keep **references** it
(`store:`) and never owns it.

### 4.6 Open vocabularies and closed kernels: who executes each name

A name is open only if an engine, or an operator pool, executes it. A name
the gateway, walker, checker or control plane executes belongs to a **closed
kernel**, and adding a member is a spec release.

| Vocabulary | Executor | Open or closed |
|---|---|---|
| work kinds, payload types, parallel axes, precisions, platforms, partition profiles, neutral settings, codecs | engine | **open** — a record edit |
| scorers and filters | an operator pool behind one neutral `Score`/`Pick` contract, reached through the one `remote-scorer` gateway plugin; or a scorer the gateway already has, by `rendered-as` | **open** |
| per-request values: vote, answer extraction, confidence threshold, width allocation, reward | an operator pool (work kinds `combine`, `extract`, `signal`, `allocate`, `score`) | **open** |
| per-token conditions (stop when confidence falls below *s*) | an engine plugin, given its parameter per request | **open** |
| transports | engine connector, plus the transport record's wiring | **open** |
| level names, device classes | records | **open** |
| route control kinds and slots (`cancel`, `until`, `width`, `combine`, `accept`, `warmup`, `let`) | walker | **closed**: route kernel |
| hand-off dispatch (`sequential-forward`, `concurrent-rendezvous`, `consumer-only`) and value sources (`literal`, `minted`, `member`, `from-response`) | walker | **closed**: dispatch kernel |
| condition atoms (one name compared with a literal, or with another name of the same type and scope) | walker, controller, gate | **closed**: AD-16 atoms |
| control-cadence statistics (`share`, `mean`, `percentile`, `rate`, `count`) | observer, through `check.aggregate` | **closed** |
| laws (`at-least-quantile`, `target-track`, `step-bounded`, `follow-ratio`) | controller | **closed**: law kernel |
| change verbs and their call shapes | engine agent, reconciler | **closed**: verb kernel |
| admission algorithms (`queue-depth`, `token-budget`, `concurrency`, `shed-by-class`) | gateway | **closed** |
| launch variables | substrate drivers | **closed** |
| relation atoms for `must-hold` (§5.3) | checker | **closed** |
| API surfaces (doc 101 §4.11j `serves`) | walker adapters | **closed** |
| prefix-hash algorithms | scorer, only where no engine reports hashes | **closed** |
| cadence values | everyone | **closed** (§4.3) |

The left column is where architectures differ. The kernels on the right are
where *machinery* differs, and they are small on purpose. Every kernel member
has a fixture that needed it, under AD-16's discipline.

### 4.7 Fields the survey needed

The fifteen field families the 47 survey rows needed before they composed.
Each has a default that leaves every older deployment's meaning unchanged
(E-3). Where the adversarial reviews changed a family, the right-hand column
says how.

| Family | Fields | Facet | Example need | As revised here |
|---|---|---|---|---|
| A1 | `change.moves: <keep>`; `in-flight: drain \| migrate \| abort`; `drain-within` | time | carrying KV across a change; draining a long session | `migrate` is token replay unless a record lists `kv-move` (§6.7) |
| A2 | `stale-at-most` on keeps and hand-offs; non-zero makes answers `approximate` | retention | caches allowed to lag | unchanged |
| A3 | hand-off `over` as an ordered list; `on-failure`; `packed-as`; `via`; `overlap` | assignment | KV over RDMA, then TCP; fp8 dispatch | `on-failure: recompute` only where legal (§6.2) |
| A4 | `runs-on.devices[].needs` over device facts; `quota`; per-alternative `cluster` | resources | AMD compute partitions, MIG profiles, spot capacity | facts, never device names |
| A5 | `unit.operates-at: {power-cap, clock}` | resources | power-capped serving | unchanged |
| A6 | `unit.formed: at-start \| per-request`; routing `picks-together` | resources, routing | units formed per request | unchanged |
| A7 | `unit.modes`: named alternative layouts | resources | elastic expert parallel, a `degraded` layout | plus `unit.members` for heterogeneous units (§5.4 (2)) |
| A8 | `bound-at` on mutable fields; replaces `unit.may-change-live` | all | role switch vs per-request role | single source (§4.4) |
| A9 | route `combines-by`, `cancels-rest`, `until`, `width` | work | voting, early cancellation, adaptive width | became the closed route slots plus operator pools (§4.6, §12 price 4) |
| A10 | `realised-by` (lowering) | assignment | an agent op served below the agent | one relation in the IR (§7.3) |
| A11 | routing `filters`, `picks`, `orders-by`, `sticks-by`, `when-the-picker-is-down`, `served-first`, `shares-fairly-by`; `callers.<class>` | routing | gateway policy declared once | per caller class (§6.8) |
| A12 | keep `forgets` per request class; `home` | retention | cache lifetimes per class | `home` drives keep edges (§4.2) |
| A13 | revision `holds-if`, `keeps-previous-for`, `finish-within`, `on-stall`, `when-superseded`, `mirrors-to`, `migrate`, `pins`; plus `restores`, `sessions`, `plan` | time | live agg → disagg with rollback | §8 |
| A14 | one record shape with token metadata | records | plugins, substrates, transports, render targets | §4.5 |
| A15 | `pool.restarts`; `replicas.<p>.on-signal-loss`; `kept-warm.as`; `change.blocks-scaling` | resources, time | restart budgets, metric loss, warm pools | every one carries its action (AD-101) |

Three further fields came from the reviews, not the survey:
`unrendered-allowed: never | best-effort` on every schema field (§6.3),
`splits-traffic.by: share | tenant | workspace` (§6.11) and
`when-bounds-conflict` (§8.7).

---

## 5. Architecture packages: a new architecture is a catalogue entry

### 5.1 What a package is

A package is a host-only catalogue entry,
`catalogue/packages/<name>/<version>/package.yaml`, with a `fixtures/` folder
beside it. A published `name@version` is **immutable**: publishing it again
with a different digest is refused. A deployment pins it by digest, as a
workspace pins a bundle.

| Part | What it is | Checked by |
|---|---|---|
| `roles` | the names the package uses in place of pools | names |
| `shape` | a **partial deployment** over the six facets, written with roles. Lists a deployment may extend are **name-keyed maps** (`hand-offs.<name>`, `tiers.<name>`, `modes.<name>`). `shape.changes` lists the change **verbs** the package allows, never their costs | the deployment schema |
| `fill-in` | typed holes, `[{path, type, needed-when}]`. A hole is never a sentinel string inside a value | `serving/a-package-left-unfilled` |
| `requires` | capability tokens per role | capability resolution (§6.2) |
| `must-hold` | relation atoms over record facts (§5.3) | the checker's fixed atom set |
| `decided` | the doc 101 §4.10 entries the package leaves `free` or `tuned`, each `tuned` or `derived` one naming a law-kernel member | rule 37; one writer |
| `pays-when` | `{freedom: [device-class \| layout \| batch-size \| precision], between: [roles]}` — doc 101 §6.8's overlap–freedom law, typed. The planner and optimiser read it; nothing enforces it | schema |
| `status` | `released`, `service` or `research` — doc 101 §4.8's three words | a `research` package checks and is never bound |
| `fixtures/` | a deployment that uses the package and checks; the expected IR digest; a measurement plan; for any claim about answers, an equivalence harness | `pact check` on publish |

**A package never writes** `answers` (derived by rule 15), `costs` or
reversibility (read from the resolved engine record), or `bound-at` (single
source, §4.4). A package that carried a cost figure would be a figure with no
measurement behind it on the hardware it ends up on.

### 5.2 How packages compose

```yaml
# catalogue/deployments/dsv3-pd/deployment.yaml — abridged; figures illustrative
uses:
  - { package: pd-split,      version: 2, digest: "sha256:…", roles: { readers: prefill, writers: decode } }
  - { package: wide-ep,       version: 1, digest: "sha256:…", roles: { experts: decode } }
  - { package: kv-tiers,      version: 1, digest: "sha256:…", roles: { home: decode } }
  - { package: draft-verify,  version: 1, digest: "sha256:…", roles: { writers: decode } }
  - { package: graph-capture, version: 1, digest: "sha256:…", roles: { target: [prefill, decode] } }
cluster: site-a
pools:
  prefill: { models: [deepseek-v3], runs-on: { devices: [{ class: H200-SXM }] } }
  decode:
    models: [deepseek-v3]
    runs-on: { devices: [{ class: H200-SXM }] }
    settings: { spec.method: mtp, compile.graphs: full-decode-only }
replicas:
  pools: { prefill: { at-least: 2, at-most: 8 }, decode: { at-least: 1, at-most: 4 } }
  devices-at-most: 256
promises: { first-reply-within: 2s, per-word-under: 60ms, statistic: p95 }
```

The merge, in order:

1. Each package's `shape` is instantiated with its role binding. A role bound
   to several pools applies to each. There is no wildcard.
2. Shapes merge **by key**. Maps merge by key; the keyed lists merge by their
   key — `chooses-by` by `scorer`, `then` by `{from, to}`, `changes` by
   `does`, `decided` by path.
3. Two packages that set one key to different values is an error naming both
   (`serving/two-packages-set-one-field`). This is doc 101's rule 5, one
   writer, applied to packages.
4. The deployment merges last. It may write only `fill-in` paths, `decided`
   paths and keys no package sets
   (`serving/a-package-field-written-outside-fill-in`). It cannot null out a
   package's key.
5. On a package upgrade, `serving/a-package-field-masked-by-the-deployment`
   warns and lists what the new version added that the deployment's own keys
   hide.
6. The merged document is checked as one whole deployment, and every derived
   may-edge must have a completion (§4.2).

A variable count is never a repeated block: it is `unit.parallel`,
`replicas` or a fork's `width`. A fixed but different number of stages is two
package versions. If one family's versions pass a published threshold, a
bounded `repeat` with a literal count is reopened as a recorded decision.

**The acceptance fixture** is the deployment above: five packages, zero
hand-merged fields (§15, test 4).

### 5.3 Relation atoms

`must-hold` is written only with these. The **fact names** are record tokens
and open; the **atoms** are closed.

| Atom | Holds when |
|---|---|
| `same: {fact, across: [roles]}` | the fact is equal across the roles |
| `within: {roles, level}` | the roles share one instance of a containment level |
| `bounded: {of, to, within}` | the ratio of two counts stays inside bounds |
| `compatible: {artefact, with: role}` | the artefact's `compiled-for` matches the role's platform, build and model |
| `divides: {axis, fact}` | a parallel axis divides a model fact |
| `at-least: {quantity, from: fact}` | a count is at least a fact |
| `listed: {token, in: role}` | the role's engine record lists the token |

A cluster's levels are a **containment graph**, not a ranked list: a record
writes `contains:` edges between open level names, and `within` asks "do A
and B share an instance of level L", never "is L below M". NVLink domains
spanning trays, rails and tori are not trees.

### 5.4 Worked packages

Every figure is illustrative. Engine-facing names are the engine's own,
checked against records. No package carries a cost.

**(1) Prefill/decode disaggregation — `pd-split@2`**

```yaml
description: Prompts and answers on separate pools; the KV cache is handed off once per request.
roles: [readers, writers]
shape:
  work:
    read-prompt:  { kind: prefill, counted-in: tokens }
    write-answer: { kind: decode,  counted-in: tokens, hands-on-every: step }
  pools:
    readers: { can-run: [read-prompt], runs: [read-prompt] }
    writers: { can-run: [write-answer], runs: [write-answer] }
  route:
    starts-at: read-prompt
    then: [{ from: read-prompt, to: write-answer, returns: none, bills: prompt }]
    answers-from: write-answer
    chooses-by: [{ scorer: kv-transfer-cost, at: writers }, { scorer: load }]
    when-the-picker-is-down: refuse      # load or random picks are illegal on a multi-hop route
  hand-offs:                             # completes the derived cut edge readers → writers
    kv: { from: readers, to: writers, every: request, over: [nvlink, rdma, tcp], how: pull, on-failure: fail }
  changes: [{ does: rebalance-pools }, { does: replace-role }]
fill-in:
  - { path: pools.readers.models, type: model-name }
  - { path: pools.writers.models, type: model-name }
  - { path: pools.readers.runs-on.devices, type: device-request }
  - { path: pools.writers.runs-on.devices, type: device-request }
  - { path: replicas.pools.readers, type: count-range }
  - { path: replicas.pools.writers, type: count-range }
requires:
  readers: [work-kinds.prefill, hand-off-protocol.kv]
  writers: [work-kinds.decode, hand-off-protocol.kv]
must-hold:
  - same: { fact: model.fingerprint, across: [readers, writers] }
  - bounded: { of: readers, to: writers, within: [0.25, 4] }
decided:
  replicas.ratio: { how: tuned, law: follow-ratio, steered-by: [queue-wait.readers, queue-wait.writers] }
pays-when: { freedom: [device-class, layout, batch-size], between: [readers, writers] }
status: released
```

- Payload compatibility (layout, dtype, block size, tokenizer) is derived on
  the cut edge's port types (§4.4). The package does not assert it.
- `returns` and `bills` say what each hop sends back and what it meters, so a
  request's prompt tokens are metered once, not once per pool.
- **A role move is not routing.** vLLM logs `kv_role='kv_both'` as deprecated
  with its NIXL connector and refuses it with prefill-context or pipeline
  parallelism (read from vLLM
  `vllm/distributed/kv_transfer/kv_connector/v1/nixl/connector.py:110-151`);
  SGLang's role switch needs an idle instance and a failed rebuild is fatal
  (read from SGLang `python/sglang/srt/disaggregation/role_switch.py:48-51`);
  no live switch was found in TensorRT-LLM (**INFERRED** from its serve
  command fixing the role at launch). So `replace-role` is a unit replacement
  by default (§8.1), and rebalancing prefill against decode is a count change
  inside `bounded`.
- The connector — NIXL pull, NIXL push, Mooncake, SGLang's bootstrap — is the
  engine record's business (§6.6). The package does not name one.

**(2) Attention–FFN disaggregation — `afd-split@1`, `status: research`**

A hand-off every layer means neither side can take a step without the other.
Failure, rollout and scaling are one domain. So this is **one heterogeneous
unit**, not two pools.

```yaml
status: research                 # no hit for it in the vLLM, SGLang or TensorRT-LLM trees read
roles: [model-servers]
shape:
  work:
    generate: { kind: decode, hands-on-every: step }
  pools:
    model-servers:
      can-run: [generate]
      runs: [generate]
      unit:
        members:                   # one unit: one fails-as, one rollout, one count
          attenders: { runs-part: attention }
          ffn:       { runs-part: ffn }
        fails-as: unit
  hand-offs:                       # completes the derived unit edge attenders ↔ ffn
    activations: { within: model-servers, between: [attenders, ffn], every: layer, over: [nvlink, rdma], overlap: micro-batch }
fill-in:
  - { path: pools.model-servers.unit.members.attenders.devices, type: count }
  - { path: pools.model-servers.unit.members.ffn.devices, type: count }
requires: { model-servers: [unit-members.attend-ffn, payloads.activations] }
must-hold:
  - within: { roles: [model-servers], level: scale-up-domain }
pays-when: { freedom: [device-class, batch-size], between: [attenders, ffn] }
```

The deployment checks today and is never bound until an engine record lists
`unit-members.attend-ffn` at `plugin` or `stable` exposure. A renderer whose
target has only leader and worker roles refuses it (§9).

**(3) Wide expert parallelism — `wide-ep@1`**

```yaml
roles: [experts]
shape:
  work: { generate: { kind: decode, hands-on-every: step } }
  pools:
    experts:
      can-run: [generate]
      runs: [generate]
      unit: { in-step: layer, fails-as: unit }
      runs-on: { keep-together: { level: rack, mode: pack } }
  hand-offs:                       # completes the derived unit edge from axis ep
    dispatch: { within: experts, every: layer, over: [nvlink, rdma], packed-as: fp8 }
  changes: [{ does: rebalance-experts }, { does: resize-unit }]
fill-in:
  - { path: pools.experts.unit.parallel.dp, type: count }
  - { path: pools.experts.unit.parallel.ep, type: count }
  - { path: pools.experts.unit.modes.degraded.parallel, type: parallel-layout, needed-when: { record-lacks: verbs.resize } }
requires: { experts: [parallel-axes.ep, parallel-axes.dp] }
must-hold:
  - divides: { axis: ep, fact: model.routed-experts }
decided:
  pools.experts.settings.experts.placement: { how: tuned, law: step-bounded, steered-by: [expert-load-skew] }
status: released
```

- The device count comes from the record's axis relations. Where `ep`
  occupies the same ranks as `dp`, `dp: 32, ep: 32` is 32 devices, not 1024
  (**INFERRED** for vLLM from its parallel config).
- `packed-as: fp8` resolves to a codec token. If that token is `lossy: yes`,
  rule 15 makes the path `approximate` and the gate runs.
- vLLM has elastic expert parallel (read from vLLM
  `vllm/config/parallel.py:434`). Where a record lacks `verbs.resize`, the
  `degraded` mode is reached by a unit replacement.
- An engine's own expert balancer registers as the writer of
  `experts.placement` in the writer table, and takes the unit's lease (§8.7).

**(4) Speculative decoding — `draft-verify@1`**

```yaml
roles: [writers]
shape:
  work:
    draft:  { kind: draft,  hands-on-every: step }
    verify: { kind: decode, hands-on-every: step }
  pools:
    writers: { can-run: [draft, verify], runs: [draft, verify] }   # one pool: no cut edge; the loop is walked: no
  route:
    starts-at: verify
    then: [{ from: verify, to: draft }, { from: draft, to: verify }]
    rounds: [{ work: draft, at-most: settings.spec.drafts-per-round }]
fill-in:
  - { path: pools.writers.settings.spec.method, type: setting-value }
  - { path: work.draft.model, type: model-name, needed-when: { setting: spec.method, is: draft-model } }
requires: { writers: [work-kinds.draft, settings.spec.method] }
decided:
  pools.writers.settings.spec.drafts-per-round: { how: tuned, law: step-bounded, within: [1, 8], steered-by: [acceptance-rate] }
status: released
```

- `answers` is derived: `verified` while acceptance is strict. A relaxed
  acceptance setting is a record token with `lossy: yes`.
- `serving/a-tuned-range-that-changes-answers` refuses a `decided` range that
  contains a value rule 15 classes worse than the revision, unless the whole
  range is the configuration that was gated.
- `rounds.at-most` is a structural bound typed `integer | reference`, not an
  AD-101 ceiling.
- That a draft model shares the target's tokenizer is not asserted: it is
  invariant V19 on the derived port between `draft` and `verify` (§7.4).
- A separate drafter pool would derive a cut edge at `step` cadence, which
  §4.3 refuses. A drafter on its own devices is a heterogeneous unit.

**(5) KV tiering and conversation reuse — `kv-tiers@1`**

```yaml
roles: [home]
shape:
  keeps:
    conversations:
      kind: kv
      tiers:
        device: { medium: device, scope: unit }
        host:   { medium: host, scope: node }
        nvme:   { medium: nvme, scope: node }
        remote: { medium: remote-pool, scope: cluster }
      forgets: { by: lease }
      found-by: prefix
      shared-as: dedup
      kept-apart-by: tenant
      home: home
      stale-at-most: none
  hand-offs:                       # completes the derived keep edge conversations → home
    reload: { from: conversations, to: home, every: turn, how: pull }
  route:
    chooses-by: [{ scorer: prefix-hit, keeps: conversations, weight: 4 }, { scorer: load }]
fill-in:
  - { path: keeps.conversations.tiers.host.holds, type: bytes }
  - { path: keeps.conversations.tiers.nvme.holds, type: bytes }
  - { path: keeps.conversations.tiers.remote.store, type: store-name, needed-when: { tier-used: remote } }
requires: { home: [keeps.kv, kv-tiers.host, kv-tiers.nvme, connectors.offload, prefix-hash] }
decided:
  keeps.conversations.forgets.after:
    how: derived
    law: at-least-quantile
    inputs: [expects.turns.gap]
    quantile: p95
    because: "a hit must outlive the gap between turns (doc 101 §5.1)"
status: released
```

- **Keys carry the state fingerprint** (§4.4). `valid-while` defaults to the
  whole fingerprint, not doc 101's `[weights, tokenizer]`, so a revision with
  a different fingerprint never reads another's entries
  (`serving/a-keep-shared-across-fingerprints`).
- The `prefix-hit` scorer reads engine-reported block hashes where the record
  lists KV events, and re-implements a hash only from the closed list.
- The tiers render onto vLLM's offload and KV connectors, SGLang's
  hierarchical cache, llm-d's KV manager or a Mooncake-style store, through
  record tokens. The package names none of them.

**(6) Graph capture — `graph-capture@1`, settings only**

```yaml
roles: [target]
shape:
  pools:
    target: {}
fill-in:
  - { path: pools.target.settings.compile.graphs, type: setting-value }
  - { path: pools.target.settings.compile.capture-sizes, type: count-list }
  - { path: pools.target.settings.compile.cache.artefact, type: artefact-name }
requires: { target: [settings.compile.graphs] }
must-hold:
  - compatible: { artefact: settings.compile.cache.artefact, with: target }
status: released
```

The vLLM record maps `compile.graphs` into `--compilation-config` at
`/cudagraph_mode`, with values `none`, `piecewise`, `full`,
`full-decode-only`, `full-and-piecewise` mapped to the engine's enum (read
from vLLM `vllm/config/compilation.py:164-174`). Capture is **authored as a
setting**; the captured graph appears in the IR only as an L6 observation
keyed to that setting (§7.1). `bound-at: start` comes from the record, so a
change of capture sizes is a unit replacement, and the compile cache is an
artefact the air-gapped bundle carries.

**(7) Diffusion — `staged-diffusion@1` and `@2`.** `@1` is doc 101 §9's
single-pool image deployment and binds today. `@2` moves the image decoder
to its own pool, on a CPU class, with a `latents` cut edge. It is `status:
research` until an engine record lists `payloads.latents` with a hand-off
protocol: stable-diffusion.cpp passes tensors between steps only through its
own graph scripting language (read from stable-diffusion.cpp
`docs/dgl.md:1-10`). An engine plugin that implements the stage contract
(§6.6) is the T2 path that brings `@2` into scope.

**(8) Speech — `streaming-asr@1`**

```yaml
roles: [listeners]
shape:
  work:
    listen: { kind: transcribe, counted-in: seconds, hands-on-every: chunk }
  pools:
    listeners: { can-run: [listen], runs: [listen] }
  route:
    starts-at: listen
    api: realtime
    sticks-by: session
  keeps:
    audio-state: { kind: stream-state, forgets: { by: lease, after: 30s }, kept-apart-by: caller }
fill-in:
  - { path: route.admits.sessions-at-most, type: count }
requires: { listeners: [work-kinds.transcribe, api.realtime] }
status: released
```

A voice agent stays three deployments and one agent (doc 101 test 40). The
checker refuses a `drain-within` below the load's session-length p95 on a
`sticks-by: session` pool unless the change declares `in-flight: abort`.

**(9) An agent graph pushed down — `served-vote@1`.** This is doc 101 §7.4's
`pact:loop/answer-more-than-once`, lowered.

```yaml
roles: [writers, extractor, voter]
shape:
  work:
    attempt: { kind: decode }
    extract: { kind: extract }       # an operator pool, e.g. "the boxed answer"
    vote:    { kind: combine }       # an operator pool: majority, weighted, confidence-weighted
  pools:
    writers:   { can-run: [attempt], runs: [attempt] }
    extractor: { can-run: [extract], runs: [extract] }
    voter:     { can-run: [vote], runs: [vote] }
  route:
    starts-at: attempt
    then:
      - { from: attempt, to: extract, together: { shares: prefix } }
      - { from: extract, to: vote, waits-for: { until: all-or-decided } }
    answers-from: vote
fill-in:
  - { path: route.then.attempt-extract.together.width, type: count }
  - { path: pools.extractor.engine, type: engine-name }
  - { path: pools.voter.engine, type: engine-name }
requires: { writers: [keeps.kv.found-by.prefix], extractor: [work-kinds.extract], voter: [work-kinds.combine] }
status: service
```

- The agent's workflow stays the source of meaning. The lowering is a
  rewrite record (§7.5) with an eval-gate obligation.
- **Meters and Origin are conserved.** Each attempt's usage reaches the run
  record in the units of the agent's ceilings, and each attempt's output
  carries `model` origin (invariants V14, V15). The fixture: the same suite
  and the same ceilings trip on the lowered and unlowered forms.
- `until: all-or-decided` asks the voter, through the stage contract's
  `decided` flag. The walker computes nothing.

**(10) A run-time rule without an expression language — `confidence-vote@1`.**
Run some warm-up traces, set a threshold from their confidence, stop later
traces whose sliding-window confidence falls below it, then vote with
confidence weights. This is the shape of the published confidence-cancelled
voting technique, and of doc 101 §10 price 4.

```yaml
roles: [writers, threshold, voter]
shape:
  work:
    trace:     { kind: decode }
    threshold: { kind: signal }      # operator pool: s from the warm-up traces' confidence
    vote:      { kind: combine }     # operator pool: confidence-weighted, with a floor
  pools:
    writers:   { can-run: [trace], runs: [trace] }
    threshold: { can-run: [threshold], runs: [threshold] }
    voter:     { can-run: [vote], runs: [vote] }
  route:
    starts-at: trace
    then:
      - { from: trace, to: vote, together: { let: { s: threshold } } }
    stops-when: { setting: stop.confidence-below, value: "let:s" }
    answers-from: vote
fill-in:
  - { path: route.then.trace-vote.together.width, type: count }
  - { path: route.then.trace-vote.together.warmup, type: count }
  - { path: pools.threshold.engine, type: engine-name }
  - { path: pools.voter.engine, type: engine-name }
requires: { writers: [settings.stop.confidence-below, payloads.token-confidence] }
status: service
```

- The per-token test runs **in the engine**, as a plugin token with a request
  parameter. The walker passes `s` as a request setting.
- The threshold and the vote run **in operator pools**. The walker forks,
  counts warm-up completions, calls the threshold operator, threads `s`,
  joins and calls the voter. Tree-search width allocation is the same
  pattern with an `allocate` operator.
- No arithmetic is in the tree, the walker or the control plane. The price
  is one hop per request to each operator (§13 R11).

---

## 6. Components and their interfaces

### 6.1 The component map

| Id | Component | Reads | Sole writer of | Never |
|---|---|---|---|---|
| C1 | spec store (git) | — | catalogue trees, revisions, locks, stored render plans, gate verdicts | holds runtime state |
| C2 | checker and capability resolution (`pact check`) | catalogue, records, lock | diagnostics, resolved tokens, refusals | reads a load or a measurement |
| C3 | compiler and planner | checked deployment, lock, cluster facts, calibration, observed IR | PACT-IR, render plans, op DAGs, ranked proposals | binds; applies |
| C4 | renderers, one per target | IR slice, render-target record | phase-tagged object ops, `unrendered`, `carried-by`, refusals, the mode chosen | applies anything; drops a field silently |
| C5 | reconciler, with a **fault lane** at highest priority | revisions, observed state | the global op DAG's execution, leases, fencing generations, drift events | sits on a request path |
| C6 | substrate drivers and probes | substrate API | reservations, `probed.yaml`, launch variables | types a fact by hand |
| C7 | engine agent: a **sidecar** (lease, fencing, watchdog, routed-request liveness) and an optional **in-engine half** (verbs over a local socket) | engine record, op requests, the fence object | engine control calls, `describe`, metrics | outlives its lease; trusts a generation given before a restart |
| C8 | gateway: L1 edge, L2 picker, **route walker**, stream relay, API adapters, the `remote-scorer` plugin, tenant salt | routes, scorer records, operator pools | the per-request pick; traffic splits when it is their writer | changes a deployment; computes a run-time value |
| C9 | bounded controller: a **count lane** (sole writer of counts) and a **tuner lane** (sole writer of `tuned` values, by law-kernel members) | named metrics, bounds, laws | counts; tuned values | writes outside the revision's bounds or across an answer class |
| C10 | observer and calibrator | metrics, traces | `measurements/`, calibration records, equivalence records, drift-watch results | publishes a prediction as a figure |
| C11 | eval gate | bound-workspace set, reachable-model set, suites, pinned judge models | verdicts keyed by digest | approves a change whose closure includes its own judge |
| C12 | optimiser service | IR, calibration, the proposal ledger | proposals: spec patches with a base revision | applies anything; writes a non-`tuned`, non-`free` field without its owner's merge |
| ART | artefact stager and mirror | lock, artefact records | staged images, weights, caches, eval sets; bundle verification | fetches across an air gap; deletes what a live revision's `keeps-previous-for` still needs |
| OP | operator pools | stage-contract requests | per-request values | — they are ordinary pools of engines |

**Code that exists once and does not change per architecture:** the walker,
the C7 sidecar, the C5 planner and executor, the C9 laws and the C2 rules.
Each has a record listing which kernel members it implements, and each is
versioned and rolled out like an engine (§8.7).

### 6.2 Checker and capability resolution (C2)

`pact check` stays static. Anything quantitative is a report from C3 or C10
(doc 101 §3). Decoding is **strict**: an unknown field, op or token refuses;
nothing is ignored.

```
resolve(token, key = (engine@build, platform-plugin@version, device-class, connector@version, parallel-layout), site-policy)
  -> { exposure, source, requires[], costs, cannot-combine[], lossy, rendered-as{target: …} }
   | Refusal{ fact, wanted, available, action }
negotiate(deployment, lock) -> { per pool: resolved tokens } | [Refusal]
confirm(pool, describe-output) -> ok | Refusal          # on start; a record is never trusted alone
```

**No component branches on an engine name**, only on resolved tokens. A
`baseline` record decides nothing and reports what it would have decided
(doc 101 §4.11e).

New rules, beside doc 101 §8's:

| Rule | Refuses |
|---|---|
| `serving/a-package-left-unfilled` | a `fill-in` the deployment did not fill |
| `serving/a-package-field-written-outside-fill-in` | a deployment write to a key a package sets |
| `serving/two-packages-set-one-field` | two packages giving one key two values |
| `serving/a-package-field-masked-by-the-deployment` (warning) | what a new package version added that the deployment hides |
| `serving/a-must-hold-atom-failed` | a relation atom that does not hold, naming the atom |
| `serving/a-derived-edge-with-no-completion` | a may-edge with no completion and no record default |
| `serving/pools-joined-below-request-cadence` | a step or layer edge across pools |
| `serving/a-token-at-an-exposure-this-site-refuses` | `dev-flag`, `internal-hook`, `deprecated` or `plugin` where site policy forbids it |
| `serving/bound-at-wider-than-the-engine` | a narrowing that widens |
| `serving/an-unrenderable-required-field` | a `never` field the chosen target cannot carry and no thin piece carries |
| `serving/a-tuned-range-that-changes-answers` | a `decided` range whose worst value is a worse answer class than the revision's |
| `serving/a-live-write-to-topology` | a change verb that writes `runs`, `can-run`, `work`, `models` or `unit.members` |
| `serving/a-keep-shared-across-fingerprints` | a shared tier without fingerprint keys |
| `serving/a-fallback-the-route-cannot-survive` | a `load` or `random` picker fallback on a multi-hop route; `on-failure: recompute` where the receiver cannot run or fit the producer's work |
| `serving/a-cost-without-provenance` | a cost figure with no `source:`, and any cost in a package |
| `serving/a-shift-before-its-gate` | an op DAG that routes traffic to an answer-worsening revision before its dark gate |
| `serving/a-drain-shorter-than-a-session` | `drain-within` below the session p95 on a sticky pool |
| `serving/fetches-at-start-unknown-offline` | `fetches-at-start: unknown` on a site with `egress: none` |
| `serving/a-feature-this-profile-lacks` | a feature needing a component the site's profile does not run |
| `serving/a-promise-below-what-a-bound-agent-needs` | a deployment promise weaker than a caller class needs, reported in agent terms |
| `serving/a-mirror-without-a-tenancy-match` | a `mirrors-to` or replay whose target lacks the source's `kept-apart-by` or `data-stays-in` |
| `serving/a-change-that-judges-itself` | a change whose closure includes the gate's judge or runner, unless a second pinned judge is named |

A diagnostic reads as every PACT diagnostic does:

```
error: 'readers' and 'writers' both run on vllm@0.21 with connector nixl@0.6, and that
  record lists neither a stage contract nor a hand-off protocol for 'kv'.
  --> catalogue/deployments/qwen-14b-pd/deployment.yaml:3:5
  fix: Install the engine plugin that implements the stage contract, or add a
       'hand-off-protocol.kv/<connector>' entry to catalogue/engines/vllm.yaml with its source.
  rule: serving/a-derived-edge-with-no-completion
```

### 6.3 Compiler and renderers (C3, C4)

> **Built, 2026-12-21.** The compiler's lower half is the resolved deployment
> (`pact_loader::serving::resolved`, printed by `pact compile`), and the
> renderers are the crate `pact-render`, run by `pact render`. The contract
> below holds as sketched; the record it reads, the harness's rules and the
> seven targets built are in §17.11.

The compiler lowers in this order: checked spec and lock → IR L2–L4 and R →
`assign` → one slice per target → render plans. The compiler build is in the
lock, so recompiling a locked revision is deterministic.

```
describe() -> render-target record:
    modes[]            # native | staged | sidecar, each with the IR node, edge and field types it carries
    co-writers[]       # backend controllers and the fields each touches
    rollout-coupling   # all-workers | per-component | per-role
    limits[]           # e.g. a multi-node update is a recreate
render(ir-slice, lock, mode) -> { ops[]: {object, target, phase: build | verify | shift | retire, disturbs: [units]},
                                  unrendered[], carried-by[], refusals[], disabled-co-writers[] }
observe(objects) -> observed IR slice { generation, per unit: revision, role, mode, drained;
                                        config generation per gateway replica; split shares; co-writer state }
```

- **A renderer never applies anything.** It returns phase-tagged ops; only
  C5 composes one DAG across targets (§8.2).
- **`unrendered-allowed: never | best-effort` on every schema field.**
  `never` covers every failure policy (`on-failure`, `on-signal-loss`,
  `when-the-picker-is-down`, `in-flight`, `on-stall`, `on-lease-expiry`), every
  tenancy and residency field (`kept-apart-by`, `data-stays-in`, the salt),
  `answers`, `holds-if`, `blocks-scaling`, `splits-traffic` and the fencing
  contract. A `never` field the target cannot carry refuses the render unless
  a thin piece carries it, listed in `carried-by` (the walker, C7 or C9).
  **No backend default survives rendering.** This sharpens doc 101 §6.6:
  `unrendered` is a report only for fields whose absence cannot change an
  answer, a tenancy boundary or a failure.
- **Co-writers.** The renderer disables, or takes ownership of, each backend
  controller that would write a field it renders — a target's own planner or
  autoscaler, native canary routing, an event-driven scaler's fallback — and
  C5 verifies each stays disabled on every `observe`.
- **Modes are a declared output.** The planner ranks targets by how much
  stays native and lists what each mode loses. "Compiles to X" never silently
  becomes "uses X as a pod launcher".
- **Render legality** is in §7.3.

### 6.4 Engine agent (C7) and the verb kernel

The same verbs whether or not the engine has a plugin API. The sidecar half
always exists: it holds the unit's lease, reads the current generation from
the fence object on every restart, runs the watchdog, and checks liveness by
a routed synthetic request on the intended revision. The in-engine half,
where an engine allows one, exposes verbs on a local socket.

A record maps each verb to one **call shape**, from a closed set:
`http(method, path, body-pointers)`, `http-then-poll(status-pointer,
until-value)`, `file-replace-then-reload(path, reload-call)`, `signal(name)`,
`restart`. A verb that fits no shape is `unsupported`, and the change falls
back to a unit replacement.

| Verb | Cadence | Precondition | If pre-empted | On lease expiry | Reversible |
|---|---|---|---|---|---|
| `describe` | on start | — | abort-safe | — | — |
| `drain`, `resume` | control | none; drained | abort-safe | `resume` | yes |
| `replace-role` | control | per record; default realisation is a unit replacement | completes, or `poison-unit` | `hold` | from the record; `unknown` means no |
| `kv.export`, `kv.import` | request, turn | equal port types and equal fingerprint | abort-safe | — | — |
| `kv.events` | stream | — | — | — | — |
| `weights.update` | control | drained, or the record lists in-place | `poison-unit` | `hold` | only while the previous artefact is staged |
| `memory.release`, `memory.resume` | control | idle | abort-safe | `resume` | yes |
| `adapters.load`, `adapters.unload` | control | slots free | abort-safe | `hold` | yes |
| `resize` | control | the record lists elastic for that axis | `poison-unit` | `hold` | to the previous `modes` entry |
| `rebalance-experts` | control | the record lists it | `poison-unit` | `hold` | yes |
| `step.hook` | step, layer | in-engine only | engine-defined | — | — |
| `metrics` | scrape | — | — | — | — |

Every verb a record lists names its precondition, its failure semantics, what
happens if it is pre-empted or its lease expires, and whether it can be
undone, each with `source:` or `unknown` — otherwise it is refused as a change
target (doc 101 test 20). `unknown` reversibility is `no`. A pre-empted
`poison-unit` verb marks the unit unroutable and replaces it at its own
revision. **Fencing on native endpoints** is by construction: the sidecar is
the endpoint's only control caller, enforced by network policy, and fencing
is claimed for PACT-initiated operations only.

### 6.5 Engines reached through their own seams

The request's third point — engines are reached through their plugin APIs —
holds unevenly. What each engine offers decides where its C7 half lives and
which tier a new capability costs.

| Engine | Plugin seam | Live control | In-engine C7 half | Not available |
|---|---|---|---|---|
| vLLM | entry-point groups `vllm.general_plugins`, `vllm.platform_plugins`, `vllm.endpoint_plugins` (read from vLLM `vllm/plugins/__init__.py:20,25,32`); KV connectors by factory or module path (read from vLLM `vllm/distributed/kv_transfer/kv_connector/factory.py:31`, `vllm/config/kv_transfer.py:110`) | sleep and wake, prefix-cache reset, adapters, weight update, elastic EP scale, mostly behind development flags | a `general_plugins` entry with its own socket. Endpoint plugins may not load under the Rust frontend (**INFERRED** from vLLM `vllm/envs.py:596-602`) | `role-per-request` is `deprecated` |
| SGLang | entry-point groups `sglang.srt.platforms`, `sglang.srt.plugins` and a hook registry over any dotted function (read from SGLang `python/sglang/srt/plugins/__init__.py:28-29`, `python/sglang/srt/plugins/hook_registry.py`) | role switch (idle only), weight update, memory release, adapters, cache backend attach | hooks at exposure `internal-hook`, bound to an exact build | — |
| TensorRT-LLM | no entry-point loader found (**INFERRED**); a KV connector by module and class (read from TensorRT-LLM `tensorrt_llm/llmapi/llm_args.py:3806-3831`) | `/release_memory`, `/resume_memory`, `/update_weights` (read from TensorRT-LLM `tensorrt_llm/serve/openai_server.py:1984-2011`) | none: sidecar only | `step.hook`; a live role switch |
| llama.cpp | none (compiled) | slot save and restore on one host, adapters, metrics (read from llama.cpp `tools/server/README.md`) | none | drain (gateway only), sleep, role; no cache salt, so `kept-apart-by: tenant` renders as one instance or slot per tenant, or refuses |
| TEI, Triton, OVMS | none | Triton model load and unload; OVMS config reload | none | most control verbs |
| a custom engine behind Dynamo | Dynamo's unified-backend worker contract (read from Dynamo `docs/fern/pages/developer-guide/advanced-customizations/writing-custom-backends/writing-unified-backends.md:1-40`) | per that contract | a **per-target C7 variant**, listed in the Dynamo render-target record | — |

**Where only a fork would do**, the package stays `status: research` until a
seam exists. The tracked seam is an upstream **stage executor**: one entry
point an engine calls per step that a plugin may replace. §13 Q2 records
whether to propose it upstream or carry it as a plugin family.

### 6.6 The stage contract and the hand-off dispatch kernel

Every multi-hop router read carries per-engine and per-connector code (§1
Layer 2). Three hand-off protocols exist for prefill/decode alone: vLLM's
NIXL pull is sequential, with the producer's response object copied into the
consumer's request; vLLM's Mooncake connector is concurrent, with per-rank
bootstrap facts; SGLang mints a shared bootstrap room. This document closes
the gap in two layers.

**Target — the stage contract (T2, once per engine).** One call per stage; a
small **opaque hand-off token** threaded from one stage to the next; the
heavy payload moved out of band by the engine's own connector. It is modelled
on llm-d's generic stage step (read from llm-d inference scheduler
`pkg/coordinator/steps/omni_stage.go`). An engine plugin implements it once;
the walker then forwards one opaque blob and never parses
`kv_transfer_params` or a bootstrap room. Operator pools implement the same
contract, with a `decided` flag for joins. **Recommendation:** propose this
neutral envelope to the vLLM, SGLang and TensorRT-LLM connector APIs.

**Bridge — the hand-off protocol map (data in the engine record).** Until an
engine implements the stage contract:

```yaml
# in catalogue/engines/vllm.yaml, per connector and version
hand-off-protocol:
  kv/nixl-pull:
    dispatch: sequential-forward
    producer-request:
      set: { /max_tokens: { literal: 1 }, /kv_transfer_params/do_remote_decode: { literal: true } }
    copy: { from-response: /kv_transfer_params, to-request: /kv_transfer_params }
    on-producer-failure: fail-consumer
  kv/mooncake:
    dispatch: concurrent-rendezvous
    consumer-request:
      set:
        /kv_transfer_params/remote_bootstrap_addr: { member: bootstrap-addr }
        /kv_transfer_params/remote_engine_id: { member: engine-id }
    member-facts:
      bootstrap-addr: { probe: /query, pointer: /bootstrap_addr, per: dp-rank }
      engine-id: { probe: /query, pointer: /engine_id, per: dp-rank }
```

```yaml
# in catalogue/engines/sglang.yaml
hand-off-protocol:
  kv/sglang-bootstrap:
    dispatch: concurrent-rendezvous
    both-requests:
      set:
        /bootstrap_room: { minted: u63 }
        /bootstrap_host: { member: host }
        /bootstrap_port: { member: port }
    on-producer-failure:                 # no producer-to-consumer failure notice exists, so the walker aborts
      abort-consumer: { http: { method: POST, path: /abort_request } }
```

The **dispatch kernel**: three members (`sequential-forward`,
`concurrent-rendezvous`, `consumer-only`), value sources (`literal`,
`minted: uuid | u63`, `member: <fact>`, `from-response: <pointer>`), JSON
pointers, and `on-producer-failure` call shapes. That is a fixed set of
moves, not an expression language.

- The checker refuses a derived cut edge whose engines have neither a
  stage-contract token nor a protocol-map entry for the resolved connector.
- **Conformance fixture:** one `pd-split` deployment renders against
  NIXL-pull, NIXL-push, Mooncake and SGLang records with **zero walker diff**
  (§15, test 6).
- A connector whose protocol fits none of the three members is kernel growth,
  counted.

### 6.7 Substrate drivers, hardware and site profiles (C6)

```
describe() -> SubstrateCapabilities{ gang, levels (containment graph), sharing, preemption-notice,
                                     in-place-resize, live-state-move, node-provisioning, max-walltime,
                                     launch-variables[], time-sync, egress, opaque }
probe() -> facts for clusters/<c>/probed.yaml, including which NIC is nearest which device
fit(unit, runs-on, memory demand) -> Fit | Fit{unknown} | Refusal{fact, wanted, available, action}
reserve(gang, fencing-token, wait-at-most) -> Reservation       # all or nothing; the capacity check IS this call
stage(lock-bundle) / start(unit, launch-variables) / observe(unit) / update(unit, in-place?)
drain(unit, within) / stop(unit) / release(reservation)
attach(unit, transport requirements) / move-state(from, to, kept, realisation) / repartition(device, profile)
```

Guarantees: a fencing token on every mutating call; gang atomicity; refusal
as data; telemetry off by default (D17). **Memory fit is a fixed sum** over
the parts a pool holds (`uses-part`) and its keeps, read from the `memory`
records; unknown demand is `Fit{unknown}`, which goes to doc 101 §4.11f's
ladder. There is no per-architecture formula. `move-state` is `replay`
(token replay, with a recompute cost) unless an engine record lists
`kv-move`.

**Hardware is data, not driver branches.** A device class is a named bundle
of facts in the cluster record, and a pool asks for facts
(`runs-on.devices[].needs`), so the tree never names a machine and the same
package runs on another vendor's devices when the facts hold.

| Difference | Where it lives | Evidence that it differs |
|---|---|---|
| device-visibility variable | the platform plugin's record | read from vLLM `vllm/platforms/cuda.py:267-269`, `rocm.py:644-647`, `xpu.py:126-128` (separate sparse clone of the platforms folder) |
| collective backend | the platform record (NCCL; RCCL through the NCCL API; XCCL on Intel GPUs; gloo on CPU) | read from vLLM `vllm/platforms/rocm.py:645`, `xpu.py:127`, `cpu.py:124` |
| partitions (MIG profiles; AMD compute and memory partitions) | `sharing` facts and partition profiles; `repartition` cost is a fact | **INFERRED** from vendor documentation |
| switchless scale-up (Gaudi's on-die RoCE) | link classes in the containment graph, not a level rank | **INFERRED** from vendor documentation |
| fp8 variants (`fnuz` vs OCP) | precision tokens with `lossy` and `exact-by` | **INFERRED** |
| CPU instruction sets (AMX, AVX-512, SVE) and NUMA | device facts; levels below `node` | probed from `/proc/cpuinfo` |
| unified host–device memory (edge boards, Apple silicon) | `shared-with-host` memory fact | probed |
| platform-specific capability claims | the five-part capability key (§4.5) | read from vLLM `vllm/platforms/interface.py:238-243` |

A mixed pool across vendors is doc 101 §4.11n's `alternatives: mix`: it
renders as two units, promises what its slowest group can keep, and its
answer class is `exact-up-to-numerics`, so the smoke subset runs.

**Substrates.**

| Substrate | What the driver does | What it cannot do |
|---|---|---|
| Kubernetes | renders through a render target (§9) | — |
| Slurm | one job per pool unit; a heterogeneous job only when a unit must co-start; `keep-together` as switch constraints; **rotate before walltime** (a unit replacement with overlap, scheduled by C5 from `max-walltime`); `reserve` with `wait-at-most`, whose expiry is an `on-stall` trigger; endpoints published through a gateway endpoints file (read from llm-d inference scheduler `docs/discovery.md:363-366`) | live count changes without requeue |
| bare metal and VMs | systemd units or containers; C5 runs its own reconcile loop; endpoints file for discovery | **the plane is not thin here** (§6.9) |
| managed endpoints | L1 only: rate, quota, retries, fallback | pools, retention and hand-offs are `unrendered` or refused; `answers: unpinned` unless a dated version is pinned |

**Site profiles.** A `profiles/` record lists which components a site runs;
the checker refuses features that need one it lacks.

| Profile | Runs | Refused without the missing component |
|---|---|---|
| **edge** — one box, air-gapped | C1 and C2 offline, a systemd driver, C7 sidecar, one single-binary gateway with the walker, local C10 | `tuned` decisions (no tuner lane); `approximate` changes unless a local suite and judge exist; multi-pool hand-offs over RDMA |
| **site** — one cluster | all of §6.1 except fleet-wide optimisation | cross-cluster proposals |
| **fleet** | all | — |

**Air-gapped (D17).** The lock yields a **bundle manifest**: images, plugins,
weights, compile caches, tokenizer files, eval sets, judge models and
signature roots. `pact bundle` builds and verifies it offline. At an
air-gapped site, a T2 capability is image plus record plus signature plus
bundle import; an engine whose record says `fetches-at-start: unknown` is
refused on an `egress: none` site; the mirror refuses to collect an artefact
a live revision may still roll back to.

### 6.8 Gateway, route walker and portable policy (C8)

The renderer's unit is the **L1 + L2 pair**: an edge gateway that applies
caller policy, and a picker that chooses an endpoint.

- **L1 carries caller policy**, declared once per caller class and rendered
  onto any gateway family by `rendered-as` in the gateway record.
- **L2 carries the routing facet**: filters, scorers, pick, admission (a
  closed kernel).
- **The scorer contract** is realised as one PACT `remote-scorer` plugin per
  gateway family, shipped once, with a latency budget. A new scorer is then an
  operator pool. This is needed because scorers in the llm-d family are
  compiled in and registered by name (read from llm-d inference scheduler
  `pkg/epp/framework/interface/plugin/registry.go:57`).

```yaml
# catalogue/deployments/qwen-14b-pd/deployment.yaml — the callers half; figures illustrative
callers:
  interactive:
    rate: { per-minute: 600, burst: 50, counted-by: token-bucket, counted-per: tenant }
    retries: { at-most: 2, waits-at-most: 2s, after-first-word: no }
    falls-back-to: [qwen2.5-7b-instruct]
    falls-back-when: { error-rate: { over: 1m, statistic: share, more-than: 5% } }
    breaks-after: 5
    screened-by: prompt-injection-screen
    served-first: yes
    shares-fairly-by: tenant
  batch:
    rate: { per-minute: 60, counted-by: fixed-window, counted-per: tenant }
    served-first: no
```

`rate`, `retries`, `falls-back-to` and `screened-by` are doc 101 §4.11j's.
New here: `counted-per`, `after-first-word` (no retry once a stream has
started), `falls-back-when` and `breaks-after` (one AD-16 atom each),
`served-first`, `shares-fairly-by`, and three not shown — `blocks`,
`mirrors-to`, `meters`. **Ownership:** the agent owns outcomes and the
platform owns mechanisms, one author per quantity. An agent's `feel:
interactive` derives `callers.<its own class>.served-first`, never a
deployment-wide value. Per-call limits stay the agent's `limits:` (doc 101
§4.11j, R61).

**The route walker** is fixed code with a versioned record. It implements
only:

- control kinds: sequence, condition (one atom), fork with `width` and
  `warmup`, join with `until`, loop with `rounds.at-most`;
- the slots `cancel`, `until`, `width`, `combine`, `accept`, `let` — each holds
  one condition atom over named values, or a reference to an operator pool
  that returns the value;
- the dispatch kernel (§6.6), the stream relay for `chunk` cadence, and the
  API-surface adapters;
- per-edge composition: `returns: stream | final | none`,
  `bills: prompt | completion | all | none`, and `answers-from: <work>`.

Its `describe` lists the IR versions, control kinds, slots, dispatch members
and API surfaces it implements; a renderer refuses a route the walker cannot
carry.

**Walker invariants.**

- A multi-hop request carries one revision id. Every hop picks only members
  of that revision, or members with an equal state fingerprint
  (`pairs-within: revision | fingerprint`).
- `when-the-picker-is-down` on a multi-hop route is `refuse`,
  `aggregated-members-only` (members whose `runs` covers every hop) or
  `queue`. On a GIE InferencePool, `refuse` renders as `FailClose` and a
  single-hop `any-member` as `FailOpen` (read from GIE
  `api/v1/inferencepool_types.go:169-179`); anything else is carried by the
  walker or refused.
- **Prefix scoring** reads engine-reported block hashes where the record
  lists KV events; otherwise it asks the engine's own hash endpoint; only as a
  last resort does it hash, with an algorithm from the closed list and the
  tenant salt on both sides.

**`splits-traffic` has one writer.** The renderer either renders it natively
— Gateway API `HTTPRoute` backend weights — with the walker passing through,
or disables the native canary and lets the walker write it. On AIBrix the
walker is honestly a hop in front: AIBrix's native canary is a header
contract, off by default (read from AIBrix
`pkg/plugins/gateway/gateway.go:96-98`), and its external selector names one
pod, not a prefill/decode pair.

### 6.9 The thin control plane: gaps only

| Gap | Why no target fills it | The piece that fills it |
|---|---|---|
| a route with arbitrary work kinds | targets route agg/disagg only, or key on three role names, or have fixed slots (§1 Layer 2) | the walker, reading the IR route |
| per-connector hand-off protocols | every router codes them | dispatch kernel and protocol maps (§6.6) |
| typed live operations with preconditions | every target equates change with a rollout | C5 planner and executor (§8) |
| ratio bounds between pools | per-pool autoscalers act independently | C9 count lane |
| fencing across components | none | fence object, leases, admission webhook (§8.7) |
| eval-gated revisions | none | C11 and release |
| non-Kubernetes substrates | the orchestrators read are Kubernetes-only | C6 drivers and C5 |

**The non-Kubernetes plane is not thin.** On bare metal and VMs, C5 and C6
also do placement, supervision (delegated to systemd or Slurm), health,
discovery and endpoint publication. That is an orchestrator, and the phases
say so (§14, phase 3b).

### 6.10 Measurement, calibration and signals (C10)

1. One trace identity spine runs from the agent's step through the gateway
   and pool to the engine (doc 101 §7.3), including per-attempt usage for
   pushed-down agent operations.
2. Iteration time is fitted per `(work kind, device class, layout)` and
   written as calibration records with `harness:`, `sample-size:` and the
   envelope `planned-for`.
3. **Signals are not a new record family.** A control-cadence condition is a
   `check.aggregate` use (`spec/kernel.yaml`): a named metric from an engine or
   gateway record, a closed statistic (`share`, `mean`, `percentile`, `rate`,
   `count`), a typed `over` duration and one of PACT's condition words. A new
   statistic is admitted one at a time against a named fixture, under AD-16.
4. **Per-request values are not signals.** They come from an engine plugin or
   an operator pool. C10 never sits on a request path.
5. **Equivalence records** are the evidence an `exact` claim needs:
   greedy-decode token identity on a fixed prompt set at a declared harness,
   plus logit-distance bounds.
6. **Drift watch** for `unpinned` managed endpoints: a canary subset of the
   suite on a schedule.
7. Outside the envelope, figures are reported, not promised (doc 101 §6.10).

### 6.11 Eval gate and release (C11)

Doc 101 §7.1's gate is kept and made precise. **A verdict is keyed** by
`(revision digest, bound-set digest, suite digests, judge digests)`; a change
to any part invalidates it.

| Trigger | Gate |
|---|---|
| the derived answer class worsens; `models` change; compute precision changes; a fallback model is added | full suite, **dark** — against built, unrouted pools, before any traffic |
| a routing or admission change alters the **set of models reachable** by a bound workspace, or the condition choosing among them (a split across models, a cascade threshold, `served-by` order) | full suite on the new mix |
| `exact-up-to-numerics`: device class, platform, layout, kernel-relevant settings, engine build | smoke subset |
| the first binding of a package or package version | smoke subset |
| a workspace newly bound to a model, or a changed suite | that key's run; until it passes, that binding is served only by revisions whose verdict covers it, or refused |
| a managed endpoint that is `unpinned` | treated as approximate for binding; drift watch |
| re-weighting among members with equal model and fingerprint; counts; placement within one device class | none |

- A hold names the failing workspaces. **Reports are scoped:** each
  workspace's owner sees its own cases; others see `{workspace: held}`.
- A hold may pin the failing workspaces to the previous revision while others
  advance, with `splits-traffic.by: workspace`, routed by caller identity at
  L1.
- **A workspace that cannot vouch** — no suite, or fewer cases than the
  site's minimum — never passes a gate by having nothing to fail. An
  approximate revision holds, or applies only to a split that excludes that
  workspace's callers, and its author sees one diagnostic in agent terms:
  *your agent is served by a model that may change answers; add `must-pass:`
  to take part.*
- **The judge is outside the change.** Judge models and the runner are pinned
  to a revision outside the change set.
- At an air-gapped site the eval sets and judges are in the bundle.

A serving revision rolls out through PACT's release service and Wait (doc 101
§7.2). A **rollback** is a revision with `restores: <revision>@<digest>`
(§8.4).

---

## 7. The graph IR, and the optimiser it is built for

> **Amended, 2026-12-21.** The owner split the IR in two (§17.9). Checking,
> diffing and rendering use a **resolved deployment** — packages merged,
> capabilities resolved, edges derived, pools assigned, stable ids — built in
> phase 2. The levels below (L0 to L6, the lowering relation, choice nodes) are
> the **optimiser IR**, built later on top of the resolved deployment. Phases 0
> and 1 build neither.

PACT-IR is a **compiled artefact, not a kind** (AD-10). C3 builds it; its
digest is a cache keyed by `(spec digest, lock digest)`. Because the lock pins
the compiler build and every record, recompiling a locked revision gives the
same IR and never creates a revision. What a rollback re-applies is the
**stored render plan**, not a recompile (§8.4).

The IR carries an IR version and a version per op namespace (`serving/`,
`agent/`, `plugin:<name>/`). A consumer — walker, renderer, reconciler — that
meets an IR version or op its `describe` does not list refuses the revision.

The request's fourth point is that every layer — kernels, engine, routing,
orchestration, agents — is a graph of its own. The IR is where that becomes
literal: one node and hyperedge vocabulary at every level, one lowering
relation between levels, and one way back to the spec.

### 7.1 Levels

| Level | Holds | Its status in the IR | Comes from |
|---|---|---|---|
| L0 agent | **references** to workflow steps, `together` / `waits-for`, tool calls, loops and cache boundaries, as `(canonical path, workspace digest)` — never copies of `canonical.json` | referenced | the workspace tree |
| L1 call | one model call: prompt shape, tools, expected tokens and media, the stable prefix | derived | `pact demand` and traces (doc 101 §5.1) |
| L2 route and gateway | caller policy per class, scorers, route edges over work, slots, operators | declared | `callers`, `route` |
| L3 deployment | work nodes, pools, keeps, the three edge families, collectives | declared | `deployment` and packages |
| L4 engine | engine instances, unit members, settings, connectors, plugins, step hooks | constrained | records and settings |
| L5 model compute | layers, experts, attention and FFN blocks | observed | the model row's `parts`, the engine's `describe` |
| L6 kernel | kernels, captured graphs, capture sizes | observed | profilers, calibration |
| R resource | devices, links, containment levels | probed | `probed.yaml` |
| O observed | an `observe()` slice of L2–L4 and R, with `source: observed` | observed | renderers, C7, C6 |

L5 and L6 are observed, not authored: a CUDA graph is captured by an engine
because a setting asked for it, so the optimiser's lever at those levels is a
setting, a record or an artefact (§7.5), never a hand-written kernel graph.

### 7.2 Nodes, hyperedges, identity

```yaml
# IR fragment: prefill/decode at L3 — shape only; the IR is JSON on disk
nodes:
  - id: "dep/qwen-14b-pd#work/read-prompt"
    sig: "sha256:…"
    level: L3
    op: flow.ask
    kind: prefill
    ports:
      in:  { type: tokens, cadence: request }
      out: { type: kv, attrs: { layout: paged, dtype: bf16, block-size: 16, model-fingerprint: "…", tokenizer: "…" }, cadence: request }
    demand: { compute: unknown, memory: { device: { value: 31 GiB, provenance: { calibrated: "cal/…" } } } }
    answers: exact-up-to-numerics
    provenance: { spec: "deployment.yaml:7:3", package: "pd-split@2#sha256:…" }
  - { id: "dep/qwen-14b-pd#pool/readers", level: L3, op: actor.composite, engine: "vllm@0.21" }
hyperedges:
  - { id: h1, kind: dataflow, family: cut, pins: { src: work/read-prompt, dst: work/write-answer }, cadence: request }
  - { id: h2, kind: within-domain, pins: { members: [pool/readers, pool/writers] }, level: scale-up-domain }
  - { id: h3, kind: collective, family: unit, pins: { members: [pool/experts] }, shape: all-to-all, cadence: layer }
```

| Element | Rule |
|---|---|
| identity | every node has a **stable id** (spec path plus role binding) and a separate **content signature**. Measurements attach by both, so they follow a node across revisions and an optimiser can learn across its own proposals |
| `op` | **one op table**: each IR op is a row of `spec/kernel.yaml`, with ports and interfaces as extra columns, or a namespaced plugin op `plugin:<name>/<op>` a record registers |
| ports | a payload type with typed attributes, and a cadence from §4.3. Compatible when type and attributes are equal, or an enforcer node sits between |
| hyperedge kinds | `dataflow` (with `family: cut \| keep \| unit`), `control` (sequence, condition, fork, join, loop), `collective`, `shares` (one device, one budget), `within-domain` (two or more pins), `budget`, `shares-prefix` |
| interfaces | Placeable, HasPorts, HoldsState, Scalable, Changeable, Routable, Renderable, Observable — **columns of the op table**, not a registry. A renderer's `describe` lists the interfaces it implements |

### 7.3 One lowering relation, alternatives, costs, legality

**`realised-by`** links a node at any level to the set that realises it at
any lower level; skipped levels are recorded as empty. Each lowering carries:

- `obligation`: `exact`, `refines-within ε`, or `approximate`;
- `assumes`: the facts it relies on;
- `trace`: links both ways;
- `meters` and `origin`: how Allowance meters and Origin labels map across it.

**Alternatives.** A **choice node** is an or-node over candidate lowerings.
The chosen index is a `decided:` entry, so it has a home in the spec and one
writer.

**Costs.** Every node and edge carries a demand vector — compute, memory per
tier, bandwidth per link class, latency, money per hour, energy — and every
figure carries provenance: `measured` with a harness, `calibrated` with a
record, `predicted` with a model and its fidelity, or `unknown`.

**Budgets.** A promise split over the L1→L3 path is one `decided:` entry per
slice of the promise.

**The prompt-cache edge.** A `shares-prefix` hyperedge joins AD-38's cache
boundaries at L0/L1 to L3 keeps with `found-by: prefix`. Its stability verdict
feeds `pact demand`'s `reuse` and the prefix scorer's salt.

**Render legality.** A node or edge renders on a target if the target record
lists its op and interfaces in the chosen mode, or if a **reference
decomposition** into listed ops exists. Decompositions are rewrite records —
data — never compiler code. Otherwise the element is `unrendered` (if
`best-effort`) or refused. A plugin op with no data lowering is **opaque**: it
renders only through its engine's settings and the compiler never decomposes
it.

### 7.4 Invariants

V1–V13 are the IR invariants the design study carried from published graph
IRs: links are re-derived after every rewrite, never copied; answer classes
are re-propagated; every field keeps one writer; and the rest. This document
adds six:

| Id | Invariant |
|---|---|
| V14 | Origin labels propagate across every `realised-by` |
| V15 | Allowance meters are conserved across every `realised-by`: per-attempt usage reaches the run record in the units of the agent's ceilings |
| V16 | `lift(lower(spec)) == spec`, and `lower(lift(ir))` is equivalent to `ir`, on every fixture |
| V17 | no route edge finer than `request` crosses pools |
| V18 | every may-edge has a completion |
| V19 | every port pair is type-and-attribute equal, or has an enforcer between |

### 7.5 Rewrites as data, the optimiser interface, and what a proposal is

A rewrite record holds only a match, a binding, the conditions under which it
applies, and **what it produces as a spec patch**. Every other fact is read
from the package and records it names.

```yaml
# catalogue/rewrites/decode-to-wide-ep.yaml
matches: { node: flow.ask, kind: decode, pool-has: { model.routed-experts: present } }
binds: { experts: matched.pool }
applies-when:                        # one-atom conditions over record facts and named metrics
  - { fact: model.routed-experts, more-than: 64 }
  - { metric: batch-size, statistic: percentile, at: p50, over: 1h, more-than: 128 }
produces:
  patch:
    uses: [{ package: wide-ep, version: 1, digest: "sha256:…", roles: { experts: "role:experts" } }]
fixtures: fixtures/                  # before and after graphs
```

`produces` is always a **spec patch** — a keyed merge on a deployment, a
record or settings patch, or a workspace pull request. An IR-only rewrite is
inadmissible, because nothing could roll it back or explain it. **Algorithms
are code; rules are data.** The optimiser's algorithms are deliberately not
specified here; its interface is:

| Op | Takes | Gives | Notes |
|---|---|---|---|
| `enumerate` | IR, rewrite records, package set | candidate rewrites with their bindings | `applies-when` filters |
| `propose` | IR, objective | ranked `{patch, base, predicted, fidelity, assumes}` | `predicted` names its model; it is never a figure |
| `cost` | IR and a patch | demand vector, transition cost from resolved records, risk | reads calibration |
| `measure` | a proposal | a measurement plan: load, harness, sample size; synthetic or consented traffic only | C10 runs it on a shadow or a split |
| `gate` | a proposal | the gates it needs: dark eval, smoke, a person, none | C11 and release decide |
| `accept` | proposal, measurements, gates | a revision in C1 by **compare-and-swap on the deployment head** against `base` | on mismatch: rebase; a three-way merge only on `tuned` and `free` fields; otherwise propose again |
| `explain` | an IR node or edge | spec `file:line` → IR → rendered object → metric | `pact explain` (doc 26) |

- **The objective is typed:** `{minimise: [cost | energy | devices |
  latency-term], subject-to: promises, weights: {…}}`, each term named.
- **Auto-accept only touches `tuned` and `free` fields.** Any other field
  becomes a proposal its owner merges.
- **The proposal ledger** keys each rejected or rolled-back patch by `(base
  fingerprint, patch digest, load envelope)` and backs off exponentially, so
  the optimiser does not flap.

**What a proposal is at each level.** This is how one optimiser reaches every
layer without ever writing a fact:

| Level | A proposal is | Merged by |
|---|---|---|
| L0–L1 | a workspace pull request: a cache boundary, an opt-in to a pushdown | the agent's owner |
| L2–L3 | a catalogue revision | auto-accepted for `tuned` and `free`; otherwise the field's owner |
| L4 | a settings or record patch, e.g. capture sizes | the platform team |
| L5–L6 | a settings patch, an artefact (a compile cache), or an input to an engine-plugin plan | the platform team |

The loop: `enumerate → propose → cost → measure → gate → accept`. Accept
always produces a revision. **The optimiser never writes a live field.**

### 7.6 Spec to IR

| Spec | IR |
|---|---|
| `work.<w>` | L3 node, op `flow.ask` |
| `pools.<p>`, `unit`, `unit.members` | L3 `actor.composite`; L4 engine-instance template with member sub-nodes; `assign` onto R |
| `keeps.<k>` | L3 node with tier sub-nodes; HoldsState; `store.*` ops |
| route `then` | `control` hyperedges between work nodes, request cadence or coarser |
| a derived edge and its completion | a `dataflow` hyperedge with its family; transport assigned on R |
| `runs-on.keep-together`, `shares-devices-with` | `within-domain`, `shares` |
| `chooses-by`, `admits`, `callers.<class>` | L2 nodes, Routable |
| route slots and operators | L2 nodes realised by an operator pool |
| `changes`, `revision` | Changeable annotations; the state and transition table |
| `promises` | `budget` hyperedges over L1→L3; slices in `decided:` |
| `decided` | per-field decision annotations; `free` and `tuned` are the optimiser's search space; choice-node indices |

---

## 8. Live change

Doc 101 §4.7 gave a deployment `change` and `revision`. This section says how a
new revision is reconciled live — role moves, re-sharding, cache moves,
aggregated to disaggregated and back — with rollback and the eval gate.

### 8.1 Change classes, and the diff that decides them

| Class | Touches | Executor | Gate (§6.11) |
|---|---|---|---|
| **R** routing | splits, scorers, a per-request role inside one pool | C8 hot reload, with config-generation acknowledgements | if the reachable-model set or the condition choosing among models changes |
| **A** admission | thresholds, queues, rates | C8 | as R |
| **C** count | replicas, ratio | C9 count lane | no |
| **E** engine, in place | sleep and wake, adapters, weights in place, elastic EP, expert rebalance | C7 through C5 | if `models`, compute precision or the answer class change |
| **U** unit replacement | template, start-bound settings, precision, KV tiers, re-shard, role change | renderer ops through C5 | if the class worsens; smoke if `exact-up-to-numerics` |
| **T** topology | `work`, `can-run`, `runs`, `models`, `unit.members` — aggregated ↔ disaggregated, adding a drafter, AFD | a C5 DAG of U, R and C | smoke always; full if the class worsens |
| **S** state move | carry KV across revisions; migrate requests | C7 and C6 `move-state` (replay unless `kv-move` is listed) | if `revision.migrate` is lossy |
| **P** platform | engine, plugin, walker or orchestrator upgrade; node faults; region moves | C5 fault lane, C6 | smoke when the engine build changes |

**The diff runs on observed state** — the O level of the IR — against the
target revision's IR, never revision N against N+1. In order:

1. Find the changed fields. The `bound-at` of each decides first: `request`
   → R or A; `live` → E or C; `start` → U.
2. Then, if `work`, `can-run`, `runs`, `models` or `unit.members` changed,
   the change is **T**: may-edges may change, so they are derived again.
3. Each op resolves against the locked records to the cheapest realisation
   they list, with costs from records only. A role change is U by default;
   never R, because a role is `runs`.

**What may change live.** Controllers, C9 and C7 verbs outside a revision may
write only resources fields, retention **values** and routing fields — the
ones that cannot add or remove a may-edge. A verb that writes `runs`,
`can-run`, `work`, `models` or `unit.members` is refused as a live change
(`serving/a-live-write-to-topology`); it must be a revision.

### 8.2 One planner, and where the gate goes

A surge plan — build new, shift, retire — needs spare capacity a full cluster
lacks. The planner is therefore one fixed search over primitive ops, written
once, whose inputs are data:

- **transition invariants** a package or revision declares, as relation atoms
  and named facts: at least one reader and one writer, the ratio bounded, the
  route consistent with `runs`, capacity at least the promises at
  `planned-for`;
- **pre- and post-conditions** of each op as named facts: `drained`,
  `runs-updated`, `route-updated`, `verified`, `reserved`;
- the target's `rollout-coupling` and each op's `disturbs` set;
- the revision's choice, `plan: surge | interleaved | refuse`.

It searches for an op sequence that keeps every invariant at every step. If
none exists within capacity it refuses, naming the invariant and the capacity
fact. Where a target's rollout coupling is wider than the plan allows — one
shared worker template rolls every worker — the renderer splits the change
into separate generations (one graph per pool) or refuses.

**Gate placement is typed.** If the class worsens or `models` change:
`build → verify → gate (dark) → shift`. The dark gate runs the bound suites
against built, unrouted pools; with no surge capacity the planner may build a
**reduced dark unit** (one replica) for evals only, or refuse. Otherwise the
gate is a measurement on the canary share. `serving/a-shift-before-its-gate`
refuses any other order.

**One DAG across targets.** C5 composes the ops of every renderer into one DAG
with phase tags. No `shift` precedes the `verify` of every object it routes
to, on any target. **`verify` means** a routed synthetic request succeeded on
the intended revision, and every gateway replica reports the new config
generation.

### 8.3 Aggregated to disaggregated, two ways

**Surge**, when spare devices exist:

```yaml
# revision r13 uses pd-split@2 where r12 used aggregated@1.
# The diff is T (runs changed). The class is exact-up-to-numerics, so the gate is smoke.
plan: surge
ops:
  - { id: o1, op: reserve, pools: [readers, writers], at: lower-bound }          # held from the first step
  - { id: o2, op: build-pool, class: U, pools: [readers, writers], after: [o1] }
  - { id: o3, op: verify, after: [o2], checks: [routed-request, hand-off-kv, gateway-acks] }
  - { id: o4, op: gate, after: [o3], gate: smoke-dark }
  - { id: o5, op: shift-split, class: R, after: [o4], to: { r13: 0.01 } }
  - id: o6
    op: shift-split
    class: R
    after: [o5]
    steps: [0.1, 0.5, 1.0]
    holds-if:
      error-rate: { over: 10m, statistic: share, less-than: 1% }
      first-reply-within: { statistic: percentile, at: p95, kept: yes }
    at-least-samples: 500
    when-unknown: hold                                                         # unknown never passes
  - { id: o7, op: retire, class: U, after: [o6], revision: r12 }
counts: { during-ramp: sized-by-share }
on-stall: restore-previous
finish-within: 2h
```

**Interleaved**, on a full cluster:

```yaml
plan: interleaved
step:                                # repeated until r12 has no units left
  - { op: drain, class: E, units: k, of: r12, in-flight: drain, drain-within: 60s }
  - { op: rebuild, class: U, units: k, as: [readers, writers], ratio: bounded }
  - { op: verify, checks: [routed-request, hand-off-kv, gateway-acks] }
  - { op: shift-split, class: R, by: capacity-share }
keeps-true:
  - "at-least-one(role:readers)"
  - "at-least-one(role:writers)"
  - "capacity-at-least(promises at planned-for)"
  - "route-consistent-with-runs"
k: largest-that-keeps-every-invariant
```

- During a ramp **C9 owns the counts of both revisions**, sizing each by
  share × demand within its bounds; the DAG writes only bounds and shares.
  `blocks-scaling` freezes only units under a lease, not the pool. A shift
  waits until C9 reports both pools at target.
- `holds-if` is a **map**, read as conjunction by PACT's convention. Its
  definitions are pinned in the lock. A step advances only after both its
  sample floor and its time floor are met.
- The split's executor is named per target: an `HTTPRoute` weight on the
  outer gateway, or the walker.

### 8.4 Preconditions, in-flight policy, rollback

Every op declares:

- **capacity** — a C6 `reserve()` with a fencing token, held from the first
  step; never a read, so no other deployment takes the devices in between;
- **in-flight policy** — `drain`, `migrate` (replay unless `kv-move` is
  listed) or `abort`, with `drain-within`;
- **transfer-failure policy** per hand-off — `fail`, `retry`, or `recompute`
  where legal;
- **reversibility** — from the resolved record, `unknown` meaning `no`. Any
  irreversible op on the path makes the planner require relaunch capacity;
- what happens if the op is pre-empted or its lease expires, from the verb
  kernel.

**Rollback.**

- A rollback is a revision with `restores: <revision>@<digest>`. It
  **pre-empts** any in-flight DAG, whatever `when-superseded` says, at
  rollback priority.
- **It skips the gate if and only if** the restored revision's stored verdict
  key still matches. Otherwise it is applied **and** flagged
  `ungated-rollback` to the release owner: an earlier gated state beats a
  known regression.
- **It is planned forward from observed state**, like any change. There is no
  reverse DAG, because a flush, a salt rotation, a role switch with no
  rollback or a lost in-place weight update cannot be reversed.
- **It re-applies the stored render plan** of the restored revision, and
  recompiles only if the target's API itself has moved.
- `keeps-previous-for` defaults to at least the gate's detection horizon (the
  `holds-if` window plus the slowest online signal), and the mirror keeps the
  artefacts that long.

### 8.5 Sessions, long runs and supersede

- `revision.sessions: drain-up-to <d> | migrate | end |
  re-pin-at-turn-boundary`, and the agent-level `pins-revision: run | turn`.
- Retirement waits for pinned sessions up to `finish-within`, then applies the
  declared policy, which counts against promises.
- A multi-hop request and a pinned session carry one revision id end to end.
- A newer revision supersedes an in-flight one per `when-superseded`; the new
  plan starts from observed state. Fixture: superseding at every op boundary
  of the plan in §8.3 converges.

### 8.6 The revision lock, record edits and drift

**The lock.** Every revision carries one: the digests of every record,
package, rewrite, render-target record, schema, compiler, renderer, walker and
statistic definition it resolved, plus `needs: {schema, walker-ir,
reconciler}` minimums. `pact check` resolves against it. A revision's identity
is `(spec digest, lock digest)`, and its applied render plan is stored with
it.

**A record edit never changes a running revision.** It makes the planner
propose N+1 for each dependent deployment, and N+1 goes through this section
like any change. The trace always names the revision that served.

**Drift.** C5 compares observed objects with the stored render plan. A
difference is an event, handled per field family by `on-drift: revert |
adopt-as-proposal | alert-only` — by default `alert-only` for counts and
`revert` for fields that carry meaning. An adopted value becomes a proposed
revision, never a silent change.

### 8.7 One writer, fencing, ordering, skew

| # | Rule |
|---|---|
| 1 | **One writer per field** — statically by rule 5 and the package merge; at run time by a writer table that lists PACT components, engine-internal tuners and disabled co-writers |
| 2 | **Layered ownership** — the revision writes bounds; C9 writes counts and tuned values inside them; the optimiser writes only through revisions |
| 3 | **Fencing** — C5 holds a lease; one fence object per deployment holds the current generation; every rendered object carries `pact/generation` in its own labels, never on its pods, which it would restart (§17.17); an admission webhook shipped with the thin plane rejects lower generations; writes carry version preconditions; C7 reads the generation on every restart. Claimed for PACT-initiated operations only |
| 4 | **One rollout per deployment at a time**, as a DAG; `restores:` pre-empts; newer revisions supersede per `when-superseded` |
| 5 | **Leases** per unit, taken in one global order by unit id, or all-or-nothing per op |
| 6 | **Priority:** fault > rollback > rollout > scaling > optimisation |
| 7 | **Ops are idempotent**, retried with the same op id |
| 8 | **Status and plans come from observation**, never from intent |
| 9 | **The data plane survives the control plane.** Gateways keep their split generation; engines keep serving; drained units resume on lease expiry; in staged or sidecar modes a local C9 with its own lease keeps scaling |
| 10 | **A fault replacement keeps revision and fingerprint.** The fault lane replaces a unit at the revision and fingerprint it was running, never at head and never across `platforms` or `compiled-for`. Another device class is a revision. Exhausting the restart budget of units under rollout is a `holds-if` hit and rolls back |
| 11 | **Infeasible bounds after a fault:** `when-bounds-conflict: [floors, ratio, ceiling]`, by default keeping the critical-path pool (decode) at its floor, with an event |
| 12 | **Time sync:** lease-based live operations are refused where `time-sync` is unknown; serving continues |
| 13 | **Version skew:** strict decoding everywhere; C5 leadership only for replicas meeting the head revision's `needs`; the walker versioned and canaried per gateway pool like any P-class change; a plugin pins its engine versions; mixed-version producer and consumer pools only when both list the same KV wire format, which the fingerprint carries |

---

## 9. Rendering onto Dynamo, AIBrix and the rest

> **Amended, 2026-12-21.** Phase 2 built these mappings as render-target
> records and renderers (§17.11). The clones were partly pruned between this
> draft and the build, and many files cited below are gone; each record cites
> what survives, line by line, and §17.11 says where the build departs from
> the tables below.

Every orchestrator is a render target. Field paths below were read in the
clones; the mapping choices are recommendations.

### 9.1 NVIDIA Dynamo (DynamoGraphDeployment, v1beta1)

**Native mode** applies only when every pool's work kinds fit Dynamo's
component types and every pool runs one engine from its backend list.

| PACT (IR L3/L4) | Dynamo | Read from Dynamo |
|---|---|---|
| one engine family | one graph per engine; `spec.backendFramework` is graph-wide | `deploy/operator/api/v1beta1/dynamographdeployment_types.go:77-80` |
| a pool running only prefill, only decode, or both | component `type: prefill`, `decode`, `worker` | `deploy/operator/api/v1beta1/common.go:30-42` |
| a unit's leader and workers | `roles[]`, leader and worker | `dynamocomponentdeployment_types.go:262`; `common.go:112-113` |
| counts, C9 the sole writer; Dynamo's planner and scaling adapter off and verified. `counted-by: outside` turns the adapter on and writes no count | `replicas` | `dynamocomponentdeployment_types.go:277-282` |
| `keep-together {level, mode: pack}` | `topologyConstraint.packDomain` | `dynamographdeployment_types.go:92` |
| a locality scorer for picking decode | `spec.experimental.kvTransferPolicy` — it does not choose a transport; `over` maps to engine connector settings | `dynamographdeployment_types.go:102-108` |
| scorers | Dynamo's KV router settings, per scorer `rendered-as`; anything else `unrendered` or refused | `docs/fern/pages/kubernetes/kv-aware-routing/gateway-api.mdx:52-58` |
| restart without a spec change | `spec.restart` | `dynamographdeployment_types.go:84` |
| launch and settings | pod template and env, from the record's `settings` and `launch` maps | — |
| rollout coupling | `all-workers`, listed in the target record (**INFERRED**: one shared worker template) | — |
| a unit replacement on a multi-node unit | a recreate: rolling update is supported only for single-node deployments outside Grove | `dynamographdeployment_types.go:142-145` |

**Staged mode.** A custom EPP configuration is forbidden from Dynamo runtime
1.5.0 (read from Dynamo
`docs/fern/pages/reference/kubernetes-api/dynamo-component-deployment.mdx:336-338`),
workers register through Dynamo's own discovery, and Dynamo's sidecar runtime
supports only vLLM, SGLang and TensorRT-LLM (read from Dynamo
`docs/fern/pages/developer-guide/knowledge-base/concepts/system-architecture/sidecar-backends.mdx:46-80`).
So a deployment outside native mode renders as:

- one aggregated graph per **request-cadence stage**, each with its own
  frontend and router;
- the PACT walker chaining the frontends through the stage contract, **in
  front of** Dynamo, not as its EPP;
- step- and layer-cadence edges across graphs refused;
- a custom engine through Dynamo's unified-backend contract, as a
  per-target C7 variant.

**Lost or limited, listed in the target record:** in the sidecar backends, no
embedding endpoints, no SLA planner, adapters on vLLM only, limited sleep and
wake; memory service, checkpointing and failover each need separate
integration (same file). Work kinds outside the enum, engines outside the
three, routes beyond aggregated and disaggregated, ratio bounds, and
non-Kubernetes substrates go to staged mode or another target.

### 9.2 AIBrix (StormService, RoleSet, PodAutoscaler)

| PACT (IR L3/L4) | AIBrix | Read from AIBrix |
|---|---|---|
| a deployment | one `StormService` with a RoleSet template | `api/orchestration/v1alpha1/stormservice_types.go` |
| a ratio pinned → Replica mode, scaling whole RoleSets; a ratio bounded → Pooled mode with C9 | `spec.mode` | `stormservice_types.go:36-37`, `:90-96` |
| a pool | one `RoleSpec`. **The `role-name` label is derived from work kinds** (`prefill`, `decode`, `encode`); any other kind gets no AIBrix routing and the walker carries it | `roleset_types.go`; `pkg/cache/cache_metrics.go:780-785` |
| a heterogeneous unit (AFD) | one RoleSet with N roles in one gang | `roleset_types.go:200-245` |
| `unit.pods`, `keep-together`, `drain-within` | `podGroupSize`, `topologyPolicy`, `RoleSpec.drain` | `roleset_types.go` |
| `rolls-out: pool-by-pool \| in-lockstep \| all-at-once` | `updateStrategy` Sequential, Interleave, Parallel | `roleset_types.go` |
| counts with a law | one PodAutoscaler per role whose **bounds** C9 rewrites, or none and C9 patches replicas | `api/autoscaling/v1alpha1/podautoscaler_types.go` |
| `splits-traffic` | Gateway API `HTTPRoute` weights over two StormServices; the native header canary disabled and verified | `pkg/plugins/gateway/gateway.go:96-98` |

**What AIBrix cannot express:** route semantics as data (algorithms are Go
code registered by name, `pkg/plugins/gateway/algorithms/pd.go:26-30`);
prefill/decode pairs through the external router, which names one pod
(`pkg/plugins/gateway/algorithms/external/protocol.go:83-85`); typed
hand-offs; multi-tier KV with a per-deployment backend; non-Kubernetes
substrates. **Fallback:** pools as roles, routing for other shapes by the PACT
walker **as a hop in front**, C9 the sole count writer, E-class ops through
C7.

### 9.3 The other targets

| Target | Mapping |
|---|---|
| **llm-d and GIE** | pools → InferencePools; scorers → in-process plugins by `rendered-as`, or the `remote-scorer` plugin to operator pools; the walker a trusted caller (read from llm-d inference scheduler `docs/coordinator_architecture.md:396-410`); hot reload carries R changes; `refuse` → `FailClose`, single-hop `any-member` → `FailOpen` |
| **KServe** | pools → `LLMInferenceService` (two pools through its prefill section, read from KServe `pkg/apis/serving/v1alpha2/llm_inference_service_types.go:111-125`; more pools through several services and the walker); engine flags through its config layering; `ServingRuntime` as an image only |
| **Ray Serve** | pools → deployments with placement groups; the walker as an ingress deployment |
| **Kubernetes itself** (no serving operator) | a pool whose unit is one pod → a `Deployment`; a pool that answers calls → a `Service`; a unit of several pods refused; the rest carried by `pact`'s pieces |
| **LWS** | a unit → a leader and worker template; `fails-as: unit` → `RecreateGroupOnPodRestart` (read from LWS `api/leaderworkerset/v1/leaderworkerset_types.go:454-455`); `restarts` → `maxGroupRestarts`; heterogeneous members refused |
| **Slurm** | §6.7 |
| **bare metal** | C6 starts engines under systemd; C5 runs its own reconcile loop; an endpoints file for discovery |
| **managed endpoints** | L1 only; `answers: unpinned` unless a dated version is pinned; drift watch |
| **gateways** (Envoy AI Gateway or agentgateway with a GIE picker; LiteLLM- or TensorZero-family proxies with a router) | L1 caller policy and L2 pick by `rendered-as`; weighted `HTTPRoute` backends for splits; the walker, the salt and typed fallbacks carried by the thin plane |
| **OME** | not a target here; evidence that device classes belong in a record, not a manifest |

---

## 10. Scenarios and failures: who detects, who decides, who acts

| Scenario | Detects | Decides | Acts | Fallback |
|---|---|---|---|---|
| engine crash in a tensor-parallel gang | C7 watchdog, C6 `observe` | C5 fault lane (`fails-as: unit`) | C6 restarts the gang **at its own revision and fingerprint**; C8 removes its members | restart budget → `holds-if` hit during a rollout, else alert |
| engine hung but alive | C7 routed synthetic request | fault lane | mark unroutable, replace | alert |
| KV transfer fails mid-hand-off | engine connector | the completion's `on-failure` | `fail` or `retry`; `recompute` only where the receiver can run and fit prefill | named metric; `breaks-after` at L1 |
| KV fingerprint mismatch across revisions | C7 handshake, key namespace | refuse the hit or the pair | recompute, or route within the revision | `fail` where recompute is illegal |
| cache forgets before the next turn | C10, hit rate against `expects.turns.gap` | C3 report; the `derived` law | a planner proposal | doc 101 test 13 |
| decode starved by prefill | C10 | C9 within `bounded` | C9 writes counts | a unit replacement if counts are at their bounds |
| out-of-band write (a person, a native planner, another autoscaler) | C5 drift against the stored plan | `on-drift` | revert, adopt as a proposal, or alert | alert |
| picker down | C8 health | `when-the-picker-is-down` | single hop: `any-member`; multi-hop: `refuse`, `aggregated-members-only`, `queue` | `FailClose` |
| control plane lost mid-DAG | — | §8.7 rule 9 | data plane holds; drained units resume; local C9 scales | C5 resumes from observed state |
| supersede or rollback mid-DAG | C5 observe | observed diff; `restores:` pre-empts | plan forward | hold and page |
| a record or package edited | C2 lock diff | planner proposes N+1 per dependent | §8 | running revisions unchanged |
| a tuned value would cross an answer class | C2, statically | refuse, or gate the whole range | — | — |
| a required field cannot be rendered | C4 | refuse, unless a thin piece carries it | — | switch target or mode |
| a render half-applied across targets | C5 global DAG | the phase rule | build → verify → shift | `half-applied` status with an owner and `on-stall` |
| gateway replicas disagree on config | config-generation acknowledgements | `verify` fails | hold the shift | re-apply |
| full cluster, topology change | C5 capacity | interleaved plan | step-wise drain and rebuild | refuse, naming the invariant |
| optimiser on a stale base | C1 compare-and-swap | rebase | — | drop; ledger back-off |
| two deployments race for capacity | C6 `reserve` | ordered leases | — | — |
| long session against retirement | C8 sessions | `revision.sessions` | re-pin at a turn boundary, or drain up to *d* | declared abort |
| spot preemption notice | C6 | fault lane | drain within the notice; migrate by replay, or abort | on-demand replacement |
| Slurm walltime | C5 timer from `max-walltime` | `rotate-before-walltime` | a unit replacement with overlap | `on-stall` |
| an FP8 swap changes answers | C2 derives `approximate` | C11 dark gate | release holds; recommends the previous revision or a per-workspace split | doc 101 test 10 |
| a route change changes answers (split across models, cascade threshold) | C2 reachable-model diff | C11 | gate | previous route |
| a workspace with no suite, on an approximate change | C11 | cannot vouch | a split that excludes its callers, or hold | agent-level diagnostic |
| a new binding after the verdict | C2/C11 key mismatch | C11 | run the new key | serve only from covered revisions, or refuse |
| a regression seen only in production | `holds-if`, user signals | `restores:` | rollback, gate-exempt if the key matches | `ungated-rollback` flag |
| a new engine build breaks a plugin's ABI | C2 `versions`, C7 `describe` | refuse, or plan a restore | — | — |
| air-gapped site, artefact missing | `pact bundle`, ART | C5 refuses before any U or T op | — | D17 |
| engine fetches at start behind `egress: none` | C2 `fetches-at-start` | refuse | — | — |
| mirror would collect a rollback artefact | ART retention check | refuse the collection | — | — |
| time sync unknown | C6 `describe` | refuse lease-based live ops | serving continues | — |
| mixed NVIDIA and AMD pool | C2 `platforms`, `compiled-for` | C3 `alternatives: mix` | C4 renders two units | promises its slowest; smoke gate |
| a fault replacement would cross revision or class | fault lane | same revision and fingerprint only | replace | a revision through §8 |
| a `poison-unit` verb pre-empted | C7 | fault lane | mark unroutable, replace | — |
| bounds infeasible after a fault | C9 | `when-bounds-conflict` | keep the critical-path floor | event |
| managed-endpoint model drift | C10 drift watch | C11 | fall back by `holds-if` | alert |
| tenant data in a shadow or a gate report | C2 mirror rule, C11 scoping | refuse, scope | — | — |
| one deployment flushes a shared store | C2 store impact list | the store's owner | the proposal lists who is flushed | — |
| the walker lacks a control kind a route needs | C4 against the walker's `describe` | refuse the render | — | walker canary |
| load outside the envelope | C10 against `planned-for` | report only | C12 may propose | doc 101 §6.10 |
| region failover with `data-stays-in` | C8, C10 | the cluster's region rule | refused across regions, allowed within one | — |

---

## 11. What the reviews found, and what each finding forces here

The first draft of this design went to four adversarial reviews — one trying
to break the no-code line, one trying to break the system under failure, one
reading every claim about an upstream system against its code, and one
reading the spec and IR against PACT's own rules. They returned 119 findings,
17 of them blocking. Each blocker and major finding is resolved in this
document or recorded as an open risk (§13). The ones that changed the shape
of the design:

1. **The walker could not be written once.** Every router read carries
   per-engine and per-connector hand-off code. *Forces:* the stage contract as
   the target, the protocol map as the bridge, a three-member dispatch kernel,
   and a zero-walker-diff fixture (§6.6).
2. **"Open vocabulary" was half true.** Names executed by the gateway or the
   control plane are code. *Forces:* §4.6's split into open vocabularies and
   closed kernels, operator pools for run-time values, the restated no-code
   line, and the fresh-names fixture (§3.1).
3. **Launch arithmetic lived in shell.** *Forces:* the closed launch-variable
   kernel, computed by C6 and referenced by `var:` (§4.5).
4. **Packages did not compose.** *Forces:* `uses:` as a list with role
   bindings, the keyed merge, one writer across packages, and the five-package
   fixture (§5.2).
5. **A second primitive set and kernel table.** *Forces:* the six facets as a
   view of doc 97's seven, and serving ops in the one `spec/kernel.yaml` (§4.1).
6. **The live-change diff was taken from intent.** *Forces:* diffing observed
   state against the target, and superseding from observed state (§8.1, §8.5).
7. **Rollback could be stuck behind a rollout and its gate.** *Forces:*
   `restores:` pre-empts; a gate exemption keyed by verdict; forward planning
   (§8.4).
8. **Records were not frozen into a revision.** *Forces:* the revision lock;
   immutable package versions; stored render plans; record edits as proposals
   (§8.6).
9. **KV state could cross revisions unmarked.** *Forces:* the derived state
   fingerprint in every key and in `valid-while`, and `pairs-within` (§4.4,
   §6.8).
10. **Controllers could write answer-changing values live.** *Forces:* the
    tuned-range rule and the live-write rule; a role change is a revision
    (§8.1).
11. **`unrendered` let backend defaults govern.** *Forces:*
    `unrendered-allowed: never | best-effort`, and `carried-by` (§6.3).
12. **Attention–FFN was drawn as two pools.** *Forces:* heterogeneous units
    and the cadence rule (§4.3, §5.4 (2)).
13. **Dynamo's sidecar mode as drafted cannot be built.** *Forces:* native
    plus staged modes (§9.1).
14. **Workspaces with no evals passed the gate by having nothing to fail.**
    *Forces:* "cannot vouch" (§6.11).
15. **Several agents could write one quantity.** *Forces:* `callers.<class>`
    and the promise-per-caller-class rule (§6.8, §6.2).

Where two reviews disagreed, the settlement follows the request's own line:
a router plugin per operator was refused in favour of operator pools, and a
plugin registry for laws was refused in favour of a closed law kernel,
because both plugins would be gateway or control-plane code per architecture.

---

## 12. What is refused, and the price

1. **No architecture as orchestrator code.** *Price:* every target is driven
   through a renderer that may not carry everything natively, so some shapes
   run through the PACT walker in front of a target's own router (§9). The
   planner reports how much stays native; "compiles to X" may mean "X runs the
   pools, PACT runs the route".
2. **No plugin in the gateway or control plane per architecture.** *Price:*
   a vote, a threshold or a new scorer is an operator image served as a pool,
   which adds one hop per request to each operator (§13 R11), and needs the
   owner's confirmation that this is inside the no-code line (§13 Q1).
3. **No claim of zero code forever.** *Price:* a new dispatch protocol,
   launch variable, law, API surface, relation atom, cadence or field is a
   spec release. The kernels are listed (§4.6) and their growth is published
   per release, so the residual is visible rather than hidden.
4. **No expression language, again — and a proposal in its place.** Doc 101
   §10 price 4 refused the research's run-time rule grammar. This document
   proposes how to carry run-time rules without one: control-cadence
   conditions are `check.aggregate` uses; data-path rules use the closed route
   slots, each holding one AD-16 atom (a name compared with a literal, or with
   another name of the same type and scope) or a reference to an operator
   pool; per-token tests are engine-plugin tokens with request parameters; all
   arithmetic is in an engine plugin or an operator image. *Price:* the
   proposal is **not yet "holds"**. Four fixtures decide it — the three
   run-time-rule specs doc 101 §6.12 and §10 price 4 name (confidence-cancelled voting,
   tree-search width allocation, step-level speculation) and
   self-consistency with answer extraction. If any fails to check and serve,
   a scoped exception (a closed serving grammar) is reopened as an AD row
   citing the failing fixture.
5. **No template language.** *Price:* a fixed but different number of stages
   is a new package version, not a parameter; the count of versions per family
   is reported, and a threshold reopens a bounded `repeat`.
6. **No cost figure in a package.** *Price:* a package says nothing about
   what it costs until a site has measured it on its own hardware; `pays-when`
   says when it might pay, never by how much.
7. **No `exact` without evidence.** *Price:* every package that claims to
   leave answers unchanged needs an equivalence record before its first
   binding skips the smoke subset, and many changes that were free under doc
   101 §7.1 now run the smoke subset (§13 R13).
8. **No live write to topology.** *Price:* a prefill/decode role change is a
   unit replacement even on SGLang, which can switch an idle instance in
   seconds; only a revision changes `runs`. The fast path returns when an
   engine record lists a role change whose failure is recoverable.
9. **No backend default survives rendering.** *Price:* some deployments that
   would run on a target today are refused there, because a `never` field
   would be left to that target's default.
10. **No fork as a plugin.** *Price:* attention–FFN disaggregation, live
    tensor-parallel re-shard and token pooling stay `status: research` until
    an engine offers a seam (§13 Q2).
11. **The non-Kubernetes plane is not thin.** *Price:* bare metal, VMs and
    Slurm need a reconciler, supervision, discovery and health that
    Kubernetes targets get for free — its own phase (§14, 3b).
12. **Three new host-only groups amend doc 101's closed list.** *Price:* the
    claim that doc 101's groups were closed is weakened by one recorded
    amendment; `packages:`, `records:` and `rewrites:` are the only additions,
    and none is a kind.

---

## 13. Risks and open questions

### Risks

| # | Risk | Mitigation | Status |
|---|---|---|---|
| R1 | `resources` does not sit cleanly under Actor plus Allowance | doc 97 §0's admission test in phase 0; if it fails, `resources` is a candidate eighth primitive, and one facet row changes | **closed**: the test passes (§17.5) |
| R2 | records drift from engine releases, so checks pass and starts fail | `record-basis`; `describe` confirms every token at start; the lock pins record digests | mitigated |
| R3 | the walker becomes the real orchestrator in staged and sidecar modes | modes are declared output; the planner ranks by native share; upstream proposals: an open component type and an external-router seam for Dynamo, a route-graph algorithm for AIBrix | **open** until upstream moves |
| R4 | step-loop architectures are reachable only by forks today | `status: research`; the stage-executor seam (Q2) | **open** |
| R5 | cross-vendor KV interchange assumed where none exists | port types and fingerprints refuse it; a converter is an enforcer only if a record lists one (Q4) | mitigated |
| R6 | the optimiser churns | priority order, `worth-it-over` on revisions, ledger back-off, compare-and-swap | mitigated |
| R7 | the vocabulary sprawls | every token needs a source; `test_every_field_has_a_reader`; unused tokens reported | mitigated |
| R8 | the gate is too slow for operational changes | only answer-worsening, reachable-model and `exact-up-to-numerics` changes trigger it, the last with a smoke subset; rollbacks exempt when the key matches | mitigated |
| R9 | the request's no-code line cannot be guaranteed for every future architecture | closed kernels enumerated; novelty pushed into engines and operator pools; kernel-growth and T3 rates published per release | **open, by nature** |
| R10 | a future connector fits no dispatch member | three members cover every connector read; the stage contract removes the map | **open** until engines adopt the stage contract |
| R11 | operator pools add a hop per request | co-locate operator pools with their callers (`within-domain`); keep per-token tests in the engine; measure the hop | **open**, measured |
| R12 | the non-Kubernetes plane is a full orchestrator | delegate supervision to systemd or Slurm; endpoints-file discovery; its own phase | accepted |
| R13 | `exact-up-to-numerics` triggers many smoke runs | small subsets, cached by verdict key | mitigated |
| R14 | the end-to-end config-only share is below the engine-level share | re-score in phase 0, four columns per target, and publish both | **open** until re-scored |
| R15 | the composition test was self-administered | a hold-out set of post-freeze architectures in phase 0 | **open** until run |

### Open questions

| # | Question | Status |
|---|---|---|
| Q1 | Does the owner accept **operator pools** — route operators, signals and scorers as container images served as pools — as within "one engine plugin, then config"? | **closed: accepted** by the owner, 2026-12-21. Operator pools are configuration: their work kinds (`combine`, `extract`, `signal`, `allocate`, `score`) are open names like any other (§17.9) |
| Q2 | Is the stage-executor seam proposed upstream, or carried as a plugin family? | open; recommendation: propose upstream, and carry the stage contract as a plugin family meanwhile |
| Q3 | Multi-cluster authority: is one pool split across clusters (prefill in one region, decode in another) ever in scope? | open. Today one deployment, one cluster (doc 101 §4.1); failover is `served-by`, and the gate's bound set includes every deployment reachable through it |
| Q4 | Cross-vendor KV converters | open: an enforcer only if a `transports/` record lists `converts:` with provenance |
| Q5 | The minimum suite size for a workspace to vouch | open: a site policy with a default |

Closed by this document: `engines:` and `clusters:` stay named maps beside
`records:`; engine-build changes run a smoke subset (through
`exact-up-to-numerics`); the walker is versioned like an engine and canaried
per gateway pool; the IR digest does not join the revision digest; package
versions are immutable and pinned by digest.

---

## 14. Phases

These extend doc 101 §11. Each phase lands only when its tests exist and fail
first.

> **Status, 2026-12-21.** Phases 0 and 1 are built, except the re-score and the
> hold-out set (R14, R15: the survey material is not in this repository) and
> the importer's report of a dropped `may-change-live` (§17.7). Phase 2 is
> built (§17.11): its "PACT-IR" is the resolved deployment of §17.9, the lower
> slice (L2–L4, R and O); the optimiser IR of §7 lands with phase 5. It built
> renderers for seven targets — Dynamo (native and staged), AIBrix, LWS,
> KServe, the inference gateway, Slurm and bare metal — taking §9.3's others
> and the Slurm and bare-metal *renderers* of phase 3b forward; their
> drivers, the walltime rotation and `pact bundle` stay in 3b. Ray Serve and
> managed endpoints are not built.

> **Status, 2026-12-21: phases 3, 3b and 4 are built as pure functions and
> data** (§17.12), in the crate `pact-control`, with the owner's scope: what
> PACT owns, never a process. *Phase 3*: the stage contract and protocol maps
> resolved at compile time; the walker's planning function over the route and
> dispatch kernels (`pact walk`), with zero walker diff across NIXL pull,
> NIXL push, Mooncake and SGLang's bootstrap connector, each read from the
> upstream code and cited; the engine agent's verb kernel, `confirm`, the
> start-up ladder and adapters as functions; published rows and the
> resolver's binding (`pact publish`); the fresh-names fixture (test 1). Not
> built: C7's in-engine halves and sidecars, rendering the remote-scorer
> plugin, the Kubernetes driver as a process, C10 calibration, and serving on
> two targets *with measured rows* — no figure here was measured. *Phase 3b*:
> walltime rotation, launch variables, the endpoints file and service-manager
> supervision on the batch scheduler and bare metal; the edge profile;
> `pact bundle`; fixtures `tests/trees/serving-batch` and
> `tests/trees/serving-airgap`. *Phase 4*: the observed diff, drift and
> fencing as admission (`pact observe`); the planner — surge, interleaved,
> or refused — with the global DAG, holds, supersede and `restores:`
> (`pact plan-change`); C9's count and tuner lanes and rule 5; the eval gate
> with verdict keys; fixtures `tests/trees/serving-live` (aggregated →
> disaggregated on a full site) and `tests/trees/serving-gate` (an fp8 swap
> held by the dark gate, planned with no render target, §17.12). The fence
> object and webhook are data the planner writes on every op, not a running
> admission controller.

> **Status, 2026-12-22: phases 5 and 6 are built as pure functions and
> data** (§17.13), in a new crate `pact-ir` above `pact-control`. *Phase 5*:
> the optimiser IR of §7, built on top of the resolved deployment (which
> checking, diffing, rendering and live change keep reading), L0 to L6, R
> and O in one node and hyperedge vocabulary, with one lowering relation,
> choice nodes from `decided:`, render legality per target, costs with
> provenance, invariants V14–V19 and the artefact keyed by spec and lock
> (`pact ir`); rewrite records producing spec patches, checked by `pact
> check` and matched by `pact_ir::rewrite`; the optimiser interface —
> propose, evaluate, accept by compare-and-swap, the ledger, per-level
> targets (`pact propose`); `pact plan` with two named predictors; L0
> references into the workspace and a binding's `served-as` (the pushdown
> opt-in is host data); `served-vote@1`, `confidence-vote@1` and four
> run-time-rule fixtures — votes, answer extraction, a confidence threshold
> and a width allocator — which check and serve. **§12 price 4 is not
> held**: of the four fixtures it names, step-level speculation does not
> check and serve (its accept rule is not built, §17.13 D7), so the scoped
> exception is reopened as `docs/25` AD-R15, citing that fixture (§17.14).
> *Phase 6*: `afd-split@1` and `elastic-ep@1` as research packages whose
> gate lifts once a plugin record lists their tokens; L5 and L6 observed
> from the model row, `describe` and a profile; the capture-size settings
> proposal as a rewrite. Of the phase 3–4 deferrals of §17.12, the review
> items S8 and S9 closed are built (§17.13); the rest — a record edit
> proposing N+1, `on-schedule`, ramp counts, `must-hold` plan invariants,
> rendering a non-checkpoint precision, `blocks` and `meters` — are not
> (§17.14). Not built: anything that runs (no optimiser process, profiler or
> walker), the optimiser's search beyond enumerate and rank, C10
> calibration, step-level speculation's accept rule, and any engine offering
> AFD (the gate lifts only on a fixture plugin record).

| Phase | What lands | Fixture |
|---|---|---|
| **0 — the ground** | doc 97's admission test on the six facets (R1); serving rows in `spec/kernel.yaml`; the doc 101 amendment for three groups; the cadence type; `bound-at` as single source; the record shape with folders, exposure levels and the capability key; **the re-score of the 73 serving rows on four columns per target, and a hold-out set** (R14, R15) | the shipped catalogue still loads; `may-change-live` imports with a reported drop; the re-score is published |
| **1 — packages that check** | the facets in the schema; three edge families; `records:`; `packages:` with `uses:`, roles, the keyed merge, `fill-in`, relation atoms and fixtures; §6.2's rules | `aggregated`, `pd-split`, `wide-ep`, `kv-tiers`, `graph-capture`, `draft-verify`, `staged-diffusion@1` and `streaming-asr` load and check alone, **and as the five-package composite** |
| **2 — the IR and renderers** | PACT-IR L2–L4, R and O; stable ids; typed ports; the lock; the renderer contract with modes, phases, co-writers and `unrendered-allowed`; renderers for Dynamo (native and staged), AIBrix and bare metal | one deployment renders on two targets; every field has a reader, an `unrendered` entry or a refusal |
| **3 — serving** | C7 (sidecar; in-engine halves for vLLM and SGLang; sidecars for TensorRT-LLM and llama.cpp); the stage contract and protocol maps; the walker with the route and dispatch kernels; the `remote-scorer` plugin; the Kubernetes driver; C10 calibration | `pd-split` serving on two targets with measured rows; **zero walker diff across NIXL-pull, NIXL-push, Mooncake and SGLang**; the fresh-names fixture |
| **3b — beyond Kubernetes** | Slurm and bare-metal drivers, launch variables, walltime rotation, the endpoints file, systemd supervision; the edge profile; `pact bundle` | the air-gapped edge fixture; a Slurm serving job rotated before walltime |
| **4 — live change** | the observed diff; the planner (surge and interleaved); the global DAG; fencing (fence object and webhook); C9's count and tuner lanes; the gate with verdict keys; `restores:` | aggregated → disaggregated on a **full** cluster; an FP8 swap held by the dark gate; supersede at every op boundary converges; an out-of-band write detected; a rollback gate-exempt by key |
| **5 — optimiser and pushdown** | the optimiser interface; rewrite records producing spec patches; choice nodes; per-level proposal targets; L0 references; `served-vote`; **the four run-time-rule fixtures** | a proposal accepted only by compare-and-swap; `answer-more-than-once` served with the same suite and ceilings tripping; the four fixtures check and serve, or the scoped exception is reopened |
| **6 — step-loop architectures** | `afd-split` and elastic `wide-ep` as engine plugins; L5–L6 observation and settings proposals | AFD checks as research, and binds once a plugin record lists `unit-members.attend-ffn` |

---

## 15. Acceptance

> **Amended, 2026-12-21: the phase-2 tests and their names.** Phase 2 built
> test 13 under its own name, `a_never_field_is_never_left_to_a_backend_default`,
> and test 19, `a_record_edit_never_changes_a_running_revision`. Five others
> landed under names that say what phase 2 can hold:
> test 2 is still `no_checker_branches_on_an_engine_name`, now reading the
> resolved deployment, the lock, the render crate and the commands that
> compile and render, beside a new `no_target_is_named_outside_its_own_module`;
> test 29's render half is `co_writers_are_disabled_and_listed` (the run-time
> half needs C9, phase 3); test 31 is
> `launch_variables_are_references_never_arithmetic` for the checker and
> `slurm_launch_variables_are_references_never_arithmetic` for the rendered
> scripts; test 35 is `the_resolved_deployment_lifts_back_to_the_merged_spec`
> (V16 narrowed to the resolved deployment: the optimiser IR is not built);
> and V19 is `ports_that_do_not_meet_are_refused`. Phase 2's own fixture
> tests (§14) are `one_deployment_renders_on_two_targets` and
> `every_field_has_a_reader_an_unrendered_entry_or_a_refusal_on_every_target`.
> Test 1 (`fresh_names_need_no_binary_change`) is not built: it ends in
> serving, which is phase 3. §17.11 lists the rest.

> **Amended, 2026-12-21: phases 3, 3b and 4.** Tests 1, 6, 12 (its run-time
> half, `a_live_write_to_runs_is_refused::a_verb_that_writes_runs_while_serving_is_refused`),
> 14–18, 20, 21, 23–28, 30, 33, 34 and 42 are built under the names in the
> table. Test 1 ends in `pact walk` and `pact publish` rather than in a
> running server. Test 6 is two files, the conformance and
> `the_walker_parses_no_hand_off_field`. Test 11's run-time half is
> `a_tuned_range_may_not_cross_an_answer_class_at_run_time`, and test 29's is
> `one_writer_per_count_at_run_time`. Test 2 keeps its phase-2 name and reads
> the control plane too. Tests 35–41 belong to phases 5 and 6. §17.12 lists
> the scenario tests of §10.

> **Amended, 2026-12-22: phases 5 and 6, and the status of every test.**
> Tests 35–40 are built under the names in the table. Test 35,
> `the_ir_lifts_back_to_the_spec`, holds the first half of V16 on the
> optimiser IR (its rows are the fields table, so `lift(lower(spec)) = spec`
> on L2–L4); the second half, `lower(lift(ir)) ≡ ir`, is not built (§17.14),
> as phase 2 left it narrowed (§17.11). Phase 2's
> `the_resolved_deployment_lifts_back_to_the_merged_spec` stays. Test 39's
> "serve" is check, compile, render on two targets and walk: nothing runs.
> Test 40 is extended with the plugin record that lifts the research gate
> (`afd_checks_as_research_and_binds_once_a_plugin_lists_its_token`); its
> token is two member kinds, `unit-members.attend` and `unit-members.ffn`
> (§17.13). Test 41 holds the new fields. With that, every test of the table
> is built:
>
> | # | Built as | Phase |
> |---|---|---|
> | 1 | `fresh_names_need_no_binary_change` (ends in `pact walk` and `pact publish`) | 3 |
> | 2 | `no_checker_branches_on_an_engine_name`, reading the checker, resolved deployment, lock, render crate, control plane, `pact-ir` and `spec/serving-ir.yaml`; and `no_target_is_named_outside_its_own_module` | 1, extended in 2–5 |
> | 3–5, 7–10 | as named | 1 |
> | 6 | as named, and `the_walker_parses_no_hand_off_field` | 3 |
> | 11 | as named; run-time half `a_tuned_range_may_not_cross_an_answer_class_at_run_time` | 1, 4 |
> | 12–21, 23–28, 30, 33, 34 | as named | 2–4 |
> | 22 | `a_multi_hop_route_never_falls_back_to_any_member` | 1 |
> | 29 | `co_writers_are_disabled_and_listed` (render); `one_writer_per_count_at_run_time` | 2, 4 |
> | 31 | as named, and `slurm_launch_variables_are_references_never_arithmetic` | 2 |
> | 32 | as named | 1 |
> | 35 | as named (V16 on the optimiser IR) | 5 |
> | 36 | as named (V14, V15) | 5 |
> | 37, 38 | as named | 5 |
> | 39 | as named | 5 |
> | 40 | as named, extended | 1, 6 |
> | 41 | as named | 1 |
> | 42 | as named, holding the IR's ops too | 1, 5 |
>
> §14's phase 5 and 6 fixtures are `an_optimiser_patch_lands_only_by_compare_and_swap`,
> `answer_more_than_once_serves_as_a_fork_with_the_same_suite_and_ceilings`,
> `the_four_run_time_rule_fixtures_check_and_serve` and
> `afd_checks_as_research_and_binds_once_a_plugin_lists_its_token`.

> **Amended, 2026-12-22: the ports.** No test of this table names a second
> port. Test 2 (`no_checker_branches_on_an_engine_name`) now also reads both
> ports' `serving` folders. §17.15 lists the ports' own tests.

| # | Test | Mutation that must kill it |
|---|---|---|
| 1 | `fresh_names_need_no_binary_change` — a deployment of record, operator-pool and package names unknown when the binaries were built checks, compiles, renders and serves | let any component branch on an engine, package or scorer name |
| 2 | `no_component_branches_on_an_engine_name` — `grep` the walker, reconciler, renderers and checker for engine names | add `if engine == "vllm"` anywhere outside a record |
| 3 | `a_package_version_is_immutable` | republish `pd-split@2` with a different digest |
| 4 | `five_packages_compose_with_no_hand_merged_field` | let a deployment write a key a package sets |
| 5 | `two_packages_setting_one_key_name_both` | let the later package win silently |
| 6 | `one_pd_deployment_renders_on_four_connectors_with_zero_walker_diff` | parse `kv_transfer_params` in the walker |
| 7 | `every_may_edge_has_a_completion` | derive edges from does-edges only |
| 8 | `pools_joined_below_request_cadence_are_refused` | accept AFD as two pools with a layer edge |
| 9 | `a_package_never_writes_answers_costs_or_bound_at` | accept `answers: exact` in a package |
| 10 | `exact_needs_evidence` — an `exact` claim with no equivalence record is `unverified` | trust a plugin's self-declared `exact` |
| 11 | `a_tuned_range_may_not_cross_an_answer_class` | let C9 tune `drafts-per-round` into relaxed acceptance |
| 12 | `a_live_write_to_runs_is_refused` | let a C7 verb change `runs` outside a revision |
| 13 | `a_never_field_is_never_left_to_a_backend_default` | let a renderer list `on-failure` as `unrendered` |
| 14 | `the_diff_is_taken_from_observed_state` | diff revision N against N+1 |
| 15 | `a_shift_never_precedes_its_dark_gate` | order `shift` before `gate` for an approximate revision |
| 16 | `agg_to_disagg_on_a_full_cluster_plans_interleaved_or_refuses` | assume surge capacity |
| 17 | `supersede_at_every_op_boundary_converges` | plan the newer revision from the older one's intent |
| 18 | `a_rollback_preempts_and_is_gate_exempt_only_by_key` | queue a rollback behind the rollout it reverts |
| 19 | `a_record_edit_never_changes_a_running_revision` | resolve a running revision against the head records |
| 20 | `a_fault_replacement_keeps_revision_and_fingerprint` | replace a failed unit at head |
| 21 | `kv_never_crosses_fingerprints` | key a shared tier by prefix alone |
| 22 | `a_multi_hop_route_never_falls_back_to_random` | accept `when-the-picker-is-down: any-member` on pd-split |
| 23 | `prompt_tokens_are_billed_once_per_request` | bill every hop |
| 24 | `a_workspace_with_no_suite_cannot_vouch` | pass a gate with zero cases |
| 25 | `a_change_that_alters_reachable_models_is_gated` | skip the gate for a split across two models |
| 26 | `the_judge_is_outside_the_change` | let a change upgrade its own judge |
| 27 | `a_verdict_is_keyed_and_goes_stale` | reuse a verdict after a suite changes |
| 28 | `the_data_plane_survives_control_plane_loss` | let drained units stay drained without a lease |
| 29 | `one_writer_per_count_at_run_time` | leave a target's own autoscaler enabled beside C9 |
| 30 | `an_out_of_band_write_is_an_event` | let C5 adopt a manual edit silently |
| 31 | `launch_variables_are_references_never_arithmetic` | accept `$(( … ))` in a record |
| 32 | `a_device_is_asked_for_by_facts` — the same deployment checks on two vendors' clusters whose facts hold | match devices by name in a package |
| 33 | `an_air_gapped_bundle_is_complete_from_the_lock` | let an engine fetch at start on `egress: none` |
| 34 | `an_edge_profile_refuses_what_it_does_not_run` | accept a `tuned` decision on the edge profile |
| 35 | `the_ir_lifts_back_to_the_spec` (V16) | accept an IR-only rewrite |
| 36 | `meters_and_origin_survive_pushdown` (V14, V15) | drop per-attempt usage from `served-vote` |
| 37 | `an_optimiser_patch_lands_only_by_compare_and_swap` | let `accept` write without a base |
| 38 | `auto_accept_touches_only_tuned_and_free_fields` | auto-accept a change to `models` |
| 39 | `the_four_run_time_rule_fixtures_check_and_serve` | admit a closed grammar without a failing fixture |
| 40 | `a_research_package_checks_and_is_never_bound` | bind `afd-split` with no plugin record |
| 41 | `no_serving_field_name_equals_an_agent_field_name_of_another_type` | name the package check list `checks:` |
| 42 | `every_serving_op_is_a_row_of_kernel_yaml` | add a sibling serving kernel table |

---

## 16. What was built here, and what was not

**Built: phases 0 and 1** (2026-12-21). §17 says what they hold and where the
build departed from the design above.

**Built: phase 2** (2026-12-21), recorded in §17.11: the resolved deployment
(the lower slice, L2–L4, R and O, of §7's PACT-IR, with stable ids, typed
ports and the fields table), the revision lock of §8.6, the renderer contract
of §6.3 with modes, phases, co-writers, `unrendered-allowed` and
`absent-means`, and renderers for Dynamo, AIBrix, LWS, KServe, the inference
gateway, Slurm and bare metal, through `pact compile`, `pact render` and
`pact check --lock`. A renderer writes objects and ops and never applies
them.

**Built: phases 3, 3b and 4** (2026-12-21), recorded in §17.12, as pure
functions and data in `pact-control`: the walker's plan, the engine agent's
verbs, published figures and binding, walltime rotation and `pact bundle`,
the observed diff, drift, fencing and the fault lane, the planner, the
control laws and the eval gate, through `pact walk`, `pact publish`,
`pact bundle`, `pact observe` and `pact plan-change`. Each returns ops,
plans and refusals; nothing is applied.

**Built: phases 5 and 6** (2026-12-22), recorded in §17.13, as pure
functions and data in `pact-ir`: the optimiser IR of §7 on top of the
resolved deployment, rewrite records, the optimiser interface, `pact plan`
and its two named predictors, pushdown and the four run-time-rule fixtures,
the research gate that lifts on a plugin record, L5 and L6 observed, and
the phase 3–4 deferrals but `blocks` and `meters`, through `pact ir`,
`pact propose` and `pact plan`. Everything else in this document is still
design: every component as a running process, the optimiser's search,
C7's sidecars, and calibration.

**Ships today, and is used here unchanged:** the `catalog`, `model`,
`served-by`, `provenance` and `figure` groups; `spec/kernel.yaml` and its
two-way test; `check.aggregate`; the AD-16 condition atoms; workflow
`together:` and `waits-for:` with their checks; AD-38's cache boundaries;
`canonical.json`; the release service and Wait; the Expansion Rule.

**Designed in doc 101 and not built, and required here:** the serving groups,
the engine and cluster records, `host-only:`, `served-by.deployment`,
`pact demand`, published rows and `measurements/`, the eval gate on
approximate revisions, `decided:`, `spec/serving-fit.yaml`.

**Designed elsewhere and not built, and required here:** doc 26's
`pact slo probe` and `pact explain`.

**New here:** the six facets as a view of doc 97's seven; three derived edge
families with may- and does-edges; one cadence type; `bound-at` as single
source; six answer classes and the state fingerprint; the record shape with
exposure levels and the capability key; the engine record's `settings`,
`launch`, `parallel-axes`, `memory`, `hand-off-protocol`, `verbs`,
`prefix-hash`, `offline` and `skew` sections; the open-vocabulary and
closed-kernel split; architecture packages, their keyed merge and relation
atoms; operator pools; the stage contract and the dispatch kernel; the
renderer contract with modes, phases, co-writers and `unrendered-allowed`;
the verb kernel; the substrate driver contract and site profiles; caller
classes; PACT-IR with levels, stable identity, one lowering relation, choice
nodes and invariants V14–V19; rewrite records and the optimiser interface;
the live-change classes, the observed diff, the planner, typed gate
placement, the revision lock, `restores:`, fencing and the writer table; the
renderings onto Dynamo and AIBrix; `pact bundle`.

**A reader must not believe** that PACT can serve an architecture package
today (since phases 0 and 1 it can describe and check one, since phase 2
render one into a target's objects, and since phases 3–4 plan how it is
walked, published and changed live, and since phases 5–6 propose changes to
it and recommend one — none of which anything yet applies); that a figure
the optimiser IR, `pact propose` or `pact plan` shows as `predicted` was
measured; that any figure in a YAML block was measured;
that the survey's counts (114 rows, 73 serving rows, 55 config-only at the
engine) were scored independently — they were not, and phase 0 re-scores
them; that the no-code line holds for every future architecture — it holds
for architectures inside the closed kernels, and the rest is counted; that
attention–FFN disaggregation is servable anywhere — no engine read offers it;
that a Dynamo or AIBrix field path quoted here is stable — both projects'
APIs were read at one commit, and several fields are marked experimental by
the projects themselves; or that anything from the private research's
third-party corpus has a place in this tree.

---

## 17. Amendments recorded while building phases 0–1

*Added 2026-12-21, while phases 0 and 1 were built. Everything above this
section is the design as drafted, apart from dated status notes that point
here; this section records where the build
departed from it, what it decided that the design left open, and what it could
not do. Where this section and an earlier one disagree, this section is the
later decision, and `spec/schema.yaml` is what PACT is.*

### 17.1 The groups, and doc 101's closed list

- The catalogue gains the three host-only groups of §2 — `packages:`,
  `records:` and `rewrites:` — beside doc 101's `deployments:`, `engines:`,
  `clusters:` and `measurements:`. All seven are `host-only: yes`, as is
  `served-by.deployment`. Doc 101's closed list of groups is amended by this
  document's §2 and by this section; doc 101 carries a pointer note under its
  header and is otherwise unchanged.
- `rewrites:` is declared as a stub (`description`, `status`) so the
  catalogue's shape is whole; its content lands in phase 5.
- `model.kind` gains `image-generation` and `model-cost` gains `per:`
  (doc 101 §4.12), the two places doc 101 explicitly changes the shipped
  schema.

### 17.2 Packages: what §5.2 needed to compose

- **A role may stand for a pool or a work.** Which, is read from where the
  role's name is used in `shape` (a key under `pools:` or under `work:`).
  `uses[].roles` binds each role to one or more pools, or to one work.
  Without this, two packages that both refine one work (§5.4's `wide-ep` and
  `pd-split` on the writing work) could not name it.
- **Equal values do not conflict.** Two packages setting one key to equal
  values is not `serving/two-packages-set-one-field`; different values are.
  Plain lists (`runs`, `can-run`, `models`, `over`) are values, equal or not,
  never unioned.
- A package that augments another package's work does not set
  `route.starts-at`.
- **Hand-offs and tiers are name-keyed maps** (`hand-offs.<name>`,
  `tiers.<name>`), as §5.1 says for lists a deployment may extend; doc 101's
  lists are not kept.
- `keyed-by:` is a field attribute: `then` by `[from, to]`, `chooses-by` by
  `[scorer]`, `rounds` by `[work]`, `changes` by `[does]`. `partial: yes` on
  `package.shape` holds a shape to its types and choices and leaves
  `required:` and `names:` to the merged deployment.
- **The pin is owed** (2026-12-21). Every `uses:` line of a deployment
  writes `digest:`; a package fixture is checked with its package and owes
  none (§17.10). A keyed item's keys, written again by the deployment, are
  its address and not a second write (§17.10).

### 17.3 Names

- **Record sections.** An engine record's `payloads`, `transports` and
  `verbs` (§4.5) replace doc 101 §4.8's `carries`, `over` and `changes`
  sections. The deployment's fields keep doc 101's names (`hand-off.carries`,
  `hand-off.over`, `changes[].does`); the record's sections say what may be
  written there.
- **`device-partition`** replaces doc 101's `sm-partition` as a
  `runs-on.sharing` word: the old word named one vendor's hardware unit.
- **Measurements in neutral names.** doc 26 §6a's `prefill-seconds` and
  `decode-tokens-per-second` are written `input-seconds` (input length →
  seconds to the first output) and `output-per-second` (input length → one
  stream's output rate), so a speech or image engine's record reads the same.
- **`serving/a-name-for-nothing`** is reported as the shipped
  `schema/no-such-name` wherever a `names:` attribute can say it (doc 101
  §8.1 places the rule in `names:`). The rule name stays for names an
  attribute cannot reach (a record in another folder, a pool named by a key
  of `replicas.pools`).

- **The record shape departs from §4.5 in six places** (amendment,
  2026-12-21). Each is what phase 1 reads; §4.5's spelling lands with the
  code that needs it.
  - **`build:`** is `{version, digest}`. §4.5's `package`,
    `entry-point-group` and `name` say how an engine finds a plugin at start;
    nothing in phase 1 loads a plugin, so a plugin record names its plugin by
    its file name and `versions:`.
  - **`versions:`** is a list of `{engine | platform | plugin, range}`, one
    entry per range, so a token that holds on two engines says so in one
    field; §4.5's single map is one entry of that list.
  - **A setting token** is `{name, values, lossy-values, bound-at}` plus the
    common token fields. `name:` is the engine's own spelling (a flag or a
    variable). §4.5's `into`, `path`, `unit` and a `values:` map from neutral
    to engine words are what a renderer writes; the renderers are phase 2,
    and phase 1 only checks a written value against `values:` as a list.
  - **`occupies:`** is one of `multiplies`, `within`, `same-ranks-as`, with
    the other axis in `of:`. §4.5 writes `within: <axis>` as one value; a
    closed word plus a name is what `one-of` and `names:` can hold.
  - **`memory:`** is `terms:`, a map of named amounts (`amount`, `per`
    `device | part | unit`, `lives-on`), summed by the budget of
    `spec/hardware-fit.yaml`. §4.5's demand per (model part, work kind,
    precision) and KV bytes per token are what the planner of phase 5 sizes
    with; phase 1 sums what the record states. Doc 101 §4.11b/§4.12e's
    section name `memory-traits` is `memory`.
- **A setting key is a neutral name, never a flag.** A record's `settings:`
  key spelt like a flag (a leading `-`) or equal to some setting's `name:`
  is refused (`serving/a-setting-named-like-a-flag`, §17.10): the record maps
  neutral names to the engine's spelling, and doc 101 test 30's mutation is
  accepting a raw flag as a key.

### 17.4 Rules

- **Rule 6** (`serving/engine-state-with-no-protocol`) is Rust, not
  `needed-when:`. `carries` is open text, so whether a payload is engine state
  is a fact of the payload's token in the engine record
  (`engine-state: yes`), which an attribute on the deployment cannot read.
- **Rule 37** (`serving/a-decision-for-nothing`) is brought forward from
  doc 101's phase 4. §4.4 makes `decided.<path>.bound-at` the one writer of
  bind time from phase 0, and a decision keyed by a path that names nothing
  would narrow nothing in silence. It refuses a key that is no place the
  deployment group declares (walked through the schema, map keys as any
  name), a key nothing writes (neither the merged deployment nor a package's
  `fill-in`), an `inputs:` path that is no place, and a `by:` that names no
  change writing exactly that key.
- **`serving/bound-at-wider-than-the-engine`** compares a decision's
  `bound-at` with the smaller of the field's schema default and, for an
  engine setting, the setting token's `bound-at`, in the order of the
  `&bind-times` list (`start < live < request < step`). Three decisions the
  design left open:
  - A setting has no schema default of its own: `pool.settings` is a set of
    neutral names, and which of them an engine can change while serving is
    the engine's fact. Its ceiling is the token's `bound-at`, absent meaning
    `start`; a setting the record does not list is left to the records rule.
  - A value inside a field the schema binds `live` is bound `live` too,
    unless a field nearer it says otherwise (`replicas.ratio.0.at-least`).
  - The schema binds five fields `live`: `replica-bounds.at-least` and
    `at-most`, `chooser.weight`, `forgetting.after`, and `replicas.ratio`
    (the field §5.4's tuned `follow-ratio` decision names). Every other field
    is `start`.
  - A baseline record's word decides nothing: the refusal arrives as a note.
- **`unit.may-change-live`** is not declared, so strict decoding refuses it
  (`schema/unknown-field`). The importer that reports the drop (phase 0's
  fixture) is deferred with the research importer to the adapters phase.
- **Rules plan §3.3 adds**, each needed by a phase-1 fixture:
  `serving/a-hand-off-nothing-needs` (warning), `a-pinned-package-that-changed`,
  `a-package-that-writes-what-is-derived`, `a-research-deployment-is-never-bound`
  (note), `a-published-figure-with-no-measurement`, `a-quantity-that-does-not-read`,
  `a-version-range-that-does-not-read`, `a-part-the-model-does-not-have`,
  `a-capability-nobody-sourced` (warning),
  `a-unit-across-nodes-with-nothing-keeping-it-together` and
  `a-device-asked-for-that-no-class-has`, all under `serving/`.

### 17.5 The kernel rows, and R1

§4.1 expected about 26 serving operations. Each candidate was put to doc 97
§0's test: is there a pattern that cannot be written, or a guarantee `pact
check` cannot give, without it? **Eleven were admitted** and are rows of
`spec/kernel.yaml`, which now lists 87:

| Operation | Primitive | What cannot be checked without it |
|---|---|---|
| `actor.pool` | Actor | replica bounds, shares and member choice are about a set of interchangeable members |
| `actor.unit` | Actor | a layout that does not fill its devices; what fails together |
| `actor.precision` | Actor | a narrower number format that makes answers approximate |
| `store.tier` | Store | the device tier of kept state counts against a unit's memory |
| `store.hand-off` | Store | an edge nothing carries; pools joined below request cadence |
| `check.capability` | Check | an open name held to a record, under its version ranges |
| `check.fit` | Check | a sum of memory terms against a capacity |
| `check.relation` | Check | `within` one level instance and `divides` are not comparisons |
| `allowance.devices` | Allowance | shares of one device across pools sum to at most one |
| `allowance.bind-time` | Allowance | a value promised to change while serving that the engine reads once |
| `allowance.exposure` | Allowance | a site that refuses capabilities below a stability level |

**Fifteen were not**, because an operation already listed means them:
`actor.place` is `actor.location`; `actor.engine-record` is `actor.figures`;
`actor.replicate` is `allowance.quantity` on a pool; `actor.parallel` is part
of `actor.unit`; `actor.change` is `flow.starts-when` (`on`),
`actor.write-set` (`writes`), `actor.figures` (`costs`), `flow.join` and
`flow.cancel` (`in-flight`); `flow.work` is `flow.ask`; `flow.admit` is
`flow.await` with `allowance.quantity`; `flow.round` is `allowance.quantity`;
`flow.stream` is `shape.stream`; `flow.split-call` is `flow.split`;
`flow.answer-from` is `flow.then`; `store.keep` is `store.write`;
`store.partition` is `store.scope` (`kept-per`); `store.fingerprint` is
`check.digest`; `check.promise` is `check.aggregate`. The serving fields that
are operations carry `kernel-op:`, inserted after each field's `tier:`; 208
fields are paired. The pattern script's check that every operation is used by
an agent pattern (`scripts/pattern-coverage.py`) now lists the eleven as
unused; it is to learn that they are the catalogue's (see 17.7).

**R1 passes.** The `resources` facet is written with `actor.unit` (what one
member spans), `actor.pool` (how many identical members), `actor.location`
(where they run, kept together or spread), `allowance.devices` (which devices
and what share of each) and `allowance.quantity` (replica bounds and ratios).
An eighth primitive, "Resource", fails doc 97 §0's test: no serving rule of
phases 0–1 needs anything the Actor and Allowance operations above do not
already give, and none of the rules (layout, replicas, shares, memory fit,
placement) reads a property those operations leave out. §13's R1 is closed.

### 17.6 Guards that hold this section

`every_serving_op_is_a_row_of_kernel_yaml` (§15 test 42),
`no_family_is_named_in_the_schema` (doc 101 test 31),
`no_serving_field_name_equals_an_agent_field_name_of_another_type`
(§15 test 41) and `no_checker_branches_on_an_engine_name` (§15 test 2) are
built. Three decisions they record:

- `route.api` lists the calls a route answers by the names callers send
  (doc 101 §4.11(j)); its `embeddings` is exempt from the family-word guard as
  the name of a call, not a kind of work.
- Besides `uses` (§5.2) and `settings` (doc 101 §4.3), two homonyms with an
  agent's fields are decided: `turns` (`expects.turns` is the load an agent's
  turns put on a deployment, doc 101 §5.1) and `needs` (a device asked for by
  facts, as a model is, §15 test 32). `needs` is a rename candidate for the
  owner.
- Test 41's mutation, "name the package check list `checks:`", is measured
  with `checked-by:`: today's agent has no `checks:` field, and `checked-by:`
  is its check list.

### 17.7 Deferred, and blocked

*Amended 2026-12-22: the ports phase built the Python guards, the per-step
trace and the "both ports" halves below; the importer's report is still not
built (§17.15).*

- **The Python guards** (`adapters/` is outside phases 0–1):
  `test_every_kernel_operation_is_written_in_a_tree_that_loads.py` asserts 76
  operations and reads only workspace trees; the reader and reachability
  guards ask that every new field and closed word be read by name in shipped
  code. What they report is the adapters phase's, with the owner's approval.
- **The re-score of the 73 survey rows on four columns per target, and the
  hold-out set** (R14, R15) need the design study's survey material, which is
  not in this repository. Blocked; R14 and R15 stay open.
- **The per-step `(prompt_tokens, completion_tokens)` trace** (doc 101's
  phase 0 prerequisite) lives in the Python harness: adapters phase.
- **The "both ports" halves** of doc 101 tests 5 and 22 (the Python side
  reading `spec/serving-fit.yaml` and `budget:`): adapters phase.
- **Printing a catalogue tree as `.pact`** (`pact write`, `pact build`):
  phase 2. Phase 0 delivers the refusal of a machine in a `.pact` file only.
- **The importer's report of a dropped `may-change-live`**: with the
  research importer, adapters phase.
- **Fields doc 101 §11 puts in phase 1 and nothing reads before phase 2**
  (`batching`, route-edge `when` and `decided-at`, `sheds-when`, tier
  `reads-at`/`writes-at`, `rounds[].counted-in`, `kept-warm`, `yields-first`,
  `cluster.storage`, a device class's figures and price, the engine record's
  `image`, `launch`, `ports`, `env`, `probes` and `boot-failures`, and
  `request-shape.reuse`): not declared, so strict decoding refuses them.
  Doc 101 §11's dated amendment lists each with the phase that reads it.

### 17.8 The fixture packages and §5.4

The eight phase-1 packages are written under `examples/serving/packages/`.
Each checks alone with its fixtures, and the composite of §5.2 merges five of
them with no hand-merged field. Where they depart from the §5.4 sketches, it
is for one of three reasons: the composite under 17.2's merge rules, the
fields phase 1 declares, or a vendor word in a sketch.

- **Throughout.** Transports are tokens both end engines list (`[rdma, tcp]`,
  never a vendor interconnect). A role's name is never a segment of a field
  or setting name, because the merge binds a role wherever a key equals it.
  A tuned or derived decision names a value someone writes, so a package's
  shape writes the starting value it tunes, or the deployment writes the
  decided path. `carries:` is written on the route step and on the hand-off
  that completes it.
- **`aggregated@1`** is new: one pool that reads the prompt and writes the
  answer. The deployment writes the admission line, because whether one is
  needed is a fact of the engine's record.
- **`pd-split@2`.** The reading work says its cadence (`request`); the route
  step and the hand-off say `carries: kv`; the tuned ratio is steered by one
  signal the engine lists (`queue-wait`); `same: {fact: model.fingerprint}`
  is read from the row's `facts:`. The deployment names no connector: the
  engine records resolve one both ends list.
- **`wide-ep@1`.** Roles `[experts, generating]`: `generating` stands for the
  work the package refines (pd-split's writing work), so both packages set
  that work and the writing pool's `runs` to equal values instead of adding
  a second work. The setting `experts.placement` is spelt
  `expert.placement` (a role inside a dotted name would be rebound), and the
  shape writes its starting value. `must-hold` states the shape's
  `keep-together` as a `within:` atom.
- **`kv-tiers@1`.** The shared remote tier is not in the shape: a deployment
  that wants it adds it and names its store, so the store fill-in is needed
  only then. `requires` names only phase-1 record sections (`keeps.kv`,
  `payloads.kv`). In the composite the keep's home is the reading pool,
  where the prompt is read.
- **`graph-capture@1`.** Unchanged. The record maps each neutral setting to
  the engine's own flag (`setting-token.name`), and the artefact record gives
  all four `compiled-for` facts.
- **`draft-verify@1`.** Roles `[writers, verifying]`. No separate draft and
  verify works, no start and no loop: the guess-and-check loop is the
  engine's own, inside the one writing work, because a drafting pool would be
  a cut edge at `step` cadence, which §4.3 refuses, and plain lists are never
  unioned. `rounds` bounds the refined work by
  `settings.spec.drafts-per-round`; the draft model is a setting fill-in; the
  engine must list `work-kinds.draft` and `metrics.acceptance-rate`.
- **`staged-diffusion@1`** is written from doc 101 §9's picture deployment.
  Precision and `answers` are the deployment's (a package never writes
  `answers`); fields phase 1 does not declare are left out; the decoder
  part's size is written so the unit's memory is decided.
- **`streaming-asr@1`.** `requires` names `keeps.stream-state` (with `grows:
  no`, so no memory line), not the route's `api`, which is not a record
  section; `answers-from` is written; the drain change and its load are the
  deployment's.

### 17.9 What the owner decided, and what integration recorded

- **Q1 is closed: operator pools are accepted as configuration.** A vote,
  an answer extraction, a threshold, a scorer or a reward model run as an
  ordinary pool of an engine, behind the stage contract, is "one engine
  plugin, then config". Nothing in phases 0 and 1 depends on it beyond this:
  `combine`, `extract`, `signal`, `allocate` and `score` are open work-kind
  names, held to an engine record like any other.
- **The IR is split in two.** The **resolved deployment** — packages merged,
  capabilities resolved, edges derived, pools assigned, stable ids — is what
  checking, diffing and rendering use; it is built in phase 2. The
  **optimiser IR** of §7 (L0 to L6, the lowering relation, choice nodes, the
  invariants) is built later on top of it, with the optimiser (phase 5).
  Phases 0 and 1 build neither: they merge packages before the schema check
  (the same pre-pass as `based-on:`) and derive edges on demand inside the
  checker. Nothing of either is stored, digested or given an id.
- **Rule names the design left open.** Research rule 14's fork and join are
  `serving/a-fork-that-never-joins` and `serving/a-join-with-nothing-forked`:
  a workflow's `together:` has no shipped rule a route could reuse, because a
  workflow's fork and join are one block and a route's are two steps.
  `serving/a-capability-reference-that-does-not-read` is added: a `requires`
  token, a `cannot-combine` entry or a `when-layout` that does not read as
  `<section>.<name>` (or a layout) would otherwise match nothing in silence.
  `loader/a-memory-figure-that-does-not-read` now also reads a device class's
  `memory` and `host-memory`, an engine's memory terms and a tier's `holds`,
  and is the one place an unreadable amount is refused.
- **Acceptance tests whose file names differ from §15 and doc 101 §12.**
  §15 test 2 is `no_checker_branches_on_an_engine_name` (the checker is the
  only component phases 0 and 1 build); §15 test 22 is
  `a_multi_hop_route_never_falls_back_to_any_member` (the word the route
  writes). Doc 101 test 17 is `a_research_deployment_is_checked_and_never_bound`,
  test 18 is `a_catalogue_row_names_one_deployment_and_one_region`, test
  32 is `every_family_loads_and_checks`, without a company's name in it, and
  test 36 (`an_engine_with_no_growing_cache_has_no_kv_term_and_no_memory_line`)
  is two files: `an_engine_with_a_growing_cache_draws_a_memory_line` for the
  admission half, and
  `an_image_part_is_checked_against_device_and_host_memory::an_engine_with_no_growing_cache_lists_no_kv_term`
  for the budget half.
- **Left open after integration**, each for the phase named: a `.pact` file
  inside a catalogue folder is refused as an unknown field rather than as a
  machine in the tree (the language reader does not yet know a catalogue,
  phase 2); a `within:` hand-off in a multi-device unit is never reported as
  needed by nothing, even when the axis names no collective (decided so, since
  the devices of one unit may pass anything between them); the
  `platform-plugin@version` part of the capability key is never filled, since
  no phase-1 field names a platform; and the Python guards' residue of §17.7.

### 17.10 After the review of phases 0–1 (2026-12-21)

What the review of phases 0–1 changed, and what it decided.

- **A keyed item's keys are its address.** A deployment may add a field no
  package sets to an item of a package's keyed list (`in-flight:` and
  `drain-within:` on pd-split's `replace-role`, `weight:` on a scorer,
  `likely:` on a step); the `keyed-by:` fields it writes again only say
  which item is meant. A field a package already sets is still a second
  writer (§5.2 step 4).
- **A decision carries what its `how:` needs**, as `needed-when:` data on
  `decision.how` (which now takes a list of values): `pinned` → `source`;
  `derived` → `law` and `inputs`; `tuned` → `law`; `free` → `within` and
  `for`. Where doc 101 §4.10 asks `tuned` for `by:` and §5.1 asks it for a
  law-kernel member, §5.1 wins: `law:` is owed and `by:` stays optional (a
  tuned ratio is the tuner lane's, not one listed change's). A free value's
  margin is one figure, 0 < ε ≤ 0.25, and `for:` is a promise the
  deployment makes: `serving/a-free-value-held-to-nothing`.
- **A deployment pins every package by digest.** An unpinned `uses:` line
  is `serving/a-package-used-without-a-pin`, with the digest in the fix; a
  package fixture is checked with its package and owes none. `uses:` names
  one package once (`serving/a-package-used-twice`).
- **What a probe finds is never typed.** `probed:` written anywhere but
  `clusters/<c>/probed.yaml`, or a device class's fact that the probe
  writes (one `probed.yaml` holds, or one ending in `-version` or `-seen`),
  is `serving/a-probed-fact-typed-by-hand`.
- **A catalogue row is held to the deployment it names**: one of its own
  pools loads the model, and `runtime:` is that pool's engine
  (`serving/a-served-by-line-its-deployment-does-not-bear-out`). `runtime:`
  stays required: a row served by a region rather than a deployment still
  needs it.
- **What a change writes is a path into the merged deployment**: a parent
  of a topology field (`pools`, `pools.<p>`, `pools.<p>.unit`) is a live write
  to topology; a path that is not dotted names, names no place, no pool, or
  a setting the engine lacks is `serving/a-name-for-nothing`; a setting the
  engine binds at `start` is `serving/bound-at-wider-than-the-engine`.
- **A protocol the records resolve is in use**, so the site's refused
  exposures hold of it; one at an allowed exposure is preferred, and none
  left is `serving/a-token-at-an-exposure-this-site-refuses`.
- **A size is a distribution**: `at-least` ≤ `typical` ≤ `p95` ≤ `at-most`
  (`serving/a-distribution-out-of-order`), and every check against a limit
  reads its largest figure. Shares are fractions that add up to 1;
  `turns.per-session` is a count or a spread. Splits and per-call limits are
  at least 1. A `keeps-pace` is at least 1.0
  (`serving/a-pace-slower-than-real-time`, `spec/serving-fit.yaml` `pace:`).
  Work that streams audio is **not** required to promise a pace in phase 1:
  a promise is the host's to make, and phase 2's demand is what asks a
  binding for one. A change that migrates sessions is not a drain.
- **Machines.** An `outside: yes` pool writes no `unit`, `runs-on`,
  `memory` or `precision` (`serving/an-outside-pool-sized-here`). A device
  request's `count:` beside `devices-per-pod` says the same number or is
  refused; a request with no class and no fact asks for nothing. A row's
  `requires.memory` is the weights term when larger than `size:` counts to,
  or when there is no size; with neither, the fit is a note. A host-memory
  kept tier is held to `host-memory`. A layout past the largest count the
  schema reads is refused rather than overflowing; the replica solver's
  sentinel is above that count. A level that contains itself is
  `serving/a-level-that-contains-itself`.
- **Open names held to records.** `decided.<path>.steered-by` is held to the
  engines' `metrics:` as `follows` is; `chooses-by[].scorer` is held to
  `records/scorers/` in a catalogue that has that folder (one with no scorer
  records says nothing of scorers, and is not held); a `packed-as` codec to
  the ends' `precisions:`; a record's setting key spelt like a flag is
  `serving/a-setting-named-like-a-flag`.
- **Smaller closures.** A `cost.per` price reads as money or `unknown`
  (`loader/a-price-that-does-not-read`); measurement figures are at or
  above 0, keyed by input lengths and by the cluster's classes
  (`serving/a-published-figure-that-does-not-read`); a version range that
  admits nothing or everything does not read; a reached work that never
  leads to `answers-from` is `serving/work-that-never-reaches-the-answer`;
  a hand-off is `within:` or `from:`/`to:`, never both
  (`serving/a-hand-off-with-two-shapes`); engine state handed between pools
  that load different models is `serving/engine-state-across-models` (the
  model-fingerprint rule of doc 101 §8.2, brought forward for engine state
  only); a pool does not share devices with itself.
- **One mistake, one message.** Serving diagnostics equal in rule, place and
  message are said once (a package line used by two deployments); a
  deployment whose `uses:` names nothing is not also told its fields are
  missing; a fill-in place that names nothing is refused once, at the
  package.
- **Catalogue kind files are scoped.** `deployment`, `cluster`, `engine` and
  `package` describe their folder only inside `deployments/`, `clusters/`,
  `engines/` and `packages/<p>/` (and a fixture's `deployment.yaml`):
  `program.engine` and `plugin.package` are fields an agent's tree may
  write as files of their own.
- **Deferred, with what they need.** Rule 15's added causes — a distilled
  sampler or fewer steps than the model row's own, and a quantised part —
  need a model row's step count and a part's precision, neither declared in
  phase 1; and `serving/a-fallback-the-route-cannot-survive` holds only the
  "cannot run" half of `on-failure: recompute`, the "cannot fit" half waiting
  for the resolved deployment of phase 2, where each pool's fit is computed
  once. The Python guards of §17.7 still need the owner's approval for their
  adapter-side edits, and the headline test counts are the Rust source count
  until the adapter suite is run with `uv`. *Amended 2026-12-22: the guards
  are built and the adapter suite is counted (§17.15).*

### 17.11 Amendments recorded while building phase 2

*Added 2026-12-21, while phase 2 was built. Like the sections before it, this
one records where the build departed from the design above, what it decided
that the design left open, and what it could not do. Where it and an earlier
section disagree, this one is the later decision.*

**The resolved deployment, named and placed.** Phase 2's "PACT-IR" is the
resolved deployment of §17.9: the type `ResolvedDeployment`, in the module
`pact_loader::serving::resolved`, printed as JSON by `pact compile`. It lives
in the checker's crate because the checker needs it: the "cannot fit" half
of `on-failure: recompute`, the port check of V19, the platform part of the
capability key and a stale lock are refusals made at check time, and a
checker cannot depend on a crate above it. It is pure (no I/O, no clock), and
the crate still builds for the browser. The renderers (C4) are a crate of
their own, `pact-render`, which nothing in the loader depends on, so no
checker rule can read a render target: §6.1's "C2 never reads a target" is
held by the crate boundary rather than by review. The phase-1 type that held
a deployment with its packages merged was renamed `Merged`, so "resolved"
names one thing.

**What it holds.** The lower slice of §7.1, and nothing above or below it:

| Level | Held |
|---|---|
| L2 | the route: the api, where it starts and answers from, the steps, the choosers with their scorer records, admission, the picker fallback, rounds |
| L3 | works with typed ports and their derived answer class; pools; keeps and tiers; written hand-offs; the three derived edge families and the edges between a unit's members, each with strength, cadence, completion, whether the walker carries it, and whether its two ports meet; changes |
| L4 | per pool the engine (record, build, basis, kind), the full capability key (engine, build, platform, device class, connector, layout), every token the pool uses resolved under it, settings in the engine's own spelling, the launch, ports, image, environment and probes, and the unit with its members |
| R | the cluster slice: device classes with their platform and how each substrate asks for them, containment levels, storage, probed machines and the site profile; per pool one assignment group per device class, with devices and machines per member, keep-together, spread, sharing and the fit verdict with its terms |
| O | the observed slice, empty at compile time and filled only by a renderer's `observe()` |

L0, L1, L5 and L6, choice nodes, costs, the lowering relation and rewrites
are not built; they are the optimiser IR's, with phase 5. Beside the levels
is the **fields table**: one row per leaf of the merged deployment, with its
value, its origin (the deployment, `<package>@<version>`, or `absent-means`),
its bind time, the `decided:` entry that governs it, whether a target may
leave it out, whether the compiler itself consumes it (`uses`, `cluster`,
`decided`, `description`, `expects`, `lock`), and its place as a
catalogue-relative file, never an absolute path. A never field the author
did not write is a row with PACT's own value, so no renderer meets an absent
one. Every list is sorted by id, every object's keys are in one declared
order, and the digest is taken over canonical JSON.

**The id rule.** An id is `<deployment>#<kind>/<key>[/<kind>/<key>…]`, the
key being the map key as it stands once roles are bound, with every byte
outside `[A-Za-z0-9._-]` percent-encoded: `chat-b-pd#pool/readers`,
`…#pool/readers/unit/member/attend`, `…#edge/cut/pool.readers->pool.writers/kv`.
A keyed list (route steps, choosers, rounds, changes) contributes its keys.
An id is never made of a list position, a value, a file, a line, or a
package's name or version, and a may-edge and a does-edge between the same
ends are one node whose strength is the stronger. A changed value moves the
node's `sig` (sha256 of its canonical JSON without ids, signatures and
provenance), never its id. So renaming one pool changes its own ids and the
ids of the edges that name it, and nothing else; reordering any map or list
leaves the output byte-identical; and moving a deployment to a later version
of a package that keeps its roles keeps every pool, unit and object name.
A target object's name is derived from the id it renders (lowercase, runs of
other characters made one `-`, and past the target's name length limit cut
and suffixed with the first eight hex digits of the id's hash).

**The lock as built** (§8.6). `pact check --lock` writes
`deployments/<d>/lock.yaml` beside the deployment; written by hand, or as
`lock:` inside `deployment.yaml`, it is `serving/a-lock-written-by-hand`. It
holds the digest of the authored deployment (its packages not merged, its lock
left out); the digest of every input the revision reads — its cluster with the
probe's facts, the site profile, each pool's engine and the plugins installed
into it under the pool's key, the model rows its pools load, the artefacts a
setting names, its packages, the scorers, stores and transports it names, the
render targets it covers with the substrate each names (§17.17), and the three
specification files compiled into `pact`; and the compiler's identity. That
identity is the render crate's version, the resolved deployment's version, and
each built-in renderer's name and version. **The git commit is not part of
it**: every commit would make every lock in the repository's fixtures stale. A
renderer whose output changes says so by its version, and the golden files
catch one that forgets. An input outside the set may change and the lock stays
fresh. One that moved, appeared or went is `serving/a-stale-lock`, said at the
lock, naming the input and both digests; the deployment's own text and the
compiler are held the same way, and `pact compile` and `pact render` refuse a
stale revision rather than compile it against the head records. That is how "a
record edit never changes a running revision" holds before the planner of phase
4 exists. A deployment with no lock compiles and renders as `"locked": false`.
No worked deployment is locked; the tests lock copies.

**The renderer contract as built** (§6.3).

- A **render-target record** (`records/render-targets/<t>.yaml`) names the
  built-in renderer that reads it, the substrate record whose slots it shares
  (`records/substrates/kubernetes.yaml` holds the pod template four targets
  write), the objects it writes, its modes in fallback order with what each
  carries and loses, its co-writers with how each is turned off, its rollout
  coupling and limits, its **slots**, the launch variables the target
  supplies, and its **spellings**: how the target spells this catalogue's
  engines, kinds of work, scorers, levels and apis, keyed by the catalogue's
  own names. A slot is a list of alternatives, each with a `versions:` range
  over the target's `build.version`, so a field path that differs by target
  version is data: KServe's record carries both of its API versions.
- Every object, slot alternative, co-writer, limit and supplied variable
  cites where it was read, as `read from <project> <file>:<line>`, or, where
  no clone holds the interface, `unverified: <what and why>`. A guard test
  refuses any other form and any absolute path, and prints every
  `unverified:` entry.
- A renderer writes only through its record's slots, so it cannot write a
  path its record does not cite; a guard holds that every slot a renderer
  uses is listed, and every slot a record lists is written by some render of
  a worked deployment.
- **The harness** gives each field to the first target of a set whose mode
  carries it, renders gateway targets first so the labels they ask for reach
  the workload pods, tries each target's modes in order and keeps the first
  with no refusal (listing why each earlier one failed and what the chosen
  one loses), and then holds every render to one account: each field is
  consumed by the compiler, read, left `unrendered` with a reason, carried by
  a thin piece, or refused. A never field left unrendered is refused
  (`serving/an-unrenderable-required-field`); a field carried by a piece the
  site's profile does not run, or that the piece's row of
  `spec/serving-fit.yaml` `carriers:` does not hold, is refused
  (`serving/a-thin-piece-this-site-does-not-run`); a co-writer whose fields
  the target writes and that is not turned off is refused
  (`serving/a-co-writer-left-writing`); a research engine or package refuses
  every target; a field no target said anything of is completed — refused
  when never, `unrendered` when best-effort. Every refusal names the fact,
  what was wanted, what is available and the action, and prints as a
  diagnostic.
- `unrendered-allowed: never | best-effort` and **`absent-means:`** are
  schema attributes; a never field that is optional must say its
  `absent-means`, or the specification is refused. Where a field's help says
  nothing of its absence, the value that fails closed was chosen and put to
  the owner.
- `observe()` reads target objects back into the observed slice: each unit
  at its revision, each co-writer `enabled` or `disabled`.
- A renderer is pure. It never applies anything, never reads the clock, the
  environment or a file, and never calls a cluster. `pact render --to`
  writes the objects as files.

**Schema additions.** The two attributes above; `deployment.lock`; on an
engine record `image`, `ports`, `launch`, `env`, `probes` and `unit-members`;
on a setting token how it reaches the engine (`into`, `in`, `path`, `unit`,
`written-as`) and `lossy-below`; `unit.members`; on a device class
`platform`, `requested-as`, `cores`, `sockets`, `numa-nodes` and
`instructions`; `cluster.storage`; `probed.machines`; a model part's
`checkpoint-precision` and `precision.parts`; and the render-target record's
fields. `spec/serving-fit.yaml` gained `carriers:` (what each thin piece can
carry), `launch-variables:` (the closed kernel of §4.5, each marked static or
not) and `references:` (the roots a launch, environment or setting value may
name). No new field names a vendor or a family.

**Targets built, and not built.** Seven renderers: **Dynamo** (native, and
staged as one graph per engine family with the walker between them),
**AIBrix** (native, and staged with the walker carrying what its gateway
cannot pair), **LWS**, **KServe** (two API versions from one record), the
**inference gateway** (an InferencePool, the endpoint picker's configuration
and an HTTPRoute; it renders beside a workload target), **Slurm** (job
scripts, one launch line per machine, an endpoints file) and **bare metal**
(service units bound into one failure domain per unit, environment files and
an endpoints file). §14 asked for Dynamo, AIBrix and bare metal; the others
cost one module and one record each, and testing the contract against seven
object models is what showed which parts of it were general. **Ray Serve is
not built**: no clone holds its interface to cite, and its deployments are
program code rather than objects a renderer writes. **Managed endpoints are
not built**: they reach L1 only and need the caller policy of phase 3. No
renderer offers the sidecar mode.

**Evidence.** Between the draft and the build the clones were partly pruned:
their history is empty and many files §9 cites are gone (Dynamo's operator
types, AIBrix's orchestration types, the LWS types file, KServe's v1alpha2
types, the Gateway API Inference Extension's Go API). Each record was
re-read against what survives and cites that, line by line: API reference
pages, the source strings of translated documentation, generated deep-copy
code, conversion code, validation code and tests. Where §9 and a record
differ, the record is what was read. Neither Slurm's directives nor the
service manager's unit lines are in any clone; those slots cite
`unverified:` and the manual they come from (nearly every entry of the two
records; one more, a volume claim, is in the pod template's), and the owner was asked whether manuals count as evidence.
Findings that §9 did not have: a Dynamo pod template's engine container must
be named `main`; Dynamo gives a multi-node component's processes their rank
and leader address but no leader port, and neither LWS nor AIBrix gives a
port, so the port a leader listens on for its workers is the engine
record's own (`port:<name>`), not a launch variable a target supplies; a
worker of a unit that serves from its leader is never probed, or its group
never becomes ready; AIBrix starts every pod of a role from one template, so
an engine that starts its leader and workers with different arguments
cannot be one role there; in the inference gateway, the prefill-to-decode
hand-off happens inside the decode pod, so pact's walker carries it; and a
co-writer a target gives no switch for (AIBrix's per-request routing header)
stays on and is listed as a loss rather than claimed off.

**The edge cases**, rendered on the worked catalogue with the overlay
`tests/trees/serving-render-edges` (held by
`the_edge_cases_render_or_refuse_by_name`):

| Case | Renders | Refused, naming |
|---|---|---|
| a unit of two kinds of member | AIBrix (a role per member, one gang), bare metal (units bound together) | Dynamo, LWS, KServe (one worker template); Slurm on the worked record (its heterogeneous-job lines are not in it) |
| one pool on two device classes | every target, one object or role per class | — |
| two engines in one deployment | AIBrix, LWS, KServe, the gateway, Slurm, bare metal; Dynamo staged, one graph per engine | Dynamo, for an engine its record spells no backend for |
| an operator pool | LWS, KServe, Slurm, bare metal; AIBrix staged (no role label for the kind) | Dynamo and the gateway, naming the kind |
| the image family | — | every target: no launch writes a part's number format (Dynamo and KServe also name the kind and the api) |
| the speech families | AIBrix, LWS, Slurm, bare metal (each reads `stale-at-most: none` on an engine's own in-place cache) | Dynamo and KServe, naming the kind and the api |
| processors only, at the edge | every target; nothing carried by a piece the edge does not run | — |
| a package upgraded between revisions | every id, object name and disturbed unit kept; the revision moves | — |

**What integration settled.** Where the slices met, these were decided
when phase 2 was put together:

- **Places print as files.** The `at` a resolved deployment prints (a
  node's provenance, a row of the fields table) and the `at` of a refusal
  is the catalogue-relative file. Line and column stay in the diagnostics,
  which still point at the line. A line moves when keys are written in
  another order, and the printed form and its digest must not, so
  reordering any map or keyed list of a deployment now moves no byte of
  `pact compile` or `pact render`.
- **Keyed lists in key order.** The revision's `spec` digest, and the
  lock's digest of the authored deployment, are taken with every keyed list
  (a field with `keyed-by:` in the schema) put in the order of its keys.
  `pact_doc::digest` sorts map keys and keeps list order.
- **Member edges name members.** A unit edge between two members of one
  unit has ends of kind `member`, named `<pool>/<member>`, so two such
  edges of one pool never fold into one node.
- **Placement and lossiness are printed.** Each assignment group carries
  its `placement`: the device kind, per node, scale-up, how each substrate
  asks for it, platform, cores, sockets, NUMA nodes, instructions, and the
  static launch variables of one member, written as literals. Each setting
  says whether its value may change an answer (`lossy`).
- **One account per field in a set of targets.** A workload target starts
  only the pools whose engine it was given. It says a thin piece carries a
  field only when the field was given to it or to no target of the set. So
  `--target dynamo --target lws` never starts a pool twice, and
  `--target lws --target llm-d` never covers a route field twice.
- **Text targets read an engine's own cache as the container targets do.**
  Slurm and bare metal read `keeps.<k>.stale-at-most: none` when the keep
  is an engine's own in-place cache of a pool they start. A written bound
  other than `none` is still refused.
- **A refusal always says what is there.** No refusal is printed with an
  empty `available`.
- **The worked catalogue.** token-engine-a and token-engine-b listen on a
  named port, `coordination`, and their workers reach the leader at
  `port:coordination`. The port a leader listens on is the engine's own:
  no target supplies one. Site B runs the profile `site` and has the
  probe's `probed.yaml`. `chat-pp2` therefore renders on Dynamo, LWS,
  KServe, Slurm and bare metal. AIBrix refuses it by name, because AIBrix
  starts every pod of a role from one template and token-engine-a starts
  its leader and its workers with different arguments. Whether the worked
  engine should use one launch for every machine is put to the owner.
- **Catalogue files.** A `.pact` file inside a catalogue folder (one with
  `catalog.yaml` at its top and no `workspace.yaml`) is read as a
  catalogue's, with or without a `catalogue` line.
- **Parts at their own number format.** The memory fit counts a model
  part's weights at the pool's `precision.parts.<part>`, then
  `precision.weights`, then the part's `checkpoint-precision`, then the
  row's. This is the order the answer class and the recompute fit already
  read.
- **The registry may name its targets.** `no_target_is_named_outside_its_own_module`
  lets `crates/pact-render/src/targets/mod.rs` name a target only on its
  `pub mod` line and in its `renderers()` entry.
- **Commands and rules.** No command or rule was renamed. Phase 2 added the
  commands `pact compile`, `pact render` and `pact check --lock`, and these
  rules: `serving/a-stale-lock`, `serving/a-lock-written-by-hand`,
  `serving/ports-that-do-not-meet` (V19),
  `serving/a-platform-the-engine-does-not-run-on`,
  `serving/two-version-ranges-for-one-build`,
  `serving/a-launch-variable-outside-the-kernel`,
  `serving/launch-arithmetic-in-a-record`,
  `serving/a-deployment-that-cannot-be-resolved`, and for renders
  `serving/a-target-that-cannot-carry-it`,
  `serving/an-unrenderable-required-field`,
  `serving/a-thin-piece-this-site-does-not-run`,
  `serving/a-co-writer-left-writing`,
  `serving/a-launch-variable-the-target-does-not-supply`,
  `serving/a-read-the-mode-does-not-carry`,
  `serving/a-slot-written-without-its-place` and
  `serving/a-unit-with-no-machine-to-run-on`. The specification gained
  `schema/a-never-field-that-says-nothing-when-absent` and
  `schema/no-such-render-allowance`, and the language gained
  `lang/a-catalogue-block-in-a-workspace`. Three phase-1 rules now cover
  more cases. `serving/a-part-the-model-does-not-have` also refuses a
  `precision.parts` key. `serving/a-capability-reference-that-does-not-read`
  also refuses a `lossy-below:` that is not `model.<fact>`.
  `serving/a-name-for-nothing` also refuses a launch reference to nothing
  declared.

**Deferrals closed and still open.** Closed in phase 2: the "cannot fit" half
of `on-failure: recompute`; rule 15's added causes (a setting below a model
fact, a part run narrower than its checkpoint); version ranges that exclude
a build, and two ranges for one build; the platform part of the capability
key (§17.9); the checks a launch needs (a variable outside the kernel, a
reference outside the closed roots, arithmetic in a record); printing a
catalogue as one `.pact` file and building it back; doc 101's test 16.
Still open: the Python guards of §17.7 (adapters; *built 2026-12-22,
§17.15*); R14 and R15; doc 101
§4.11's round trip through a third-party rendered spec (none is in the
repository, and a renderer never reads one back); `retire` ops, computed
from an observed diff in phase 4; applying anything (C5), the walker, the
engine agent, the controller and the drivers (phase 3); a quantised part on
any target, since no launch reference writes a precision (put to the owner);
the fields doc 101 §11 puts with `pact demand`; and the sidecar mode.

**What the review of phase 2 settled** (2026-12-21). A review of the built
phase found renders that exited 0 while the target would have served its own
default, or nothing. Each was fixed with a test that fails without the fix;
what was not fixed is listed as such.

- **A launch field is read only when the launch writes it.** The fields only
  an engine's launch can carry — each axis of `unit.parallel`, `models`,
  `runs`, `can-run`, and each run work's `kind` — were counted read by path
  pattern on every workload target, though nothing written held them: the
  engine got `serve <model> --devices 4` whatever the layout, and both halves
  of a prompt/answer split started alike. Launch assembly now records which
  fields of the pool a filled value came from (`Assembled::wrote`) and why the
  rest are not written (`Assembled::unwritten`), and every renderer reads a
  launch field only when it was written; otherwise it is left out, and a
  never one refused. The data path is new: a reference root `parallel.<axis>`
  in `spec/serving-fit.yaml` `references:` (the unit's degree on that axis, 1
  where it does not split on it; a name the engine does not list under
  `parallel-axes:` is `serving/a-name-for-nothing`), and an engine record's
  `launch.runs-only.<kind>`, the arguments that make a member run that kind
  of work and no other (keyed by no listed kind: the same rule). A pool of one
  kind of work on an engine that lists more is started with them; a pool of
  several kinds runs the engine's default, which serves every kind. An axis
  of degree 1 on a member of one device is written by the device count. A
  pool that loads several models is refused at `models`: a launch names one
  (`model.name`). The worked engines name their axes, and token-engine-b and
  the item engine name their kinds.
- **V19 holds an engine's state.** A hand-on whose payload an engine marks
  `engine-state: yes`, and whose attributes are not known on both ends, is
  now refused as `serving/ports-that-do-not-meet` (before, only a known
  difference was), at the receiving pool's line in the deployment's own
  file. Keep edges are held too: the store's writers (its `home`, else the
  pools that hand into it) against the pool that reads it. Still narrower
  than §7.4: two ports whose fingerprints differ only in the engine, its
  build or the parallel layout, with every attribute the payload lists known
  and equal, pass — the attributes are what the receiving engine reads; and
  a payload that is no engine's state, or a store whose writer is not known,
  may stay `unknown`.
- **Names.** Two pools of one deployment, a pool and another pool's part on
  one device class, two pools of two deployments, or a deployment and a pool
  that come to one name once made a name a target takes
  (`<deployment>-<pool>[-<class>]`, lower case, runs of anything but letters
  and digits made one `-`) are refused by the checker,
  `serving/two-names-that-render-as-one`, at the one that sorts second. The
  Writer refuses a second object of an id or a file it already holds,
  `serving/an-object-written-twice`, so no render overwrites one in silence.
- **Placement on machines.** Bare metal and the batch scheduler place every
  process holding its engine's ports on its machine, so two processes of one
  deployment that listen on one port never share a machine (or the render is refused, naming
  the port), and bare metal selects the devices it placed each process on,
  by the variable the device class names for it (`requested-as.<target>`,
  through the record's `device-selection` slot). The pod targets place every
  pod by the labels its class's machines carry (a device class's new
  `node-labels:`, through the substrate's `pod-node-selector` slot), and a
  processor class's member asks for its cores; a class nothing keeps apart
  (no labels, and no device name of its own on the substrate) is refused at
  `runs-on.devices`.
- **The gateway.** The InferencePool's endpoint picker is rendered: a
  Deployment running the picker the record spells, reading its configuration
  from the ConfigMap mounted as a folder, and the Service the pool names. A
  route the walker takes through several pools uses the picker's
  `header-profile-handler`: the walker asks for one stage per call, naming
  its profile, as llm-d's coordinator does (a handler that ran every stage
  in one call would land each request on the answering pool, which runs it
  whole). When a pool's member answers calls on its leader alone, the
  gateway asks the workload targets for a label on the answering pods
  (`pact/serves`, `PodLabel::serving`), LWS and Dynamo put it on the leader's
  template only, and the pool selects by it; KServe and AIBrix, which label
  every pod of a group alike, refuse such a pool beside the gateway.
- **Dynamo.** Every engine pod that answers calls runs the Dynamo runtime
  beside the engine as an init container (`spellings.runtime.sidecar`):
  Dynamo's sidecar mode, so a worker registers with Dynamo's discovery
  whatever its own launch is. Every typed component carries the record's
  runtime version (`runtimeVersionOverride`, canonical `MAJOR.MINOR.PATCH`),
  which admission requires. A record that names no runtime, or no canonical
  version, is refused. `DYN_DECODE_FALLBACK` is read as upstream says it:
  what happens when no prefill worker is available, not a transfer that
  fails after one was chosen.
- **KServe.** The service writes the engine's program as the container's
  `command` (an engine image's new `command:`), so the preset's command,
  which starts the preset's own engine and would take the launch as extra
  arguments, is replaced; and the engine's ready probe as the startup probe.
  An engine that names no program is refused, naming the preset.
- **AIBrix.** Every pod the gateway is offered carries
  `model.aibrix.ai/engine`, as the record spells the engine; an engine it does
  not spell is refused, and a pair the gateway routes on an engine whose
  pairing needs an annotation no slot writes is refused. The StormService is
  still written without `spec.selector` or template labels: the types are
  not in the clone, so whether the CRD requires them is put to the owner, and
  both modes' `loses` say so.
- **Substrates.** A render target's `substrate:` that names no record under
  `records/substrates/` is `serving/a-name-for-nothing`, once, at the line.

Rules added by this review: `serving/two-names-that-render-as-one`,
`serving/an-object-written-twice`. Rules that cover more:
`serving/ports-that-do-not-meet` (above), `serving/a-name-for-nothing` (a
`parallel.` reference, a `runs-only` kind, a `substrate:`),
`serving/a-unit-with-no-machine-to-run-on` (a port), and
`serving/a-target-that-cannot-carry-it` (the cases above). Schema fields
added: `engine-launch.runs-only`, `engine-image.command`,
`device-class.node-labels`.

**Still recorded as not built** after that review, each deferred to the
optimiser IR or to the phase that applies and observes (§14):

- **Ops and interfaces on nodes.** No node of the resolved deployment
  carries an `op` from `spec/kernel.yaml` or interface columns (§7.2); render
  legality is a record's `carries:` patterns, not §7.3's op-and-interface
  check. Deferred to the optimiser IR.
- **The IR version a consumer lists.** `resolved-version` is printed and is
  part of the compiler's identity; no renderer's `describe()` lists the
  versions it reads, so none refuses one (§7). Deferred to the first change
  of that version.
- **The lock's `needs:`.** The lock records the compiler's identity and
  digests; it holds no `needs: {schema, walker-ir, reconciler}` minimums
  (§8.6). Deferred to phase 3, where the walker and reconciler exist.
- **`shares`, transports and axis edges.** `shares-devices-with` is a row of
  the fields table, not a `shares` relation on R; a cut edge's transport is
  the hand-off's unassigned `over:` list, not a choice; an axis edge's
  cadence is empty and its collective is only in its completion text (§7.6).
  Deferred to the optimiser IR.
- **The observed slice.** `observe()` reads back units (revision, role,
  mode, replicas) and co-writers. It reads no config generation per gateway
  replica; `drained` is always false, and `generation` is set only by
  Dynamo, from Kubernetes' `status.observedGeneration`, not PACT's (§6.3,
  §8.7 rule 3). Deferred to phase 3, where something drains and a
  generation is written.
- **The lift test.** `the_resolved_deployment_lifts_back_to_the_merged_spec`
  lifts the fields table; the typed nodes renderers read (each pool's
  engine, models, works, layout and settings) are now held to their rows of
  that table, not lifted themselves, and there is no lower(lift(ir)) half
  (§15 test 35, narrowed).


### 17.12 Amendments recorded while building phases 3, 3b and 4

*Added 2026-12-21, while phases 3, 3b and 4 were built. Like the sections
before it, this one records where the build departed from the design above,
what it decided that the design left open, and what it could not do. Where it
and an earlier section disagree, this one is the later decision.*

**Scope, as the owner decided it.** What PACT owns, as pure functions and
data. The walker, the engine agent, the controller, the reconciler, the
gateway's admission, the drivers and the observer are each built as a
*planning function* over the resolved deployment and an observed state: it
returns ops, plans, decisions and refusals, and nothing applies them, calls a
cluster or touches the network. The optimiser IR of §7 (L0, L1, L5, L6, choice
nodes, costs, rewrites) is not built; live change diffs and plans over the
resolved deployment of §17.11 and its observed slice. Operator pools count as
configuration (Q1 closed).

**Where it lives.** A new crate, `pact-control`, above `pact-loader` and
`pact-render`, with one module per component: `demand`, `walker`, `agent`,
`figures`, `substrate`, `bundle`, `observed`, `change` (the diff, drift,
fencing, the fault lane and the planner), `laws` and `gate`. Each module's
`mod.rs` holds the types and signatures every other module calls; each
signature delegates to the body in a submodule of the same module, and no
module reaches another's submodules. Checker rules the new components need
are in `pact-loader` (`serving/{demand,protocols,verbs,ladder,adapters,exposure,profiles,revision,writers,decisions,bindings,answers}.rs`),
so `pact check` holds them without the control plane. The new commands —
`pact demand`, `pact walk`, `pact publish`, `pact bundle`, `pact observe`,
`pact plan-change` — print, and write files only where they are told to
(`--into`, `--to`). Three runtime-state formats are PACT JSON read strictly
(unknown keys refused), not schema groups: the per-step trace, the observed
state (documented in `crates/pact-control/src/observed.rs`) and an engine's
`describe` output. The guard `no_checker_branches_on_an_engine_name` reads
the whole new crate and `spec/serving-{change,gate}.yaml`; a render target's
name is refused anywhere in it.

**Two new tables.** `spec/serving-change.yaml` — change classes by path or
bind time, what is topology, which inputs are platform, what is never
diffed, drift families, the writer table and fencing (priority, leases,
generation, on-lease-expiry, time sync); first matching row wins, topology
before classes. `spec/serving-gate.yaml` — ten facts of a change and the gate
each needs (`full`, `smoke`, `none`, `key`; dark or not), and
`minimum-cases: 1` (Q5's default). Both are lock inputs.

**The schema, as the foundation wrote it.** Thirty-four groups were added
(`revision`, `hold-condition`, `session-policy`, `traffic-split`,
`prediction`, `caller-class` and its rates and retries, `start-rung`,
`boot-failure`, `adapters`, `restart-budget`, `kept-warm`, `settle`,
`step-limit`, `alternative`, `reuse`, `request-edit`, `value-source`,
`copy-rule`, `member-fact`, `failure-call`, `verb-token`, `call-shape`,
`remote-scorer`, `stream-rate`, `cache-skip`, `binding`, `bound-agent`,
`suite-fact`, `verdict` and its key and result). Departures from the plan:
the lock's `needs.schema` is the spec version string `pact.dev/v1`;
`route.pairs-within`, `replicas.when-bounds-conflict` and
`replica-bounds.on-signal-loss` / `when-it-runs-out` are best-effort, not
`never`, because no renderer marks them carried yet (a `never` field no
target writes refuses every render) — they become `never` when the
renderers mark them carried by the walker and the controller;
`round.counted-in` is text held to the quantity list by the checker (a YAML
alias cannot precede its anchor); a plugin's `verbs:` are `verb-token`s as an
engine's are; `stage-contract:` rows carry `in: request | response`;
`Demand.totals` names no family; `pact compile` does not print the lock's
`needs` (the lock does). Integration then changed three: `binding.judges`
names `[models, pact:models]`, so a suite graded by a model `pact` ships can
be recorded; `measurement.served-window` is the context window as served, in
tokens (§5.2 of doc 101), not seconds; and an observed unit gains
`started-at` and `rotations` (below).

**The closed kernels, counted.** `spec/kernel.yaml` `kernels:` holds
sixteen kernels, each one list shared with exactly one other place (a schema
field's choices or field names, a spec table, or a Rust constant), and
`every_closed_kernel_is_one_list_and_counted` holds the two equal (§15 test
42, extended). A word is a *member* when a fixture writes it, *proposed* when
it is design no fixture writes yet (in the list, checkable, not counted), or
*considered* (in no list). `kernel-growth.added` is **5** — the five phase-1
verbs (`rebalance-pools`, `replace`, `resize-batch`, `resize-unit`,
`scale`), admitted and counted (Q1 of the plan: packages are immutable) —
and phases 3–4 added none: every connector read fit the existing dispatch
members (NIXL push is `concurrent-rendezvous`). Words moved from proposed to
members because a fixture now writes them, each `since: design`: value
sources `literal`, `minted`, `member`, `from-response`; minted `uuid`, `u63`;
producer failure `fail-consumer`, `abort-consumer`; verbs `describe`,
`resume`, `weights.update`, `memory.release`, `memory.resume`,
`adapters.load`, `adapters.unload`; call shapes `file-replace-then-reload`,
`signal`; statistics `share`, `percentile`. The reconciler's plan ops and
change classes stay proposed: no author writes them, a plan prints them, and
the rule is about what a fixture writes. Found and not taken (candidates for
a fixture that needs them): a value that is the chosen member's own address
or a port it was configured with, a request header, removing a field, and a
minted value with a fixed prefix — all four used by the proxies of the
connectors read, and marked `unverified:` in the fixture's entries.

**Demand (doc 101 §5.1; phase 2 of doc 101).** `pact demand` derives one
demand per agent and the model it binds (`unpinned` when PACT picks by
`needs:`; a `model-for-checking:` gives a second demand whose measured lines
are unknown). Every spread figure is a value the trace holds — the lower
median as typical, the nearest-rank p95 — and reuse is unknown unless every
step says `prefix-tokens`. `turns.gap` is the p95 gap (Q3); the mean is
printed and never compared (doc 101 test 13). A round's load is keyed
`<work>.<quantity>` and counted only against a deployment. `--into` writes
`deployments/<d>/expects.yaml`, keeping the host's `arrivals:` (Q2), and
refuses a deployment that writes its own `expects:`. The served window is the
row's `capabilities.context-window` until an engine declares a neutral
setting for it. `pact check` warns of a sticky route's session cache that
forgets before the p95 gap (`serving/a-cache-that-forgets-before-the-next-turn`).
Not derived: `knowledge:` as an embedding work kind; request shapes split by
case (one shape, share 1).

**The stage contract, the dispatch kernel and the walker (§6.6, §6.8).**
Each cut edge's hand-off is resolved at compile time to the producer end's
`hand-off-protocol` entry — the engine record's or an installed plugin's,
under the capability key — and copied into `edges[].protocol` as its six
moves only, keys sorted; the stage contract wins where both ends take it.
Integration made the checker and the capability key read plugins' entries
too, so a deployment on a plugin-provided connector need not write
`protocol:` (pd-split@2's own comment). `walker::plan` turns the moves into
field sets sorted by pointer and never reads a pointer's meaning
(`the_walker_parses_no_hand_off_field`). Under `pairs-within: fingerprint`
an engine-state hop whose fingerprints are unequal *or unknown* is refused
(fail closed); billing counts route steps; a chooser's scorer is answered
by the gateway, by the walker, or remotely by an operator pool. Integration
made the checker count a work run only by a chooser's `by-pool` pools as
reached by that chooser (its answer goes to the chooser), so an operator
pool needs no route step of its own. The resolved deployment still names a
scorer's record but not its `rendered-as`, `remote` or `by-pool`, so
`walker::plan(rd)` alone plans every scorer as the walker's; `pact walk`
reads the records (`plan_with`). Walk-time rules beyond the plan's:
`serving/a-scorer-no-pool-answers`, `serving/a-recompute-the-receiver-cannot-run`.

**The engine agent's verbs, the start-up ladder and adapters (§6.4; doc 101
§4.11f, g).** The verb kernel is read by the checker from
`spec/kernel.yaml` and held equal to `pact_control::agent::VERBS`. A change
target's token must say `needs-first`, `if-pre-empted`, `on-lease-expiry` and
every field its call shape needs. `confirm` holds an engine's `describe`
output to the pool's engine, build, platform and tokens; the verbs a change
names are held by `confirm_in`, because a pool carries no changes. A verb
with no call is `unsupported`, and the planner replaces the unit. A
pre-empted `poison-unit` call leaves the unit unroutable, replaced at its own
revision; unknown words fail closed. Each rung of `if-it-will-not-start:` is
an RFC 7386 patch, and the whole deployment is checked with it applied; a
precision change in a rung is a note held by the eval gate, not an error;
the stock rung removes every pool's settings and is tried last whatever
failed. Adapters' slots and rank are neutral settings (Q5); an adapter row's
`served-by` names the deployment that loads it as an adapter. Nothing
checks an adapter's rank (no row records one).

**Figures come up (doc 101 §5.2, §4.11c, j, l, m).** Prefix reuse is read
off the deployment in one place (`exposure::prefix_reuse`), which the check
and the publisher share; `found-by: prefix` counts as found by the request's
start. A measurement's `guaranteed` reuse is held to the build;
`opportunistic` is what a run saw and is not. `pact publish` prints the row
patch and the cost to serve — it writes nothing into a tree; a measurement
with no harness or sample size publishes nothing; no figure is extrapolated
past the longest input measured; a planner's `predicted:` is never read;
`tool-calling: parallel` is never published. `figures::bind` rebuilds a run
from the demand's spreads (a demand carries no single trace), prints both
bounds, decides on the optimistic one only when the row's deployment
guarantees reuse, makes a promise implied by `feel:` provisional rather than
refusing on it, and names the first other measured row that would bind. It
checks `per-word-under`, `first-reply-within` and `finishes-within` only,
and does not compare a measurement's statistic with the promise's. §15 test
1 is built: the fresh-names catalogue, every renamable name minted at test
time, checks, compiles, renders on two targets per deployment, walks and
publishes to output equal to the original's under the renaming.

**Beyond Kubernetes (§6.7; phase 3b).** A job on a substrate whose record
states `max-walltime` is rotated at `started-at + max-walltime −
rotate-before`, at its own revision and stored fingerprint, through reserve
→ rotate → verify → shift-split (the endpoints file) → retire, the old and new
serving together for `rotate-before`; no capacity for the overlap is the
on-stall trigger, carried as a reserve-op check. The job's start is a fact
the substrate reports: integration added `started-at` and `rotations` to the
observed unit, so `substrate::rotate` reads them from an observed-state file.
The replacement job is the same render, renamed `-r<n>` and unpinned. The
job script still writes the scheduler's own `walltime` beside the neutral
`max-walltime`, held equal by a test (one source needs the schema crate in
the render crate). Every launch variable of the kernel is supplied or
refused by name on both text targets. Bare metal's supervision is a restart
budget (the pool's, or the record's defaults written out), the container
runner's health check on the engine's `alive` probe, and one failure domain
per unit. The edge profile refuses what it does not run
(`serving/a-feature-this-profile-lacks`), and an engine, plugin or image
that may fetch at start on a site with no way out
(`serving/fetches-at-start-unknown-offline`); approximate work there needs a
local gate whose judges are bundled. `pact bundle` builds a manifest from the
lock, verifies a bundle by digest on read, fetches nothing, and reads only
`artefacts/sha256-<hex>` files its manifest names; the mirror check refuses
collecting what a revision may still run. Signatures are not checked (no
format exists).

**Observed state, the diff, drift, fencing and the fault lane (§8.1, §8.6,
§8.7).** The diff reads each path's running value from what the target
reports, else from the stored compile output of the revision the pool's units
run (the revision most replicas run), never from the previous revision's
intent; a role change is T and U, never R; derived edges are compared by
strength. A platform change (P) needs each running revision's lock inputs,
which an observed state may carry; without them the diff says nothing of P.
Kept state *moves* only when the running end lists `kv.export`, the target
end `kv.import`, and both fingerprints are fully known and equal; otherwise
it is replayed, which is exact; a move in a codec its engine marks lossy is
lossy. A stale observation plans nothing. Drift is an event; `adopt-as-proposal`
prints a patch and never applies it. Admission holds a live write to the
topology rule, the fence generation, the writer table, time sync for leased
ops and kv fingerprints; leases are taken all or nothing in unit-id order;
on lease expiry a drained unit resumes and nothing else moves. The fault lane
replaces a unit from its own stored revision; another device class is
refused as a revision; a pre-emption notice drains within it. Every
Kubernetes target's `observe` reads `pact/pool`, `pact/generation` and
`pact/drained` from the labels it wrote (the generation from the object's own, §17.17), and ready replicas where the
upstream status field was read; integration made the inference gateway write
`pact/generation` on every object it labels. `lock::unmet` refuses a
revision whose `needs:` the control plane does not meet. Not covered: hung
detection (the fault lane is given the unit), per-verb lease-expiry words
beyond `drained-units: resume`, time sync from the site profile.

**The planner (§8.2–§8.5).** Capacity decides the kind: a surge when the
devices the target needs beyond what is running fit the observed free
devices, else interleaved with the largest `k` keeping every invariant at
every step in a pure simulator, else refused naming the invariant and the
free devices. `capacity-at-least` counts units; measured capacity at
`planned-for` is not computed. A dark gate goes before any shift; no shift
precedes the verify of every object a build before it applied, on any target;
holds never pass an unknown value and stall past `finish-within`; retirement
waits for pinned sessions. Supersede and resume plan from observed state
only. A rollback pre-empts, keeps the restored revision's running units,
re-applies its stored render, and is gate-exempt only while the restored
revision's verdict key still matches. Not built: counts sized by the count
lane during a ramp (shifts say `counts-sized-by-share`), migrations (class
S), the package's `must-hold` atoms as plan invariants, and rotation and
fault ops inside one plan.

**Control laws (C9) and rule 5.** The four laws clamp every value to the
revision's bounds; the count lane decides all pools together through the
checker's own replica solver, gives bounds way in the written
`when-bounds-conflict` order with the critical-path floor kept, and proposes
a unit replacement where a law asks past `at-most`; the tuner lane never
crosses an answer class, read by the checker's own class function. What a
pool's inputs do not say — the line a signal is held to, the critical-path
pool, devices, money, idle time — is a separate input the controller fills
(the observed-state format carries none of money or idle time). Rule 5
(`serving/two-writers-for-one-field`) refuses a change writing a count its
pool `follows:` a signal for, a change writing a `tuned` value other than
the one its `by:` names, and two changes writing one path; the phase-1 trees
`serving-records` (chat-split) and `serving-split` had that conflict and now
have one writer. At run time a target's own controller observed writing a
count stops the count lane (`serving/two-writers-at-run-time`). A
`spends-at-most` with no `when-it-runs-out` holds at its floor, as the schema
reads the absence, rather than being refused (doc 101 §4.11i says refused).
`admits.sheds-when` fails open on an unknown value; its schema type names no
measured value (an owner's question, below). Replica bounds above 2^53 are
held exactly. `on-schedule` is not built.

**The eval gate (C11; doc 101 §7.1).** A change's facts are taken from the
stored and target compile outputs and the diff; the gate each needs is read
from `spec/serving-gate.yaml`, the heaviest winning. The bound set is direct
and through callers' fallbacks. A verdict key is
`<deployment digest>@<lock digest>` (the computed lock's when unlocked),
with the bound set, suites and judges; it goes stale naming the part that
moved; a smoke verdict does not satisfy a full need, nor a lit one a dark
need. Nobody bound means no gate, with the facts kept as reasons. A
workspace with no suite, or fewer cases than its site asks, cannot vouch. A
change that would upgrade its own judge is refused. Reports are scoped: a
held workspace's owner sees its failed cases, everyone else that it is held.
A fallback no verdict covers is a hold reason, not a refusal. An answer
cache found by similar meaning makes the works it answers approximate. The
gate's acceptance tests are library-level: no render target carries a pool's
non-checkpoint number format, so the fixture's fp8 revision is planned with
no render target (an owner's question, below).

**§15, the names.** Tests 6, 12 (run-time half), 14–18, 20, 21, 23–28, 30,
33, 34 and 42 (extended) are built under their own names; test 1 is
`fresh_names_need_no_binary_change`; test 2 is still
`no_checker_branches_on_an_engine_name`, now reading the control plane too;
test 11's run-time half is `a_tuned_range_may_not_cross_an_answer_class_at_run_time`;
test 29's run-time half is `one_writer_per_count_at_run_time`; test 22
remains the static rule of phase 1. §10's scenarios each have a test named
for what PACT decides (`a_fault_replacement_keeps_revision_and_fingerprint`,
`a_preemption_notice_drains_within_it`, `leases_are_taken_in_one_global_order`,
`lease_based_ops_need_time_sync`, `follow_ratio_moves_counts_within_bounds`,
`infeasible_bounds_keep_the_critical_path_floor`,
`a_shift_waits_for_every_target_it_routes_to`,
`gateway_replicas_that_disagree_hold_the_shift`,
`retirement_waits_for_pinned_sessions_then_applies_the_policy`,
`a_plan_resumes_from_observed_state`, `a_numerics_change_runs_the_smoke_subset`,
`a_gate_report_is_scoped_to_its_workspace`, `a_new_binding_needs_its_own_key`).

**Fixes after the phases 3–4 review.** What the review found the planner,
the gate, the bundle and the readers did that §8 does not, and what they do
now:

- *Plans are held to what is observed and applied.* Units an earlier (or a
  superseded) plan drained are taken over by the next rebuild before more is
  drained, so a plan resumed or superseded after a drain converges. Every
  instance is costed by its own revision's shape, not the target's. A
  build's `disturbs` folds in every instance of another revision the render
  says its objects restart (`Op.disturbs`, widened by `rollout-coupling`);
  the simulator removes them and counts their pool as serving whatever is
  routed to it from then on. Each build, rebuild and verify op says, under
  `replicas`, how many target instances of each pool exist once it is
  applied: a build applies its objects at that count, not the render's
  floor (a reduced dark unit is one of each), and a verify waits for that
  many ready at the plan's generation. A drain advances once as many
  replicas as it names are drained. With nothing running and too few
  devices, or any plan that ends below a floor, the plan is refused.
- *The ramp.* An interleaved plan shifts along `revision.ramp`, each step no
  further than the capacity built so far carries; before a gate that is not
  dark only the canary step runs.
- *Fencing (rules 5, 12).* Every leased op (reserve, build, rebuild, drain,
  retire, verb) takes its leases against the observed state: a plan is
  refused where time sync is not known (`serving/a-lease-without-time-sync`)
  and held at the first op whose lease another holder has.
- *Stale observations.* An in-flight plan now says which of its ops built
  units (`in-flight.builds`, from its stored plan); a build done and not
  seen, or done ops with no `builds:`, refuse planning
  (`serving/a-stale-observation`).
- *Measurement on the canary.* A metric sample names the revision it was
  measured on (`metrics[].revision`); verify's routed request and hand-off,
  and every `holds-if` condition, read only samples of the revision the op
  acts at, over exactly the window the condition names; a sample of no
  revision never passes.
- *Verbs and the gate.* An adapter's weights (`adapters.loaded.<a>.model`)
  are part of what a pool loads: changing them is `models-change`. Under a
  dark gate no verb is called in place (the pool is a unit replacement,
  flagged `verb-under-a-dark-gate:<pool>`); under another gate the verb goes
  after it; `serving/a-verb-before-its-gate` refuses any other order.
- *Topology.* `spec/serving-gate.yaml` has a `topology-changes` row (smoke,
  dark): class T is "smoke always", as §8.1 says, whatever the class. A pool
  only the target has is topology: its `models` and `precision` are not a
  models or precision change (aggregated to disaggregated with one model is
  smoke, dark, as §8.3 writes).
- *Splits by workspace.* No op routes by caller identity, so a revision
  whose `splits-traffic` (by workspace) keeps a workspace on the previous
  revision is refused by the planner
  (`serving/a-split-the-planner-cannot-carry`) rather than planned as if
  every caller moved; the gate still names the split and leaves the
  workspace's suite out of the key.
- *Rollback.* A rollback must compile to the restored revision's stored
  output but for `revision.*`; one that adds a fallback or changes anything
  else is refused (`serving/a-restore-that-is-not-the-stored-revision`), so
  it is never gate-exempt by the restored revision's key. Drained units of
  the restored revision are taken over or retired, never left drained.
- *The judge.* A judge is inside the change when a deployment serving it
  may fall back to a model the change serves (`gate::bound::moved_by`).
- *One bound set.* The bound set is read in `pact-loader`
  (`bindings::bound`): the gate, the air-gap bundle's eval sets and judges,
  the edge profile's judge check and the lock all read it. An air-gapped
  revision's lock (`egress: none`) pins the bindings bound to it, their
  judges and the signature roots, so one lock digest gives one bundle and an
  error in a binding it reads refuses the bundle. `pact bundle --verify`
  refuses a manifest that cannot be a whole bundle (no deployment, a lock
  that is no digest, no artefact, no image or weights), and `--against
  <deployment>` rebuilds the manifest from the lock and requires every
  artefact of it.
- *Hand-off entries.* Two ends of a hand-off on two engines that list the
  entry carrying it unlike (another `dispatch`, other moves) are refused at
  check (`serving/a-protocol-entry-that-does-not-read`, naming both records).
- *Readers.* A trace whose prefix is longer than its prompt, a step that
  ends before it starts, a step number twice, a case run twice, audio below
  zero, or counts (or totals) above 2^53 is refused; `pact publish` refuses
  a measurement the checker refuses, and a blank `harness:` names none.

Recorded as not built after that review: reserving the devices an
interleaved plan drains for the rebuild that follows (its `reserve` holds
only what is free at the start); `keeps-previous-for` defaulted from the
gate's detection horizon (the mirror and `retire` read only a written
value); a unit that exhausts its restart budget during a rollout as a
`holds-if` hit; refusing U or T ops on an `egress: none` site whose bundle
lacks an artefact (`pact bundle` refuses it; `pact plan-change` does not
read the bundle); `capacity-at-least` from observed load (it is the smaller
floor sum); `served-first` derived from an agent's `feel:`, and the caller
policy fields `blocks`, `mirrors-to` and `meters`; a measurement's
`statistic` carried into what it publishes and binds; and a deployment that
scales to zero priced at a measured throughput.

**Not built in phases 3, 3b and 4.** Anything that runs: no walker, engine
agent, controller, reconciler, gateway, driver or observer process — each is
a planning function. C7's in-engine halves and sidecars; C10 calibration
beyond publishing measurements; rendering the remote-scorer plugin into a
gateway's own configuration (the walker's plan carries it); the sidecar mode
of any renderer; Ray Serve; managed endpoints (`unpinned` is computed and
nothing derives it); the optimiser IR and `pact plan` (phase 5); the Python
port of any of it. Phase 3's fixture of doc 101 — "one deployment measured
on real hardware" — is not met: every measurement in this repository is
illustrative. §10's rows that are not PACT's in these phases: the optimiser
on a stale base, managed-endpoint drift, region failover at run time (the
static rule exists), and a record edit proposing a revision N+1 (phase 2
holds running revisions; proposals are C12's).

**Questions left to the owner.** (1) No renderer carries a pool's
non-checkpoint `precision.weights` (every target refuses it), so an fp8
revision is checked and gated but cannot be rendered: either an engine record
spells the weights' format as a setting a renderer writes, or doc 101 §11's
phase-4 fixture is read as planned with no render target, as built.
(2) `admits.sheds-when` is one `hold-condition` with no name for what it
measures; a `map of group:hold-condition` keyed by the measured value, as
`revision.holds-if` is, would let the gateway's admission read it without
its caller naming it. (3) The four best-effort fields above become `never`
once the renderers mark them carried.

### 17.13 Amendments recorded while building phases 5 and 6

Phases 5 and 6 were built on 2026-12-22 as pure functions and data, with
the owner's scope as before: what PACT owns, never a process. Nothing
applies anything, calls a cluster, reads a clock or touches the network;
time is an input and every command prints, or writes a file only where it
is told to (`--into`, `--to`).

**Where it lives.** A new crate, `pact-ir`, above `pact-control`, holds the
optimiser IR and everything that reads it: the builder, the invariants,
rewrites, the optimiser interface, the predictors, `pact plan`, pushdown's
conservation checks and the profile reader. Nothing below it depends on it,
and it is not built for wasm. The IR is split in two, as the owner decided:
phase 2's resolved deployment is unchanged and stays what checking,
diffing, rendering, walking and live change read (its version did not
move, and no render golden or lock digest moved for the IR); the optimiser
IR is built on top of it. The IR is a compiled artefact, never a kind: no
schema group, no catalogue folder, no field of the lock.
`spec/serving-ir.yaml` holds its tables (levels, spec to IR, the L0
vocabulary, ceilings, proposal targets, back-off, the predictors) as data,
compiled into `pact` and not a lock input.

**Decisions made in these phases** (defaults in force; the owner may
reverse any):

| # | Decision | Why |
|---|---|---|
| D1 | The crate `pact-ir`, as above | keeps `pact-control` closed; one crate per layer of the IR split |
| D2 | The pushdown opt-in is host data: a binding's agent line gains `served-as: {loop, workspace-digest, deployment, rewrite}`, merged by the agent's owner. No workspace field is added | a workspace field would need both language ports; the loop's text stays the source of meaning (§5.4 (9)) |
| D3 | AD-38's `cache-boundaries:` is not in the schema (§16 lists it as shipping; it does not), so L0 cache boundaries are derived references (the agent's instructions and tool manifests, with `pact demand`'s reuse as evidence), and no proposal adds one | no field to propose into |
| D4 | Figure provenance has five kinds: `measured`, `calibrated`, `recorded` (a record's or row's sourced figure), `predicted`, `unknown` | a record's figure is neither measured nor calibrated |
| D5 | IR ops are rows of `spec/kernel.yaml` (or `plugin:<record>/<name>`); interfaces are an `ir-interfaces:` column of those rows | one op table (§7.2) |
| D6 | `let`, `warmup` and `cancel` are route-kernel members (`since: phase-5`); a `let:` value is a name, never arithmetic. `kernel-growth.added` goes **5 → 8** | §5.4 (10), §6.8's slots, §12 price 4 |
| D7 | The four run-time-rule fixtures are votes, answer extraction, a confidence threshold and a width allocator; step-level speculation keeps `draft-verify@1`'s shape and its per-token accept rule is not built | no record read lists the engine-plugin token it needs |
| D8 | A research package checks like any other; what it waits for is a note (`serving/a-research-package-waits-for-a-token`); its gate lifts for one deployment when every `requires:` token is listed at `stable` or `plugin` exposure under each of its pools' keys, its status unchanged; a package requiring nothing never lifts; binding a deployment whose gate is shut is `serving/a-binding-to-a-research-deployment` | §5.4 (2), test 40 |
| D9 | Only named predictors predict: `measured-elsewhere@1` (another deployment's measurement of the same model, engine, class and packages, `low = high`, never grounded) and `memory-bandwidth-bound@1` (a per-word floor: weights ÷ bandwidth × the ways each layer is split, on the axis the engine's record says does that) | doc 101 phase 5: every figure a prediction naming its model |
| D10 | The profile (`profile-version: 1`) and the ledger (`ledger-version: 1`) are run-time state decoded strictly, not schema groups | as the trace, the observed state and `describe` |
| D11 | A caller class named after an agent's feel derives `served-first` from it (`spec/serving-fit.yaml` `served-first-feels`), never deployment-wide; `blocks` and `meters` have no meaning in the design and are not built | §17.12's deferral |
| D12 | `model-speed` gains `statistic`: a figure at a lower quantile than promised, at none stated, or against a promise over the mean never satisfies it; the binding is provisional on that word and says why | a change to a shipped group; the ports follow |

**The IR, as built.** L2–L4, R and O are the resolved deployment
re-expressed: the resolved ids, ops and levels from `spec-to-ir` (a row
whose pattern is exactly the element's), and, for an element no row names,
the op the schema's `kernel-op:` names — the route (`flow.then`) and the
cluster (`actor.location`). Every written row of the fields table has one
holder — the node, edge or attribute its longest covering row says, the
holder of `<path>` for a `decided.<path>` row, the route for a path no row
covers — and is kept under the holder's `spec` attribute, so the IR lifts
back to the fields table row for row and the first half of V16 holds by
composition with phase 2's lift (the second half is not built: §17.14). L0 nodes are references `{workspace, path, digest}` and hold
no text; a shipped loop's stage is referenced into the file `pact` compiles
in (`pact:loop/<name>.steps.<s>`). One L1 call per derived demand, lowered
onto the route only when the model's row names the deployment in
`served-by`; the prompt-cache edge is `shares-prefix`, `stable` only when
every traced step said its prefix. L5 and L6 are observed only: the model
row's parts, `describe` and the profile's layers, blocks, experts, graphs
and kernels; a profile of another deployment, engine or build is refused
for that pool (`ir/a-profile-of-another-engine`). Every node and edge
carries a demand vector filled from records and measurements, never
predicted; what nothing gives is `unknown` and says why. Choices: one per
`decided.<path>` with `instead-of`, an alternative legal when it names
something that exists and checks; a choice with none legal is
`ir/a-choice-with-no-legal-alternative`. Render legality per node per
target is read from that target's render outcome; a plugin op is
`decomposes(<rewrite>)` or `opaque`. V17 reads "finer than `request`" as the
checker reads §4.3 (a `chunk` stream may cross pools); V19 compares
payloads and the attributes known on both ends, not fingerprints (two
layouts of one model are two states whose ports still meet).
`promises.statistic` qualifies every budget edge rather than being one.
Origin labels: the route and every work on a pool that loads a model carry
`model`, an L1 call's label, so V14 binds on a served call's lowering; a
served loop's stage carries it too, and the deployment's answering work the
labels the named rewrite's `origin:` maps it to (with no rewrite named,
nothing says the served answer is the model's, and V14 refuses). The IR is
keyed by the deployment's digest and the lock `pact compile` labels the
revision with — its own when locked, otherwise the one `pact check --lock`
would write, which is also what its rendered objects and observed metrics
name — so `pact ir` and `pact propose` give one key for one revision;
`pact ir --into` writes `ir-<spec 12>-<lock 12>.json` once and afterwards
admits and compares the cached file byte for byte.

**Rewrites.** A rewrite (`rewrites/<name>.yaml`) is a match, bound names,
one-atom conditions and a spec patch, checked by `pact check`:
`serving/a-rewrite-that-matches-everything` (the match must narrow beyond
its operation), `serving/a-rewrite-condition-that-is-not-one-atom`,
`serving/an-ir-only-rewrite` (nothing could roll it back or explain it),
`serving/a-bind-that-is-not-a-name` (no arithmetic, ever),
`serving/a-rewrite-patch-outside-its-target` and `serving/a-name-for-nothing`.
The matcher reads records through the same rules and never enumerates a
`research` one. A fact is read where it is recorded, for the pool the match
runs on, plus `deployment.<path>` and the matched node's own
`observed.<attr>` (L5, L6 or O); a fact its record does not hold is
missing, one that cannot be read is unknown, and an unknown atom never
holds. A measured value is read only on the IR's lock's revision. The patch
is RFC 7386 over its target, so it states every key it changes (a key may
be a bound name), and a `uses:` line can be added only where none exists
(the merge replaces a list whole; a keyed merge is an owner question).
Fixtures are before and after deployments: the patched catalogue checks
and its IR equals the after's, the deployment's name aside. The worked
catalogue holds `decode-to-wide-ep` and `capture-graphs`; the capture-size
proposal of phase 6 is a rewrite matched on the L6 graphs node, a name
against a name (`observed.batch-sizes.p99` more than
`observed.graphs.largest`), producing a settings patch.

**The optimiser interface.** `pact propose` ranks proposals by a typed
objective (`--minimise cost|energy|devices|latency:<promise>`; unknown
ranks last; ties by id). A proposal is a patch with its base, predictions
from the listed predictors only, what it assumes, and who merges it, read
from `proposal-targets:`. It is auto-accepted only when written into a
deployment at a `tuned-and-free` row and every path it writes is decided
`tuned` (inside its range) or `free` (its promise predicted to stay within
its margin — never on nothing predicted). The ledger backs a turned-down
patch off per base and load envelope (`sha256:` of `revision.planned-for`,
or `unstated`); `revision.worth-it-over` (default 0.05) filters a saving too
small to put to its owner. `evaluate` lays the patch over the catalogue,
re-checks it (only the errors the patch brings refuse it,
`ir/a-patch-that-does-not-check`), compiles it and returns change classes, a
gate, a demand delta and a measure plan on synthetic traffic. `accept` lands
only by compare-and-swap: no base is `ir/an-accept-without-a-base`; a moved
head is merged onto only with the base's fields at hand (`accept_onto`),
every path tuned or free and disjoint from what the head changed, otherwise
proposed again naming the paths. Binding and workspace patches always go to
the agent's owner, record patches to the platform team. Recorded: the
command line reaches `MergedOnto` only through the library (it re-derives
proposals from the catalogue it is given, which is the base); no command
writes a `rolled-back` ledger entry (a control-plane outcome).

**`pact plan`.** One candidate per package version × engine whose record
(with its plugins) lists every token the package requires × cluster ×
device class, at the smallest tensor-parallel size the class's machines
hold that the memory fit accepts; each composed as a `deployment.yaml`,
checked in memory with the whole catalogue, gated by the research gate,
predicted by D9's predictors, and lost if a predicted low already breaks a
promise. The rest rank by `--prefer` (`balanced` by default): recorded price
at the floor, the largest predicted per-word low, or both. The winner's
draft carries `decided.uses` with every loser under `instead-of` and why,
and `revision.predicted` (`grounded: no`) for each word a predictor gave
both ends of; a floor, having no high, is a comment (the prediction group
requires `high`: an owner question). The draft holds the demand's promises
at the statistic the agent's `limits.measured-at` names — a `p90` at the
`p95`, the next one up, and `max` at the `p99`, said to be less than asked,
since a deployment promises only at `p50 p95 p99 mean` — else at the
`p95`. Nothing is bound and `--to` writes only the draft. Not built:
composing add-on packages, layouts beyond tensor-parallel on one machine,
predictions of `finishes-within`, energy and devices. `fastest` compares
lows across predictors, so a floor can outrank a copied measurement (an
owner question).

**Pushdown and the run-time rules.** The four fixtures check and serve as
`tests/trees/serving-pushdown`, on a token engine, an operator engine whose
work kinds are `extract`, `combine`, `signal` and `allocate`, and an engine
plugin that takes `stop.confidence-below` per request: each checks with
`--deny-warnings`, compiles, renders on two targets and is walked. No route
slot is an expression; `let:s*2` is `serving/an-expression-in-a-route-value`.
The walker plans a fork's width (a number, a setting or `let:<name>`), its
warm-up, each `let` as one stage-contract call to an operator pool, the
stop rule as a request setting set from a `let`, `until: all-or-decided`,
and what each attempt reports; it computes nothing. New rules:
`serving/an-expression-in-a-route-value`, `serving/a-route-value-that-names-nothing`,
`serving/a-width-that-waits-for-its-own-fork`, `serving/a-let-that-is-not-an-operator`,
`serving/a-stop-rule-no-engine-takes`, `serving/a-decided-join-without-the-stage-contract`,
`serving/a-served-loop-on-a-deployment-that-does-not-fork`,
`serving/a-served-loop-that-calls-tools`. The sketches of §5.4 (9) and (10)
were adapted: the prompt is read in its own work and the fork is the step
out of it; `requires` names `keeps.kv`; roles are named for their pools. V14
and V15 hold over every lowering; a served loop's meters are what the fork
reports for every attempt, laid on the fork hyperedge by the builder. The
two vote packages live in the worked catalogue without fixtures there: they
need an operator engine it does not record, so the deployments that use
them alone are the pushdown tree's.

**Phase 6.** afd-split's sketch named one token for the pairing
(`unit-members.attend-ffn`); the schema names a unit's members one entry
per kind, so the package requires `unit-members.attend`,
`unit-members.ffn` and `payloads.activations`, its members use `runs:`, and
its hand-off is `within:` + `carries:` + `every: layer` (no `between:`,
`overlap:` or `pays-when:` fields). Elastic experts are a new package,
`elastic-ep@1` (wide-ep@1 stays released and unchanged), requiring the verb
kernel's `resize-unit`. The phase-1 research fixture
(`tests/trees/serving-research-package`) now requires a token no record
lists, `unit-members.layer-relay`: under D8 its only token was already
listed, so it had become bindable. Recorded: `pact-render` still refuses a
deployment using a research package even once its gate has lifted (the
renderer reads the resolved deployment and has no capability lookup); an
owner question whether a lifted research deployment renders.

**Phase 3–4 deferrals of §17.12, built.** An interleaved plan's `reserve`
holds the devices of every unit its rebuilds take over (`holds-devices`),
never free to another build until its `release`. On an `egress: none`
site `pact plan-change --bundle <folder>` reads what the site holds, and a
build or rebuild whose artefacts it does not hold is
`serving/an-artefact-the-site-does-not-hold`. `keeps-previous-for`
defaults to the gate's detection horizon (the longest `holds-if.over` plus
the longest observed window a hold reads); the retire waits it, the mirror
keeps artefacts as long, and a shorter written value is
`serving/a-previous-revision-kept-shorter-than-its-detection`. A unit of the
revision being rolled out restarted past its pool's `restarts.at-most`
stalls the step that judges it. `capacity-at-least` reads observed
`sessions` over a member's sessions per class (else the floors, flagged
`capacity-from-floors`). A measurement's `statistic` is published
(`speed.statistic`) and bound (D12), and an agent's `limits.measured-at`
reaches the binding as the promises' `statistic`; `pact demand` says, word
by word, which statistic makes a verdict provisional (`provisional-on`).
`served-first` is derived per class (D11); `mirrors-to` is checked for a
tenancy match, another deployment of the catalogue and a share in (0, 1],
and the walker plans one hop per class. A pool that scales to zero is
priced while serving, with `when-idle` beside it. Deviation: `holds-devices`
is carried in an op's `checks` and printed as its own key (no struct
field); the JSON is the field's.

**Shared changes made at integration.** `spec/serving-ir.yaml` gains the
L0 rows `workspace` (`actor.composite`) and `call` (`flow.ask`); the route
kernel's three words move to members; the census of the worked catalogue's
packages names the four later packages; the examples' README names the new
folders and trees. Not applied: rows for the route and the cluster in
`spec-to-ir` (they would move the `cluster` row from the route node to the
cluster node, which a test holds on the route; the ops are data either way),
and `holds-devices` as a struct field.

**Not built in phases 5 and 6.** Anything that runs: no optimiser process,
walker, profiler or measuring harness. The optimiser's search beyond
enumerate and rank; C10 calibration (no `calibrated` figure exists);
`measure` and `gate` as running steps (`evaluate` returns their plans);
`explain` beyond the IR's provenance; L0 cache-boundary proposals (D3);
`blocks` and `meters` (D11); step-level speculation's accept rule (D7); any
engine offering AFD or elastic experts (the gate lifts only on a fixture
plugin record); hyperedge render legality; observed out-of-band field
values on IR nodes; route slots other than a scorer with `by-pool` as L2
nodes realised by an operator pool; a `pact ir --check`; the Python and
TypeScript ports of every new field (D2, D12); rendering an operator pool
differently from any pool.

**Questions left to the owner.** (1) D2's opt-in as host data rather than a
loop-stage field once the ports carry one. (2) D3: `cache-boundaries:` is
absent from the schema. (3) D6's growth of the route kernel by three words.
(4) D8: a research gate that lifts on `stable` or `plugin` exposure with its
status unchanged, and whether a lifted research deployment renders.
(5) `blocks` and `meters` need a definition. (6) D12 changes a shipped
group; whether the Python resolver's `accept-when` holds
`first-words-within` to `speed.statistic`. (7) A keyed merge of `uses:` in
a rewrite patch. (8) `high: unknown` under `revision.predicted` for a
floor. (9) Whether `fastest` ranks a measurement ahead of a floor.
(10) Whether `mirror.deployment` takes `names: deployments`. (11) Whether a
workspace may copy a host's published row verbatim (its provenance carries
`sample-size`, which a workspace row refuses).

### 17.14 After the review of phases 5–6 (2026-12-22)

The review of phases 5 and 6 found two blockers and nineteen majors. Each
was verified against the build and fixed with a test that fails without the
fix, or recorded here.
What §17.13 says is superseded where this section says otherwise.

**The optimiser lands only what it can hold.**

- A `free` value's margin counts a prediction only from a predictor that
  reads a path the patch writes: each row of `spec/serving-ir.yaml`
  `predictors:` gains `reads-fields:` (the deployment's paths it reads, `*`
  one name). `measured-elsewhere@1` copies another deployment's
  measurement onto both sides of a patch and reads no admission line, so
  its move of 0 holds no margin of `route.admits.memory-under`; a free value
  no reading predictor predicts never lands alone. `accept` predicts the
  margin again on the head (it no longer trusts the proposal's flag).
- A `tuned` path whose decision writes no `within: [low, high]` (or one that
  is not two numbers) never lands alone.
- An IR its own invariants refuse proposes nothing that lands alone, and
  `pact propose` prints those refusals with the proposals; `evaluate` and
  `accept` refuse a patch whose patched IR brings a refusal the base's does
  not hold.
- Compare-and-swap comes first for every patch: a record, binding or
  workspace patch against a moved head is proposed again, never put to its
  owner as current. A binding or workspace patch's base names the
  workspace's digest too (`base.inputs`), and so does the head.
- A proposal's id carries its base (`<candidate>#<patch 12>@<base 12>`):
  an id reviewed at one revision names no proposal at another, and
  `--accept` says which base it was proposed against and where the
  catalogue is now.
- A patch that writes no field is `serving/an-ir-only-rewrite` (a map of
  empty maps included); a deployment patch whose patched deployment is the
  base's is not proposed.
- A deployment patch that makes the deployment research is refused in its
  evaluation (`ir/a-patch-that-makes-a-deployment-research`).
- `pact propose` never shows a proposal its evaluation refuses as
  `auto-accept`.
- `pact plan` no longer says the winner keeps every promise: it names the
  promises a predictor's high keeps and those nothing predicts (an unknown
  is never taken as kept).

**The served loop, end to end.** A rewrite binds `matched.agent`,
`matched.model`, `matched.path` (the stage's path in its workspace, what
`served-as.loop` holds — never the IR's id) and
`matched.workspace-digest`; a binding patch's `binds:` merges agent by
agent, so the other agents' lines stay. `served-vote` now proposes a
binding patch that checks once applied, gated by the full suite, dark (a
binding patch that serves a loop is gated at its rewrite's obligation, not
as the workspace's own run). The IR serves a stage only when it forks
(`forks: yes`; `serving/a-served-loop-whose-stage-does-not-fork`) and calls
no tool (`serving/a-served-loop-that-calls-tools`, now said by the
builder); otherwise the agent runs the loop (choice 0). A binding's
`served-as` is part of the bound set's digest (an entry with none keeps its
old digest), so a verdict of the agent's own loop never vouches for the
served one; and the IR chooses the served alternative only once a passing
verdict is filed under that key at the rewrite's obligation's gate
(doc 101 §7.4: lowered only when the evals pass on the lowered form).

**The IR.**

- **L3 to L4.** Each work is lowered (exact, skipping nothing) to the unit
  and members of every pool it runs on; units of a pool that loads a model,
  and L5 and L6 nodes, carry `model`. The IR reads from an agent down to the
  model as computed, and to L6 with a profile.
- **Total and referential.** A lowering's `from` and `to` must be in the IR
  (`ir/a-lowering-of-nothing`); its `skipped` is exactly the levels
  between (`ir/a-skip-that-is-not-the-levels-between`); every node at
  L0–L5 is realised or says why under `leaf`
  (`ir/a-node-nothing-realises`); every hyperedge pins a node
  (`ir/a-hyperedge-that-pins-nothing`). A hand-off `within:` a pool is
  pinned to its unit and members.
- **One key, one IR.** The key gains `inputs`: the digest of every other
  input (renders, observed state, `describe`, the profile by content, the
  workspace's declared name and digest with its demand, the deployment's
  measurement), so `--into` caches each IR under its own name. A proposal's
  base is the revision (`Key::revision`).
- **Nothing local in the IR.** A profile is named by its content
  (`observed:profile:sha256:…`); its refusals carry no file (the command
  line points them at it). L0 and L1 ids are the workspace's declared
  `name:`, never its folder's.
- **Signatures.** A node's signature leaves out `observed.*` attributes and
  the fields-table rows (`spec`, `decided`) it holds for the lift: a
  description, or a unit's restarts, moves no signature.
- **O.** The observed slice is O nodes, one per (unit, role, revision), each
  `observes` its declared unit; nothing is folded into the unit.
- **V14** is held on the nodes that answer (`answered_by`: the route's
  `answers-from` work, a served loop's answering work, a work's units),
  every one of them — never a sibling's label for the answer's. With no
  rewrite named, a served form answering from a model's pool keeps `model`;
  one answering from an operator pool (a vote) carries none, and V14
  refuses (§17.13's sentence held only for the latter).
- **V15** is held on every lowering: what a lowering must meter is what
  every lowering into its `from` meters (L0: the agent's ceilings), so a
  meter dropped at L1 → L2 or below is refused; the builder carries the
  meters down its own chain and says so. The per-attempt rule binds only
  where a fork serves an L0 stage. The exemption is structured
  (`agent_counts`), never read from `assumes:` prose.
- **V19** finds each end's port by direction (the edge's payload, else the
  end's one port that way), refuses a pinned end with none, compares
  payloads, and holds an enforcer to be a node with a way in and out.
- **Plugins.** A consumer reads every plugin namespace its catalogue's
  engine-plugin records register (`Reads::with_plugins`), at the record's
  new `ops-version:` (absent means 1) — never its build's version.
- **L6** `keyed-to` names the L4 unit holding the setting and the setting's
  neutral name, a node of the IR.
- **Measured figures** attach only to the revision the measurement names:
  a measurement record gains `revision:` (the deployment's digest, or its
  first twelve hex digits); one of another revision, or naming none, is
  `unknown` ("nobody measured it"). The worked catalogue's and the agent
  tree's measurements name theirs.

**Price 4 is reopened** (§12 price 4's own rule): of the four fixtures it
names, step-level speculation does not check and serve — §17.13's four
split self-consistency with answer extraction in two and left speculation
out (D7). The scoped exception (a closed serving grammar) is reopened as
`docs/25-ARCHITECTURE-DECISIONS.md` **AD-R15**, citing the missing fixture;
doc 101 §10 price 4's status and the CHANGELOG are corrected. It closes
when a step-speculation fixture — an engine-plugin token with a request
parameter — checks, compiles, renders and is walked.

**Not built, recorded.** V16's second half, `lower(lift(ir)) ≡ ir` (no code
lifts the IR to a spec and lowers it again; the in-IR check compares the
rows with the digest the builder noted, and typed attributes are not
compared with the rows they came from). Budget hyperedges pin the route
and its works only (L2–L3): the L1 calls a route realises are not pinned,
and no promise is split into `decided:` slices along L1 → L3. One demand
term keeps a unit per level (`bytes per member` on a pool, `bytes` on its
unit), and a hand-off's bandwidth is carried on it and on each edge it
completes. Of §17.12's deferrals: a record or package edit proposing a
revision N+1 per dependent deployment (proposals now exist; none is made
from a record edit), `on-schedule`, counts sized by the count lane during
a ramp (`counts-sized-by-share` still), a package's `must-hold` atoms as
plan invariants, and rendering a non-checkpoint precision. A proposal's
value is not held to be a legal alternative of the choice it changes
(only that some legal alternative exists).


### 17.15 The ports (2026-12-22)

What the earlier phases deferred to `adapters/` is built here: every serving
table is read by three languages, and an agent's run is priced, traced and
bound on measured rows as the Rust half says. Nothing here applies anything,
calls a cluster or touches the network, and no port checks, resolves, renders
or plans a catalogue: those stay in Rust.

**One name, one case, one answer.** A decider is a pure function from a JSON
case to a JSON answer, in `adapters/python/src/pact_adapters/serving/` and, under
the same module name, `adapters/typescript/src/serving/`. Every row of the
tables is replayed through each port, and six files under `tests/conformance/`
hold the cases the rows leave out:

| File | Cases | Decided | Replayed in Rust by |
|---|---|---|---|
| `serving-fit.json` | 133 | quantities, rates, admission, pace, versions, cadences, layouts, shares, replicas, devices, weights, units, and whether a machine runs a model | `pact-loader/tests/serving_fit_cases.rs` |
| `statistics.json` | 36 | which measured statistic keeps which promise | `pact-loader/tests/statistic_cases.rs` |
| `prices.json` | 82 | what a call costs, and whether a row can price a transport | `pact-control/tests/price_cases.rs` |
| `traces.json` | 15 | the run a trace holds | `pact-control/tests/trace_cases.rs` |
| `bindings.json` | 47 | a demand bound to a measured row, the whole report | `pact-control/tests/binding_cases.rs` |
| `serving-tables.json` | 110 | change classes, what a moved lock input does, topology, drift, writers, gates, the fewest cases, IR rows, ceilings, back-off, the least worth proposing, who merges | `table_cases.rs` in `pact-control` and `pact-ir` |

`test_every_serving_section_is_decided_or_host_only.py` lists every section of
the five tables as decided by all three or read only by a host's own piece,
with its reason; a section in neither fails. Two readings have no Rust
function to replay: whether a machine runs a model is a runtime's question,
and the checker gives one reason where the table has one per unreadable range.

**What changed for an author.**

- An `accept-when: first-words-within` line holds only on a figure measured at
  the promised statistic or a higher percentile (`limits.measured-at`, p95 when
  unsaid). A figure with no `statistic:` never holds, and at `mean` or `max`
  none does. `prefer: fastest` ranks figures that keep the promise first, then
  those that do not, then rows with none. This answers §17.13's question 6.
- A row priced `per:` picture, question, second of sound or character meters
  the spend cap. The cap is on `unmetered` when the transport cannot count
  something the row prices, when a price is `unknown`, or when a call during
  the run turns out to have no price.
- `pact-eval --traces-to` writes the trace `pact demand --traces` reads, and
  `pact demand --traces --against` says what a traced run costs.
- After a checking stage the meter charges the model that was asked; it used
  to charge the working model's last call again.
- A voice plan never names a blank model: with no transcription or speech row
  it says which half is missing.
- A host binds on measured rows with `resolve.bind_measured`, or `decideBind`
  in TypeScript. It hands over the catalogue `pact show` prints and, for each
  measured deployment, how far it reuses a prefix and why.

**What the ports found in Rust, fixed here.** A unit that exactly fills a
fraction of its device is no longer refused by one byte (57 GB on 0.57 of
100 GB: the product is taken exactly). `<0` is refused as a range no version is
in. An infinite or not-a-number rate, pace or quantity is refused for what it
is. The checker refuses an artefact's `found-at:` that no cluster has.
`admission.sheds-when` gained a reader, `laws::admit_to`, which is a library
law for whoever holds the gate: no `pact` command decides it, and what makes
the line act is the gateway its `carriers:` row gives it to.

**One reading, spelling by spelling.** All three read white space as Unicode's
White_Space (a no-break space is one; a byte order mark and a control
character are not) and digits as the ten of ASCII. An amount, a count of
parameters and a length of time are exact until the one rounding, half up, to
a byte or a millisecond. A price has one reader for the promise and the bill,
so `$400` counts towards a cap and `400 USD per million` does not. A curve with
one length written twice is no curve, and the checker refuses it. A part of a
version past 2^64 does not read. A call that carried part of a picture has no
trace. In TypeScript, a map whose order is part of the answer (`classes`,
`pools`, `parallel`) may be handed over as a list of `[name, value]`, and must
be where a name is all digits, since the language lists those first.

**A work and its engine count in one unit.** A work's `counted-in` is held to
the engine record's for that kind (`serving/work-counted-in-another-unit`,
docs/101 §4.12a). Nothing read either before, and the guard on values passed
them on the price code's list of quantities, which is no longer evidence for
any other field.

**Guards.** The kernel guard reads its count from `spec/kernel.yaml` and
finds all 87 operations written in a tree that loads. The reader and
reachability guards pass without a raised cap; 17 fields that only a gateway
or an observer acts on are in a separate register, each with the renderer that
carries it, whose size may only shrink. That proves the word is passed on,
not that the gateway obeys it.

**Not built.** The importer's report of a dropped `may-change-live` (§17.7),
because there is no research importer; `served-as` in a workspace (D2); a YAML
reader in TypeScript, which is handed JSON; reuse derived in a port; counts of
pictures, questions, sound or characters on a live transport; a check that a
cap's currency is the row's. The TypeScript port's closing request, after a
ceiling, still sends the bare instructions where Python sends its closing
words, the skills and the answer's shape.

**Questions left to the owner.** (1) `sample-size: 0` counts as a measurement
in all three languages; only the checker refuses it. (2) The host-only register
of 17 fields. Two more that stood here are answered: ratios that turn round just
above one no longer hang (§17.16), and `data-stays-in` now sees a model served
outside its region.

### 17.16 After the review of the whole range (2026-12-22)

A last review read every phase together, by running what a host would run: the
worked catalogue rendered, observed, edited, locked and planned. What it found
is fixed here at the layer that owns it.

**A live change sees everything that runs.**

- A unit of several machines is observed as a leader's row and a worker's. They
  are one unit in the diff, the plan and the simulator (`change/members.rs`).
- `spec/serving-change.yaml` gains `lock-inputs:`, which says what each input of
  a lock does when it moves, and to which pools: a model's row replaces the units
  that load it and raises the gate's `models-change`; a device class replaces
  those placed on it; a site's description nothing. `starts-nothing:` lists the
  fields bound at start that start no unit. Any other change of class U, T or P
  that names no pool (`cluster:`, a kept state with no `home:`) touches every
  pool. All three languages read both.
- `pact compile` prints what a locked revision's lock pins (`revision.inputs`,
  outside its `digest`), so a stored output says it to a later plan. Where nobody
  says it the plan is flagged `lock-inputs-not-known:<short>`.
- A stored compile output is held to the revision it is filed under, and one read
  from a file to its own `digest`. A count, a share or a generation no target
  could report is refused.
- Devices are counted per assignment group: a pool on two classes deals its
  members over both, a unit of unlike members takes all of theirs, and a share is
  a share. A plan of thousands of units weighs groups of like ones.

**One meaning is one revision.** The compared value of a field has one spelling
(`resolved/fields.rs`): the order of `runs:`, `"128"` and `128`, `can-run:` left
unsaid, a checkpoint's own number format written out. Nested map keys and
the keys of a record choose nothing by their order. `pact check --lock` moves no digest: the
one a measurement, a verdict or a proposal names is taken without the lock.

**A render does only what its target can.** On bare metal only the machine that
answers has a health check. A Slurm job starts the program its image names, and
is refused where the engine names none. A share of a device that a target hands
out whole is said, and refused past `devices-at-most`. `pact render` names
the other deployments of the cluster whose route on one gateway would match the same calls.

**A figure belongs to a revision.** A measurement's `revision:` is the `digest`
`pact compile` prints. `pact publish`, `pact demand --against`, the binding of
all three languages and the cost in the IR read a measurement taken at another revision, or at
none, as unmeasured.

**A recommendation is for the model asked for.** `pact plan` drops an
arrangement whose calls or work the model's `kind:` does not do (`kind-answers:`
in `spec/serving-fit.yaml`), and one that a requirement or `residency` of the
demand is known not to be met by; what the records do not say is printed, never
taken as met. It splits a model on the axis the engine's record says
`occupies: multiplies` with `collective: all-reduce`, whatever it is called, and so
does the bandwidth floor. `pact demand --against` and `pact publish` ask the
same question of the same pools about tool calls.

**The walker's plan holds what a render says the walker carries**: the ways in and
out, the rounds, `splits`, each chooser's weight and kept state, and every line
of `hand-offs:`. A prompt is billed once per request, so once for each way in.

**Ratios that do not settle** end after 10 000 passes in all three languages, as
bounds that cannot hold. A contrived set that would settle later is refused with
them.

| Rule | Refuses |
|---|---|
| `serving/a-name-with-a-dot-in-it` | a work, pool, kept state, hand-off, caller class, member or tier whose name splits its own field path |
| `serving/a-name-the-host-cannot-hold` | a machine that is no host name; an environment variable that is none |
| `serving/a-port-nothing-can-listen-on` | an engine's port above 65535, or one number twice |
| `serving/a-value-that-would-write-a-second-line` | a value holding a line break, in a script or a service unit |
| `serving/an-object-written-outside-its-folder` | a rendered file whose name leaves the folder |
| `serving/a-bundle-with-no-weights` | a bundle that `--verify` would refuse, before a file is written |
| `serving/prompt-billed-twice` | at `pact check` too, not only in the walker's plan |
| `schema/a-machine-in-the-tree` | a catalogue's `deployments`, `engines`, `clusters` or `records` in an agent's tree, as a folder or a key |
| `plan/an-arrangement-for-another-kind-of-model`, `plan/a-need-of-the-demand-not-met` | a candidate of `pact plan`, which lose with the reason |

**Left to the owner.** (1) Bare metal and Slurm place each deployment alone. Two
deployments rendered for the same machines are given the same devices and ports;
both records' `loses` say so. Refusing it needs an input that says what else
the machines hold, and where that comes from is a decision. (2) A chat
arrangement that writes no `api:` matches every path, so beside one that does it takes what
the other leaves. (3) The roles a package names are not held to the dot rule
apart from the pools they bind.

### 17.17 What a deployment writes reaches the engine (2026-12-23)

A list of suspected gaps, gathered by someone about to use this from another
program, was read against the code. This is what was real and PACT's own, fixed
at the layer that owns it.

**A line that was read is a line that was written.** A renderer names the fields
it wrote, and only those count as read. Bare metal and Slurm
had counted a setting `into: file` and written no file.

| A deployment or a record writes | It now becomes |
|---|---|
| `speaks: {tool-calls, reasoning, template}` | the arguments of the engine's `parsers.<what>.<name>.arguments` and `parsers.template` |
| `precision.weights` in a format the engine makes as it loads | `precisions.<format>.arguments`; nothing where the published weights are in it already |
| `keeps.<k>.tiers.<t>` beyond the device | `keeps.<kind>.tiers.<medium>.arguments`, on the pools that read the state, `tier.holds` in the unit of `holds-in` |
| `adapters.loaded` | `launch.loads-adapter`, once for each |
| a setting whose values are switches | `writes: {<value>: [arguments]}` in place of `name`, `into` and `written-as`; `also-writes` adds beside either |
| a setting `into: file` | that file, in its `format:`, on every target: a ConfigMap and its mount, a file of a service unit, a here-document of a job |
| `env:` naming `secret:<secret>/<key>` | a reference to the site's secret; refused on a target that could only write the value down |
| `pools.<p>.takes: {cores, memory, shared-memory}` | requests and a memory-backed `/dev/shm` on Kubernetes; said not to be written elsewhere |
| `pools.<p>.takes: {cores-at-most, memory-at-most}` | limits, beside the requests; the same two under a target's `beside:` process and, on Dynamo, `spellings.frontend.component` |
| `pools.<p>.stops-within` | the engine's `before-stop:` run in each member before it is stopped, and that long, plus the substrate's `spellings.stops.after-the-wait`, before it is ended by force |
| `pools.<p>.updates: {extra-at-most, missing-at-most}` | the rolling update of a Deployment and of a LeaderWorkerSet; on Dynamo, two annotations of that pool's own pods |
| a share of a device | the names a class gives under `on-system.<system>`, with its runtime, tolerations, capabilities and user |
| `clusters.<c>.image-secrets`, `image-pull`; `image.command` | the same on every pod |
| `probes.started`, and `every`, `times-out-after`, `fails-after`, `waits-first` | a startup probe, and each probe's timing; a probe with no `path:` asks a `grpc` or `tcp` port |

An engine that says no arguments for such a line has it reported `unrendered`
with that reason, or the render refused where the field may not be left out.

**Counts something else moves.** `replicas.counted-by: outside` writes no count,
so applying a render again never undoes one, and the count lane has no input
from that deployment. `follows-at:` is the line a followed signal is held at,
below one the caller hands in and above a promise of the same name.

**A revision is what runs.** `description:` and `expects:` are out of a
deployment's digest, and `description:` out of each record's, so rewording a
sentence rolls no pod and leaves the lock fresh. The load is still checked every
time a deployment is read. A digest printed by an earlier build is another one:
lock again, and measurements name the new `digest`.

**Targets.** `kubernetes` is new: a Deployment per pool and a Service per pool
that answers, for a cluster with no serving operator. On Dynamo the process
beside each engine is data (`beside:`), the scorers' weights reach the router
as a policy file in a ConfigMap named by its content, `route.sticks-by`,
`route.copies` and the front door's size are written, and `counted-by: outside`
turns the graph's scaling adapter on. The gateway's route may match a header or
a host name holding the deployment's name (`spellings.gateway.match`), or go to
the workload target's own Service with no picker (`spellings.gateway.backend`).
On bare metal the engine's `image.command` is started whatever the image starts
by itself, and an engine's own variable that asks for a launch variable is
given its value.

**A frontend's fixed variables** are data too: `spellings.frontend.starts-with`
in the Dynamo record is on every frontend. A key under `spellings.frontend`
that nothing reads is refused, where it had been dropped in silence.

**A revision covers the targets it is rendered on.** It had covered every
render-target record of the catalogue, so editing one target's record labelled
the pods of every other anew. `pact check --lock --target <t>` now says which
targets a revision is for: only their records, and the substrate each names,
are in its lock. Locked again it keeps them; with none ever named it covers all
the catalogue has, and says so. `pact render`, `plan-change` and `ir` on a
target outside the lock are refused (`cli/a-target-outside-the-lock`). A
deployment with no lock is labelled by the targets it is rendered on together.
So rendering on one more target is a new revision, locked or not.

**A change to one pool restarts that pool.** The revision had been a label of
every pod, so one worker setting restarted every other pool and the frontend,
and cut the streams they held. `pact/revision` and `pact/generation` are now
labels of each object, where `observe` reads them (and still reads the old place
on an object written before). A pod carries `pact/contents` instead: a digest of
its own template, of the `facts.fingerprint` of each model its pool loads and of
each artefact its settings name. So it moves when what runs in that pod moves,
when a model's files change at the same path, and not when a price does. A model
whose row writes no fingerprint restarts nothing when its files change. The
first apply after upgrading restarts every pod once, as the label moves.

**A member is waited for before it is stopped.** An engine told to stop may drop
the requests it holds. Its record says how to wait, `before-stop:`, a command
that returns once the member holds no calls, with `stop.seconds` for how long it
may take; a pool says how long that is, `stops-within:`. Kubernetes counts both
the wait and the engine's own ending against one limit, so the time written is
the two together. It is said not to be written where the engine gives no command,
where a member spans machines and answers on the first alone (the others are
stopped with it), and on bare metal and Slurm.

**Whose counts an update keeps.** On Dynamo the two counts are on the pool's
pods, since on the graph they apply to its single frontend too. Dynamo reads them
for a component of one machine that it runs as a Deployment: not for one of
several machines, which is said, and not where the site runs components through
Grove, which no record tells `pact`. KServe, AIBrix, bare metal and Slurm have no
place for them that has been read, and say so.

**A site's own records need the new lines.** A target or substrate record
written before this lists no slot for what is new (`container-command`,
`run-program`, `spellings.probes` and the rest). A render that needs one is
refused, naming the slot and the record; copy its line, with where it was read,
from `examples/serving/records`.

**`own-address` joined the launch variables** (§4.5): where the machine a
process runs on is reached. It is the ninth word past the design, counted in
`spec/kernel.yaml`.

**The shape of a render** says its version, `format: 1`. It goes up when a key is
taken away, renamed or means something else; a new key leaves it, so a reader
skips keys it does not know. Beside `deployment` and `revision` it holds
`targets`, each with `target`, `renderer`, `mode`, `why-not`, `loses`, `objects`
(`id`, `kind`, `name`, `file`, `body`), `ops` (`id`, `object`, `phase`,
`disturbs`, `condition`), `reads`, `unrendered`, `carried-by`,
`disabled-co-writers` and `refusals`.

| Rule | Refuses |
|---|---|
| `serving/a-setting-written-two-ways` | `writes:` beside a name of its own; a value of `values:` with no line under it; a `format:` in no file, or two for one file; a file at no whole path |
| `serving/a-health-question-nothing-can-ask` | a probe with no `path:` on a port that speaks http |
| `serving/a-limit-below-what-is-taken` | `cores-at-most:` or `memory-at-most:` less than the `cores:` or `memory:` beside it |
| `serving/an-update-that-could-replace-nothing` | `updates:` with both counts at 0 |
| `serving/a-launch-variable-outside-the-kernel` | also a `tier.`, `adapter.`, `speaks.`, `stop.` or `secret:` reference written where nothing fills it in |
| `serving/a-name-for-nothing` | also a name under `cannot-combine:` that no record lists |
| `serving/an-engine-that-cannot` | also two settings at values that clash (`settings.<name>=<value>`), and a value `writes:` has no line for |
| `loader/a-unit-that-cannot-hold-its-model` | also a pool with no room for the state of one of the longest requests it expects, where the engine says what a token takes (`per-token`) and nothing else sets that memory aside |

**Not built.** Nothing here runs: the walker, the engine agent, the controller,
the picker's own gateway and the observer are still what `carried-by` names
and no program (§14). Bare metal and Slurm do not hold a member to its `takes:`
and say so.
