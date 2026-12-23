# The 215 kinds

Generated from `spec/schema.yaml`. Every kind, what it is for, and how
many fields it has. You do not need to learn these — `pact check` names the
right one when you need it.


Every field of every kind is on two pages: [agents and models](fields.md) and
[serving](fields-serving.md).

**215 kinds.** A kind is a *shape a document can take*, not a file you must
write: most workspaces use a dozen.


## Agents and behaviour

| Kind | Fields | Core fields |
|---|---:|---|
| `action` | 22 | `description`, `topics`, `takes`, `reads-only`, `needs-a-person` |
| `agent` | 30 | `name`, `description`, `instructions`, `team`, `teamwork` |
| `loop` | 4 | `description`, `based-on` |
| `knowledge` | 15 | `description`, `topics`, `documents`, `passages-at-most`, `must-cite` |
| `skill` | 14 | `name`, `description`, `use-when`, `do-not-use-when`, `if-unsure` |
| `stage` | 32 | `does`, `says`, `asks`, `call`, `may-call` |
| `tool` | 17 | `description`, `connect`, `url`, `method`, `says` |
| `program` | 7 | `description` |
| `program-fuel` | 4 | — |
| `value` | 4 | `description`, `rows-are`, `value` |
| `variant` | 6 | — |
| `turn` | 6 | — |
| `voice` | 10 | — |
| `workspace` | 40 | `name`, `workspace-id`, `description`, `owner`, `profile` |

## Topics, events and reactions

| Kind | Fields | Core fields |
|---|---:|---|
| `topic` | 2 | `description`, `noticed-by` |
| `event` | 6 | `description`, `at`, `when-this`, `more-than`, `topic` |
| `reaction` | 10 | `description`, `event`, `at`, `when-this`, `more-than` |
| `reaction-step` | 4 | `remind`, `consult`, `tell`, `stop` |
| `subscription` | 3 | `topic`, `event`, `how` |

## Workflows

| Kind | Fields | Core fields |
|---|---:|---|
| `workflow` | 17 | `description`, `accepts`, `answers-with`, `starts-at`, `steps` |
| `if-it-fails` | 8 | `after-that`, `gives-up-after`, `backup`, `carry-on-with`, `asks` |
| `reminder` | 5 | `at`, `nudges`, `tells`, `hands-over-to`, `runs` |
| `moment` | 5 | `at`, `after`, `before`, `counted-in`, `in-time-zone` |
| `rung` | 5 | `rules`, `agent`, `if-unsure-below`, `if-it-disagrees`, `asks` |
| `route-rule` | 3 | `when`, `choose`, `because` |
| `ownership` | 3 | `owned-by`, `locked`, `locked-until` |
| `release` | 1 | `asks` |

## People and permission

| Kind | Fields | Core fields |
|---|---:|---|
| `credential-reference` | 1 | `by-reference` |
| `interceptor` | 6 | `description`, `when`, `applies-to`, `may`, `rules` |
| `policy` | 2 | `applies-to`, `ask-a-person` |
| `question` | 20 | `description`, `says`, `answer`, `shows`, `asked-of` |
| `question-rule` | 4 | `when`, `because`, `question`, `first-times` |
| `redaction` | 2 | `description`, `hide` |
| `detector` | 3 | `description` |

## Limits and models

| Kind | Fields | Core fields |
|---|---:|---|
| `call-order` | 2 | `call`, `first` |
| `benchmark` | 5 | — |
| `catalog` | 13 | — |
| `copied-from` | 1 | — |
| `figure` | 2 | — |
| `limits` | 24 | `feel`, `finishes-within`, `starts-from`, `paused-during`, `milestones` |
| `model` | 18 | — |
| `model-can` | 12 | — |
| `model-cost` | 6 | — |
| `model-cost-tier` | 5 | — |
| `model-requires` | 2 | — |
| `model-speed` | 2 | — |
| `needs` | 12 | `reasoning`, `tool-calling`, `images`, `audio`, `computer-use` |
| `provenance` | 9 | — |
| `figure-interval` | 3 | — |
| `served-by` | 6 | — |

## Memory and context

| Kind | Fields | Core fields |
|---|---:|---|
| `context-policy` | 7 | `description`, `when-full`, `always-keep`, `if-it-still-does-not-fit`, `asks` |
| `state` | 15 | `description`, `lasts`, `forget-after`, `kept-for`, `kept-per` |
| `tidy-step` | 3 | — |

## Working together

| Kind | Fields | Core fields |
|---|---:|---|
| `bundle` | 5 | `description`, `version`, `from`, `brings` |
| `plugin` | 7 | `description`, `if-it-cannot-be-loaded` |
| `port` | 22 | `description`, `kind`, `every`, `says`, `if-still-running` |
| `resource` | 18 | `resource-kind`, `endpoint`, `auth`, `asks-to-connect`, `description` |
| `published` | 5 | — |
| `published-tool` | 4 | — |
| `teamwork` | 9 | `may-start`, `waits-for`, `enough-is`, `gives-up-after`, `starts` |
| `when-this` | 12 | `tool`, `value`, `arg`, `more-than`, `less-than` |
| `comparand` | 3 | `value`, `now-plus`, `now-minus` |

## Measuring and learning

| Kind | Fields | Core fields |
|---|---:|---|
| `case` | 8 | `when`, `with`, `turns`, `expect`, `because` |
| `cycle-limits` | 3 | `per-cycle`, `per-month`, `evals` |
| `drift` | 1 | `at-most` |
| `eval-rule` | 8 | `must-say-one-of`, `must-contain`, `must-not-contain`, `must-call-before`, `judged` |
| `evals` | 12 | `description`, `population`, `from-the-last`, `sample`, `reviewed-by` |
| `learning` | 8 | `enabled`, `may-improve-on-its-own`, `needs-a-person-to-approve`, `keep-only-if`, `review` |
| `learning-model` | 2 | — |
| `metric` | 4 | — |
| `outcome` | 8 | `declined`, `nobody-answered`, `heard` |

## Observing

| Kind | Fields | Core fields |
|---|---:|---|
| `settings` | 12 | `max-tokens`, `thinking` |
| `watch` | 3 | `description`, `when`, `writes-to` |

---

## Serving (a host's catalogue)

These kinds are written only in a host's catalogue — the folder with `catalog.yaml` at its top that says how each model is served — never in an agent's tree (`schema/a-machine-in-the-tree`) — but for `model-part` and `quantity-prices`, which a model's row in an agent's own `catalog.yaml` uses too, under `parts:` and `cost.per:`. See `docs/101-SERVING-THE-MODELS-AGENTS-BIND.md` and `docs/102-ONE-SPEC-FROM-SILICON-TO-AGENT-GRAPH.md`.

| Kind | Fields | Core fields |
|---|---:|---|
| `model-part` | 4 | — |
| `quantities` | 16 | — |
| `quantity-prices` | 16 | — |
| `quantity-counts` | 16 | — |
| `quantity-rates` | 16 | — |
| `distribution` | 5 | — |
| `deployment` | 18 | — |
| `package-use` | 4 | — |
| `work` | 6 | — |
| `pool` | 16 | — |
| `pool-updates` | 2 | — |
| `machine-share` | 5 | — |
| `unit` | 8 | — |
| `unit-mode` | 1 | — |
| `placement` | 6 | — |
| `device-request` | 5 | — |
| `keep-together` | 2 | — |
| `pool-precision` | 4 | — |
| `pool-memory` | 1 | — |
| `speaks` | 3 | — |
| `kept` | 13 | — |
| `tier` | 6 | — |
| `forgetting` | 2 | — |
| `hand-off` | 12 | — |
| `route` | 15 | — |
| `route-edge` | 8 | — |
| `fork` | 4 | — |
| `join` | 1 | — |
| `chooser` | 5 | — |
| `admission` | 5 | — |
| `round` | 3 | — |
| `replicas` | 5 | — |
| `replica-bounds` | 15 | — |
| `ratio-bound` | 4 | — |
| `change` | 6 | — |
| `decision` | 12 | — |
| `serving-promise` | 11 | — |
| `serving-load` | 3 | — |
| `arrivals` | 4 | — |
| `request-shape` | 4 | — |
| `turns` | 2 | — |
| `engine` | 27 | — |
| `build` | 2 | — |
| `token` | 7 | — |
| `work-kind-token` | 14 | — |
| `axis-token` | 11 | — |
| `payload-token` | 9 | — |
| `keep-token` | 11 | — |
| `tier-token` | 3 | — |
| `precision-token` | 9 | — |
| `setting-token` | 20 | — |
| `protocol-entry` | 12 | — |
| `parsers` | 3 | — |
| `parser-token` | 8 | — |
| `engine-memory` | 1 | — |
| `memory-term` | 4 | — |
| `token-need` | 3 | — |
| `version-range` | 4 | — |
| `cluster` | 13 | — |
| `device-class` | 19 | — |
| `system-needs` | 8 | — |
| `toleration` | 3 | — |
| `level` | 1 | — |
| `link-class` | 3 | — |
| `probed` | 3 | — |
| `records` | 9 | — |
| `record` | 34 | — |
| `record-tokens` | 11 | — |
| `compiled-for` | 4 | — |
| `package` | 10 | — |
| `fill-in` | 3 | — |
| `fill-in-condition` | 4 | — |
| `atom` | 7 | — |
| `atom-same` | 2 | — |
| `atom-within` | 2 | — |
| `atom-bounded` | 3 | — |
| `atom-compatible` | 2 | — |
| `atom-divides` | 2 | — |
| `atom-at-least` | 2 | — |
| `atom-listed` | 2 | — |
| `pays-when` | 2 | — |
| `rewrite` | 12 | — |
| `measurement` | 14 | — |
| `revision-lock` | 6 | — |
| `unit-member` | 4 | — |
| `engine-image` | 4 | — |
| `engine-port` | 3 | — |
| `engine-launch` | 7 | — |
| `engine-probes` | 3 | — |
| `probe` | 6 | — |
| `member-token` | 8 | — |
| `storage` | 3 | — |
| `platform-use` | 2 | — |
| `probed-machine` | 3 | — |
| `target-object` | 3 | — |
| `render-mode` | 2 | — |
| `co-writer` | 5 | — |
| `render-limit` | 3 | — |
| `companion` | 13 | — |
| `target-slot` | 4 | — |
| `supplied-variable` | 3 | — |
| `adapters` | 2 | — |
| `adapter-load` | 1 | — |
| `restart-budget` | 2 | — |
| `cache-skip` | 2 | — |
| `kept-warm` | 2 | — |
| `settle` | 2 | — |
| `step-limit` | 3 | — |
| `alternative` | 2 | — |
| `reuse` | 1 | — |
| `request-edit` | 1 | — |
| `value-source` | 4 | — |
| `copy-rule` | 2 | — |
| `member-fact` | 3 | — |
| `failure-call` | 2 | — |
| `verb-token` | 13 | — |
| `call-shape` | 9 | — |
| `boot-failure` | 3 | — |
| `remote-scorer` | 2 | — |
| `stream-rate` | 2 | — |
| `revision` | 16 | — |
| `hold-condition` | 6 | — |
| `session-policy` | 2 | — |
| `traffic-split` | 2 | — |
| `prediction` | 4 | — |
| `caller-class` | 9 | — |
| `caller-rate` | 7 | — |
| `caller-retries` | 3 | — |
| `start-rung` | 4 | — |
| `binding` | 5 | — |
| `bound-agent` | 3 | — |
| `suite-fact` | 3 | — |
| `verdict` | 4 | — |
| `verdict-key` | 5 | — |
| `verdict-result` | 3 | — |
| `stop-rule` | 2 | — |
| `served-as` | 4 | — |
| `mirror` | 2 | — |
| `rewrite-match` | 5 | — |
| `rewrite-condition` | 9 | — |
| `rewrite-produces` | 3 | — |
| `rewrite-fixture` | 2 | — |

## How to read a kind

Every kind follows the same shape, so 215 is not 215 things to learn:

```yaml
description: what this is, in one line     # every kind has this
<the two or three fields that kind needs>
```

Each field carries three things the schema enforces:

| | |
|---|---|
| `help:` | one line explaining it to somebody who cannot write code |
| `surface:` | its governance class — see [Governance](../concepts/governance.md) |
| `tier:` | `core` (you will need it) or `expert` (you probably will not) |

**A field with no `help:` cannot exist.** `pact check` refuses to validate
against a specification that leaves one out, because nothing could then tell an
author what they were being asked for.

## You do not need to learn these

Most workspaces use about a dozen. When you need one you do not have,
`pact check` names it:

```
error: 'loop' names 'carefull', and there is no such entry in `loops:`.
  fix: Change it to one of: careful, pact:loop/answer-more-than-once, pact:loop/plan-then-do, pact:loop/react, pact:loop/reflexion, pact:loop/standard, pact:loop/tree-of-thought — or add a file `loops/nonsense.yaml`.
       — or add a file `loops/carefull.yaml`.
```

## Where each is defined

All of them live in `spec/schema.yaml`, which is **itself a PACT document**
loaded by the same loader. Adding a field to the specification is a YAML edit.

!!! note "One honest exception"
    A *package-shaped* kind — one whose folder form is `watch/slow-tools/watch.yaml`
    rather than a field inside another file — also needs one word in the loader's
    list of kind stems. The claim is "one word, the same one every kind costs",
    not "no code change ever".
