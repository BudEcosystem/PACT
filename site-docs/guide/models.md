# Choosing and pinning a model

## Two ways to say which model

An agent either **pins** a model or says **what a model has to reach**, and PACT
picks one that does. Both are lines in `agent.yaml`; neither is code.

```yaml title="agents/desk/agent.yaml — pinned"
model: gpt-5.5                    # one exact model; a list is a fallback chain
settings:
  thinking: none                  # see below: GPT-5.5 drops sampling while it reasons
  max-tokens: 2048                # the longest answer
  temperature: 0.2
  top-p: 0.9
  seed: 7
```

```yaml title="agents/desk/agent.yaml — chosen by what it must reach"
needs:
  because: a phone call cannot wait, and customers read the replies
  prefer: cheapest                # or fastest, or best-on-the-evals
  accept-when:
    - mmlu.score > 50             # a benchmark the catalogue records
    - refund-tone.score >= 0.8    # a check of your own suite, by its name
    - pass-rate >= 90%            # the whole suite, on this model
    - cost < 0.05 USD             # what one case cost on this model
    - context-window >= 128k
```

`max-tokens:` is the longest **answer**. How much a model can **read** is its
catalogue `context-window`, which `accept-when:` (or `needs.context-at-least:`)
holds it to.

An entry of `model:` may also be written long, to keep the name the system that
runs the agent gives what serves that model — a deployment, an endpoint:

```yaml title="agents/desk/agent.yaml — a pin with the host's name for it"
model:
  - { id: qwen2.5-14b-instruct, alias: prod-14b }
  - qwen2.5-7b-instruct             # a fallback, written short
```

`{id, alias}` pins exactly what `id` alone pins: the id is held to the
catalogue, to `allow-egress:` and to the model's kind as a short entry is, and
the alias is resolved by nothing here. A host that exported the tree reads it to
find its own deployment again; every other runtime reads the id. The same
`alias:` line is written on an agent, a resource, a skill (in `SKILL.md`), a
policy, an interceptor and a port, each the host's own name for what it stands
for.

## How the model is called

`settings:` says how the model is asked to behave, and four lines say how each
call goes:

```yaml title="agents/desk/agent.yaml — how hard it thinks, and for how long one call may take"
settings:
  thinking: high              # none, minimal, low, medium, high, very-high or the-model-picks
  thinking-at-most: 8k        # counted the way the model counts it
  max-tokens: 16000           # the answer, its thinking included
  call-times-out-after: 60s   # one call; a failed call goes to the next model in `model:`
  logprobs: yes               # how likely each word was; the answer is the same
tool-tries-at-most: 3         # a tool that keeps failing, counting the first
```

`the-model-picks` lets the model think as much as it judges the question needs,
and a model with fewer levels gets the nearest one it has — the run says so.
`thinking-at-most:` is read only beside a `thinking:` that is not `none`
(`loader/a-thinking-budget-with-no-thinking`), and it comes out of `max-tokens:`,
so a budget as large as the answer is warned about
(`loader/thinking-that-leaves-no-room-to-answer`). `call-times-out-after:` bounds
one call and not the run; longer than `limits.runs-for-at-most:` — or
`finishes-within:` where that is not written — the run stops first
(`loader/a-call-allowed-longer-than-its-run`). A tool that fails is handed back to
the model `tool-tries-at-most:` times in a row (2 when it is left out) before the
failure is its answer and the run goes on.

## When a conversation gets long

A context policy tidies at a share of what the model holds (`when-full:`), at a
length that is the same on every model (`when-longer-than: 24k`), or at
whichever of the two comes first. With a length alone `when-full:` still stands
at its default, so a conversation is never let past what the model holds.

```yaml title="context-policies/long-threads.yaml — two new moves"
when-longer-than: 24k
then:
  - what: quote-older               # keeps, word for word, what bears on the latest messages
  - what: summarise-older
    folds-into: a-summary-each-time # or one-summary, the default
```

`quote-older` calls no model. `folds-into:` is read only on `summarise-older`,
and is refused anywhere else (`loader/a-fold-on-a-step-that-folds-nothing`).

## How it is served to everybody at once

```yaml title="agents/desk/agent.yaml — what the runtime that serves it keeps"
serving:
  runs-at-once-at-most: 8     # every caller together; one past it waits its turn
  kept-ready-for: 2           # at most runs-at-once-at-most
  grows-with-demand: yes      # up to runs-at-once-at-most
  runs-per-minute-at-most: 120
  streams-the-answer: no
```

Nothing here changes what one run does, and leaving it out leaves the runtime to
decide. Ready for more than it may run is refused
(`loader/ready-for-more-than-it-may-run`); room to grow with no ceiling to grow
to, or already at it, is warned about (`loader/room-to-grow-that-is-not-there`);
and a streamed answer that `answers-with:` a shape or is `checked-by:` rules is
warned about, because what was read before the check may still be asked for
again (`loader/a-streamed-answer-read-before-it-is-checked`). `limits.at-once-at-most:`
on an agent is refused, and its fix names `serving.runs-at-once-at-most:`.

## What other agents read about it

`pact card` publishes what an agent `uses:` and its `team:` as its skills. A
`card:` says the rest, and its own skills replace those:

```yaml title="agents/desk/agent.yaml — an A2A card written out"
card:
  skills:
    triage:                   # the id a caller asks for it by
      name: Triage a ticket
      description: Says how urgent a ticket is and who should take it.
      tags: [support]
      examples: [How urgent is ticket 4411?]
      takes: [text/plain]
      gives: [application/json]
  made-by: { organisation: Example Support, website: https://support.example.com }
  documentation: https://support.example.com/desk
  icon: https://support.example.com/desk.png
```

The addresses are published as written and never fetched, so they are not held
to `allow-egress:`.

## A setting the model would throw away is refused

Not every model takes every setting. In the code PACT runs on, OpenAI's models
are never sent `top-k`, GPT-5.x drops `temperature` and `top-p` while it reasons
(and GPT-5.5 reasons unless told not to), and Claude Opus 5 drops all three. Each
catalogue row records which settings its model ignores — `call-times-out-after`,
`thinking-at-most` and `logprobs` among them — so this is refused where you wrote
it:

```text
error: `desk` sets `temperature:`, and 'gpt-5.5' takes no notice of it while it is
thinking — which it does here, so the run would use the model's own temperature
and nothing would say so.
  fix: Write `thinking: none` under `settings:` to keep `temperature:` …
```

## How `accept-when:` lines are decided

One comparison per line, and every line has to hold — there is no `&&` to learn.
What a line may name is closed and each name has a unit:

| Name | Unit | Known |
|---|---|---|
| a benchmark — `mmlu`, `gsm8k`, `humaneval`, `terminal-bench`, `swe-bench-verified`, … | out of 100 (`81` and `81%` mean the same) | before anything runs |
| a metric of your suite, by its `name:` — any DeepEval metric, a G-Eval in your words | a share: `0.8` or `80%`; `.score` is the mean, `.pass-rate` the share of cases over its own bar | after the model runs your cases |
| `pass-rate`, `cost` | a share; money in USD | after |
| `input-price`, `output-price` (per million tokens), `context-window`, `first-words-within` | money, size, time | before |

A figure nobody recorded never holds: a model with no MMLU score is not accepted
by `mmlu.score > 50`, and the refusal says so. `cost > 0.05` is refused too —
write the currency, `cost < 0.05 USD`.

## Where benchmark figures come from

The model catalogue declares the benchmarks by name, with their aliases (`MMLU`
and `mmlu` are one score) and how each is measured: DeepEval runs eleven of them
(`runs: deepeval:MMLU`), and the rest — Terminal-Bench, SWE-bench Verified, GPQA,
MMMU — come from their own harness or a published table. Every figure a row
records carries where it came from.

In Bud Agent Flow, `budflow benchmark record` writes a figure with its source,
`budflow benchmark run` measures a DeepEval benchmark against a model you serve,
and `budflow choose-model --candidate URL#MODEL …` runs your suite on each
candidate and picks by `accept-when:` and `prefer:`.
