<!-- Generated from spec/schema.yaml by scripts/field-reference.py. Do not edit. -->
# Every field: serving

The 860 fields that say how a model is served. They are written in a host's catalogue, never in an agent's workspace. A complete catalogue to read beside this page is in [`examples/serving`](https://github.com/BudEcosystem/PACT/tree/master/examples/serving).

## The files of a catalogue

- [catalog](fields.md#catalog): `catalog.yaml`: the models, and what each can do and costs
- [deployment](#deployment): `deployments/<name>/deployment.yaml`: how one model is served
- [engine](#engine): `engines/<name>.yaml`: what one engine can do, and how it is launched
- [cluster](#cluster): `clusters/<name>/cluster.yaml`: the machines, and how they are wired
- [probed](#probed): `clusters/<name>/probed.yaml`: what a probe found on them
- [package](#package): `packages/<name>/<version>/package.yaml`: a reusable shape of a deployment
- [records](#records): `records/<family>/<name>.yaml`: scorers, transports, stores, render targets
- [rewrite](#rewrite): `rewrites/<name>.yaml`: a change of shape a planner may propose
- [measurement](#measurement): `measurements/<deployment>.yaml`: what was measured while it served
- [binding](#binding): `bindings/<name>.yaml`: which agents are bound to which model
- [verdict](#verdict): `verdicts/<name>.yaml`: what a run of the eval gate found

**required** means the checker refuses the kind without it. **core** marks the
fields most authors need. A linked name under *Takes* is another kind, with a
table of its own. The example values come from the trees under `examples/`; a
blank one means that no example writes a short value there.

## `catalog.yaml`

### `model-part`

Written at `models.<name>.parts.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `does`<br>**required** | text | the kind of work this part does, in the words the engine record lists under `work-kinds:` | `encode-prompt` |
| `size` | [figure](fields.md#figure) | how many parameters this part has, as a count such as `4.7B`, with where that figure came from |  |
| `requires` | [model-requires](fields.md#model-requires) | what a machine needs to hold this part, with where each figure came from |  |
| `checkpoint-precision` | text | the number format this part's published weights are stored in, where it differs from the model's |  |

### `quantity-prices`

Written at `models.<name>.cost.per`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `text-tokens` | text | what one token of text costs, e.g. `0.000002 USD`, or `unknown`. A row that already writes `input-per-mtok` does not write this too. |  |
| `cached-text-tokens` | text | what one token of text served from a cache costs. A row that already writes `cache-read-per-mtok` does not write this too. |  |
| `images` | text | what one picture costs, e.g. `0.003 USD`, or `unknown` | `0.003 USD` |
| `image-size` | text | what one pixel of picture size costs, where a picture is billed by its size |  |
| `steps` | text | what one refining step costs |  |
| `guidance` | text | what a unit of guidance costs, where it is billed at all |  |
| `audio-seconds` | text | what one second of sound costs | `0.0002 USD` |
| `video-seconds` | text | what one second of video costs |  |
| `characters` | text | what one character of text costs | `0.00001 USD` |
| `items` | text | what one item costs, such as one passage put in order | `0.00001 USD` |
| `item-tokens` | text | what one token of an item costs |  |
| `questions` | text | what one question costs | `0.0001 USD` |
| `choices` | text | what one label chosen between costs |  |
| `state-tokens` | text | what one token of kept state costs |  |
| `sessions` | text | what one session costs |  |
| `session-seconds` | text | what one second of an open session costs |  |

## `deployments/<name>/deployment.yaml`

### `deployment`

Written in `deployments/<name>/deployment.yaml`: how one model is served.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description` | text | what this way of serving is, in one line | `vector-model-a turning batches of texts into vectors.` |
| `cluster`<br>**required** | text, naming an entry of `clusters` | the one cluster this deployment is checked against, by the name of its folder under `clusters/` | `site-a` |
| `uses` | list of [package-use](#package-use) | the packages this deployment is built from, each with the version it pins and which of its pools play each of the package's roles | `[{package: kv-tiers, version: 1, roles: {home: together}}]` |
| `work`<br>**required** | map of [work](#work) | the kinds of work a request needs, one entry per kind, named as you like | `{generating: {kind: decode, hands-on-every: step}}` |
| `pools`<br>**required** | map of [pool](#pool) | the pools of identical engines that do the work, one entry per pool | `{writers: {settings: {spec.drafts-per-round: 4}}}` |
| `keeps` | map of [kept](#kept) | state that outlives one request, such as a conversation's cache, one entry per thing kept |  |
| `hand-offs` | map of [hand-off](#hand-off) | what moves between pools and kept state, and how, one entry per hand-off. The checker works out which hand-offs the route needs; an entry here says how each one is carried. | `{dispatch: {within: experts, every: layer, over: [rdma]}}` |
| `route`<br>**required** | [route](#route) | the way a request goes through the work, from where it starts to what answers it |  |
| `replicas` | [replicas](#replicas) | how many of each pool may run, and in what proportion to each other |  |
| `changes` | list of [change](#change) | what may change while it serves, what sets each change off, and what each one costs | `[{does: rebalance-pools}, {does: replace-role}]` |
| `promises` | [serving-promise](#serving-promise) | what it must keep, in the same words an agent's `limits:` uses, so one length of time means one thing at both ends | `{finishes-within: 500ms, statistic: p95}` |
| `expects` | [serving-load](#serving-load) | the load it was planned for — how often requests arrive and how big they are |  |
| `decided` | map of [decision](#decision) | how each value was chosen, keyed by where it is written — `pools.readers.unit.parallel.tp`. A value with no entry is one somebody set by hand. |  |
| `lock` | [revision-lock](#revision-lock) | the revision this deployment is locked at: the digest of every file it was checked against. Written by `pact check --lock` into `lock.yaml` beside the deployment, and never by hand. |  |
| `revision` | [revision](#revision) | how this revision takes over from the one running — the plan, the shares traffic moves in, what must hold before each step, and what happens when it does not |  |
| `callers` | map of [caller-class](#caller-class) | the classes of caller this deployment answers, one entry per class, each with how fast it may call, how it retries, and where its calls go when this deployment cannot answer |  |
| `if-it-will-not-start` | list of [start-rung](#start-rung) | what to try, in order, when a member will not start — each rung a check that failed, the part of this deployment to change, and why. The last rung may say `stock: yes`, the engine's own defaults alone. |  |
| `on-drift` | map of one of `revert`, `adopt-as-proposal`, `alert-only` | what to do when something outside PACT changes what this revision wrote, one line per family of field — `counts: alert-only`. `revert` writes it back; `adopt-as-proposal` keeps it and proposes a revision that says it; `alert-only` says so and changes nothing. Left out, it means: the family's default in spec/serving-change.yaml. |  |

### `revision-lock`

Written at `deployments.<name>.lock`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `lock-version` | integer, at least 1 | which shape of lock this is — `1` |  |
| `deployment` | text | `sha256:` and the digest of the deployment as its author wrote it, before packages are merged and with no lock in it |  |
| `inputs` | map of text | every file of the catalogue this revision was checked against, by where it is in the catalogue, each with `sha256:` and its digest |  |
| `compiler` | map of text | the version and digest of the compiler and renderers that read it |  |
| `needs` | map of text | the versions the running pieces of `pact` must read to carry this revision — `schema`, `walker-ir`, `reconciler` — each the least it needs |  |
| `digest` | text | `sha256:` and the digest of everything above it in the lock |  |

### `package-use`

Written at `deployments.<name>.uses[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `package`<br>**required** | text, naming an entry of `packages` | which package, by the name of its folder under `packages/` | `aggregated` |
| `version`<br>**required** | text | which published version of it, by the name of its folder — `2` | `1` |
| `digest` | text | `sha256:` and the digest of the package as it was when this deployment pinned it, so a version published again with other contents is caught |  |
| `roles`<br>**required** | map of list of text | which pools (or which work) of this deployment play each of the package's roles — `readers: front-pool`. A role may be played by several pools. | `{together: together}` |

### `route`

Written at `deployments.<name>.route`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `starts-at`<br>**required** | text, naming an entry of `work` | the work a request starts at | `read-prompt` |
| `also-starts-at` | list of text, naming an entry of `work` | other work a request may start at |  |
| `then` | list of [route-edge](#route-edge) | where a request goes after each work, one line per step from one work to the next. Left out, it means: none. | `[{from: read-prompt, to: write-answer}]` |
| `chooses-by` | list of [chooser](#chooser) | how the member that takes a request is chosen, one line per scorer with its weight | `[{scorer: load}]` |
| `admits` | [admission](#admission) | when a request is let in, and when it waits or is turned away. Left out, it means: every-request. | `{memory-under: 0.9}` |
| `turns-at-most` | integer, at least 1 | how many times a request may go round a loop in the route |  |
| `rounds` | list of [round](#round) | how many rounds one work may repeat in a single request, one line per work | `[{work: verifying, at-most: settings.spec.drafts-per-round}]` |
| `answers-from` | text, naming an entry of `work` | the work whose result is the answer. Left out, it means: starts-at. | `write-answer` |
| `when-the-picker-is-down` | one of `refuse`, `aggregated-members-only`, `queue`, `any-member` | what happens to a request when whatever chooses its member cannot answer — refuse it, queue it, or send it to any member. Left out, it means: refuse. | `refuse` |
| `api` | one of `chat`, `completions`, `responses`, `embeddings`, `rerank`, `classify`, `moderation`, `decisions`, `images`, `transcriptions`, `speech`, `realtime` | the kind of call the route answers, by the name callers use for it | `chat` |
| `sticks-by` | one of `session`, `caller`, `tenant` | what keeps a run of requests on the same member | `session` |
| `splits` | [quantity-counts](#quantity-counts) | the most of each quantity one call to the engine carries; a larger request is split into calls this size | `{questions: 64}` |
| `pairs-within` | one of `revision`, `fingerprint` | which members of two pools may be paired on one hop — only members of the same revision, or any two whose handed-on state has the same fingerprint. Leave it out for `revision`. |  |
| `stops-when` | [stop-rule](#stop-rule) | when the requests started together stop early — a request setting an engine lists, set on every request that follows to a value the route names | `{setting: stop.confidence-below, value: let:s}` |
| `copies` | integer, at least 1 | how many copies of the front door that takes requests and chooses their members run |  |

### `replicas`

Written at `deployments.<name>.replicas`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `pools` | map of [replica-bounds](#replica-bounds) | how many members of each pool may run, one line per pool | `{together: {at-least: 1, at-most: 4, follows: queue-depth}}` |
| `ratio` | list of [ratio-bound](#ratio-bound) | how the counts of two pools must stay in proportion | `[{of: readers, to: writers, at-least: 0.25, at-most: 4}]` |
| `devices-at-most` | integer, at least 1 | how many devices the whole deployment may use | `48` |
| `when-bounds-conflict` | list of one of `floors`, `ratio`, `ceiling` | which bounds are kept first when they cannot all hold, in order — the pools' floors, the ratio between pools, the ceiling on devices. Leave it out for `[floors, ratio, ceiling]`. |  |
| `counted-by` | one of `pact`, `outside` | who moves the counts while it serves — `pact`, or something `outside` it that the site runs. Counted outside, a render writes no count, so applying it again never undoes one. Leave it out for `pact`. |  |

### `change`

Written at `deployments.<name>.changes[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `does`<br>**required** | text | what the change does, in the words the engine lists under `verbs:` | `rebalance-pools` |
| `writes` | text | the setting it changes, by where it is written in this deployment | `pools.experts.unit.parallel.ep` |
| `on` | one of `signal`, `clock`, `fault` | what sets it off — a signal crossing a line, the clock, or a failure |  |
| `costs` | map of [figure](fields.md#figure) | what it costs each time, each figure with where it came from |  |
| `in-flight` | one of `drain`, `migrate`, `abort` | what happens to requests already running — they finish, move, or stop. Left out, it means: drain. | `drain` |
| `drain-within` | duration | how long running requests have to finish before the change goes ahead. Left out, it means: unbounded. | `120s` |

### `serving-promise`

Written at `deployments.<name>.promises`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `first-reply-within` | duration | how long before the first of the answer comes back — `1s`. Needs `statistic` beside it. | `1s` |
| `per-word-under` | duration | the most time between one streamed token and the next — `50ms`. Needs `statistic` beside it. | `50ms` |
| `finishes-within` | duration | how long before the whole answer is back — `4s`. Needs `statistic` beside it. | `500ms` |
| `keeps-pace` | number | how much faster than real time streamed sound must be made, as a ratio — `1.2` | `1.0` |
| `rate-at-least` | [quantity-rates](#quantity-rates) | how much it must get through — `images: 20 per minute` | `{images: 20 per minute}` |
| `sessions-at-once-at-least` | integer, at least 1 | how many sessions it must hold open at once |  |
| `statistic` | one of `p50`, `p95`, `p99`, `mean` | which share of requests the lengths of time hold for — `p95`. `mean` is the typical value and never a promise about the worst case. | `p95` |
| `tokens-per-second-at-least` | [stream-rate](#stream-rate) | how many tokens a second must stream, to one caller and over the whole deployment |  |
| `power-at-most` | text | the most power the deployment may draw, in watts — `12000 W` |  |
| `prefer` | one of `cheapest`, `fastest`, `balanced` | what to favour when more than one way of serving keeps every promise |  |
| `measured-at` | one of `typical`, `worst-case` | whether the promise holds for the load as typically measured, or for the worst case the deployment was planned for |  |

### `serving-load`

Written at `deployments.<name>.expects`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `arrivals` | [arrivals](#arrivals) | how often requests arrive | `{per-second: 5, pattern: poisson}` |
| `requests` | list of [request-shape](#request-shape) | the sizes requests come in, one line per shape with its share |  |
| `turns` | [turns](#turns) | how many requests one session makes, and the time between them | `{per-session: 5, gap: 41s}` |

### `revision`

Written at `deployments.<name>.revision`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `plan` | one of `surge`, `interleaved`, `refuse` | how it takes over — `surge` builds the new pools beside the old, `interleaved` replaces a few members at a time on a full cluster, and `refuse` means it is never changed while it serves. Leave it out and the planner chooses. |  |
| `ramp` | list of number | the shares of traffic moved to it, one step at a time, increasing and ending at `1` |  |
| `holds-if` | map of [hold-condition](#hold-condition) | what must stay true at each step before the next, one line per measured value or promise, all of them together |  |
| `at-least-samples` | integer, at least 1 | how many requests a step must see before its conditions are read |  |
| `when-unknown` | one of `hold`, `restore-previous` | what a step does when a value it must read is not known — wait, or put the previous revision back. Leave it out for `hold`. |  |
| `on-stall` | one of `restore-previous`, `hold` | what happens when it has not finished within `finish-within`. Leave it out for `hold`. |  |
| `finish-within` | duration | how long the whole change may take |  |
| `keeps-previous-for` | duration | how long the previous revision's pools are kept after it has taken over, so going back is quick |  |
| `when-superseded` | one of `at-next-op`, `after-finish` | when a newer revision takes over from this change while it is under way — at its next step, or once it has finished. Leave it out for `at-next-op`. |  |
| `restores` | text | the revision this one puts back, for a rollback — `<revision>@sha256:<lock digest>`. A rollback goes ahead of any other change. |  |
| `sessions` | [session-policy](#session-policy) | what happens to sessions still pinned to the previous revision |  |
| `splits-traffic` | [traffic-split](#traffic-split) | how traffic is split between the two revisions while it takes over |  |
| `migrate` | list of text | the kept state carried over from the previous revision, by its name under `keeps:` |  |
| `planned-for` | [serving-load](#serving-load) | the load the change was planned for; a load outside it is reported |  |
| `predicted` | map of [prediction](#prediction) | what is expected of it, before it is measured — `first-reply-within`, `per-word-under`, `tokens-per-second`, `starts-within` — each a range and how it was worked out. A prediction is never published as a figure. |  |
| `worth-it-over` | number | the least share of what is being minimised a proposed change must save to be put to its owner, above `0` and at most `1` — `0.05`. Leave it out for the default the specification states. |  |

### `start-rung`

Written at `deployments.<name>.if-it-will-not-start[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `when`<br>**required** | text | the check that failed — one the cluster lists under `start-checks:`, or `boot-failed:<name>` for one of the engine's `boot-failures:` |  |
| `then` | map of anything | the part of this deployment to change, written as the deployment writes it and merged over it |  |
| `because`<br>**required** | text | why this rung is worth trying |  |
| `stock` | yes-no | `yes` for the last rung: the engine's own defaults alone |  |

### `quantity-counts`

Written at `deployments.<name>.route.splits`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `text-tokens` | integer, at least 1 | how many tokens of text one call may carry |  |
| `cached-text-tokens` | integer, at least 1 | how many tokens of cached text one call may carry |  |
| `images` | integer, at least 1 | how many pictures one call may carry | `1` |
| `image-size` | integer, at least 1 | how many pixels of picture one call may carry |  |
| `steps` | integer, at least 1 | how many refining steps one call may take |  |
| `guidance` | integer, at least 1 | the highest guidance scale one call may ask for |  |
| `audio-seconds` | integer, at least 1 | how many seconds of sound one call may carry |  |
| `video-seconds` | integer, at least 1 | how many seconds of video one call may carry |  |
| `characters` | integer, at least 1 | how many characters one call may carry | `4000` |
| `items` | integer, at least 1 | how many items one call may carry | `128` |
| `item-tokens` | integer, at least 1 | how many tokens each item of one call may hold |  |
| `questions` | integer, at least 1 | how many questions one call may ask | `64` |
| `choices` | integer, at least 1 | how many labels one call may choose between | `26` |
| `state-tokens` | integer, at least 1 | how many tokens of state one session may keep |  |
| `sessions` | integer, at least 1 | how many sessions may be open at once |  |
| `session-seconds` | integer, at least 1 | how many seconds one session may stay open |  |

### `quantity-rates`

Written at `deployments.<name>.promises.rate-at-least`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `text-tokens` | text | how many tokens of text, as a number per length of time — `600000 per minute` |  |
| `cached-text-tokens` | text | how many tokens of cached text, per length of time |  |
| `images` | text | how many pictures, per length of time — `20 per minute` | `20 per minute` |
| `image-size` | text | how many pixels of picture, per length of time |  |
| `steps` | text | how many refining steps, per length of time |  |
| `guidance` | text | how much guidance, per length of time, where it is counted at all |  |
| `audio-seconds` | text | how many seconds of sound, per length of time |  |
| `video-seconds` | text | how many seconds of video, per length of time |  |
| `characters` | text | how many characters, per length of time |  |
| `items` | text | how many items, per length of time |  |
| `item-tokens` | text | how many tokens of items, per length of time |  |
| `questions` | text | how many questions, per length of time |  |
| `choices` | text | how many labels chosen between, per length of time |  |
| `state-tokens` | text | how many tokens of kept state, per length of time |  |
| `sessions` | text | how many sessions opened, per length of time |  |
| `session-seconds` | text | how many seconds of open sessions, per length of time |  |

### `work`

Written at `deployments.<name>.work.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `kind`<br>**required** | text | what the work is, in the words of the work kinds listed by the engine that runs it. Checked against every engine that runs it. | `prefill` |
| `counted-in` | one of `tokens`, `items`, `steps`, `seconds`, `characters` | the unit the work is counted in — `tokens` for text, `steps` for a picture being refined | `tokens` |
| `hands-on-every` | one of `session`, `turn`, `request`, `phase`, `chunk`, `round`, `step`, `layer` | how often the work hands its result on, from the coarsest to the finest — once a `request`, or once every `step`. Leave it out for once a `request`. Two pools are never joined more often than once a `chunk`. | `request` |
| `answers` | one of `exact`, `exact-up-to-numerics`, `verified`, `approximate`, `unverified`, `unpinned` | how far its answers may differ from one engine running the model alone. `exact` needs evidence; `approximate` means answers may change. The checker works this out from the engine records, and refuses a claim the deployment cannot back. Leave it out to take what the checker works out. | `approximate` |
| `model` | text, naming an entry of `models` | which of this catalogue's models the work runs, when it is not the pool's only one |  |
| `uses-part` | text | which of the model's `parts:` this work runs, for a model served as several pieces | `text-encoder` |

### `pool`

Written at `deployments.<name>.pools.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `engine`<br>**required** | text, naming an entry of `engines` | which engine every member of the pool runs, by the name of its file under `engines/` | `token-engine-a` |
| `can-run` | list of text, naming an entry of `work` | the work this pool is able to do for as long as it runs. A change may move work among these and never outside them. Leave it out for what it `runs`. | `[read-prompt, write-answer]` |
| `runs` | list of text, naming an entry of `work` | the work this pool does now, out of what it `can-run`. Left out, it means: nothing. | `[read-prompt, write-answer]` |
| `models` | list of text, naming an entry of `models` | the models every member loads, by their names in this catalogue. Left out, it means: none. | `[chat-model-a]` |
| `settings` | map of text | the engine's settings, written in neutral names the engine record maps to its own — `memory.device-fraction: "0.9"`. Left out, it means: none. | `{batch.max-running: 128}` |
| `unit` | [unit](#unit) | how many devices one member spans, and how the work is split across them | `{devices-per-pod: 1, parallel: {tp: 1}}` |
| `runs-on` | [placement](#placement) | which devices each member runs on, and how they are shared and kept together | `{devices: [{class: gpu-80g}]}` |
| `outside` | yes-no | `yes` for a pool this deployment hands work to and does not run itself, so nothing of its own carries what crosses to it. Leave it out for no. |  |
| `precision` | [pool-precision](#pool-precision) | the number formats the pool runs the model in, where they differ from the published weights. Leave it out for the published weights' own. | `{weights: q8_0}` |
| `memory` | [pool-memory](#pool-memory) | how much of each device's memory the pool may use | `{device-fraction: 0.9}` |
| `speaks` | [speaks](#speaks) | which of the engine's readers it uses for tool calls and reasoning, and which chat template | `{tool-calls: json-calls, reasoning: think-tags}` |
| `adapters` | [adapters](#adapters) | the adapters every member loads on top of the pool's model, and whether each is applied as calls arrive or merged into the weights |  |
| `restarts` | [restart-budget](#restart-budget) | how many times a member may be restarted in place within a length of time before it is replaced instead |  |
| `takes` | [machine-share](#machine-share) | what each machine of a member sets aside for it beside its devices — processor cores, memory and shared memory — and the most it may use |  |
| `stops-within` | duration | the longest a member may take to finish the calls it holds before it is stopped — `10m`. Its engine's record says how to wait, under `before-stop:`. Leave it out and a member is stopped at once. |  |
| `updates` | [pool-updates](#pool-updates) | how many members may be extra, and how many missing, while the pool's members are replaced with new ones. Leave it out for the render target's own figures. |  |

### `kept`

Written at `deployments.<name>.keeps.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `kind`<br>**required** | text | what is kept, in the words the engine lists under `keeps:` — `kv` | `kv` |
| `tiers` | map of [tier](#tier) | where it is kept, one entry per tier, from the fastest to the slowest |  |
| `forgets` | [forgetting](#forgetting) | when it is thrown away | `{by: lease, after: 60s}` |
| `found-by` | text | how a request finds what was kept for it — `session-prefix` | `prefix` |
| `valid-while` | list of text | what must stay the same for a kept entry to be reused. Leave it out for the whole `fingerprint` — everything that could change the answer. A list written for state read beyond one unit, or shared, must hold `fingerprint`. |  |
| `shared-as` | one of `private`, `dedup`, `copy-on-write`, `base-plus-delta`, `sharded`, `shared-live` | how one kept entry is shared between the requests that read it | `dedup` |
| `packed-as` | text | the format it is packed in while kept, as the engine names it |  |
| `kept-apart-by` | one of `tenant`, `project`, `caller`, `nothing` | whose requests may never read each other's kept entries. `nothing` shares across everyone and needs a `because:`. Left out, it means: tenant. | `tenant` |
| `because` | text | why sharing kept state across everyone is safe here |  |
| `home` | text, naming an entry of `pools` | the pool that holds it, when it is held apart from the pools that read it | `readers` |
| `stale-at-most` | text | how old a kept entry may be and still be read, as a length of time, or `none` when it must never be stale. Left out, it means: none. | `none` |
| `mode` | one of `False`, `shadow`, `reads`, `writes`, `reads-and-writes` | for a cache of whole answers, how far it is used — `off`, `shadow` (looked up and compared, never answered from), `reads`, `writes`, or `reads-and-writes` |  |
| `skips-when` | [cache-skip](#cache-skip) | for a cache of whole answers, the requests it never answers from |  |

### `hand-off`

Written at `deployments.<name>.hand-offs.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `from` | text, naming an entry of `pools` or `keeps` | the pool or kept state it leaves | `readers` |
| `to` | text, naming an entry of `pools` or `keeps` | the pool or kept state it arrives at | `writers` |
| `within` | text, naming an entry of `pools` | the pool it moves inside, for a hand-off between the devices of one unit | `writers` |
| `carries` | text | what it carries, in the words both engines list under `payloads:` — `kv` | `kv` |
| `every` | one of `session`, `turn`, `request`, `phase`, `chunk`, `round`, `step`, `layer` | how often it happens, from once a `session` down to every `layer` | `request` |
| `over` | list of text | how it travels, in order of preference, as both engines and the cluster name it — `rdma` | `[rdma, tcp]` |
| `protocol` | text | the connector that carries it, as the engines' `hand-off-protocol:` entries name it — `kv/connector-a`, or `connector-a` for what it carries. Left out, an entry every engine at its ends lists. |  |
| `how` | one of `push`, `pull`, `query`, `in-place` | whether the sender pushes it, the receiver pulls it, asks for it, or reads it where it lies | `pull` |
| `on-failure` | one of `fail`, `recompute` | what happens when it does not arrive — the request fails, or the receiver does the work again. Left out, it means: fail. | `fail` |
| `packed-as` | text | the format it is packed in on the way, as the engine names it | `fp8` |
| `link-class` | text | which of the cluster's link classes it uses |  |
| `stale-at-most` | text | how old what it carries may be when it arrives, as a length of time, or `none`. Left out, it means: none. |  |

### `route-edge`

Written at `deployments.<name>.route.then[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `from`<br>**required** | text, naming an entry of `work` | the work a request leaves | `read-prompt` |
| `to`<br>**required** | text, naming an entry of `work` | the work it goes to next | `write-answer` |
| `carries` | text | what it takes with it, in the words the engines list under `payloads:` | `kv` |
| `likely` | number | how often a request takes this step, as a fraction, where it may take another |  |
| `returns` | one of `stream`, `final`, `none` | what this step sends back towards the caller — a stream, the final result, or nothing | `none` |
| `bills` | one of `prompt`, `completion`, `all`, `none` | which tokens this step counts towards what the caller pays, so nothing is counted twice | `prompt` |
| `together` | [fork](#fork) | that this step starts several requests at once, and what they share | `{shares: prefix, let: {s: threshold}}` |
| `waits-for` | [join](#join) | that this step waits for the requests started together, and for how many of them | `{until: all}` |

### `stop-rule`

Written at `deployments.<name>.route.stops-when`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `setting`<br>**required** | text | the request setting that stops a request, by the neutral name an engine lists — `stop.confidence-below` | `stop.confidence-below` |
| `value`<br>**required** | text | the value it is set to — `let:<name>` for an answer the fork named, or a literal | `let:s` |

### `chooser`

Written at `deployments.<name>.route.chooses-by[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `scorer`<br>**required** | text | which scorer, by the name its record gives it — `load` | `load` |
| `weight` | number | how much this scorer counts against the others | `4` |
| `keeps` | text, naming an entry of `keeps` | the kept state this scorer looks at, for one that prefers a member already holding a request's start | `conversations` |
| `at` | text, naming an entry of `pools` | the pool whose members this scorer chooses between | `writers` |
| `by-pool` | text, naming an entry of `pools` | the pool of this deployment that answers this scorer, for a scorer that is itself served |  |

### `admission`

Written at `deployments.<name>.route.admits`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `memory-under` | number | the share of memory above which no new request is let in, as a fraction no more than one — `0.9` | `0.9` |
| `queued-at-most` | integer, at least 1 | how many requests may wait before more are turned away | `128` |
| `sessions-at-most` | integer, at least 1 | how many sessions may be open at once | `64` |
| `sheds-when` | [hold-condition](#hold-condition) | the condition over a measured value that turns new requests away — `{statistic: percentile, at: p95, over: 1m, more-than: 2s}` named by what it measures |  |
| `sheds-first` | list of text | the classes of caller turned away first when requests are shed, in order, by their names under `callers:` |  |

### `round`

Written at `deployments.<name>.route.rounds[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `work`<br>**required** | text, naming an entry of `work` | the work that repeats | `write-answer` |
| `at-most`<br>**required** | text | how many times it may repeat in one request — a number, or a setting that holds one | `settings.spec.drafts-per-round` |
| `counted-in` | text | the quantity one round adds to — `text-tokens` for a round that writes text |  |

### `ratio-bound`

Written at `deployments.<name>.replicas.ratio[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `of`<br>**required** | text | the pool counted on top | `readers` |
| `to`<br>**required** | text | the pool counted underneath | `writers` |
| `at-least` | number | the smallest the proportion may be | `0.25` |
| `at-most` | number | the largest the proportion may be | `4` |

### `decision`

Written at `deployments.<name>.decided.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `how`<br>**required** | one of `pinned`, `derived`, `tuned`, `free` | how the value was chosen — `pinned` by something outside, `derived` from other values, `tuned` while serving, or `free` within a margin of the best plan. `source:` is needed when this is `pinned`. `law:` is needed when this is `tuned` or `derived`. `inputs:` is needed when this is `derived`. `within:` is needed when this is `free`. `for:` is needed when this is `free`. | `tuned` |
| `source` | text | what fixed the value — a sweep, a default, a contract — for a pinned one |  |
| `law` | one of `at-least-quantile`, `target-track`, `step-bounded`, `follow-ratio` | the rule that computes or steers the value | `follow-ratio` |
| `inputs` | list of text | the values a derived one is computed from, by where they are written | `[expects.turns.gap]` |
| `by` | text | the change that sets a tuned value, by what it `does` |  |
| `within` | list of number | the bounds a tuned value stays inside, or the margin a free one may be from the best | `[1, 8]` |
| `for` | text | the promise a free value is chosen for |  |
| `steered-by` | list of text | the signals a tuned value follows | `[queue-wait]` |
| `quantile` | one of `p50`, `p95`, `p99` | which quantile a derived value is computed at | `p95` |
| `because` | text | why it was chosen this way | `a cached conversation must outlive the gap between its turns` |
| `bound-at` | one of `start`, `live`, `request`, `step` | the latest the value may change — at `start` only, while serving, per request, or per step. It may only be narrower than the engine allows. |  |
| `instead-of` | list of [alternative](#alternative) | the other values that were weighed and not chosen, each with why it lost |  |

### `arrivals`

Written at `deployments.<name>.expects.arrivals`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `per-second` | number | how many requests arrive each second | `5` |
| `per-minute` | number | how many requests arrive each minute | `20` |
| `at-once` | integer, at least 1 | how many requests are in flight at once, for a load that waits for each answer | `40` |
| `pattern` | one of `poisson`, `gamma`, `bursty`, `constant`, `diurnal`, `weibull` | how arrivals are spread in time | `poisson` |

### `request-shape`

Written at `deployments.<name>.expects.requests[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `share` | number | what share of requests have this shape, as a fraction | `1` |
| `in` | [quantities](#quantities) | how much each request carries in | `{text-tokens: {typical: 600, at-most: 4000}}` |
| `out` | [quantities](#quantities) | how much each answer carries out | `{text-tokens: {typical: 200, at-most: 1000}}` |
| `reuse` | [reuse](#reuse) | how much of each request repeats the start of the one before it |  |

### `turns`

Written at `deployments.<name>.expects.turns`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `per-session` | text | how many requests one session makes — a number, or a spread | `5` |
| `gap` | duration | the time between one request of a session and the next, as the p95 — ninety-five gaps in a hundred are no longer than this | `41s` |

### `stream-rate`

Written at `deployments.<name>.promises.tokens-per-second-at-least`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `per-stream` | number | how many tokens a second one caller's answer must stream at |  |
| `overall` | number | how many tokens a second the whole deployment must stream, all callers together |  |

### `session-policy`

Written at `deployments.<name>.revision.sessions`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `then` | one of `drain`, `migrate`, `end`, `re-pin-at-turn-boundary` | what is done with a session still pinned to the previous revision — wait for it, move it, end it, or re-pin it between two turns. Leave it out for `drain`. |  |
| `up-to` | duration | the longest a pinned session is waited for |  |

### `traffic-split`

Written at `deployments.<name>.revision.splits-traffic`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `by` | one of `share`, `tenant`, `workspace` | what traffic is split by — a share of requests, or whole tenants or workspaces kept on one revision. Leave it out for `share`. |  |
| `shares` | map of number | the share each revision, tenant or workspace is given |  |

### `caller-class`

Written at `deployments.<name>.callers.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `rate` | [caller-rate](#caller-rate) | how fast callers of this class may call |  |
| `retries` | [caller-retries](#caller-retries) | how a failed call is tried again |  |
| `falls-back-to` | list of text, naming an entry of `models` | the models a call goes to, in order, when this deployment cannot answer it |  |
| `falls-back-when` | [hold-condition](#hold-condition) | the condition that sends calls to the fallbacks |  |
| `breaks-after` | integer, at least 1 | how many failures in a row stop calls being sent here for a while |  |
| `screened-by` | text | what screens a call before it is let in, by the name its record gives it |  |
| `served-first` | yes-no | `yes` for a class whose calls go ahead of the others when calls wait |  |
| `shares-fairly-by` | one of `tenant`, `project`, `caller` | what the class's share of the deployment is divided fairly between |  |
| `mirrors-to` | [mirror](#mirror) | a deployment that is also sent a share of this class's calls, whose answers are read and never returned — kept apart and kept in the same places as this one |  |

### `quantities`

Written at `deployments.<name>.expects.requests[].in`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `text-tokens` | [distribution](#distribution) | how many tokens of text, as a spread — `{typical: 600, at-most: 4000}` | `{typical: 600, at-most: 4000}` |
| `cached-text-tokens` | [distribution](#distribution) | how many tokens of text the engine already holds from an earlier request |  |
| `images` | [distribution](#distribution) | how many pictures | `{typical: 1, at-most: 1}` |
| `image-size` | [distribution](#distribution) | how big each picture is, as width and height in pixels — `{typical: 1024x1024}` | `{typical: 1024x1024}` |
| `steps` | [distribution](#distribution) | how many refining steps each picture takes | `{typical: 4, at-most: 8}` |
| `guidance` | [distribution](#distribution) | the guidance scale each picture is made at |  |
| `audio-seconds` | [distribution](#distribution) | how many seconds of sound | `{typical: 30, at-most: 120}` |
| `video-seconds` | [distribution](#distribution) | how many seconds of video |  |
| `characters` | [distribution](#distribution) | how many characters of text, for work counted in characters | `{typical: 200, at-most: 2000}` |
| `items` | [distribution](#distribution) | how many separate items one call carries, such as passages to put in order | `{typical: 8, at-most: 64}` |
| `item-tokens` | [distribution](#distribution) | how many tokens each item holds | `{typical: 200, at-most: 512}` |
| `questions` | [distribution](#distribution) | how many questions one call asks | `{typical: 16, at-most: 200}` |
| `choices` | [distribution](#distribution) | how many labels one call chooses between |  |
| `state-tokens` | [distribution](#distribution) | how many tokens of state a session keeps between its turns | `{typical: 1024}` |
| `sessions` | [distribution](#distribution) | how many sessions are open at once |  |
| `session-seconds` | [distribution](#distribution) | how long a session stays open, in seconds | `{typical: 40, p95: 60}` |

### `pool-updates`

Written at `deployments.<name>.pools.<name>.updates`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `extra-at-most`<br>**required** | integer, at least 0 | how many members may be started above the pool's count, each needing devices of its own — `1`, or `0` where none are free |  |
| `missing-at-most`<br>**required** | integer, at least 0 | how many members may be away at once — `0` to keep the whole count serving. One of the two is above `0`, or no member could be replaced. |  |

### `machine-share`

Written at `deployments.<name>.pools.<name>.takes`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `cores` | number, at least 0 | how many processor cores — `8` |  |
| `memory` | text | how much of the machine's memory, as an amount — `64 GiB` |  |
| `shared-memory` | text | how much memory its processes may share with each other, as an amount — `16 GiB` |  |
| `cores-at-most` | number, at least 0 | the most processor cores it may use — `cores:` or more. Leave it out for no limit but the machine's. |  |
| `memory-at-most` | text | the most of the machine's memory it may use, as an amount — `memory:` or more. A process that passes it is stopped, the memory its processes share counted in. Leave it out for no limit but the machine's. |  |

### `adapters`

Written at `deployments.<name>.pools.<name>.adapters`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `applied` | one of `on-the-fly`, `merged` | `on-the-fly` to apply each adapter to the calls that name it, or `merged` to fold it into the weights when the member starts |  |
| `loaded` | map of [adapter-load](#adapter-load) | the adapters loaded, one entry per adapter, named as callers name it |  |

### `restart-budget`

Written at `deployments.<name>.pools.<name>.restarts`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `at-most`<br>**required** | integer, at least 0 | how many restarts in place are allowed |  |
| `within`<br>**required** | duration | the length of time they are counted over — `10m` |  |

### `unit`

Written at `deployments.<name>.pools.<name>.unit`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `pods` | integer, at least 1 | how many machines one member spans. Leave it out for one. | `2` |
| `devices-per-pod` | integer, at least 1 | how many devices one member uses on each machine | `1` |
| `parallel` | map of integer, at least 1 | how the work is split across the unit's devices, one line per way of splitting it, named as the engine names it — `tp: 2`. Left out, it means: none. | `{tp: 1}` |
| `in-step` | one of `none`, `request`, `stage`, `step`, `layer`, `sublayer`, `async`, `static` | how often the unit's devices wait for each other | `step` |
| `fails-as` | one of `rank`, `pod`, `unit` | what goes down together when one device fails — one device, one machine, or the whole unit | `unit` |
| `nesting` | list of text | the ways of splitting, outermost first, where the engine needs the order said | `[pp, tp]` |
| `modes` | map of [unit-mode](#unit-mode) | other ways the same unit may be split, one entry per mode, named as you like |  |
| `members` | map of [unit-member](#unit-member) | the members of one unit, where its devices do different work, one entry per kind of member named as the engine lists it under `unit-members:`. Leave it out for one member running all the pool's work. | `{attend: {runs: [generating]}, ffn: {runs: [generating]}}` |

### `placement`

Written at `deployments.<name>.pools.<name>.runs-on`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `devices` | list of [device-request](#device-request) | the devices each member may run on, in order of preference; the first that fits is used | `[{class: gpu-80g}]` |
| `sharing` | one of `exclusive`, `fraction`, `time-slice`, `device-partition` | how a device is shared with other pools — `exclusive` for not at all, `fraction` for a share of its memory. The cluster has to allow it. | `fraction` |
| `keep-together` | [keep-together](#keep-together) | which level of the cluster a member's machines must share, and how tightly | `{level: rack, mode: pack}` |
| `shares-devices-with` | list of text, naming an entry of `pools` | the other pools of this deployment whose members may sit on the same devices |  |
| `spread-over` | text | the level of the cluster that members are spread across, so one failure takes few of them |  |
| `alternatives` | one of `first-that-fits`, `mix` | what happens when more than one kind of device is listed — `first-that-fits`, or `mix` to run members on several kinds at once |  |

### `pool-precision`

Written at `deployments.<name>.pools.<name>.precision`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `weights` | text | the number format the weights are held in, as the engine lists it under `precisions:` — `fp8`. Fewer bits than the model's `checkpoint-precision` makes every work the pool runs `approximate`. | `q8_0` |
| `kv` | text | the number format kept attention state is held in, as the engine lists it. Fewer bits than the checkpoint makes the pool's work `approximate`. |  |
| `activations` | text | the number format the work computes in, as the engine lists it. Fewer bits than the checkpoint makes the pool's work `approximate`. |  |
| `parts` | map of text | the number format each of the model's `parts:` is run in, by part. Fewer bits than that part's checkpoint makes the work it does `approximate`. |  |

### `pool-memory`

Written at `deployments.<name>.pools.<name>.memory`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `device-fraction` | number | the share of each device's memory the pool may fill, as a fraction — `0.9`. Leave it out for all of it. | `0.9` |

### `speaks`

Written at `deployments.<name>.pools.<name>.speaks`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `tool-calls` | text | which of the engine's tool-call readers the pool uses, by the name the engine lists | `json-calls` |
| `reasoning` | text | which of the engine's reasoning readers the pool uses | `think-tags` |
| `template` | text | which chat template the pool uses |  |

### `cache-skip`

Written at `deployments.<name>.keeps.<name>.skips-when`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `temperature-above` | number | a request sampled above this temperature is never answered from the cache |  |
| `tools` | yes-no | `yes` to skip every request that offers tools |  |

### `forgetting`

Written at `deployments.<name>.keeps.<name>.forgets`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `by` | one of `lru`, `lfu`, `ttl`, `lease`, `refcount`, `value` | which entries go first when room is needed, or when an entry ends | `lease` |
| `after` | duration | how long an entry lasts — `60s` | `60s` |

### `fork`

Written at `deployments.<name>.route.then[].together`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `shares` | one of `prefix`, `nothing` | whether the requests started together share the start of their input | `prefix` |
| `width` | text | how many requests are started at once — a number, or a setting that holds one |  |
| `warmup` | text | how many of the requests started together finish before the names under `let:` are asked for — a number, or a setting that holds one |  |
| `let` | map of text, naming an entry of `work` | names for answers the route uses later, each the work whose answer it holds — `{s: threshold}`. Elsewhere in the route a value `let:<name>` is that answer, passed on as it is. | `{s: threshold}` |

### `join`

Written at `deployments.<name>.route.then[].waits-for`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `until` | one of `all`, `any`, `all-or-decided` | how many of the requests started together it waits for — `all`, the first one, or all unless one decides early | `all` |

### `replica-bounds`

Written at `deployments.<name>.replicas.pools.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `at-least` | integer, at least 0 | the fewest members that run | `1` |
| `at-most` | integer, at least 1 | the most members that may run | `4` |
| `follows` | text | the signal that moves the count, by a name the engine lists under `metrics:` | `queue-depth` |
| `kept-warm` | [kept-warm](#kept-warm) | how many members are kept started beyond what the load needs, and whether running or asleep |  |
| `yields-first` | yes-no | `yes` for a pool whose members are given back first when devices are short. Leave it out for no. |  |
| `settles-for` | [settle](#settle) | how long the count waits after one change before it moves again, up and down |  |
| `grows-by-at-most` | [step-limit](#step-limit) | the most the count may grow in one length of time |  |
| `shrinks-by-at-most` | [step-limit](#step-limit) | the most the count may shrink in one length of time |  |
| `sleeps-after` | duration | how long a member with nothing to do waits before it is put to sleep |  |
| `wakes-with` | integer, at least 1 | how many members are woken at once when a request arrives for a pool that sleeps |  |
| `spends-at-most` | text | the most this pool's members may cost in one period — `400 USD`. Needs `resets-every` beside it. |  |
| `resets-every` | duration | the period a spending ceiling is counted over — `1d`. Needs `spends-at-most` beside it. |  |
| `when-it-runs-out` | one of `hold-at-floor`, `shrink-to-floor` | what happens when the spending ceiling is reached — the count is held where it is, never below its floor, or shrunk to its floor. Leave it out for `hold-at-floor`. |  |
| `on-signal-loss` | one of `hold`, `floor` | what the count does when the signal it follows stops arriving — `hold` where it is, or go to its `floor`. Leave it out for `hold`. |  |
| `follows-at` | number | the value of the signal it `follows` that the count is moved to hold, for each member — `8` requests waiting. Leave it out for a signal a promise already gives a line. Needs `follows` beside it. |  |

### `alternative`

Written at `deployments.<name>.decided.<name>.instead-of[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `value`<br>**required** | text | the value that was weighed |  |
| `because`<br>**required** | text | why it was not chosen |  |

### `reuse`

Written at `deployments.<name>.expects.requests[].reuse`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `shared-prefix-tokens` | [distribution](#distribution) | how many tokens at the start of a request repeat the one before it, as a spread |  |

### `hold-condition`

Written at `deployments.<name>.revision.holds-if.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `over` | duration | the length of time the value is read over — `5m` |  |
| `statistic`<br>**required** | one of `share`, `mean`, `percentile`, `rate`, `count` | how the value is summed up — a share, a mean, a percentile, a rate or a count. Exactly one of `less-than`, `more-than`, `kept` is written. |  |
| `at` | one of `p50`, `p95`, `p99` | which percentile, for a percentile — `p95` |  |
| `less-than` | text | the value must stay below this |  |
| `more-than` | text | the value must stay above this |  |
| `kept` | yes-no | `yes` for a promise of the deployment's that must stay kept |  |

### `prediction`

Written at `deployments.<name>.revision.predicted.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `low`<br>**required** | text | the lowest it is expected to be |  |
| `high`<br>**required** | text | the highest it is expected to be |  |
| `by`<br>**required** | text | how it was worked out — the model or the measurement it came from |  |
| `grounded` | yes-no | `yes` when it was worked out from measurements of this deployment |  |

### `mirror`

Written at `deployments.<name>.callers.<name>.mirrors-to`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `deployment`<br>**required** | text | the deployment the copies are sent to |  |
| `share`<br>**required** | number | the share of the class's calls copied, above `0` and at most `1` — `0.1` |  |

### `caller-rate`

Written at `deployments.<name>.callers.<name>.rate`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `per-second` | number | how many calls a second |  |
| `per-minute` | number | how many calls a minute |  |
| `per-hour` | number | how many calls an hour |  |
| `burst` | integer, at least 1 | how many calls may arrive at once above the rate |  |
| `at-once-at-most` | integer, at least 1 | how many calls may be in flight at once |  |
| `counted-by` | one of `token-bucket`, `fixed-window`, `sliding-window` | how calls are counted against the rate |  |
| `counted-per` | one of `tenant`, `project`, `caller` | whose calls are counted together |  |

### `caller-retries`

Written at `deployments.<name>.callers.<name>.retries`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `at-most` | integer, at least 0 | how many times a failed call is tried again |  |
| `waits-at-most` | duration | the longest a retry waits before it is sent |  |
| `after-first-word` | yes-no | `yes` to try a call again even after its answer has started to stream. Leave it out for no: a caller would be told the start twice. |  |

### `distribution`

Written at `deployments.<name>.expects.requests[].in.text-tokens`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `typical` | text | the usual value — `600`, or `1024x1024` for a picture size | `600` |
| `p95` | text | the value ninety-five in a hundred stay under | `60` |
| `at-least` | text | the smallest value there is |  |
| `at-most` | text | the largest value there is | `4000` |
| `spread` | one of `lognormal`, `exponential`, `normal`, `fixed` | the shape the values fall in. `fixed` means every value is `typical:`. |  |

### `device-request`

Written at `deployments.<name>.pools.<name>.runs-on.devices[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `class` | text | which device class of the cluster, by name | `gpu-80g` |
| `needs` | map of text | what the device must have, when any class that has it will do — `memory: ">= 80 GB"` | `{memory: >= 24 GB}` |
| `count` | integer, at least 1 | how many such devices |  |
| `share` | number | what share of one device each member takes, as a fraction — `0.5` | `0.25` |
| `quota` | one of `on-demand`, `spot`, `reserved` | which kind of capacity the devices come from |  |

### `keep-together`

Written at `deployments.<name>.pools.<name>.runs-on.keep-together`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `level`<br>**required** | text | the level of the cluster a member's machines share, by the name the cluster gives it | `rack` |
| `mode` | one of `pack`, `spread`, `exclusive` | `pack` to fill one instance of the level first, `spread` to use as many as possible, `exclusive` to share it with nothing else | `pack` |

### `tier`

Written at `deployments.<name>.keeps.<name>.tiers.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `medium` | one of `device`, `host`, `cxl`, `nvme`, `object`, `remote-pool` | what it is kept on — the device's own memory, the machine's, a disk, or another pool | `device` |
| `scope` | text | who can read this tier — `unit`, `node`, `cluster` | `unit` |
| `holds` | text | how much this tier holds, as an amount of memory — `512 GiB` | `256 GiB` |
| `store` | text | the shared store this tier lives in, by its name under `records/stores/` | `cluster-kv` |
| `reads-at` | text | how fast an entry is read back from this tier, as a rate of bytes — `25 GB/s` |  |
| `writes-at` | text | how fast an entry is written to this tier, as a rate of bytes — `12 GB/s` |  |

### `kept-warm`

Written at `deployments.<name>.replicas.pools.<name>.kept-warm`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `count`<br>**required** | integer, at least 0 | how many members beyond the load's need |  |
| `as` | one of `running`, `asleep` | whether they are kept running or asleep. Leave it out for `running`. |  |

### `settle`

Written at `deployments.<name>.replicas.pools.<name>.settles-for`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `up` | duration | how long after the count grows before it may move again |  |
| `down` | duration | how long after the count shrinks before it may move again |  |

### `step-limit`

Written at `deployments.<name>.replicas.pools.<name>.grows-by-at-most`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `count` | integer, at least 1 | the most members, as a whole number |  |
| `share` | number | the most members, as a share of the count now — `0.5` |  |
| `every`<br>**required** | duration | the length of time the limit is counted over. Exactly one of `count`, `share` is written. |  |

### `adapter-load`

Written at `deployments.<name>.pools.<name>.adapters.loaded.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `model`<br>**required** | text, naming an entry of `models` | the catalogue's row for the adapter, which says the model it adapts |  |

### `unit-member`

Written at `deployments.<name>.pools.<name>.unit.members.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `runs` | list of text, naming an entry of `work` | the work this member does, out of what its pool runs | `[generating]` |
| `pods` | integer, at least 1 | how many machines this member spans. Leave it out for one. |  |
| `devices-per-pod` | integer, at least 1 | how many devices this member uses on each machine | `2` |
| `parallel` | map of integer, at least 1 | how this member's work is split across its devices, one line per way of splitting it |  |

### `unit-mode`

Written at `deployments.<name>.pools.<name>.unit.modes.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `parallel` | map of integer, at least 1 | how the work is split in this mode, one line per way of splitting it |  |

## `engines/<name>.yaml`

### `engine`

Written in `engines/<name>.yaml`: what one engine can do, and how it is launched.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required** | text | which engine this is, as built and run at this site, in one line |  |
| `kind` | one of `released`, `service`, `research` | `released` for a build anyone can run, `service` for one run for you behind an address, `research` for one that exists only in a paper. A deployment on a `research` engine is checked and never bound. | `released` |
| `build`<br>**required** | [build](#build) | which build of the engine this record describes | `{version: 0.9}` |
| `record-basis` | one of `exact`, `inherited`, `baseline` | how far this record is known to be true of the build — `exact`, `inherited` from a build next to it, or a `baseline` nobody has checked, which decides nothing | `exact` |
| `platforms` | list of [version-range](#version-range) | the platforms and versions this build runs on | `[{platform: device-runtime, range: >=12.0}]` |
| `work-kinds` | map of [work-kind-token](#work-kind-token) | the kinds of work it can do, each with where that is documented |  |
| `parallel-axes` | map of [axis-token](#axis-token) | the ways it can split work across devices, each with how it uses them |  |
| `payloads` | map of [payload-token](#payload-token) | what it can hand on to another engine or take from one |  |
| `transports` | map of [token](#token) | how it can move what it hands on — `rdma`, `tcp` |  |
| `keeps` | map of [keep-token](#keep-token) | the state it can keep between requests |  |
| `precisions` | map of [precision-token](#precision-token) | the number formats it can run in, each with how many bits it holds |  |
| `settings` | map of [setting-token](#setting-token) | the neutral setting names it understands, each with when it may change |  |
| `verbs` | map of [verb-token](#verb-token) | the changes it can make while it serves, each with the call that makes it, what must hold first, and whether it can be undone |  |
| `boot-failures` | map of [boot-failure](#boot-failure) | the ways a member is known to fail at start, each with the line in its output that shows it and what it means |  |
| `hand-off-protocol` | map of [protocol-entry](#protocol-entry) | how it hands each payload over each connector, keyed by both — `kv/connector-a` |  |
| `stage-contract` | [token](#token) | that it takes and passes on the one neutral hand-off between stages, with where that is documented |  |
| `parsers` | [parsers](#parsers) | the readers it has for tool calls and reasoning in what the model writes |  |
| `metrics` | map of text | the signals it reports, from a neutral name to its own name for it — `queue-depth: num_requests_waiting` | `{queue-depth: calls_waiting}` |
| `memory` | [engine-memory](#engine-memory) | what a unit running it holds in memory, term by term |  |
| `cannot-combine` | list of text | capabilities of its own that may not be used together, each entry two or more `<section>.<name>` joined by `+` — `parallel-axes.pp + keeps.kv`. A setting may say the one value that clashes — `settings.<name>=<value>`. |  |
| `image` | [engine-image](#engine-image) | the packaged build every member starts from, by reference and digest |  |
| `ports` | map of [engine-port](#engine-port) | the ports a member listens on, one entry per port, named as you like |  |
| `launch` | [engine-launch](#engine-launch) | how a member is started on each of its machines, as arguments that are plain text or references — `var:rank`, `model.name`, `port:api` |  |
| `env` | map of text | the variables every process of a member is started with, each plain text or a reference — `var:leader-address` | `{ENGINE_METRICS_PORT: port:metrics}` |
| `probes` | [engine-probes](#engine-probes) | how to ask a member whether it is ready to serve, and whether it is still alive |  |
| `before-stop` | list of text | the command run inside a member before it is stopped, for a pool that says `stops-within:`. It returns once the member holds no calls, or when the time is up. Each argument is plain text or a reference — `port:metrics`, `stop.seconds` for how long it may wait. | `[wait-until-idle, --at, port:api, --for, stop.seconds]` |
| `unit-members` | map of [member-token](#member-token) | the kinds of member one unit may be built from, where its devices do different work, each with how often they pass work between them |  |

### `engine-image`

Written at `engines.<name>.image`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `ref`<br>**required** | text | where the packaged build is fetched from, as the site names it — `registry.example/engine:2.1` | `registry.example/decision-engine:0.9` |
| `digest` | text | `sha256:` and the digest that names exactly this packaged build |  |
| `command` | list of text | the program the packaged build starts, which the launch's arguments are given to — `[token-engine]`. Written for a target that layers its own program under the engine's unless one is named. | `[/usr/bin/decision-engine]` |
| `fetches-at-start` | one of `True`, `False`, `unknown` | whether the build fetches anything over the network when it starts — `no` for one that runs from what it was given |  |

### `engine-launch`

Written at `engines.<name>.launch`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `leader` | list of text | the arguments the first machine of a member is started with, each plain text or a reference. On a member of one machine, the only ones. |  |
| `workers` | list of text | the arguments every other machine of a member is started with. Leave it out for the leader's. |  |
| `start-order` | one of `leader-first`, `workers-first`, `together` | which machines of a member start first. Leave it out for `together`. | `together` |
| `serves-from` | one of `leader`, `every-rank` | whether calls reach only the first machine of a member, or every one of its processes | `leader` |
| `runs-only` | map of list of text | for each kind of work the engine lists, the arguments added to every machine's that make a member run works of that kind and no other — `<kind>: [--role, <kind>]`. Each is plain text or a reference. A pool that runs one kind of work, on an engine that lists more than one, is started with these; without them it is not. | `{embed: [--task, embed], rerank: [--task, rerank]}` |
| `needs-shell` | yes-no | `yes` when the arguments must be read by a shell before the process starts. Leave it out for no. |  |
| `loads-adapter` | list of text | the arguments that load one adapter as a member starts, written once for each — `[--adapter, adapter.name, adapter.model]`. Leave it out for an engine that loads adapters only while it runs. | `[--adapter, adapter.name, adapter.model]` |

### `engine-probes`

Written at `engines.<name>.probes`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `ready` | [probe](#probe) | the question that says a member may be sent calls | `{path: /ready, port: api}` |
| `alive` | [probe](#probe) | the question that says a member is still running and should not be restarted | `{path: /alive, port: api}` |
| `started` | [probe](#probe) | the question that says a member has finished starting. Until it answers, neither of the others is asked, so a model that takes minutes to load is not restarted while it loads. |  |

### `build`

Written at `engines.<name>.build`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `version`<br>**required** | text | the version of the build — `0.21.1` | `0.9` |
| `digest` | text | the digest that names exactly this build |  |

### `parsers`

Written at `engines.<name>.parsers`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `tool-calls` | map of [parser-token](#parser-token) | the readers it has for tool calls, by the names it gives them |  |
| `reasoning` | map of [parser-token](#parser-token) | the readers it has for reasoning |  |
| `template` | list of text | the arguments that give a member its chat template, each plain text or a reference — `[--chat-template, speaks.template]` | `[--chat-template, speaks.template]` |

### `engine-memory`

Written at `engines.<name>.memory`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `terms` | map of [memory-term](#memory-term) | what a unit holds, one entry per term — the weights, kept state, working space |  |

### `version-range`

Written at `engines.<name>.platforms[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `engine` | text | the engine the range is of |  |
| `platform` | text | the platform the range is of | `device-runtime` |
| `plugin` | text | the plugin the range is of |  |
| `range`<br>**required** | text | the versions, as `>=0.21`, `>=0.21,<0.23` or `==0.21.1` — each part one of `>=`, `<=`, `>`, `<`, `==` and a version of whole numbers joined by dots, the parts joined by commas. Exactly one of `engine`, `platform`, `plugin` is written. | `>=12.0` |

### `engine-port`

Written at `engines.<name>.ports.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `number`<br>**required** | integer, at least 1 | the number it listens on — `8000` | `8000` |
| `protocol` | one of `http`, `grpc`, `tcp` | what it speaks. Leave it out for `http`. |  |
| `serves` | list of one of `api`, `metrics`, `health`, `hand-off`, `control` | what it is for — the calls callers make, the signals it reports, its health, what it hands on to another member, or its own control | `[api, health]` |

### `probe`

Written at `engines.<name>.probes.ready`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `path` | text | the address asked, on the member — `/health`. Leave it out for a port that speaks `grpc`, asked by gRPC's own health call, or `tcp`, asked only whether it is open. |  |
| `port`<br>**required** | text | which of the engine's `ports:` it is asked on, by name | `api` |
| `every` | duration | how long between one asking and the next — `10s`. Leave it out for what the target does. |  |
| `times-out-after` | duration | how long an answer may take before it counts as none — `5s` |  |
| `fails-after` | integer, at least 1 | how many askings in a row go unanswered before the member has failed the question |  |
| `waits-first` | duration | how long after the process starts before the first asking — `30s` |  |

### `token`

Written at `engines.<name>.transports.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `source`<br>**required** | text | where the capability is documented, one sentence somebody else could follow — or `unknown`, which is reported and never relied on | `the engine's manual, how it is called (illustrative)` |
| `versions` | list of [version-range](#version-range) | the versions it holds for; outside them it is not there |  |
| `exposure` | one of `stable`, `dev-flag`, `plugin`, `internal-hook`, `deprecated` | how far it is from a stable release. A site may refuse anything below `stable`. Leave it out for `stable`. |  |
| `requires` | list of [token-need](#token-need) | the other capabilities it needs, each perhaps only under one condition |  |
| `cannot-combine` | list of text | the capabilities it may not be used with, as `<section>.<name>`, or `settings.<name>=<value>` for one value of a setting |  |
| `costs` | map of [figure](fields.md#figure) | what using it costs, each figure with where it came from |  |
| `lossy` | yes-no | `yes` when using it may change an answer, which makes every answer through it approximate. Leave it out for no. |  |

### `work-kind-token`

Written at `engines.<name>.work-kinds.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `source`<br>**required** | text | where the capability is documented, one sentence somebody else could follow — or `unknown`, which is reported and never relied on | `the engine's manual, one call of questions (illustrative)` |
| `versions` | list of [version-range](#version-range) | the versions it holds for; outside them it is not there |  |
| `exposure` | one of `stable`, `dev-flag`, `plugin`, `internal-hook`, `deprecated` | how far it is from a stable release. A site may refuse anything below `stable`. Leave it out for `stable`. |  |
| `requires` | list of [token-need](#token-need) | the other capabilities it needs, each perhaps only under one condition |  |
| `cannot-combine` | list of text | the capabilities it may not be used with, as `<section>.<name>`, or `settings.<name>=<value>` for one value of a setting |  |
| `costs` | map of [figure](fields.md#figure) | what using it costs, each figure with where it came from |  |
| `lossy` | yes-no | `yes` when using it may change an answer, which makes every answer through it approximate. Leave it out for no. |  |
| `counted-in` | one of `tokens`, `items`, `steps`, `seconds`, `characters` | the unit the engine counts this work in | `items` |
| `sized-by` | list of one of `text-tokens`, `cached-text-tokens`, `images`, `image-size`, `steps`, `guidance`, `audio-seconds`, `video-seconds`, `characters`, `items`, `item-tokens`, `questions`, `choices`, `state-tokens`, `sessions`, `session-seconds` | the quantities how long this work takes depends on — `[images, image-size, steps]` | `[state-tokens, questions, text-tokens]` |
| `streams` | one of `nothing`, `tokens`, `audio`, `partial-images` | what it sends back while it works, before it is finished | `nothing` |
| `per-call-at-most` | [quantity-counts](#quantity-counts) | the most of each quantity one call may carry | `{questions: 64, choices: 26}` |
| `at-once-per-process` | integer, at least 1 | how many requests one process does this work for at once | `1` |
| `exact-by` | one of `batch-invariant`, `bitwise-verified` | the evidence that the answer does not depend on what else is running beside it |  |
| `at-best` | one of `exact`, `exact-up-to-numerics`, `verified`, `approximate`, `unverified`, `unpinned` | the best answer class this work can give — `verified` for a draft that is checked | `verified` |

### `axis-token`

Written at `engines.<name>.parallel-axes.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `source`<br>**required** | text | where the capability is documented, one sentence somebody else could follow — or `unknown`, which is reported and never relied on | `the engine's manual, one device per process (illustrative)` |
| `versions` | list of [version-range](#version-range) | the versions it holds for; outside them it is not there |  |
| `exposure` | one of `stable`, `dev-flag`, `plugin`, `internal-hook`, `deprecated` | how far it is from a stable release. A site may refuse anything below `stable`. Leave it out for `stable`. |  |
| `requires` | list of [token-need](#token-need) | the other capabilities it needs, each perhaps only under one condition |  |
| `cannot-combine` | list of text | the capabilities it may not be used with, as `<section>.<name>`, or `settings.<name>=<value>` for one value of a setting |  |
| `costs` | map of [figure](fields.md#figure) | what using it costs, each figure with where it came from |  |
| `lossy` | yes-no | `yes` when using it may change an answer, which makes every answer through it approximate. Leave it out for no. |  |
| `occupies` | one of `multiplies`, `within`, `same-ranks-as` | how it uses devices against the other ways of splitting — it `multiplies` them, sits `within` another, or uses the `same-ranks-as` another | `multiplies` |
| `of` | text | the other way of splitting that `within` or `same-ranks-as` refers to | `dp` |
| `divides` | list of text | the facts of the model its size has to divide — `model.heads` | `[model.routed-experts]` |
| `collective` | text | the exchange between devices it needs, as the engine names it — `all-reduce` | `all-reduce` |

### `payload-token`

Written at `engines.<name>.payloads.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `source`<br>**required** | text | where the capability is documented, one sentence somebody else could follow — or `unknown`, which is reported and never relied on |  |
| `versions` | list of [version-range](#version-range) | the versions it holds for; outside them it is not there |  |
| `exposure` | one of `stable`, `dev-flag`, `plugin`, `internal-hook`, `deprecated` | how far it is from a stable release. A site may refuse anything below `stable`. Leave it out for `stable`. |  |
| `requires` | list of [token-need](#token-need) | the other capabilities it needs, each perhaps only under one condition |  |
| `cannot-combine` | list of text | the capabilities it may not be used with, as `<section>.<name>`, or `settings.<name>=<value>` for one value of a setting |  |
| `costs` | map of [figure](fields.md#figure) | what using it costs, each figure with where it came from |  |
| `lossy` | yes-no | `yes` when using it may change an answer, which makes every answer through it approximate. Leave it out for no. |  |
| `attributes` | list of text | what two ends must agree on to pass it — `[dtype, block-size]` | `[layout, number-format, block-size]` |
| `engine-state` | yes-no | `yes` when it is the engine's own working state, which needs a named connector to move. Leave it out for no. | `yes` |

### `keep-token`

Written at `engines.<name>.keeps.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `source`<br>**required** | text | where the capability is documented, one sentence somebody else could follow — or `unknown`, which is reported and never relied on |  |
| `versions` | list of [version-range](#version-range) | the versions it holds for; outside them it is not there |  |
| `exposure` | one of `stable`, `dev-flag`, `plugin`, `internal-hook`, `deprecated` | how far it is from a stable release. A site may refuse anything below `stable`. Leave it out for `stable`. |  |
| `requires` | list of [token-need](#token-need) | the other capabilities it needs, each perhaps only under one condition |  |
| `cannot-combine` | list of text | the capabilities it may not be used with, as `<section>.<name>`, or `settings.<name>=<value>` for one value of a setting |  |
| `costs` | map of [figure](fields.md#figure) | what using it costs, each figure with where it came from |  |
| `lossy` | yes-no | `yes` when using it may change an answer, which makes every answer through it approximate. Leave it out for no. |  |
| `grows` | yes-no | `yes` when it grows with the requests in flight, so admission needs a memory line. Leave it out for no. | `no` |
| `in-place` | yes-no | `yes` when devices of one unit read it where it lies, with nothing handed on. Leave it out for no. | `yes` |
| `per-token` | text | how much memory one token of this state takes, as an amount — `160 KiB` |  |
| `tiers` | map of [tier-token](#tier-token) | the places beyond the device it can keep this state, by the medium a deployment writes — `host`, `nvme` — each with the arguments that turn it on |  |

### `precision-token`

Written at `engines.<name>.precisions.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `source`<br>**required** | text | where the capability is documented, one sentence somebody else could follow — or `unknown`, which is reported and never relied on | `the engine's manual, number formats (illustrative)` |
| `versions` | list of [version-range](#version-range) | the versions it holds for; outside them it is not there |  |
| `exposure` | one of `stable`, `dev-flag`, `plugin`, `internal-hook`, `deprecated` | how far it is from a stable release. A site may refuse anything below `stable`. Leave it out for `stable`. |  |
| `requires` | list of [token-need](#token-need) | the other capabilities it needs, each perhaps only under one condition |  |
| `cannot-combine` | list of text | the capabilities it may not be used with, as `<section>.<name>`, or `settings.<name>=<value>` for one value of a setting |  |
| `costs` | map of [figure](fields.md#figure) | what using it costs, each figure with where it came from |  |
| `lossy` | yes-no | `yes` when using it may change an answer, which makes every answer through it approximate. Leave it out for no. | `yes` |
| `bits` | integer, at least 1 | how many bits one number takes | `16` |
| `arguments` | list of text | for a format the engine makes of the weights as it loads them, the arguments that ask for it — `[--quantization, fp8]`. Leave it out for a format the engine only reads from a checkpoint already held in it. | `[--type, q8_0]` |

### `setting-token`

Written at `engines.<name>.settings.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `source`<br>**required** | text | where the capability is documented, one sentence somebody else could follow — or `unknown`, which is reported and never relied on | `the engine's manual, batching (illustrative)` |
| `versions` | list of [version-range](#version-range) | the versions it holds for; outside them it is not there |  |
| `exposure` | one of `stable`, `dev-flag`, `plugin`, `internal-hook`, `deprecated` | how far it is from a stable release. A site may refuse anything below `stable`. Leave it out for `stable`. |  |
| `requires` | list of [token-need](#token-need) | the other capabilities it needs, each perhaps only under one condition |  |
| `cannot-combine` | list of text | the capabilities it may not be used with, as `<section>.<name>`, or `settings.<name>=<value>` for one value of a setting |  |
| `costs` | map of [figure](fields.md#figure) | what using it costs, each figure with where it came from |  |
| `lossy` | yes-no | `yes` when using it may change an answer, which makes every answer through it approximate. Leave it out for no. |  |
| `bound-at` | one of `start`, `live`, `request`, `step` | the latest the engine lets this setting change. Leave it out for `start`. | `start` |
| `values` | list of text | the values it takes, where they are a closed list | `[on, off]` |
| `lossy-values` | list of text | the values that may change an answer |  |
| `name` | text | the engine's own name for this setting — its flag, variable or key — `--max-running`. A pool writes the neutral name and never this one. | `--state-cache-mb` |
| `into` | one of `flag`, `env`, `file`, `json-path-in` | how the setting reaches the engine — as a flag, a variable, a line of a file, or a key inside a flag that takes a document. Leave it out for a flag. | `flag` |
| `in` | text | the flag or file it is written inside, for `json-path-in` and `file` |  |
| `path` | text | where inside that flag or file it is written, as dotted keys — `cache.size` |  |
| `unit` | text | the unit the engine reads the value in, where it differs from how it is written — `bytes` |  |
| `written-as` | map of text | the engine's own spelling of each neutral value, where it differs — `static: fixed` | `{on: true, off: false}` |
| `lossy-below` | text | the fact of the model the value may not fall below without changing the answer, as `model.<fact>` — `model.steps` |  |
| `format` | one of `yaml`, `json`, `toml`, `properties` | for `file`, how the file is written. Every setting in one file says the same. Leave it out for `yaml`. |  |
| `writes` | map of list of text | for a setting whose values are not written after its name, the arguments each value is written as — `yes: [--enable-x]` and `no: []` for a switch that is there or not. Written instead of `name`, `into` and `written-as`, with one entry for every value a pool may write. |  |
| `also-writes` | list of text | arguments added beside this one whenever a pool writes it, each plain text or a reference — a switch the engine needs on before it reads the value |  |

### `member-token`

Written at `engines.<name>.unit-members.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `source`<br>**required** | text | where the capability is documented, one sentence somebody else could follow — or `unknown`, which is reported and never relied on |  |
| `versions` | list of [version-range](#version-range) | the versions it holds for; outside them it is not there |  |
| `exposure` | one of `stable`, `dev-flag`, `plugin`, `internal-hook`, `deprecated` | how far it is from a stable release. A site may refuse anything below `stable`. Leave it out for `stable`. |  |
| `requires` | list of [token-need](#token-need) | the other capabilities it needs, each perhaps only under one condition |  |
| `cannot-combine` | list of text | the capabilities it may not be used with, as `<section>.<name>`, or `settings.<name>=<value>` for one value of a setting |  |
| `costs` | map of [figure](fields.md#figure) | what using it costs, each figure with where it came from |  |
| `lossy` | yes-no | `yes` when using it may change an answer, which makes every answer through it approximate. Leave it out for no. |  |
| `cadence` | one of `session`, `turn`, `request`, `phase`, `chunk`, `round`, `step`, `layer` | how often members of this kind pass work to each other, from once a `session` down to every `layer` |  |

### `protocol-entry`

Written at `engines.<name>.hand-off-protocol.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `dispatch`<br>**required** | one of `sequential-forward`, `concurrent-rendezvous`, `consumer-only` | how the two requests are sent — one after the other, both at once and meeting, or to the receiver only | `sequential-forward` |
| `source`<br>**required** | text | where this way of handing over is documented | `the engine's manual, connector A (illustrative)` |
| `versions` | list of [version-range](#version-range) | the versions it holds for; outside them it is not there |  |
| `exposure` | one of `stable`, `dev-flag`, `plugin`, `internal-hook`, `deprecated` | how far it is from a stable release. A site may refuse anything below `stable`. Leave it out for `stable`. |  |
| `requires` | list of [token-need](#token-need) | the other capabilities it needs, each perhaps only under one condition |  |
| `cannot-combine` | list of text | the capabilities it may not be used with, as `<section>.<name>`, or `settings.<name>=<value>` for one value of a setting |  |
| `producer-request` | [request-edit](#request-edit) | what is set in the request to the pool that hands state on, by JSON pointer |  |
| `consumer-request` | [request-edit](#request-edit) | what is set in the request to the pool that takes the state, by JSON pointer |  |
| `both-requests` | [request-edit](#request-edit) | what is set the same in both requests, by JSON pointer |  |
| `copy` | [copy-rule](#copy-rule) | what is copied from the first pool's answer into the second pool's request |  |
| `member-facts` | map of [member-fact](#member-fact) | the facts about each member the requests are filled in from, each with where it is asked for and where in the answer it is |  |
| `on-producer-failure` | [failure-call](#failure-call) | what the walker does with the second request when the first fails. Leave it out for `fail-consumer`. |  |

### `verb-token`

Written at `engines.<name>.verbs.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `source`<br>**required** | text | where the capability is documented, one sentence somebody else could follow — or `unknown`, which is reported and never relied on | `the engine's manual, replacing a process (illustrative)` |
| `versions` | list of [version-range](#version-range) | the versions it holds for; outside them it is not there |  |
| `exposure` | one of `stable`, `dev-flag`, `plugin`, `internal-hook`, `deprecated` | how far it is from a stable release. A site may refuse anything below `stable`. Leave it out for `stable`. |  |
| `requires` | list of [token-need](#token-need) | the other capabilities it needs, each perhaps only under one condition |  |
| `cannot-combine` | list of text | the capabilities it may not be used with, as `<section>.<name>`, or `settings.<name>=<value>` for one value of a setting |  |
| `costs` | map of [figure](fields.md#figure) | what using it costs, each figure with where it came from |  |
| `lossy` | yes-no | `yes` when using it may change an answer, which makes every answer through it approximate. Leave it out for no. |  |
| `call` | [call-shape](#call-shape) | the call that makes the change. Leave it out for a change the engine cannot make while it runs: the unit is replaced instead. | `{shape: restart}` |
| `needs-first` | list of one of `drained`, `idle`, `slots-free`, `equal-fingerprint`, `listed-in-place`, `listed-elastic` | what must hold before the call is made — `[drained]` | `[drained]` |
| `if-pre-empted` | one of `abort-safe`, `completes`, `poison-unit` | what stopping it halfway leaves — nothing changed, a change that finishes anyway, or a unit that must be replaced | `completes` |
| `on-lease-expiry` | one of `resume`, `hold`, `nothing` | what the unit does when the control plane's lease on it runs out | `hold` |
| `reversible` | one of `True`, `False`, `unknown` | whether the change can be undone. `unknown` is read as no. | `yes` |
| `undone-by` | text | the verb that undoes it, by its name under `verbs:` |  |

### `boot-failure`

Written at `engines.<name>.boot-failures.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `pattern`<br>**required** | text | the text in a member's output that shows it |  |
| `means`<br>**required** | text | what it means, in one line |  |
| `source`<br>**required** | text | where this failure is documented, or `unknown` |  |

### `request-edit`

Written at `engines.<name>.hand-off-protocol.<name>.producer-request`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `set`<br>**required** | map of [value-source](#value-source) | each JSON pointer set, with where its value comes from — `/max_tokens: {literal: 1}` |  |

### `copy-rule`

Written at `engines.<name>.hand-off-protocol.<name>.copy`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `from-response`<br>**required** | text | the JSON pointer in the first pool's answer to copy |  |
| `to-request`<br>**required** | text | the JSON pointer in the second pool's request to copy it to |  |

### `failure-call`

Written at `engines.<name>.hand-off-protocol.<name>.on-producer-failure`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `then`<br>**required** | one of `fail-consumer`, `abort-consumer`, `retry`, `recompute` | fail the second request, abort it on its pool, send the pair again, or have the second pool compute what was not handed over |  |
| `call` | [call-shape](#call-shape) | the call that does it, for `abort-consumer` |  |

### `call-shape`

Written at `engines.<name>.verbs.<name>.call`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `shape`<br>**required** | one of `http`, `http-then-poll`, `file-replace-then-reload`, `signal`, `restart` | how the call is made — one HTTP call, one then a poll until done, a file replaced and reloaded, a signal, or a restart | `restart` |
| `method` | one of `GET`, `POST`, `PUT`, `DELETE` | the HTTP method, for `http` and `http-then-poll` | `POST` |
| `path` | text | the path called, for `http` and `http-then-poll` |  |
| `body` | map of [value-source](#value-source) | what the body holds, by JSON pointer, each with where its value comes from |  |
| `status-pointer` | text | for `http-then-poll`, the JSON pointer in the poll's answer that says how far it is |  |
| `until-value` | text | for `http-then-poll`, the value at that pointer that means it is done | `done` |
| `file` | text | for `file-replace-then-reload`, the file replaced |  |
| `reload-path` | text | for `file-replace-then-reload`, the path called to reload it |  |
| `signal` | text | for `signal`, which signal is sent — `HUP` |  |

### `parser-token`

Written at `engines.<name>.parsers.tool-calls.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `source`<br>**required** | text | where the capability is documented, one sentence somebody else could follow — or `unknown`, which is reported and never relied on | `the engine's manual, tool calls (illustrative)` |
| `versions` | list of [version-range](#version-range) | the versions it holds for; outside them it is not there |  |
| `exposure` | one of `stable`, `dev-flag`, `plugin`, `internal-hook`, `deprecated` | how far it is from a stable release. A site may refuse anything below `stable`. Leave it out for `stable`. |  |
| `requires` | list of [token-need](#token-need) | the other capabilities it needs, each perhaps only under one condition |  |
| `cannot-combine` | list of text | the capabilities it may not be used with, as `<section>.<name>`, or `settings.<name>=<value>` for one value of a setting |  |
| `costs` | map of [figure](fields.md#figure) | what using it costs, each figure with where it came from |  |
| `lossy` | yes-no | `yes` when using it may change an answer, which makes every answer through it approximate. Leave it out for no. |  |
| `arguments` | list of text | the arguments that turn it on when a member starts — `[--tool-call-parser, json-calls]` | `[--tool-calls, json]` |

### `memory-term`

Written at `engines.<name>.memory.terms.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `source`<br>**required** | text | where this figure comes from | `the engine's manual, working space (illustrative)` |
| `amount` | text | how much, as an amount of memory — `2 GiB` — or `unknown` | `2 GB` |
| `lives-on` | one of `device`, `host` | whether it is held in the device's memory or the machine's | `host` |
| `per` | one of `unit`, `device`, `part` | what the amount is counted per — the whole unit, each device, or each model part | `unit` |

### `token-need`

Written at `engines.<name>.work-kinds.<name>.requires[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `token`<br>**required** | text | the capability needed, as `<section>.<name>` — `transports.rdma` |  |
| `when-layout` | text | the way of splitting under which it is needed, as one way of splitting, a comparison and a whole number — `tp>1`, `pp>=2`. A way of splitting the pool does not write counts as 1. |  |
| `when-device-class` | text | the device class on which it is needed |  |

### `tier-token`

Written at `engines.<name>.keeps.<name>.tiers.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `source`<br>**required** | text | where the capability is documented, one sentence somebody else could follow — or `unknown`, which is reported and never relied on | `the engine's manual, its cache on the machine (illustrative)` |
| `arguments`<br>**required** | list of text | the arguments a member is started with to keep state there, each plain text or a reference — `tier.holds`, `tier.store` | `[--host-cache-gib, tier.holds]` |
| `holds-in` | one of `bytes`, `MB`, `MiB`, `GB`, `GiB` | the unit the engine reads `tier.holds` in. Leave it out for the amount as the deployment writes it. | `GiB` |

### `member-fact`

Written at `engines.<name>.hand-off-protocol.<name>.member-facts.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `probe`<br>**required** | text | the path on the member that answers it — `/query` |  |
| `pointer`<br>**required** | text | the JSON pointer in that answer the fact is at |  |
| `per` | one of `member`, `rank`, `dp-rank` | whether the fact is one per member, per process, or per data-parallel rank. Leave it out for `member`. |  |

### `value-source`

Written at `engines.<name>.verbs.<name>.call.body.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `literal` | anything | the value itself, written as it is sent. Exactly one of `literal`, `minted`, `member`, `from-response` is written. |  |
| `minted` | one of `uuid`, `u63` | a fresh value made for each request — a `uuid`, or a whole number below 2^63. Exactly one of `literal`, `minted`, `member`, `from-response` is written. |  |
| `member` | text | a fact about the chosen member, by its name under `member-facts:`. Exactly one of `literal`, `minted`, `member`, `from-response` is written. |  |
| `from-response` | text | a value read from the first pool's answer, by JSON pointer. Exactly one of `literal`, `minted`, `member`, `from-response` is written. |  |

## `clusters/<name>/cluster.yaml`

### `cluster`

Written in `clusters/<name>/cluster.yaml`: the machines, and how they are wired.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description` | text | which machines these are, in one line | `Site A, racks of machines with eight devices each.` |
| `region` | text | the region the machines are in, as the catalogue's `served-by.region` names it | `region-1` |
| `devices`<br>**required** | map of [device-class](#device-class) | the classes of device it has, one entry per class, named as you like |  |
| `sharing` | list of one of `exclusive`, `fraction`, `time-slice`, `device-partition` | the ways a device here may be shared between pools | `[exclusive, fraction]` |
| `levels` | map of [level](#level) | how its machines are grouped, one entry per level — `node`, `rack` — with what each contains | `{node: {contains: []}, rack: {contains: [node]}}` |
| `over` | list of text | how its machines can reach each other — `rdma`, `tcp` | `[rdma, tcp]` |
| `link-classes` | map of [link-class](#link-class) | the kinds of link between its devices, each with how fast it is |  |
| `profile` | text | which site profile it runs under, by its name under `records/profiles/` | `site` |
| `probed` | [probed](#probed) | what a probe found on the machines, written by the probe beside this file and never by hand |  |
| `storage` | map of [storage](#storage) | the places members may read files from and write them to, one entry per place, named as you like |  |
| `start-checks` | map of [token](#token) | the checks this site runs before a member starts, each by a name of your choosing with where it is documented — a rung of a deployment's `if-it-will-not-start:` names the one that failed |  |
| `image-secrets` | list of text | the names of the secrets the site keeps for fetching packaged builds from its registries |  |
| `image-pull` | one of `always`, `if-missing`, `never` | when a machine fetches a packaged build again. Leave it out for what the target does. |  |

### `storage`

Written at `clusters.<name>.storage.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `kind`<br>**required** | one of `shared-filesystem`, `object-store`, `local-disk`, `volume-claim` | what sort of place it is — a filesystem every machine mounts, a bucket, a machine's own disk, or a volume asked for by name | `shared-filesystem` |
| `at`<br>**required** | text | where it is, as the site names it — a mount point, a bucket's address, or the volume's name | `compile-caches` |
| `holds` | list of one of `weights`, `caches`, `kept-state` | what members keep there — weights, compiled caches, or kept state | `[weights]` |

### `device-class`

Written at `clusters.<name>.devices.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `kind` | one of `gpu`, `cpu`, `accelerator`, `asic` | what sort of device it is | `gpu` |
| `per-node` | integer, at least 1 | how many there are on one machine | `8` |
| `scale-up` | integer, at least 1 | how many can be joined by the fastest link | `8` |
| `memory` | text | how much memory one device has — `80 GB` | `80 GB` |
| `host-memory` | text | how much memory the machine holding them has — `512 GB` | `1024 GB` |
| `facts` | map of text | anything else a request for a device may ask for, one line per fact | `{number-formats: bf16 fp8 q8_0}` |
| `platform` | [platform-use](#platform-use) | the platform the devices run engines through, and its version | `{name: device-runtime, version: 12.4}` |
| `requested-as` | map of text | the name each system that starts engines on machines asks for one of these devices by, one line per system — the system's record name, then its own name for the device |  |
| `node-labels` | map of text | the labels every machine of this class carries, and no machine of another class carries all of — `pool: accelerators-80g`. A system that places a member's pods by label keeps them on machines of this class. | `{example.com/device-class: gpu-80g}` |
| `cores` | integer, at least 1 | how many processor cores one machine has, for a class that computes on them |  |
| `sockets` | integer, at least 1 | how many processor sockets one machine has |  |
| `numa-nodes` | integer, at least 1 | how many memory domains one machine's processors are split into |  |
| `instructions` | list of text | the instruction sets the processors offer, as engine records name them |  |
| `compute` | map of [figure](fields.md#figure) | how many operations a second one device does, one figure per number format it computes in — `fp8: {value: "1979 TFLOP/s", ...}` |  |
| `memory-bandwidth` | [figure](fields.md#figure) | how fast one device reads its own memory — `3.35 TB/s` |  |
| `power` | [figure](fields.md#figure) | how much power one device draws at most, in watts |  |
| `price` | map of [figure](fields.md#figure) | what one device costs an hour, one figure per kind of capacity — `on-demand`, `spot`, `reserved` |  |
| `bought-for` | [figure](fields.md#figure) | what one device cost to buy, for a site that owns its machines |  |
| `on-system` | map of [system-needs](#system-needs) | what else each system that starts engines on machines must be told for these devices, one entry per system by its record name, as `requested-as:` is keyed |  |

### `level`

Written at `clusters.<name>.levels.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `contains` | list of text, naming an entry of `levels` | the levels one instance of this level holds — a `rack` contains `node`s | `[node]` |

### `link-class`

Written at `clusters.<name>.link-classes.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `bandwidth` | text | how much it carries each second |  |
| `latency` | duration | how long the first byte takes to cross it |  |
| `between` | list of text | the levels or device classes it joins |  |

### `platform-use`

Written at `clusters.<name>.devices.<name>.platform`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `name`<br>**required** | text | the platform, as engine records name it under `platforms:` | `device-runtime` |
| `version` | text | the version of it the machines run — `12.4` | `12.4` |

### `system-needs`

Written at `clusters.<name>.devices.<name>.on-system.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `share-memory-as` | text | the name a share of one device's memory is asked for by, where the system can give one | `example.com/accelerator-memory` |
| `share-memory-in` | one of `percent`, `MB`, `MiB`, `GB`, `GiB` | the unit that share is asked for in. Needs `share-memory-as` beside it. | `MiB` |
| `share-compute-as` | text | the name a share of one device's computing is asked for by, in percent |  |
| `also-asks-for` | map of text | other things a member's pod asks for beside the devices, by the system's name, each with how many — a network card that hands kept state on |  |
| `runtime-class` | text | the runtime the system must start these containers with |  |
| `tolerates` | list of [toleration](#toleration) | the marks these machines carry to keep other work off, which a member is let past |  |
| `capabilities` | list of text | the capabilities the engine's container is given beyond its own — `IPC_LOCK` |  |
| `runs-as` | integer, at least 0 | the number of the user the engine's process runs as |  |

### `toleration`

Written at `clusters.<name>.devices.<name>.on-system.<name>.tolerates[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `key`<br>**required** | text | the mark's key |  |
| `value` | text | the mark's value. Leave it out for any. |  |
| `effect` | text | what the mark does to work it is not let past, in the system's word. Leave it out for any. |  |

## `clusters/<name>/probed.yaml`

### `probed`

Written in `clusters/<name>/probed.yaml`: what a probe found on them.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `probed-at` | text | when the probe ran | `2026-12-01T00:00:00Z` |
| `facts` | map of text | what the probe found, one line per fact | `{devices-seen: 64, machines-seen: 8}` |
| `machines` | map of [probed-machine](#probed-machine) | the machines the probe found, one entry per machine, by the name it found |  |

### `probed-machine`

Written at `clusters.<name>.probed.machines.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `address` | text | where the machine is reached on the site's network | `10.0.0.11` |
| `class` | text | which of the cluster's device classes its devices are | `gpu-80g` |
| `devices` | integer, at least 0 | how many of those devices it has | `8` |

## `packages/<name>/<version>/package.yaml`

### `package`

Written in `packages/<name>/<version>/package.yaml`: a reusable shape of a deployment.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required** | text | what arrangement this package sets up, in one line |  |
| `roles`<br>**required** | list of text | the names the package uses in place of pools, which each deployment binds to its own | `[model-servers, generating]` |
| `shape`<br>**required** | [deployment](#deployment) | the part of a deployment the package writes, with its roles in place of pool names. It may leave anything open; the deployment that uses it is checked whole. | `{pools: {target: {}}}` |
| `fill-in` | list of [fill-in](#fill-in) | what a deployment using the package must write, one line per place | `[{path: route.admits.sessions-at-most, type: count}]` |
| `requires` | map of list of text | the capabilities each role's engine must list, as `<section>.<name>` — `readers: [payloads.kv]` | `{together: [work-kinds.prefill, work-kinds.decode]}` |
| `must-hold` | list of [atom](#atom) | relations between the roles that must hold, one line each | `[{within: {roles: [model-servers], level: rack}}]` |
| `decided` | map of [decision](#decision) | how the values the package leaves to be chosen are chosen |  |
| `pays-when` | [pays-when](#pays-when) | when splitting work this way is worth it | `{freedom: [device-class, batch-size], between: [together]}` |
| `status` | one of `released`, `service`, `research` | `released`, `service`, or `research` for an arrangement that exists only in a paper — checked, and never bound | `research` |
| `fixtures` | map of [deployment](#deployment) | deployments that use the package and must check, one folder each under `fixtures/` |  |

### `fill-in`

Written at `packages.<name>.<name>.fill-in[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `path`<br>**required** | text | where the deployment writes it — `pools.readers.models` | `pools.model-servers.unit.members.attend.devices-per-pod` |
| `type`<br>**required** | one of `model-name`, `engine-name`, `device-request`, `count`, `count-range`, `count-list`, `setting-value`, `artefact-name`, `store-name`, `bytes`, `parallel-layout` | what sort of value goes there | `count` |
| `needed-when` | [fill-in-condition](#fill-in-condition) | the condition under which it must be filled in. Leave it out for always. | `{setting: spec.method, is: draft-model}` |

### `atom`

Written at `packages.<name>.<name>.must-hold[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `same` | [atom-same](#atom-same) | that a fact is equal across roles | `{fact: model.fingerprint, across: [readers, writers]}` |
| `within` | [atom-within](#atom-within) | that roles share one instance of a level of the cluster | `{roles: [model-servers], level: rack}` |
| `bounded` | [atom-bounded](#atom-bounded) | that the proportion of two counts stays inside bounds | `{of: readers, to: writers, within: [0.25, 4]}` |
| `compatible` | [atom-compatible](#atom-compatible) | that a compiled file fits a role's engine, platform and model | `{artefact: settings.compile.cache.artefact, with: target}` |
| `divides` | [atom-divides](#atom-divides) | that a way of splitting divides a fact of the model | `{axis: ep, fact: model.routed-experts}` |
| `at-least` | [atom-at-least](#atom-at-least) | that a count is at least a fact |  |
| `listed` | [atom-listed](#atom-listed) | that a role's engine lists a capability |  |

### `pays-when`

Written at `packages.<name>.<name>.pays-when`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `freedom` | list of one of `device-class`, `layout`, `batch-size`, `precision` | what splitting the work lets each side choose for itself | `[device-class, batch-size]` |
| `between` | list of text | the roles that gain that freedom | `[together]` |

### `fill-in-condition`

Written at `packages.<name>.<name>.fill-in[].needed-when`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `record-lacks` | text | needed only when the role's engine does not list this capability — `verbs.resize` | `verbs.resize` |
| `setting` | text | needed only when this setting, on the pool the place belongs to, has the value in `is:` — `spec.method`. Needs `is` beside it. | `spec.method` |
| `is` | text | the value of `setting:` that makes it needed. Needs `setting` beside it. | `draft-model` |
| `tier-used` | text | needed only when this tier of kept state is used | `remote` |

### `atom-same`

Written at `packages.<name>.<name>.must-hold[].same`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `fact`<br>**required** | text | the fact that must be equal — `model.fingerprint` | `model.fingerprint` |
| `across`<br>**required** | list of text | the roles it must be equal across | `[readers, writers]` |

### `atom-within`

Written at `packages.<name>.<name>.must-hold[].within`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `roles`<br>**required** | list of text | the roles that must share it | `[model-servers]` |
| `level`<br>**required** | text | the level of the cluster they share one instance of | `rack` |

### `atom-bounded`

Written at `packages.<name>.<name>.must-hold[].bounded`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `of`<br>**required** | text | the role counted on top | `readers` |
| `to`<br>**required** | text | the role counted underneath | `writers` |
| `within`<br>**required** | list of number | the smallest and largest the proportion may be — `[0.25, 4]` | `[0.25, 4]` |

### `atom-compatible`

Written at `packages.<name>.<name>.must-hold[].compatible`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `artefact`<br>**required** | text | the compiled file, by its name under `records/artefacts/` | `settings.compile.cache.artefact` |
| `with`<br>**required** | text | the role it must fit | `target` |

### `atom-divides`

Written at `packages.<name>.<name>.must-hold[].divides`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `axis`<br>**required** | text | the way of splitting — `ep` | `ep` |
| `fact`<br>**required** | text | the fact of the model it must divide — `model.routed-experts` | `model.routed-experts` |

### `atom-at-least`

Written at `packages.<name>.<name>.must-hold[].at-least`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `quantity`<br>**required** | text | the count that must be large enough |  |
| `from`<br>**required** | text | the fact it must be at least |  |

### `atom-listed`

Written at `packages.<name>.<name>.must-hold[].listed`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `token`<br>**required** | text | the capability, as `<section>.<name>` |  |
| `in`<br>**required** | text | the role whose engine must list it |  |

## `records/<family>/<name>.yaml`

### `records`

Written in `records/<family>/<name>.yaml`: scorers, transports, stores, render targets.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `engine-plugins` | map of [record](#record) | plugins installed into an engine, each with the engine versions it fits |  |
| `substrates` | map of [record](#record) | what each system that starts engines on machines can do |  |
| `gateways` | map of [record](#record) | the front doors requests arrive through |  |
| `scorers` | map of [record](#record) | the scorers a route may choose members by |  |
| `transports` | map of [record](#record) | the transports hand-offs may travel over, with what each needs wired |  |
| `render-targets` | map of [record](#record) | the systems a deployment may be written out for |  |
| `artefacts` | map of [record](#record) | weights, compiled caches and other files a deployment loads |  |
| `stores` | map of [record](#record) | stores several deployments share, each with who owns it |  |
| `profiles` | map of [record](#record) | what each site runs, and which capabilities it refuses |  |

### `record`

Written at `records.engine-plugins.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required** | text | what this is, in one line | `Picks the member the cache can be handed to most cheaply.` |
| `build` | [build](#build) | which build this record describes | `{version: 1.30}` |
| `versions` | list of [version-range](#version-range) | the versions of what it plugs into that it fits — `{engine: an-engine, range: ">=1.0"}` |  |
| `platforms` | list of [version-range](#version-range) | the platforms and versions it runs on |  |
| `tokens` | [record-tokens](#record-tokens) | the capabilities it adds, in the sections an engine record uses |  |
| `record-basis` | one of `exact`, `inherited`, `baseline` | how far this record is known to be true — `exact`, `inherited`, or an unchecked `baseline` |  |
| `refuses-exposure` | list of one of `stable`, `dev-flag`, `plugin`, `internal-hook`, `deprecated` | on a site profile, the levels of exposure the site will not run — `[dev-flag, internal-hook]` | `[dev-flag, internal-hook]` |
| `owner` | text | on a shared store, who owns it | `site A's serving team` |
| `compiled-for` | [compiled-for](#compiled-for) | on a compiled file, what it was compiled for |  |
| `ops-version` | integer, at least 1 | on an engine plugin, the version of the operations it adds to the optimiser IR (its namespace `plugin:<record>`), which a reader of the IR reads it at (1 when it says none) — raised only when what its operations take or give changes, never with its build |  |
| `renderer` | text | on a render target, which of the renderers built into `pact` reads it, by its name | `aibrix` |
| `substrate` | text | on a render target, the substrate record whose machines it starts members on, by name | `kubernetes` |
| `objects` | map of [target-object](#target-object) | on a render target, every kind of object it writes, one entry per kind, with where each was read |  |
| `modes` | map of [render-mode](#render-mode) | on a render target, the ways it can carry a deployment, the most native first, each with the fields it carries and what it loses |  |
| `co-writers` | map of [co-writer](#co-writer) | on a render target, its own controllers that would write a field the deployment owns, each with how it is turned off |  |
| `rollout-coupling` | one of `all-workers`, `per-component`, `per-role` | on a render target, what is restarted together when one part of an object changes | `per-role` |
| `limits` | map of [render-limit](#render-limit) | on a render target, the bounds it holds what it writes to, each with where it was read |  |
| `slots` | map of list of [target-slot](#target-slot) | on a render target or a substrate, every place in its objects a renderer may write, by a name of your choosing, each a list of the paths it has had in different versions |  |
| `supplies` | map of [supplied-variable](#supplied-variable) | on a render target or a substrate, the launch variables it gives a process, each with how a process reads it |  |
| `spellings` | map of map of map of text | on a render target, how it spells the catalogue's own names — an engine, a kind of work, a scorer, a call — keyed by what is spelled and then by the catalogue's name | `{levels: {rack: {switches: 1}}}` |
| `runs` | list of one of `walker`, `engine-agent`, `controller`, `gateway`, `observer` | on a site profile, the pieces of `pact` the site runs beside the engines, which may carry what a render target cannot | `[walker, engine-agent, controller, gateway, observer]` |
| `found-at` | text | on an artefact, where it lies, as one of the cluster's `storage:` places and a path — `models:/chat-a` |  |
| `kernel-members` | map of list of text | on a build of one of `pact`'s own pieces, the members of each closed kernel it carries — `route: [sequence, fork, join]` — so a route it cannot carry is refused before it is sent |  |
| `rendered-as` | map of text | on a scorer, the name each render target's gateway knows it by, keyed by the target's record |  |
| `remote` | [remote-scorer](#remote-scorer) | on a scorer answered by a pool rather than by a gateway, what kind of work answers it and how soon |  |
| `egress` | one of `open`, `none` | on a site profile, whether anything at the site may reach outside it — `none` for a site with no way out |  |
| `time-sync` | one of `known`, `unknown` | on a site profile, whether the machines' clocks are known to agree, so a lease can be trusted to run out when it says. Leave it out for `unknown`. |  |
| `gates-locally` | yes-no | on a site profile, `yes` when the eval gate runs at the site, with its suites and judges in the bundle |  |
| `min-suite-cases` | integer, at least 1 | on a site profile, the fewest cases a workspace's suite needs to vouch for a change. Leave it out for one. |  |
| `signature-roots` | list of text | on a site profile, the artefacts whose signatures everything else a bundle holds is checked against |  |
| `artefact` | one of `image`, `plugin`, `weights`, `compile-cache`, `tokenizer`, `eval-set`, `judge-model`, `signature-root` | on an artefact, what kind of file it is |  |
| `digest` | text | on an artefact, `sha256:` and the digest that names exactly this file |  |
| `fetches-at-start` | one of `True`, `False`, `unknown` | on an artefact or a plugin, whether it fetches anything over the network when it starts |  |
| `beside` | map of [companion](#companion) | on a render target, the process of the target's own that runs beside each engine, by the engine's name — or `any` for every engine without an entry |  |

### `remote-scorer`

Written at `records.engine-plugins.<name>.remote`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `work-kind`<br>**required** | text | the kind of work, as engine records name it, that answers the scorer |  |
| `within`<br>**required** | duration | how long the scorer may take before the choice is made without it |  |

### `record-tokens`

Written at `records.engine-plugins.<name>.tokens`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `work-kinds` | map of [work-kind-token](#work-kind-token) | kinds of work it adds |  |
| `parallel-axes` | map of [axis-token](#axis-token) | ways of splitting work it adds |  |
| `payloads` | map of [payload-token](#payload-token) | payloads it adds |  |
| `transports` | map of [token](#token) | transports it adds |  |
| `keeps` | map of [keep-token](#keep-token) | kept state it adds |  |
| `precisions` | map of [precision-token](#precision-token) | number formats it adds |  |
| `settings` | map of [setting-token](#setting-token) | settings it adds |  |
| `verbs` | map of [verb-token](#verb-token) | changes while serving it adds, each with the call that makes it |  |
| `hand-off-protocol` | map of [protocol-entry](#protocol-entry) | ways of handing over it adds, keyed by payload and connector — `kv/connector-a` |  |
| `stage-contract` | [token](#token) | that it adds the one neutral hand-off between stages, with where that is documented |  |
| `unit-members` | map of [member-token](#member-token) | kinds of member a unit may be built from that it adds |  |

### `compiled-for`

Written at `records.engine-plugins.<name>.compiled-for`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `engine` | text | the engine and build it was compiled for | `token-engine-b` |
| `version` | text | the engine version it was compiled for | `2.1` |
| `platform` | text | the platform it was compiled for | `device-runtime` |
| `model` | text | the model it was compiled for | `moe-model-a` |

### `companion`

Written at `records.engine-plugins.<name>.beside.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `name`<br>**required** | text | the name its container is given | `runtime` |
| `image`<br>**required** | text | the packaged build it starts from | `nvcr.io/nvidia/ai-dynamo/dynamo-runtime:1.7.0` |
| `version`<br>**required** | text | the version of the target's runtime inside it | `1.7.0` |
| `restart-policy`<br>**required** | text | how the target restarts it, in the target's word | `Always` |
| `command` | list of text | the program it starts |  |
| `arguments` | list of text | the arguments it is started with, each plain text or a reference to the engine it is beside — `port:api`, `model.name` | `[--engine-port, port:api, --model, model.name]` |
| `runs-only` | map of list of text | for each kind of work, the arguments added when the engine beside it runs that kind and no other |  |
| `env` | map of text | the variables it is started with, each plain text or a reference |  |
| `cores` | number, at least 0 | how many processor cores it takes | `1` |
| `memory` | text | how much of the machine's memory it takes, as an amount | `2 GiB` |
| `cores-at-most` | number, at least 0 | the most processor cores it may use — `cores:` or more. Leave it out for no limit but the machine's. |  |
| `memory-at-most` | text | the most of the machine's memory it may use, as an amount — `memory:` or more. A process that passes it is stopped. Leave it out for no limit but the machine's. |  |
| `mounts` | yes-no | `yes` when it reads the places the engine beside it does. Leave it out for no. |  |

### `target-object`

Written at `records.engine-plugins.<name>.objects.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `api-version` | text | the version of the target's interface the object is written in | `v1` |
| `kind`<br>**required** | text | the target's own name for this kind of object | `ConfigMap` |
| `read-from`<br>**required** | text | where this was read, as `read from <project> <file>:<line>`, or `unverified:` and why no source could be read | `read from kserve pkg/apis/serving/v1alpha1/v1alpha1.go:35-44` |

### `render-mode`

Written at `records.engine-plugins.<name>.modes.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `carries` | list of text | the fields of a resolved deployment it writes into the target's objects, as patterns — `pools.*.unit.pods` |  |
| `loses` | list of text | what the target does in this mode that is lost, one line each |  |

### `co-writer`

Written at `records.engine-plugins.<name>.co-writers.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `touches`<br>**required** | list of text | the fields of a resolved deployment it would write, as patterns — `replicas.pools.*` | `[replicas.pools.*]` |
| `disabled-by`<br>**required** | one of `omitting`, `setting` | how it is turned off — by writing none of its objects, or by setting one place to one value | `omitting` |
| `slot` | text | the slot that turns it off, by its name under `slots:`, for `setting` |  |
| `value` | text | the value that slot is set to |  |
| `read-from`<br>**required** | text | where this was read, as `read from <project> <file>:<line>` or `unverified:` and why |  |

### `render-limit`

Written at `records.engine-plugins.<name>.limits.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `value` | text | the bound, where it is a number or a word — `63` | `1` |
| `says` | text | what the bound means, in one line | `the port a member's first machine listens on for the others` |
| `read-from`<br>**required** | text | where this was read, as `read from <project> <file>:<line>` or `unverified:` and why | `unverified: a folder this site chooses; no clone holds it` |

### `target-slot`

Written at `records.engine-plugins.<name>.slots.<name>[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `path`<br>**required** | text | the dotted path written, inside `within` — `replicas` | `apiVersion` |
| `within` | text | the path of the object or entry the path is inside, with `[]` for a list entry and `*` for a map entry — `spec.services.*` | `metadata` |
| `versions` | text | the versions of the target that write it here, as `>=1.0` or `>=1.0,<2.0`. Leave it out for every version. | `<0.21` |
| `read-from`<br>**required** | text | where this was read, as `read from <project> <file>:<line>` or `unverified:` and why | `read from llm-d-inference-scheduler docs/metrics.md:1749` |

### `supplied-variable`

Written at `records.engine-plugins.<name>.supplies.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `as`<br>**required** | text | how a process reads it, in the target's own words — a variable reference such as `$(RANK)` | `$(PACT_OWN_ADDRESS)` |
| `read-from`<br>**required** | text | where this was read, as `read from <project> <file>:<line>` or `unverified:` and why |  |
| `field` | text | where the target keeps it, for a variable the target sets only when asked — `status.podIP`. The renderer sets the variable `as` names from it. | `status.podIP` |

## `rewrites/<name>.yaml`

### `rewrite`

Written in `rewrites/<name>.yaml`: a change of shape a planner may propose.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required** | text | what change of shape it proposes, in one line |  |
| `status` | one of `released`, `service`, `research` | whether it is `released`, run as a `service`, or only `research` | `released` |
| `matches`<br>**required** | [rewrite-match](#rewrite-match) | the nodes of a deployment's graph it applies to — an operation and something narrower: a kind, attributes, or a fact of the pool that runs it |  |
| `binds` | map of text | names for what the patch refers to, each a reference into the match — `matched.node`, `matched.pool`, `matched.work`, `matched.deployment`, `matched.agent`, `matched.model`, `matched.path` (an L0 match's path in its workspace), `matched.workspace-digest`, `fact.<path>`, `observed.<name>` or `record.<subject>/<name>.<path>`. A name is never worked out from others. | `{pool: matched.pool}` |
| `applies-when`<br>**required** | list of [rewrite-condition](#rewrite-condition) | the conditions under which it applies, each one comparison over a record's fact or a named measured value; all of them must hold, and an unknown value never does |  |
| `produces`<br>**required** | [rewrite-produces](#rewrite-produces) | the change it proposes, as a patch to a deployment, a record, a binding or a workspace |  |
| `obligation` | one of `exact`, `refines-within`, `approximate` | how close what it produces is to what it replaces — the same answers (`exact`), within a stated margin (`refines-within`), or only approximately, which a full eval gate must vouch for. Leave it out for `approximate`. `within:` is needed when this is `refines-within`. | `exact` |
| `within` | number | the margin of a `refines-within` obligation, as a fraction. Needs `obligation` beside it. |  |
| `meters` | map of text | for each ceiling an agent may write (`tokens-at-most`, `steps-at-most`, …), the measured quantity of the served form that reports it for every attempt, so a ceiling trips the same way on both forms |  |
| `origin` | map of text | for each origin label the replaced form's outputs carry, the label the outputs of what replaces it carry |  |
| `decomposes` | text | the operation (or `plugin:<record>/<name>`) this rewrite is a reference breakdown of, into operations a render target lists |  |
| `fixtures` | list of [rewrite-fixture](#rewrite-fixture) | pairs of deployments it was checked on, as it found them and as it leaves them |  |

### `rewrite-match`

Written at `rewrites.<name>.matches`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `node`<br>**required** | text | the operation of the nodes it matches — a row of the kernel (`flow.ask`), or `plugin:<record>/<name>` for one an installed plugin lists | `flow.ask` |
| `level` | one of `L0`, `L1`, `L2`, `L3`, `L4`, `L5`, `L6` | the level of the graph the nodes are at — `L3` for a deployment's work and pools | `L3` |
| `kind` | text | the kind the node must have — a work kind, or what a loop stage does | `decode` |
| `attrs` | map of text | attributes the node must hold, each with its value — `forks: yes` |  |
| `pool-has` | map of text | facts the pool that runs the node must have, each with its value or `present` — `model.routed-experts` with `present` | `{engine.settings.compile.graphs: present}` |

### `rewrite-condition`

Written at `rewrites.<name>.applies-when[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `fact` | text | the record fact compared, by its path — `model.routed-experts`. Exactly one of `fact`, `metric` is written. | `settings.compile.graphs` |
| `metric` | text | the measured value compared, by the name the observed state gives it — `batch-size`. Needs `statistic` beside it. Exactly one of `fact`, `metric` is written. | `batch-size` |
| `statistic` | one of `share`, `mean`, `percentile`, `rate`, `count` | how the measured value is summed up — a share, a mean, a percentile, a rate or a count | `percentile` |
| `at` | one of `p50`, `p95`, `p99` | which percentile, for a percentile — `p50` | `p95` |
| `over` | duration | the length of time the measured value is read over — `1h` | `1h` |
| `more-than` | text | it holds when the value is above this — a literal, or `fact:<path>` for another fact of the same type. Exactly one of `more-than`, `less-than`, `is`, `present` is written. | `fact:unit.devices-per-pod` |
| `less-than` | text | it holds when the value is below this — a literal, or `fact:<path>` for another fact of the same type. Exactly one of `more-than`, `less-than`, `is`, `present` is written. | `32` |
| `is` | text | it holds when the value is exactly this — a literal, or `fact:<path>`. Exactly one of `more-than`, `less-than`, `is`, `present` is written. |  |
| `present` | yes-no | `yes` when it holds if the value is known at all, `no` when it holds if it is not. Exactly one of `more-than`, `less-than`, `is`, `present` is written. | `no` |

### `rewrite-produces`

Written at `rewrites.<name>.produces`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `into`<br>**required** | one of `deployment`, `record`, `binding`, `workspace` | what the patch is written into — the matched deployment, a record, the binding of an agent (an opt-in its owner merges), or the workspace. `record:` is needed when this is `record`. | `deployment` |
| `record` | text | the record patched, as `<subject>/<name>`, for a patch into a record |  |
| `patch`<br>**required** | map of anything | the patch, written as the target writes itself and merged over it; a value `bind:<name>` is one of the names the rewrite binds, and nothing in it is worked out |  |

### `rewrite-fixture`

Written at `rewrites.<name>.fixtures[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `before`<br>**required** | text | a deployment of this catalogue, or `<package>@<version>/<fixture>`, as the rewrite finds it |  |
| `after`<br>**required** | text | the deployment the rewrite's patch must make of it |  |

## `measurements/<deployment>.yaml`

### `measurement`

Written in `measurements/<deployment>.yaml`: what was measured while it served.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `provenance`<br>**required** | [provenance](fields.md#provenance) | how it was measured — the harness, the sample size, the date. A record that publishes any figure names both `harness:` and `sample-size:`; a figure nobody has measured is left out, and a figure left out is unknown. |  |
| `revision` | text | the revision it was measured at — the deployment's digest as `pact compile` prints it (`sha256:…`, or its first twelve hex digits). The optimiser IR attaches its figures to that revision only: a revision nobody measured has no measured figure, and one that does not say is attached to none |  |
| `driven-at-concurrency` | integer, at least 1 | how many requests were in flight at once while it was measured | `16` |
| `statistic` | one of `p50`, `p95`, `p99` | which share of requests the figures hold for | `p95` |
| `input-seconds` | map of number | seconds to the first of the answer, keyed by how long the input was — `"4096": 0.42` | `{1000: 0.12, 4000: 0.41}` |
| `output-per-second` | map of number | how fast one answer streams, keyed by how long the input was | `{1000: 48, 4000: 41}` |
| `prefix-reuse` | one of `guaranteed`, `opportunistic`, `none` | whether requests sharing a start were measured reusing it | `none` |
| `per-class` | map of number | how many sessions one member keeps at once on each device class, keyed by class |  |
| `throughput` | map of number | how much was got through each second, keyed by the quantity counted or `requests` — `text-tokens: 41000` |  |
| `queued-for` | duration | how long a request waited before it was started |  |
| `error-rate` | number | the share of requests that failed, as a fraction |  |
| `cache-hit-rate` | number | the share of requests that found what they needed already kept, as a fraction |  |
| `acceptance-rate` | number | the share of drafted tokens a round accepted, as a fraction |  |
| `served-window` | integer, at least 0 | the context window the deployment served with, in tokens — the window as served, which a row publishes as its context window (docs/101 §5.2) |  |

## `bindings/<name>.yaml`

### `binding`

Written in `bindings/<name>.yaml`: which agents are bound to which model.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `workspace`<br>**required** | text | the workspace that is bound, by its name |  |
| `digest` | text | `sha256:` and the digest of the workspace as it was bound |  |
| `binds`<br>**required** | list of [bound-agent](#bound-agent) | each agent of the workspace and the model it is bound to |  |
| `suite` | [suite-fact](#suite-fact) | the workspace's eval suite, by digest. Leave it out for a workspace with none, which cannot vouch for a change. |  |
| `judges` | list of text, naming an entry of `models` or `pact:models` | the models that grade the suite's judged rules — a row of this catalogue, or a model `pact` ships |  |

### `bound-agent`

Written at `bindings.<name>.binds[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `agent`<br>**required** | text | the agent, by its name in the workspace |  |
| `model`<br>**required** | text, naming an entry of `models` | the model it is bound to, by its name in this catalogue |  |
| `served-as` | [served-as](#served-as) | that one of this agent's loops is served by a deployment as one request, and against which version of the workspace the owner agreed to it |  |

### `suite-fact`

Written at `bindings.<name>.suite`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `digest`<br>**required** | text | `sha256:` and the digest of the suite |  |
| `cases`<br>**required** | integer, at least 0 | how many cases it has |  |
| `must-pass` | text | what share of its cases must pass — `100%` |  |

### `served-as`

Written at `bindings.<name>.binds[].served-as`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `loop`<br>**required** | text | the loop stage that is served, by its path in the workspace — `loops.<loop>.steps.<stage>` |  |
| `workspace-digest`<br>**required** | text | `sha256:` and the digest of the workspace the owner agreed against; once the workspace moves, the loop is the agent's again |  |
| `deployment`<br>**required** | text, naming an entry of `deployments` | the deployment that serves the loop |  |
| `rewrite` | text, naming an entry of `rewrites` | the rewrite whose obligation, meters and origin labels the served form keeps |  |

## `verdicts/<name>.yaml`

### `verdict`

Written in `verdicts/<name>.yaml`: what a run of the eval gate found.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `key`<br>**required** | [verdict-key](#verdict-key) | everything the run was made against; a change to any of it makes the verdict stale |  |
| `gate`<br>**required** | one of `full`, `smoke` | whether every case was run, or the smoke subset |  |
| `dark` | yes-no | `yes` when it was run against pools built and not yet sent traffic |  |
| `results`<br>**required** | map of [verdict-result](#verdict-result) | what each bound workspace's suite found, keyed by workspace |  |

### `verdict-key`

Written at `verdicts.<name>.key`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `revision`<br>**required** | text | the revision gated, as `<deployment digest>@<lock digest>` |  |
| `bound-set`<br>**required** | text | `sha256:` of the set of workspaces bound to the models it reaches |  |
| `suites` | map of text | each workspace's suite digest, keyed by workspace |  |
| `judges` | map of text | each judge's digest, keyed by model |  |
| `digest`<br>**required** | text | `sha256:` over everything above |  |

### `verdict-result`

Written at `verdicts.<name>.results.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `passed`<br>**required** | yes-no | whether its suite passed |  |
| `cases-run` | integer, at least 0 | how many cases were run |  |
| `failed` | list of text | the cases that failed, by name |  |
