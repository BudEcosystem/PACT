# A worked serving catalogue

This folder is a host's catalogue: what the people who run the machines write
down about how each model is served. It is the other half of a workspace. An
agent's tree names a model and says nothing about machines. This catalogue
says which deployment serves that model, on which cluster, with which engine,
split how, cached where, and promising what (docs/101, docs/102).

It holds one deployment for every family of model PACT serves today, the eight
architecture packages of phase 1, each checked alone in its own fixture, one
deployment built from five of those packages with nothing merged by hand, and
one model split across two machines.

**Every figure in this folder is illustrative.** No size, price, latency,
memory amount or measurement here was measured, read from a real machine or
quoted from a real price list. Every name is neutral: the engines, clusters and
models are made up so that nothing here names a product.

Every field a catalogue may write is listed in
[the serving field reference](../../site-docs/reference/fields-serving.md).

## Checking it

From the repository root:

```bash
pact check examples/serving --deny-warnings
pact show examples/serving
```

`pact check` reads the whole folder as one catalogue. It merges each
deployment's packages into it, checks the merged deployment against the
schema, and then holds it to the serving rules: the engine record lists every
name the deployment uses, every hop between pools has a hand-off, the layout
fills its unit, the unit holds its model, the load says what sizes the work,
and so on. `pact show` prints the merged catalogue as JSON, so you can see
exactly what each deployment comes to once its packages are laid down.

## Compiling and rendering it

Phase 2 turns a checked deployment into what a target runs. Nothing here
applies anything or reaches a cluster: `pact` prints, or writes files.

```bash
pact compile examples/serving/deployments/chat-b-pd
pact render examples/serving/deployments/chat-b-pd --target dynamo
pact render examples/serving/deployments/chat-b-pd --target lws --target llm-d --to rendered/chat-b-pd
pact check --lock examples/serving/deployments/chat-b-pd
```

`pact compile` checks the catalogue and prints the deployment's resolved
form as JSON: its packages merged, every capability resolved against the
engine records, the edges between pools derived, each pool placed on the
cluster's devices, stable ids, and a fields table with one row for every
field, each saying where it came from, when it is bound, and whether a
target may leave it out. Given the catalogue folder, it prints every
deployment, keyed by name.

`pact render` compiles the deployment and renders it on the targets named.
A target is a record under `records/render-targets/`, and `--target` takes
the record's name. The record says which built-in renderer reads it, which
objects it writes, the place of every field it writes and the line of the
target's own documentation that place was read from, and how the target
spells this catalogue's engines, kinds of work and scorers. Each target
renders in its first mode that works (`native`, then `staged`); `--mode`
asks for one. The answer is JSON. Per target it gives the mode and what that
mode loses, the objects and the ops that would apply them, and an account of
every field: the fields it read, the ones it left `unrendered` and why, the
ones `carried-by` a piece of `pact` the site runs (the walker, the gateway,
the engine agent, the controller or the observer), and its refusals. A
refusal names the fact, what was wanted, what is available, and what to do.
A field the deployment must never leave to a target's default is read,
carried, or refused, never left out. The target's own autoscalers and
planners are listed as turned off. `--to <folder>` writes each object as a
file, and `render.json` beside them. A gateway target (`llm-d`) renders
beside a workload target, which starts the engines.

`pact check --lock` writes `deployments/<d>/lock.yaml`. The lock holds the
digest of every file the revision reads and of the compiler. Once a lock is
written, `pact check`, `pact compile` and `pact render` refuse the
deployment when anything it names has changed, until it is locked again.
Name the targets you render on, `pact check --lock <deployment> --target
dynamo`, and editing the record of any other target changes nothing. With none
named the lock covers every target of the catalogue.
No deployment here is locked; a deployment with no lock compiles and renders
as `"locked": false`.

## Demand, walking, figures and live change

Phases 3 and 4 plan how a deployment is used and changed. As before, nothing
here applies anything: each command prints a plan, a report or a patch, and
writes a file only where it is told to (`--into`, `--to`).

```bash
pact demand examples/refund-desk --traces tests/trees/serving-demand/refund-desk-run.json \
  --agent refund-desk --against examples/serving/deployments/chat-b-pd
pact walk examples/serving/deployments/chat-b-pd
pact publish examples/serving/deployments/chat-a
pact observe examples/serving/deployments/chat-b-pd --target lws --objects rendered/chat-b-pd
pact plan-change <deployment> --observed observed.json --target lws --target llm-d
pact bundle <locked deployment> --from <artefacts> --to <bundle>
```

`pact demand` reads what a workspace asks of its model from an eval trace —
its promises, the shape and spread of its requests, the gap between turns as
its p95, the prompt start every step repeats — and never the volume, which is
the host's `arrivals:`. Against a deployment it says whether each kept cache
outlasts the gap between turns. `pact walk` prints the route walker's plan:
every hop between pools, how the hand-off protocol's moves set each request's
fields, and who answers each scorer. `pact publish` prints the row a
deployment's measurements publish, as a patch for `catalog.yaml`, with every
figure naming its measurement. `pact observe` reads rendered objects back;
`pact plan-change` diffs the target revision against what is observed running
and plans the change: a surge, an interleaved ramp, or a refusal naming the
invariant, with the eval gate it needs before any traffic moves. `pact bundle`
gathers a locked revision's artefacts for a site with no way out and verifies
them by digest.

Phases 5 and 6 build the optimiser's view of a deployment and what reads it.
Nothing here runs or applies anything either:

```bash
pact ir examples/serving/deployments/chat-b-pd --json
pact propose <deployment> --observed observed.json
pact plan examples/serving --model chat-model-a --demand demand.json
```

`pact ir` prints the optimiser IR, built on top of the resolved deployment:
one vocabulary of nodes and hyperedges from the workspace's references down
to what a profile observed, the lowerings between levels, a choice for every
`decided:` line that says what it was chosen instead of (`instead-of:`), the render legality of every node on each target, and a
figure with its provenance on every node and edge. `pact propose` matches the
catalogue's `rewrites/` against that IR and prints the ranked proposals, each
a patch with its base, what it predicts and by which named predictor, and who
must merge it; `--accept` lands one only by compare and swap. `pact plan`
recommends a deployment for a demand from the packages and records — every
candidate checked in memory, predicted by named predictors and ranked by
`--prefer` — names what lost and why, and never binds; `--to` writes only the
draft's `deployment.yaml`.

The trees the repository keeps for phases 3 to 6, under its tests folder,
each laid over a copy of this folder unless it has a `catalog.yaml` of its
own:

| Tree | What it holds |
|---|---|
| `serving-demand` | The refund desk's six eval cases as one trace (mean gap between turns 15s, p95 45s), and a deployment whose session cache it is compared with. |
| `serving-connectors` | One `pd-split@2` deployment and four engine plugins, each a way of handing the cache over read from an upstream proxy and cited; the walker's plan is the same on all four. |
| `serving-walker` | Stage contracts, served and named scorers, and a walker build that lists the kernel members it carries. |
| `serving-agent` | A standalone catalogue: an engine whose every verb says what must hold first and the call that makes it, a start-up ladder, two adapters, and an engine's start-up report as recorded and drifted (`.describe/`). |
| `serving-figures` | `chat-b-pd` measured (harness, sample size), site A's device figures and prices, and its callers. |
| `serving-callers` | `chat-b-pd` with two classes of caller: `interactive` served first from its feel, `batch` not, and a tenth of interactive calls mirrored to `moe-pd` on the same site, both caches kept apart by tenant. |
| `serving-fresh` | A standalone catalogue whose every renamable name is renamed at test time to one minted then, so nothing can branch on a name. |
| `serving-batch` | Two one-machine jobs on the batch scheduler, rotated before their walltime. |
| `serving-airgap` | An edge site with no way out, its artefacts by digest (`.artefacts/`), for `pact bundle`. |
| `serving-observed` | Two deployments read back while they serve: a kept cache carried over, and two pools that can trade roles. |
| `serving-live` | Aggregated to disaggregated on a full site of sixteen devices: r12 (in its README) running, r13 the target. |
| `serving-laws` | `pd-split@2` with the replica behaviour the count lane keeps, a shedding line at the gateway, and a decision that says what it set aside. |
| `serving-gate` | The refund desk bound to `chat-model-b`; a revision that quantises the writers' weights, held at its dark gate until the suite passes. |
| `serving-ir` | Three deployments for `pact ir`: one using a package, one using a research package (its choice has no legal alternative), and one whose pool runs an engine plugin's op. |
| `serving-ir-agent` | A standalone catalogue with the workspace it serves beside it (`desk/`, and its trace): the IR's references into the workspace, its calls derived from demand, the prompt-cache edge, and a binding whose `served-as` names a workspace digest that has moved. |
| `serving-rewrites` | The worked catalogue's two rewrites with their before and after deployments as fixtures, and a research rewrite that is never enumerated. |
| `serving-optimiser` | A deployment with tuned, free and owned values, six rewrites a planner may propose, an observed state they read, and a ledger that has turned one down, for `pact propose`. |
| `serving-plan` | A standalone catalogue for `pact plan`: two engines, two sites (one dear with large devices, one cheap with small ones), three packages — one of them research — a deployment already measured, and a demand as `pact demand --json` prints it (`demand.json`, and `demand-tight.json` with a promise no small device keeps). |
| `serving-pushdown` | A standalone catalogue: the four run-time-rule fixtures (votes, answer extraction, a confidence threshold, a width allocator) on a token engine, an operator engine and a stop-on-low-confidence plugin; copies of the two vote packages; the rewrite that serves an agent's loop as a fork; and the binding of `serving-pushdown-desk` with `served-as:`. |
| `serving-pushdown-desk` | A workspace: one agent working a question three times independently and settling, with token, money and step ceilings and an eval suite — the loop `serving-pushdown` serves as one forked request. |
| `serving-step-loop` | The two research packages on an engine that lists none of what they require (checked, never bound), the plugin records a test lays in to lift their gate, a profile of what one of them ran (`pact ir --profile`), and the capture-size rewrite. |

## What each file is for

| Path | What it says |
|---|---|
| `catalog.yaml` | The model rows: what each model is, what it costs per unit of what it does, and which deployment serves it (`served-by.deployment`). |
| `engines/token-engine-a.yaml` | A token engine that reads a prompt and writes its answer on one pool, and splits a model across devices and machines. |
| `engines/token-engine-b.yaml` | A token engine that can split prompts from answers, spread experts wide, guess ahead and replay captured graphs. |
| `engines/decision-engine.yaml` | An engine that reads a text once and answers many questions about it in one call, at most 64 a call. |
| `engines/item-engine.yaml` | An engine that turns texts into vectors, or scores texts against a query. |
| `engines/image-engine.yaml` | An engine that draws pictures, one at a time per process, in three stages. |
| `engines/listen-engine.yaml` | An engine that writes down live speech, a session per caller. |
| `engines/speak-engine.yaml` | An engine that reads text aloud, streaming the sound. |
| `clusters/site-a/cluster.yaml` | Site A: machines of eight 80 GB devices, in racks, under the site profile `site`. |
| `clusters/site-a/probed.yaml` | What a probe read off site A's machines. Written by the probe, never by hand. |
| `clusters/site-b/cluster.yaml` | Site B: machines of four 48 GB devices, in racks, under the site profile `site`. |
| `clusters/site-b/probed.yaml` | What a probe read off site B's machines: each machine's address, device class and device count. Written by the probe, never by hand. |
| `records/profiles/site.yaml` | The pieces of `pact` site A runs, and the exposure of capability it refuses to run. |
| `records/stores/cluster-kv.yaml` | A conversation cache the deployments of site A share. |
| `records/scorers/kv-transfer-cost.yaml` | A scorer that picks the member the cache can be handed to most cheaply. |
| `records/scorers/load.yaml` | A scorer that picks the least loaded member. |
| `records/scorers/prefix-hit.yaml` | A scorer that picks the member already holding the start of the prompt. |
| `records/artefacts/compile-cache.yaml` | Captured graphs, and the engine, build, platform and model they were compiled for. |
| `records/transports/rdma.yaml` | Direct memory access between the machines of site A. |
| `records/substrates/kubernetes.yaml` | The pod template every target that starts engines in pods writes, each place with where it was read. |
| `records/render-targets/aibrix.yaml` | AIBrix's StormService: its object, native and staged modes and what each loses, its PodAutoscaler left out and its routing-strategy header listed with its risk, its limits, every field path with the line of AIBrix's documentation it was read from, the launch variables it gives a pod group, and how AIBrix spells this catalogue's work kinds, scorers, scaling shapes and pod labels. |
| `records/render-targets/bare-metal.yaml` | Machines the site runs itself: one service unit and one environment file per process placed on the probed machines, the ranks of a unit bound together, an endpoints file with the probed addresses, and every line with where it was read (the service manager's lines cite its manual as unverified). |
| `records/render-targets/dynamo.yaml` | Dynamo's graph deployment: its object, native and staged modes and what each loses, its planner and scaling adapter left off, its limits, every field path with the line of Dynamo's documentation it was read from, and how Dynamo spells this catalogue's engines, kinds of work, scorers and levels. |
| `records/render-targets/kserve.yaml` | KServe's LLMInferenceService: its object in two API versions chosen by the site's KServe release, its autoscaler left off, every field path with the line of KServe's source it was read from for each version, and how KServe spells this catalogue's container, work kinds, parallel axes, apis and models. |
| `records/render-targets/kubernetes.yaml` | Kubernetes with no serving operator on it: a Deployment per pool and a Service per pool that answers calls, every field path with where it was read. |
| `records/render-targets/llm-d.yaml` | The inference gateway at site A: an InferencePool per pool a request starts at, the endpoint picker's configuration in a ConfigMap, and an HTTPRoute from the site's gateway, every field path with the line of the Gateway API Inference Extension or llm-d documentation it was read from, and how the picker spells this catalogue's scorers, kinds of work, calls and admission. |
| `records/render-targets/lws.yaml` | LeaderWorkerSet: one group of pods per unit, from a leader and a worker template, recreated together; the launch variables it gives a group's pods; every field path with where it was read. |
| `records/render-targets/slurm.yaml` | A batch scheduler: one job script per unit with its directives, one rank script with one launch line per machine, the variables the scheduler gives each process, an endpoints file, and every line with where it was read (the scheduler's directives cite its manual as unverified). |
| `packages/aggregated/` | `aggregated@1`: the prompt read and the answer written on one pool. |
| `packages/pd-split/` | `pd-split@2`: prompts and answers on separate pools, the cache handed over once a request. |
| `packages/wide-ep/` | `wide-ep@1`: a pool's experts spread over many devices, kept in one rack. |
| `packages/kv-tiers/` | `kv-tiers@1`: a conversation cache on the device, the machine and its disks. |
| `packages/graph-capture/` | `graph-capture@1`: pools that replay captured graphs from a compiled file. |
| `packages/draft-verify/` | `draft-verify@1`: a writing pool that guesses several words ahead and checks them in one step. |
| `packages/staged-diffusion/` | `staged-diffusion@1`: a picture drawn in three stages on one pool. |
| `packages/streaming-asr/` | `streaming-asr@1`: live speech written down as it is heard, a session per caller. |
| `packages/afd-split/` | `afd-split@1`, research: one unit of an attention member and a feed-forward member handing activations every layer; checked, never bound until an engine or a plugin lists its members and payload. |
| `packages/elastic-ep/` | `elastic-ep@1`, research: a pool's experts spread over many devices and resized while it serves; checked, never bound until the pool's engine or a plugin lists the change `resize-unit`. |
| `packages/served-vote/` | `served-vote@1`: several attempts at one prompt started together, sharing its start; each answer read out by an operator pool and the answers combined by another, which says when the rest need not be waited for. The served form of an agent's "answer more than once" loop. |
| `packages/confidence-vote/` | `confidence-vote@1`: traces started together, a threshold set from the first few by an operator pool, the traces that follow stopped early below it by an engine plugin's per-request setting, and the traces combined by confidence. A run-time rule with no expression in it. |
| `deployments/chat-a/deployment.yaml` | Language on `token-engine-a`, from `aggregated@1`. |
| `deployments/chat-b-pd/deployment.yaml` | Language on `token-engine-b`, from `pd-split@2` and `kv-tiers@1`, with a shared remote tier. |
| `deployments/moe-pd/deployment.yaml` | The composite: `pd-split@2`, `wide-ep@1`, `kv-tiers@1`, `draft-verify@1` and `graph-capture@1`, nothing merged by hand. |
| `deployments/chat-pp2/deployment.yaml` | The pp-2 example on site B: tp 4 × pp 2 over two machines of four devices, one unit kept in one rack. |
| `deployments/decide/deployment.yaml` | Decision: calls of up to 200 questions, split into calls of 64. |
| `deployments/embed-items/deployment.yaml` | Embedding, on a device asked for by how much memory it has. No memory line. |
| `deployments/rerank-items/deployment.yaml` | Reranking, on the same engine as the embeddings. |
| `deployments/picture/deployment.yaml` | Image, from `staged-diffusion@1`, weights at eight bits and so marked approximate. |
| `deployments/listen/deployment.yaml` | Speech to text, from `streaming-asr@1`. |
| `deployments/speak/deployment.yaml` | Text to speech. |
| `measurements/chat-a.yaml` | What `chat-a` was measured to do, with the harness and the sample size. |
| `rewrites/decode-to-wide-ep.yaml` | A change of shape a planner may propose: spread the experts of a pool that writes a routed-experts model's answers over its devices with `wide-ep@1`, when its batches are large. The patch says every key it changes, and nothing in it is worked out. |
| `rewrites/capture-graphs.yaml` | A change of shape a planner may propose: replay captured graphs on a pool that writes answers and captures none, when its batches stay small. |

## The families

Nothing in PACT's format names a family. A family is a set of facts in an
engine record and a model row, so each family below is told apart only by
what its engine says it does:

| Family | Row kind | Deployment | Engine | Its work is counted in |
|---|---|---|---|---|
| language | `language` | `chat-a`, `chat-b-pd`, `moe-pd`, `chat-pp2` | `token-engine-a`, `token-engine-b` | tokens |
| decision | `decision` | `decide` | `decision-engine` | items |
| embedding | `embedding` | `embed-items` | `item-engine` | items |
| reranking | `reranking` | `rerank-items` | `item-engine` | items |
| image | `image-generation` | `picture` | `image-engine` | tokens, steps, items |
| speech to text | `transcription` | `listen` | `listen-engine` | seconds |
| text to speech | `speech` | `speak` | `speak-engine` | characters |

A voice agent is three deployments and one agent: `listen`, a language
deployment, and `speak`. The agent names the two speech models in its own
`voice:` block. No deployment names another, and the schema has no field that
could.

## The packages

Each package is `packages/<name>/<version>/package.yaml`, with at least one
deployment under `fixtures/` that uses it alone. The two vote packages are the
exception: they need an operator engine this catalogue does not record, so
the deployments that use them alone are the pushdown tree's (`votes` and
`confidence-threshold`). A package is a partial
deployment written with roles in place of pool or work names. It also lists
the places it leaves for a deployment to fill in, the capabilities each role's
engine must list, and the relations that must hold between roles. A deployment
that uses packages writes only those places, the values a package's
`decided:` names, and keys no package sets.

The packages follow the sketches in docs/102 §5.4. Where a sketch could not
compose with the others, or named a capability no record section holds, the
package here was changed. Each change and its reason is recorded in the
amendment note of docs/102 §17.
