# serving-live — a live change on a full site (docs/102 §8.3, §15 tests 15–18)

Laid over a copy of `examples/serving`. `clusters/site-full` is two machines of
eight devices each, sixteen in all. `deployments/chat-live` is revision **r13**:
chat-model-b with its prompts and answers on separate pools (`pd-split@2`).

Revision **r12**, below, is what runs before it: the same model with prompts
and answers on one pool (`aggregated@1`). It is not a file of the catalogue.
The tests that plan r12 → r13 write it over
`deployments/chat-live/deployment.yaml`, compile it, store what it compiles to
as the running revision of an observed state, and write r13 back:

- **full** — r12's count lane has grown it to eight units, every device is
  taken: the plan is interleaved, `k` the largest that keeps every invariant;
- **spare** — r12 runs its four floor units, eight devices are free: surge;
- **none** — r12 runs its four floor units and no device is free: refused,
  naming the invariant that breaks and the free devices.

The change is one of topology (`runs` moves), so classes T and U.

```yaml
description: chat-model-b on one pool of four to eight units, on a full site.
cluster: site-full
uses:
  - {package: aggregated, version: 1, digest: "sha256:f3868d6497414f69da50b803da28dc85445b4d28aff4d9052d6b8a61a2a363c7", roles: {together: together}}
pools:
  together:
    engine: token-engine-b
    models: [chat-model-b]
    unit: {devices-per-pod: 2, parallel: {tp: 2}}
    runs-on: {devices: [{class: gpu-80g}]}
route:
  admits: {memory-under: 0.9}
replicas:
  pools:
    together: {at-least: 4, at-most: 8}
promises:
  first-reply-within: 1s
  per-word-under: 50ms
  statistic: p95
```
