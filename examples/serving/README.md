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
| `clusters/site-b/cluster.yaml` | Site B: machines of four 48 GB devices, in racks. |
| `records/profiles/site.yaml` | The exposure of capability site A refuses to run. |
| `records/stores/cluster-kv.yaml` | A conversation cache the deployments of site A share. |
| `records/scorers/kv-transfer-cost.yaml` | A scorer that picks the member the cache can be handed to most cheaply. |
| `records/scorers/load.yaml` | A scorer that picks the least loaded member. |
| `records/scorers/prefix-hit.yaml` | A scorer that picks the member already holding the start of the prompt. |
| `records/artefacts/compile-cache.yaml` | Captured graphs, and the engine, build, platform and model they were compiled for. |
| `records/transports/rdma.yaml` | Direct memory access between the machines of site A. |
| `packages/aggregated/` | `aggregated@1`: the prompt read and the answer written on one pool. |
| `packages/pd-split/` | `pd-split@2`: prompts and answers on separate pools, the cache handed over once a request. |
| `packages/wide-ep/` | `wide-ep@1`: a pool's experts spread over many devices, kept in one rack. |
| `packages/kv-tiers/` | `kv-tiers@1`: a conversation cache on the device, the machine and its disks. |
| `packages/graph-capture/` | `graph-capture@1`: pools that replay captured graphs from a compiled file. |
| `packages/draft-verify/` | `draft-verify@1`: a writing pool that guesses several words ahead and checks them in one step. |
| `packages/staged-diffusion/` | `staged-diffusion@1`: a picture drawn in three stages on one pool. |
| `packages/streaming-asr/` | `streaming-asr@1`: live speech written down as it is heard, a session per caller. |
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
deployment under `fixtures/` that uses it alone. A package is a partial
deployment written with roles in place of pool or work names. It also lists
the places it leaves for a deployment to fill in, the capabilities each role's
engine must list, and the relations that must hold between roles. A deployment
that uses packages writes only those places, the values a package's
`decided:` names, and keys no package sets.

The packages follow the sketches in docs/102 §5.4. Where a sketch could not
compose with the others, or named a capability no record section holds, the
package here was changed. Each change and its reason is recorded in the
amendment note of docs/102 §17.
