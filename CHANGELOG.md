# Changelog

What changed in PACT, newest first. Each entry says what an author can now write, or what now
holds that did not; the commits are listed under it for whoever wants the detail.

## 2026-12 — P26: a policy a runtime can build from the file (15 December)

A policy file could say only part of what a runtime's own policy holds: rules on a tool call that ask,
refuse or tell. A runtime's policy also lets things through on purpose, hides values, acts at any
moment of a run, looks for things in what is said, weighs its rules against each other and switches
them off, and its escalation belongs to each agent it covers, not to the policy. A tree exported from
such a runtime lost all of that, and the runtime could not build the policy again from the file.

### What an author can write now

- **`allow:` and `hide-values:`** beside `ask-a-person:`, `refuse:` and `tell-a-person:`, and
  **`when-rules-conflict: deny-wins | highest-priority | allow-wins | most-specific`** on the policy.
- **A rule in a runtime's own words**: `name:`, `patterns:` (the runtime's tool names, `*` and a
  trailing `*` allowed, carried as written), `detects:` (a thing PACT recognises or a `detectors:`
  entry), `runs-at: [run-start, model-input, model-output, tool-call, tool-result, run-end]`,
  `priority:` (50 when unwritten) and `enabled:`.
- **`policy-settings.<policy>.asks: <question>`**: who is asked, how many must agree and whether a
  yes is remembered, for that agent. **`remember-approval:`** is now a question's line, and
  **`asked-of: [the-caller-by-voice]`** names the person on a voice call.
- **`scanner:` and `level: probe | rule`** on a detector the runtime keeps, so `alias:` finds the
  right entry of a catalogue that has both.

### What holds now

- **Master's shape is unchanged.** A rule writing none of the new lines still needs `when:`,
  `because:` and (to ask or tell) `question:` — held by `budrules.rs` instead of the schema, which is
  why `schema-fields.txt` shows those three as optional. A rule in a runtime's words needs `patterns:`
  or `detects:`, names calls only at `tool-call` / `tool-result`, writes `runs-at:` when it only
  detects, and names no `question:` (`loader/a-rule-that-checks-nothing`,
  `loader/patterns-outside-a-call`, `loader/detects-with-no-moment`,
  `loader/a-question-on-a-runtime-rule`, `loader/two-rules-one-name`, `loader/not-a-detector`).
- **`the-caller-by-voice` answers alone, once, on an agent with `voice:`**
  (`loader/the-caller-with-company`, `loader/a-caller-with-no-voice`).
- **A question named only by `policy-settings.<policy>.asks` leaves silence to the runtime**, as a
  workflow stage's `nobody-answered:` exit does, so it needs no `if-nobody-answers:`.
- **Removed, both branch-only (P21, P24):** a rule's `about:` (now `runs-at: [tool-result]`), a
  policy's `asks:` (now each agent's `policy-settings.<policy>.asks`) and
  `policy-settings.<policy>.remember-approval` (now the question's). The worked example's
  `refund-desk` moved its `remember-approval: no` to `questions/is-this-ok.yaml`; that tree's digest
  and golden document moved with it, and no other tree's did.
- **The Bud adapter** builds each Bud policy from the file and writes each Bud policy back as one
  policy file; patterns, detectors (by alias, scanner and level), stages, priorities and switched-off
  rules make the round trip. The wait (`answer-within:`) and what silence does are Bud's and are
  listed as Can't convert.

## 2026-12 — a turn can carry the file itself (12 December)

A turn could attach only a run input by name, so a worked example that shows the model a picture or
a document had nothing to write the picture or the document with, and every host dropped it.

### What an author can write now

- **`attaches: [{image: https://…/photo.png}, {image: "data:image/png;base64,…"}, {document: https://…/invoice.pdf}]`**
  on a `user` turn, beside `run-inputs.<name>`: an `http(s)://` address or a base64 `data:` URI, an
  image's type `image/…` and a document's `application/pdf` or `text/…`. An eval case's turns take the
  same entries.

### What holds now

- **Only the person's turn carries a file** (`loader/an-attachment-on-a-turn-that-cannot-carry-one`),
  and a value that is no address or data URI of its kind is refused
  (`loader/an-attachment-that-is-not-a-file`; `turns.rs`).
- **The Pydantic AI lowering sends the file** — `ImageUrl` or `DocumentUrl` for an address,
  `BinaryContent` for a data URI (`pydantic_ai_turns.py`).

## 2026-12 — a voice agent says how long a caller is kept on hold (12 December)

A voice agent can come to wait for an answer its caller cannot give out loud: an approval somebody
else gives, or a question with several parts. The line stays open meanwhile, and nothing said how
long. On a phone line every minute of it is paid for, and a caller hearing nothing hangs up without
knowing why.

### What an author can write now

- **`holds-the-line-for: 5m`** in `voice:`: how long a caller is kept on hold while the agent waits
  for such an answer, counted from the last reply the caller heard. Past it the agent says it is
  ending the call and why, and hangs up. The wait is not cancelled: the approval or question keeps
  its own `answer-within:`, and its answer continues the work in writing. Left out, the runtime
  decides.

### What holds now

- **The bound reaches the host.** `pact_adapters.voice.plan_for` carries it as
  `VoicePlan.holds_the_line_for`, in seconds, on every plan, including one PACT could not make
  (`tests/test_a_desk_that_listens_reads_and_chooses.py`); the listening desk's tree writes it.

## 2026-12 — an agent that answers in words on running out is read as having answered (12 December)

`when-it-runs-out: answer-with-what-it-has` makes one more request with no tools and hands its
reply back as the run's answer. A host that runs agents for a cell or a workflow
(`cells.callers_of`) hands that answer back as `RanOut`, so the stage says `ended: ran-out` and goes
on with it. It did so only when the answer had fields: an agent with no `answers-with:` answers in
`RunResult.output` alone, its `answer` is empty, and the host read it as an agent that did not answer
and failed the call (issue #58). An empty `answer` is also what a closing reply its checks refused
leaves, so the run could not say which it was.

### What holds now

- **The run says it answered on running out.** `RunResult.answered_on_running_out` is set only when
  the closing reply of an `answer-with-what-it-has` ceiling was handed back as the answer; it stays
  false for a run that did not run out and for a closing reply its checks or a rule refused
  (`adapters/python/src/pact_adapters/harness.py`).
- **A called agent that answered on running out ran out, with its answer.** `callers_of` reads that
  field, so an agent that answers in words comes back as `RanOut({"answer": <its reply>})`, as one
  that answers with fields comes back as `RanOut(<its fields>)`; an agent that stops and says so, or
  whose closing reply never fits, still did not answer
  (`adapters/python/tests/test_an_agent_that_answers_on_running_out_is_read_as_ran_out.py`).

## 2026-12 — a figure written as a list fills a list (12 December)

`values.<name>` with no `shape:` is held to the place it is bound (`loader/a-call-that-does-not-fit`,
from PACT Core). The check read every such figure as one figure, so a figure written as a list was
refused wherever a list goes: `value: []` bound into a `list of text, optional` answer, and
`value: [healthcare, logistics]` bound into a call that takes `list of text`, were both refused as
"one figure", although each is exactly what the place takes. Bud Agent Flow's corpus has three trees
that write one (a recovery round's `nobody`, a lead scorer's `target-industries`, an SMS desk's
`health-words`).

### What holds now

- **A figure is read by how it is written.** Into `list of <shape>`, a figure written as a list fits
  when each of its items fits `<shape>` by the same reading; a single word still does not. Into a
  shape with parts, a single word or a list is refused and a figure written as a map is left to the
  run. Into `one of a, b`, the figure must still be one of them (`a_figure_cannot_be`,
  `crates/pact-loader/src/bindings.rs`).

## 2026-12 — an agent reached over A2A says what happens while it works (11 December)

An A2A task does not always end in one exchange: the remote agent can answer `input-required` (it
asks something back before it can go on) or `submitted`/`working` (it took the task and is not
done). No line said what a client does then, so a client could only treat both as a failure, or
wait with nobody named to answer and no ceiling.

### What an author can write now

- **`asks-back: what-does-booker-need`** on a `resource-kind: a2a-agent` resource: the question put
  to a person when that agent asks back, with that question's own `asked-of:`, `answer-within:` and
  `if-nobody-answers:`. Left out, a task that asks back ends the call, saying what the agent asked.
- **`checks-again-after: 30s`, `waits-at-most: 2h` and `when-it-runs-out: stop-and-say-so`** on the
  same resource: how long to wait before reading again a task the agent has not finished (the run is
  parked in between), how long it may go on in all, and what happens then (`stop-and-say-so`,
  `ask-a-person` or `answer-with-what-it-has`). The three are written together or not at all; there
  is no default.

### What holds now

- **The four lines are an agent's reached over A2A.** On an `mcp-server` or a `sandbox` they are
  refused by `loader/a-line-only-a-remote-agent-has` (`crates/pact-loader/src/remote.rs`).
- **Asking back is a wait with its own reason.** `pact waits` lists it as `x-input-required`, and
  `suspension.PauseRule.from_document` reads its rule off the question `asks-back:` names
  (`remote_agents_asking_back`), so a runtime that calls remote agents parks with an audience and a
  deadline (`tests/test_a_remote_agent_that_asks_back_has_a_question.py`). The reference harness has
  no A2A step client, so it keeps the named difference `remote-agents` and never parks under this
  reason itself.

## 2026-12 — a `typescript` program has a body contract (11 December)

`engine: typescript` was a legal declaration with no contract: `pact_adapters.programs` said "no
contract yet; a host that runs one says how", so two hosts could run one body two ways and the trace
stopped being the portability oracle for it.

### What holds now

- **The body contract for `typescript`** (`pact_adapters.programs`): one `.ts` file in the body
  folder (or `main.ts`), an ES module whose types erase without changing it, importing only its own
  body's files by relative `.ts` paths; its default export is called once with `inputs`, keyed by
  the program's `takes:` names, and what it returns (or what its promise settles to) is the answer.
- **A conformance case per engine a host may supply.** `tests/trees/a-desk-whose-programs-run`
  carries `days-left`, a `typescript` program behind the desk tool's new `left` action, its room
  hosts `typescript`, and `tests/conformance/programs.json` holds two of its answers beside the
  `python` and `wasm` ones (`tests/test_a_program_carries_what_a_runner_needs.py`).

## 2026-12 — a long prompt is billed at its own price (8 December)

Some providers charge more for a long prompt: Anthropic bills Claude Haiku 5.5 at 0.10 USD per
million input tokens up to a 100,000-token prompt and 0.50 USD above it, and OpenAI bills gpt-5.4 at
2.50 USD up to 272,000 tokens and 5.00 USD above. `cost:` held one price per direction, so such a
row under-billed every long call or over-billed every short one.

### What an author can write now

- **`cost: { long-prompt: { above-tokens: 100000, input-per-mtok: 0.50 USD, output-per-mtok: 2.50 USD } }`**
  beside the base prices, with optional `cache-read-per-mtok` and `cache-write-per-mtok`. A call
  whose prompt (plain input plus cache reads and writes) is longer than `above-tokens` is billed
  wholly at the tier's prices; a tier's cache price left out is the tier's input price.

### What holds now

- **A long call is billed at the tier.** `ModelEntry.long_prompt` carries a `PriceTier`, and
  `Catalogue.price_of` picks it by the call's prompt length; an `unknown` tier price leaves a long
  call unpriced (`tests/test_a_long_prompt_is_billed_at_its_tier.py`).
- **One currency per row, tier included** (`currency.rs`).
- **Catalogue rows** for `claude-opus-5-5`, `claude-sonnet-5-5` and `claude-haiku-5-5` with their
  cache prices and Haiku's tier. `gpt-5.4` stays unpriced: the adapter tests that need a shipped
  hosted row nobody priced bind it. The Anthropic transport binds the cheapest row it serves when the
  author pins none, which is now `claude-haiku-5-5`.

## 2026-12 — a cached prompt is billed at the cache price (8 December)

A provider that serves part of a prompt from its prompt cache bills those tokens at its own cache
prices: Anthropic charges a cache read at a tenth of the input price and a cache write at a quarter
more. `cost:` held one input price, so the Anthropic transport, which priced `input_tokens` alone,
dropped every cached token from the bill (Anthropic counts them apart), and the OpenAI Agents
transport charged a cache read at the full input price (OpenAI counts them inside `input_tokens`).

### What an author can write now

- **`cost: { cache-read-per-mtok: 0.10 USD, cache-write-per-mtok: 1.25 USD }`** beside the input and
  output prices. Left out, cached tokens are billed at `input-per-mtok`; written `unknown`, a call
  that used that kind of cache token has no price, as a row with an `unknown` output has none.

### What holds now

- **Each kind of prompt token is billed at its own price.** `Catalogue.price_of` and
  `resolve.price_of` take `cache_read_tokens` and `cache_write_tokens`, `ModelEntry` carries
  `cache_read_cost` and `cache_write_cost`, and the Anthropic and OpenAI Agents transports pass the
  counts their SDKs report (`tests/test_a_cached_prompt_is_billed_at_the_cache_price.py`).
- **One currency per row.** A row whose cache price names another currency than its input and
  output makes no currency spendable in the currency check (`currency.rs`).

## 2026-12 — the stage after a forked one reads every attempt whole (5 December)

When a run left a stage that writes `forks: yes`, the next stage read the attempts' answers through
`quoted`, which cuts a value at `SHOW_LIMIT` (200 characters), the bound on what a person is shown.
A settling stage therefore read each longer answer cut short. On a staff-desk agent whose attempts
answered with figures, citations and a second part past the cut, the settling step said it would
look the figures up again instead of settling them.

### What holds now

- **Forked answers are quoted whole.** `quoted(value, whole=True)` neutralises control characters
  and double quotes as before, without the cut; the harness quotes each forked answer that way
  (`tests/test_forks_stops_and_a_growing_each.py`). Values shown to a person keep the cut.

## 2026-12 — an `each` starts no queued item once its join has its answer (3 December)

An `each` with `at-once-at-most:` queued its items on a gate. When an item ended, the gate let the
next one in as soon as the ended item released it, before the join had read the end and seen its
`waits-for:` met, so items past the answer still ran (all three of a three-item `each` under
`the-first-good-answer` and `at-once-at-most: 1`).

### What holds now

- **The join starts the items.** `_Run.branches` takes the work as callables and an `at_once`
  bound, starts that many, and starts the next only after it took the one that ended and its rule
  is not met (`tests/test_forks_stops_and_a_growing_each.py`). `together` goes through the same
  join with no bound.
## 2026-12 — a growing `each` takes what the requests that joined the run bring (2 December)

A port's `if-still-running: join` "hands it to the open run (… or it becomes the latest update)",
and the loader reads `latest-update.` as what an event changes, but the reference runtime had no
`latest-update` and no way for a host to hand a run the requests that joined it. A growing `each`
grew only when the host mutated the very list it had passed as the input, which no other runtime
can do and which does not survive a restart.

### What holds now

- **`latest-update.` reads the requests that joined the run.** `run_workflow(..., heard=)` takes
  the host's `Heard` callback, which answers every request that joined so far, oldest first. An
  `each` whose `over:` reads `latest-update.` lays each request it has not seen over the input in
  turn, field by field, and takes the new items of every list that leaves, so two requests that
  joined between looks both bring theirs; a request that brings no fields changes nothing. It looks
  when it starts and, with `keeps-taking: yes`, each time an item ends
  (`tests/test_forks_stops_and_a_growing_each.py`).
- **`examples/kernel/work-queue` grows through a port.** Its `each` reads `latest-update.tasks`, and
  a `tasks` port with `if-still-running: join` hands more tasks to the open run
  (`tests/test_the_shipped_work_queue_runs.py`).

## 2026-12 — P25: what a typical call looks like (2 December)

Whatever serves a model sizes it for a typical call: how much goes in, how much comes back, how
many are going at once. An agent said only what may happen (`runs-at-once-at-most:`,
`max-tokens:`), never what usually does, so a host that sizes its deployments had to guess, and
whatever it was sized for was lost on the way out.

### What an author can now write

- **`serving:`** takes **`typical-input:`** and **`typical-output:`** (sizes, counted the way the
  model counts them) and **`typical-at-once:`** (how many calls usually go at once). They are what
  the model is sized for, not limits.

### What now holds

- `loader/usually-more-at-once-than-it-may-run` *(warning)*: `typical-at-once:` above
  `runs-at-once-at-most:`.
- `loader/a-typical-answer-longer-than-it-may-be` *(warning)*: `typical-output:` above
  `settings.max-tokens:`.
- `loader/a-typical-call-bigger-than-the-model-holds` *(warning)*: `typical-input:` above the
  `context-window` of the model the agent runs on. A window nobody published holds nothing against it.

## 2026-12 — P24: how an agent is called, served, published and talked to (1 December)

A host that runs agents for many callers keeps per agent how hard its model thinks and for how
long, how long one call may take, how many runs go at once, what its A2A card says, how a voice
call opens and ends, which arrivals start one run, when a conversation is over, and what a
request must satisfy before any work starts. None of it had a line in a tree, so each was lost
on the way out of such a host and back. The same host keeps governance PACT had no words for:
policies that refuse or tell rather than ask, rules held by the runtime under a name, and rules
that act on what a message or an answer carries.

### What an author can now write

- **`settings:`**: `thinking:` takes **`minimal`**, **`very-high`** and **`the-model-picks`**
  beside `none`, `low`, `medium` and `high` (every word but `none` thinks); **`thinking-at-most:`**
  (a size, out of `max-tokens:`), **`call-times-out-after:`** (one call; a failed call goes to
  the next model in `model:`) and **`logprobs:`**. A catalogue row's `ignores:` and
  `ignores-while-thinking:` take the three new keys.
- **`tool-tries-at-most:`** on an agent: how many times in a row a failing tool is tried,
  counting the first, before its failure is its answer (2 when unwritten).
- **`serving:`** on an agent — `runs-at-once-at-most`, `kept-ready-for`, `grows-with-demand`,
  `runs-per-minute-at-most`, `streams-the-answer` — how the runtime serves it to every caller
  together. Nothing in it changes one run.
- **`card:`** on an agent — `skills:` keyed by id (`name`, `description`, `tags`, `examples`,
  `takes`, `gives`), `made-by: {organisation, website}`, `documentation`, `icon` — which
  `pact card` publishes as the A2A card's skills, `provider`, `documentationUrl` and
  `iconUrl`. No line on it is an address `allow-egress:` holds.
- **`checks-what-it-is-sent:`** on an agent (the rule shapes of `checked-by:`), and
  **`about:`** on a rule: the one line of the answer, or of what is sent, the rule reads.
- On a **port**: `same-conversation-when:` takes **`event.<path>`**; **`conversation-ends-after:`**;
  and, on a port that answers an agent, **`gathers: {arrivals, within, if-some-never-come}`**.
- On a **context policy**: **`when-longer-than:`** (a size, the same on every model; with
  `when-full:` whichever comes first); a step **`what: quote-older`**; and **`folds-into:`**
  (`one-summary`, `a-summary-each-time`) on `summarise-older`.
- On **`voice:`**: `hears-with:` and `speaks-with:` may be **`{id, alias}`**; **`speaks-at`**,
  **`opens-with`**, **`speaking-style`** (both with the agent's holes), **`speaks-field`**,
  **`hangs-up-after`**, **`calls-last-at-most`** and **`settings`** (the speaking runtime's own
  words).
- **`description:`** on a policy, and an address on `resource.endpoint:` as well as a name.
- **Governance.** `policy:` on an agent is a **list** (a bare name still loads). A policy may
  **`refuse:`** a call (`when`, `because`: the model is told why and the run goes on) or
  **`tell-a-person:`** about one (a question nobody waits for); each rule, and each
  `ask-a-person:` rule, takes **`about: the-call | what-it-answered`** and **`applies-when:`**
  (conditions on the run, as `policy-settings` writes them). A policy or a detector may be
  **`provided-by: the-runtime`** under its `alias:` — a policy then writes no rules and may say
  what it **`asks:`**; a detector then has no `looks-like:`. An interceptor **`may:`**
  `refuse-the-call`, `ask-a-person` and `tell-a-person`, with the sentences `if anything looks
  like <thing>, stop and say "…"` / `refuse the call and tell the model "…"` / `put <question>
  to a person and wait` / `… and carry on`, and takes **`applies-when:`**. A tool whose server is
  a `host-tool` is guarded whole by `tool: <name>`.

### What holds now

- `loader/rules-the-runtime-keeps`, `loader/a-line-only-the-runtime-reads`,
  `loader/patterns-the-runtime-keeps` and `loader/a-detector-that-recognises-nothing`;
  `loader/no-such-action-to-guard` on a host tool named with an action; the warning
  `loader/nobody-waits-for-this` on a question only told; every approval and condition check on
  `refuse:` and `tell-a-person:` as on `ask-a-person:`; a refused way out counts as guarded for
  the leak check. The Python runtime carries out a refusal at `step.tool.before` (the call is not
  made) and at `step.tool.completed` (the answer is not shown), and says an interceptor's ask or
  tell in `unenforced` rather than skipping it. The language reader takes `…: tell <question>,
  because …` and `…: refuse, because …`.
- `loader/a-thinking-budget-with-no-thinking`, and the warnings
  `loader/thinking-that-leaves-no-room-to-answer` and `loader/a-call-allowed-longer-than-its-run`
  (`settings.rs`).
- `loader/ready-for-more-than-it-may-run`, and the warnings
  `loader/room-to-grow-that-is-not-there` and `loader/a-streamed-answer-read-before-it-is-checked`
  (`serving.rs`); `limits.at-once-at-most:` on an agent is refused with a fix naming
  `serving.runs-at-once-at-most:` (`waits.rs`).
- `loader/a-rule-about-a-line-it-does-not-have`, `loader/about-a-line-nothing-names` and
  `loader/an-input-rule-about-what-has-not-happened` (`fieldrules.rs`).
- `loader/gathers-what-never-arrives`, `loader/a-gathering-on-a-workflows-port`, and the warnings
  `loader/a-gathering-that-outlasts-its-conversation` and
  `loader/a-repeat-ignored-after-its-conversation-ended` (`arrivals.rs`);
  `loader/nothing-arrives-at-a-timer` holds `gathers:`, `conversation-ends-after:` and an
  `event.` key too, and `loader/a-conversation-said-in-words` reads no `event.` key (`ports.rs`).
- `loader/a-fold-on-a-step-that-folds-nothing` (`tidying.rs`).
- `loader/speaks-a-line-it-does-not-answer-with`; `loader/a-voice-nobody-hears` is quiet under
  `pipeline: transcribe-think-speak`; `{id, alias}` on `hears-with:`/`speaks-with:` is held to
  the model's kind, its voices and `allow-egress:` as the id alone is (`voice.rs`, `egress.rs`).
- The harness refuses a request that breaks a `checks-what-it-is-sent:` rule before the first
  model call (`halted: refused-at-the-door`, the rule's `because:` as the output), and a rule's
  `about:` reads one line (`evals.first_broken`). `ir.AgentSpec` carries `serving`, `card`,
  `tool_tries_at_most` and `checks_what_it_is_sent`; `ir.PortSpec` `conversation_ends_after` and
  `gathers`; `VoicePlan` the voice lines; `ContextPolicy` `when_longer_than` and each step's
  `folds_into`. Pydantic AI takes `call-times-out-after` as `timeout` and `very-high` and
  `the-model-picks` as `xhigh` and `True`, and its thinking levels come back exactly; OpenAI
  Agents takes `very-high` as `xhigh` and reports `the-model-picks`. Bud's table has a row for
  every new field (`an_agent_says_how_its_model_is_called_and_how_it_is_served.rs`,
  `a_port_gathers_and_a_conversation_ends.rs`, `a_rule_reads_one_line_and_what_is_sent_is_checked.rs`,
  `tidying_says_how_long_and_what_it_folds_into.rs`, `a_voice_agent_says_how_a_call_goes.rs`,
  `test_an_agent_says_how_it_is_served.py`, `test_a_tidy_quotes_or_folds.py`).

## 2026-11 — an agent says how each rule that covers it is applied to it (29 November)

A policy and an interceptor say what they hold; how hard, for whose runs and under which
conditions they hold for one agent had nowhere to be written, so a runtime that binds a rule
per agent — enforcing for one, only watching for another, only for people and not for other
agents — lost all of it on the way out and back.

### What an author can now write

- **`policy-settings:`** on an agent, keyed by the name of a policy or interceptor that covers
  it (the one `policy:` names, one in `interceptors:`, or one that `applies-to: every-agent`),
  each with **`mode:`** (`enforce`, `observe`, `off`), **`callers:`** (`end-users`, `agents`,
  `events`), **`when:`** (a list of `{fact, op, value, presence}` conditions on the run, in the
  runtime's own words, which it takes where it knows them and reports where it does not) and
  **`remember-approval:`**.

### What holds now

- **`loader/a-setting-for-a-rule-that-does-not-cover-it`**: a key naming a policy or interceptor
  that does not cover the agent, with the files that do (`policysettings.rs`). A key naming
  nothing is `schema/no-such-name`.
- The worked example writes an entry on every agent — `approvals` and `redact-card-numbers`
  through `every-agent`, `stop-runaway-refunds` on refund-desk — so its document and digest
  move. `ir.AgentSpec.policy_settings` reads them as `PolicySetting`s
  (`an_agent_says_how_each_rule_applies_to_it.rs`,
  `test_an_agent_says_how_each_rule_applies_to_it.py`).

## 2026-11 — a tool the runtime itself ships, and a locked room that says its size and what it may reach (29 November)

A runtime's own built-in tools — searching the web, fetching a page, keeping a plan, waiting for
work started elsewhere — had no kind: a tree could only name them in an `x-` key, which another
runtime reads as nothing. And a `sandbox` said which programs it could host and nothing about
how big it was, how long it lives or what its programs may reach.

### What an author can now write

- **`resource-kind: host-tool`**, with **`capability:`** (`web-search`, `web-fetch`,
  `planner`, `await`; required on a host tool) and **`settings:`**, the runtime's own words for
  how it sets the tool up, kept as written and checked by nothing here. A tool `connect:`s to
  it and writes no `actions:`.
- On a **`sandbox`**: **`size: {cpus, memory}`**, **`idle-timeout:`** (a length of time, or
  `never`) and **`network:`** — `off`, `open`, or `{mode: filtered, allow: [...], block:
  [...]}`. `text-or-group:` now reads a bare value as its group's first field checked as that
  field is, so `network: off` is held to `mode:`'s three words.

### What holds now

- `loader/a-line-of-another-kind` (a host tool's lines on another kind, a sandbox's elsewhere),
  `loader/actions-the-runtime-supplies`, `loader/not-a-length-of-time-or-never`,
  `loader/not-an-amount-of-memory`, `loader/a-room-with-no-processor`,
  `loader/a-filter-with-nothing-in-it` and `loader/a-list-only-a-filter-reads`
  (`crates/pact-loader/src/hosttools.rs`).
- **The boundary holds them:** under an `allow-egress:` that does not list `tools`, a
  `web-search` or `web-fetch` host tool and a sandbox whose network is not `off` are
  `loader/reaches-outside-the-box`, as a tool's outside address is.
- `ir.ResourceSpec` carries `capability`, `settings`, `size`, `idle_timeout`, `network`,
  `network_allow` and `network_block` (`a_tool_the_runtime_itself_ships.rs`,
  `test_a_tool_the_runtime_ships_is_read_as_written.py`).

## 2026-11 — a host's own name for what each entity stands for (29 November)

A host exporting its agents as a tree had nowhere to say which of its own records each entity
stood for — the deployment behind a model, the connection behind a resource, the policy behind
a policy file — so reading the tree back meant matching by guesswork, and any key it added was
refused as `schema/unknown-field`.

### What an author can now write

- **`alias:`** on an agent, a resource, a skill (in `SKILL.md`, beside `name:`), a policy, an
  interceptor and a port: the name the system that runs the tree gives what it stands for. Kept
  as written; PACT resolves nothing by it.
- **A `model:` entry written `{id, alias}`**: the same model as `id` alone, with the host's name
  for what serves it. A plain `model: <id>` means exactly what it meant. The new type
  `text-or-group:<group>` reads a bare entry as the group's first field (`model-pin.id`), so
  `names: pact:models` and `model-kind:` hold the long entry's id exactly as they hold a short
  one, and every reader of `model:` — the egress boundary, the catalogue's kinds, the settings a
  model drops, the grader check, `pact discover` — reads both through `pact_loader::pins`.
  `agent.model`'s declared type is now `list of text-or-group:model-pin`; every value it
  accepted it still accepts, to the same document and digest.

### What a runtime reads

- `pact show` keeps each entry as written: `agents.<key>.model[i]` is an id, or
  `{"id": …, "alias": …}`; `agents.<key>.alias`, `resources.<key>.alias`,
  `skills.<key>.alias`, `policies.<key>.alias`, `interceptors.<key>.alias`,
  `ports.<key>.alias`.
- `ir.AgentSpec.models` is the ids in order and `model_aliases` the `{id: alias}` map;
  `AgentSpec.alias`, `ResourceSpec.alias`, `SkillSpec.alias` and `PortSpec.alias` carry the
  rest. `pydantic_ai_skills` keeps a skill's `alias:` both ways
  (`a_host_names_what_each_entity_stands_for.rs`, `test_a_host_finds_its_own_names_again.py`).

## 2026-11 — a timer answering an agent names its zone, and the shipped question asks somebody who exists (29 November)

Four corrections that add no field.

### What holds now

- **`loader/a-time-with-no-zone` for every timer.** It was held only for a timer answering a
  workflow, so an agent's `every: Friday at 4pm` with no zone loaded clean and fired at 4pm
  wherever the runtime was. `examples/refund-desk/ports/weekly-review.yaml` and
  `examples/kernel/governed-change/ports/weekly-review.yaml` now say `in-time-zone:`, so both
  trees' documents and the worked example's digest move.
- **The redaction says what it does.** `spec/schema.yaml` called `redaction.yaml` what must
  never leave "inside a promoted case or a report"; it is hidden for every agent, at every
  moment of a run that carries values, and in those as well.
- **The shipped question asks `the-requester`.** `spec/questions/is-this-ok.yaml` (and
  `questions.LIBRARY`, its mirror) said `asked-of: [whoever-is-running-this]`, which is no word
  `asked-of:` has and was read as a team nobody belongs to. The worked example's own questions
  keep `support-leads`.
- **A skill's rules are counted when its body is a folder.** `content:` may be a folder of
  prose, and `loader/where-the-rules-are` read only a body written as one text, so a skill whose
  rules were split across files was said to hold none (`corrections_that_add_no_field.rs`).

## 2026-11 — a port says where work arrives, and what makes a conversation in words a runtime can bind (29 November)

`through:` named the system that carries a port and nothing said where in it work arrives,
what sort of system it is, or what it calls what arrives, so a runtime binding a port to one of
its own connections read all three out of `description:`. And on a port answering an agent,
`same-conversation-when:` was any sentence (`they are in the same thread`), which a person can
read and no runtime can group by.

### What an author can now write

- **`reached-in:`** — where in the `through:` system work arrives, as that system names it
  (`"#support"`, `support@`). It needs `through:`.
- **`category:`** — one of `chat`, `email`, `tickets`, `webhook`, `phone`, `monitoring`.
- **`arrives-as:`** — the system's own names for what arrives (`ticket.created`), on a
  conversation, an event or an inbound call.
- **`same-conversation-when:` in four words** on a port that answers an agent: `thread`,
  `channel`, `sender`, `direct-message`. A port answering a workflow still names fields of what
  arrives (WF-27).

### What holds now

- **`loader/nothing-arrives-at-a-timer`**: `arrives-as:` on a timer, which the clock starts.
- **`loader/a-conversation-said-in-words`** (a warning): an entry outside the four words on a
  port answering an agent, with the word to write when the sentence names one.
- `ir.PortSpec` carries `reached_in`, `category` and `arrives_as`; the worked example's Slack
  and email ports write all three and say `thread` (`a_port_says_where_work_arrives.rs`), so
  `examples/refund-desk`'s digest moves (`tests/conformance/digests.json`).

## 2026-11 — a skill keeps the Agent Skills keys, and is told when its name would not travel (29 November)

A PACT skill is the Agent Skills layout, a folder holding `SKILL.md`, and a `SKILL.md` written
for another runtime was refused here for the lines that runtime reads (`license:`,
`compatibility:`, `metadata:`, `allowed-tools:`), while `pact_adapters.pydantic_ai_skills`
dropped them on the way in. And a skill named `Refund Policy` loaded clean here and was refused
the first time it was handed to a runtime that finds skills by name.

### What an author can now write

- **`license:`, `compatibility:`, `metadata:` (a map of named values) and `allowed-tools:`** on
  a skill, kept as written. `allowed-tools:` is recorded and never a permission: what an agent
  may call is its `uses:`.
- `from_skills_directory` keeps the four keys and `skills_directory` writes them back, so they
  cross both ways (`test_skills_cross_as_a_directory.py`).

### What holds now

- **`loader/not-an-agent-skills-name`** (a warning): a skill whose name — `name:`, else its
  folder — is not 1 to 64 lowercase letters, digits and single hyphens with no hyphen at either
  end, with the nearest name that is (`a_skill_another_runtime_can_load.rs`).

## 2026-11 — what a host keeps of every field a tree writes (29 November)

A host importing PACT into its own records knows what it does with each field, and could not
know which fields a particular tree wrote — so the day PACT gained a field the host had never
heard of, a tree writing it lost it with nothing said.

### What a host can now ask

- **`pact check --target <table.yaml> [--json]`.** The table is the shape of
  `pydantic_ai_registry.yaml`: rows `<group>.<field>: {outcome: carried | mapped | loss, how}`
  under `fields:` (or at the top), anything else at the top the host's own. The check walks the
  loaded document through the specification and lists every field written — `{field, path,
  file, line, column, how, row}`, `row` holding the row's other keys as written — as carried,
  mapped or lost, per agent (the agent it is written in, or every agent that reaches its entry
  by name, by `applies-to: every-agent` or as the agent a port answers) and for the workspace.
  The walk goes into a field only when its row keeps it.
- **`silent_losses`**: every written field the table does not mention, with where it is and the
  agents it is about. A host's contract test asserts it is empty, so a new field fails the test.
- A row with no usable `outcome:` is refused (`target/not-an-outcome`); one naming no field is
  said once (`target/a-row-for-nothing`, a note). A silent loss changes no exit code.

`tests/targets/an-agent-registry.yaml` is such a table for `examples/refund-desk`
(`a_host_says_what_it_keeps_of_every_field.rs`); the contract is in
`site-docs/reference/cli.md`, "What a host keeps".

## 2026-11 — the problems a check found, as data (29 November)

A host standing between an author and PACT — a product that shows the problems in its own
screens, blocks on an error and marks the agent each one is about — could only read what
`pact check` found by parsing the rendered text, and those sentences are reworded whenever one
reads badly. No `Diagnostic` could be serialised, and `check` refused any option it did not
know, so there was no other way in.

### What a host can now read

- **`pact check --json PATH`** prints one object on stdout in place of its report:
  `{diagnostics: [{severity, rule, message, fix, file, line, column, related, agent}], errors,
  warnings, notes, egress, root}`. `file` is relative to `root` (the folder checked, or the
  workspace around an agent checked on its own); `line` and `column` are `null` for a folder;
  `agent` is the key of the agent the diagnostic is about, from `agents/<key>/…` or the agent's
  inline block, else `null`; `egress` is the boundary `pact check` states in words, for a
  workspace with no errors.
- **`show`, `waits` and `discover` take `--json` too.** Their stdout is byte for byte what it
  was, and their diagnostics go to stderr as one object of the same shape, every time.
  `discover` adds `skipped: [{root, because}]` and carries a skipped workspace's diagnostics.
- **A command that read nothing** (an unknown option, a path that is not there) is the same
  object with one `cli/…` error. Exit codes do not change.
- **`pact-import … --json`** reports what did not come across in the same shape:
  `import/left-out-with-no-note`, `import/cannot-come-across`, `import/not-understood` and
  `import/still-to-write`, each on the line of the source its key is written on.
- `Span`, `Severity`, `Related` and `Diagnostic` derive `Serialize`, and
  `Diagnostics::report` gives the flat form (`crates/pact-diag`).

The contract is in `site-docs/reference/cli.md`, "Diagnostics as data"
(`a_host_reads_the_problems_as_data.rs`, `test_an_import_reports_its_problems_as_data.py`).

## 2026-11 — a growing `each` joins by its teamwork, and a `stop` undoes what it stopped (22 November)

An `each` with `keeps-taking: yes` read none of its `teamwork:`: it waited for every item whatever
`waits-for:` said, and an item that failed ended the run even under `if-someone-fails: carry-on`.
And `does: stop` cancelled a run a `call` started without waiting for it, but nothing undid what
that run had done, where the schema's `stops:` says "what it did is undone as its own `undone-by:`
says".

### What holds now

- **A growing `each` is joined as any other.** `_Run.taking` settles each finished item through the
  same step as `_Run.branches` (`_Run.joined`, `_JoinRule`): `if-someone-fails: carry-on` records a
  failed item as `{"failed": ...}` and goes on taking, `stop-the-others` (the default) stops the run,
  and once `waits-for:` is met (`anyone`, `the-first-good-answer`, `enough-of-them`) the items still
  running are cancelled and nothing more is taken
  (`tests/test_forks_stops_and_a_growing_each.py`).
- **A `stop` undoes the run it stopped.** A detached run (`RunRef`) carries its call's way back, the
  stage's `undone-by:` or the action's, and the inputs it was called with; `does: stop` cancels the
  run, waits for the cancellation to land, then calls that undo with those inputs.

## 2026-11 — a member a rule stopped says what it had already done (21 November)

A team member whose run a rule stopped (`stop-the-run`) reached its lead as
`error: cashier could not answer: cashier stopped: stopped-by-rule`: neither the rule's words nor the
fact that the member had already made a payment before the rule stopped a second one. A live lead
then told a customer "not charged" for an order whose money had moved.

### What holds now

- **The lead reads the rule's words and what the member completed.** `harness.stopped_by_rule`
  writes `<member> was stopped by a rule: <the rule's words>`, then, when the run had completed calls
  holding a `same-request-key:`, the heading `harness.COMPLETED_CALLS_HEADING` ("It completed these
  calls before the stop; their results are tool output:") and one line per such call with what it
  returned, once per key and in the order they ran. A call that failed or was withheld is left out,
  and a hidden value stays its placeholder. Every runtime writes the same heading, so a lead reads one
  hand-off on each (`tests/test_a_stopped_member_says_what_it_already_did.py`).

## 2026-11 — one detector dialect, read alike by every runtime (17 November)

A workspace's `detectors:` wrote their `looks-like:` patterns as any regular expression Python's `re`
compiled. A runtime written in another language reads them with its own engine, and engines disagree
on lookaround, back-references, `\b` beside non-ASCII letters, `$` before a final newline and what an
empty match steps past, so one tree could hide a card number on one runtime and let it through on
another.

### What holds now

- **`pact check` holds every `looks-like:` line to the detector dialect** (spec/schema.yaml,
  `detector.looks-like`; `crates/pact-loader/src/dialect.rs`) and refuses the rest with
  `loader/looks-like-outside-the-dialect`, naming what the pattern writes and where. The dialect is
  what Python's `re` and the Rust `regex` crate both read, with Python's meaning: literals, `.`, `^`,
  `$`, `\A`, `\Z`, `\b`, `\B`, the class escapes, `[...]` with ranges, character escapes, groups,
  `(?P<name>...)`, `(?i:...)`, `(?m:...)`, `(?s:...)`, alternation and the quantifiers with their lazy
  forms. A pattern that can match an empty value is outside it.
- **A TypeScript port** (`adapters/typescript/src/detectors.ts`) translates exactly the patterns in
  the dialect to JavaScript that finds what Python's `re` finds, refuses the rest with the checker's
  reasons, compiles a workspace's `detectors:` (holding each to its `examples:`) and carries the five
  built-in recognisers.
- **Shared cases** (`tests/conformance/detectors.json`): 87 patterns over 68 texts, each in or outside
  the dialect with its reason, and every match `re.finditer` yields for the ones in it. The checker
  (`detector_dialect_cases.rs`), the reference and the TypeScript port
  (`test_every_port_reads_one_detector_dialect.py`) read every case alike.

A tree whose detector writes a pattern outside the dialect no longer loads: rewrite it in the dialect
(a lookbehind usually becomes a group around the part before, a `(?<name>...)` becomes
`(?P<name>...)`).

## 2026-11 — a catalogue row says what a model needs of the machine that runs it (17 November)

A runtime choosing among models served on its own machine could not tell whether the machine could
hold one: a row said where a model was served and what it cost, never how big it was or how much
memory it took, so a local row the machine could not load was bound and failed on its first call.

### What an author can now write

- **`size:`** — a figure: how many parameters the model has, as a count (`7.6B`, `405B`, `500M`),
  with its provenance, or `unknown`.
- **`requires: {memory, accelerator}`** — `memory:` is a figure: how much memory loading and running
  the model as served takes (`4.7 GB`, `9 GiB`); `accelerator: gpu` says it runs only on an
  accelerator, so `memory:` is the accelerator's memory.

### What holds now

- **A runtime that knows its machine leaves out a model served on that machine alone that the
  machine cannot hold**, with a sentence: *"needs 9 GB of memory, and this machine has 8 GB"*, *"runs
  only on an accelerator, and this machine has none"*. A row with no figure, a machine figure the
  runtime does not know, and a row some runtime serves elsewhere are never left out for it. The
  reference reads the machine's memory when it scores (`pact_adapters.machine.this_machine`); it does
  not know an accelerator, so it decides nothing on one.
- **The checker refuses a figure no runtime could read**, where it is written:
  `loader/a-parameter-count-that-does-not-read` and `loader/a-memory-figure-that-does-not-read` (a
  bare `8` could be bytes or gigabytes).
- `spec/hardware-fit.yaml` holds the readings and the decisions; the Rust checker reads its value
  sections and the Python resolver all of it. The shipped rows record no `size:` or `requires:` yet:
  each figure needs a source somebody else can follow.

## 2026-11 — a metric a model is held to is taken on every case, and `prefer:` says what "best" means (16 November)

### What holds now

- **A metric an `accept-when:` line reads is taken on every case.** A case stops at its first failed
  rule, so `refund-tone.score >= 0.8` was held to the mean over only the cases a model got past their
  first failure — an easier subset, which favoured the model that failed more. The reference now
  takes each metric an `accept-when:` line names on every case, a failed one included (the case still
  fails, for the reason it failed before); `<metric>.score`, `<metric>.pass-rate` and
  `<metric>.cases` are over the whole suite. Any other metric still stops at the first failure, so a
  suite nobody holds a model to costs no more grading than before.
- **`best-on-the-evals` is the largest share of the suite's cases passed**, the cheaper of two that
  passed the same share. The help said "the highest score", which could be read as a metric's mean.
- **`prefer:` chooses only when `model:` is left out.** A named `model:` is used as named; the help
  now says so.
- **`cost` is what the agent's own calls spent per case**, not what grading them cost; the help now
  says so.

## 2026-11 — a benchmark named in any script, a figure recorded under an alias, and DeepEval's ARC challenge set (16 November)

### What holds now

- **An `accept-when:` name is everything before the comparison, in both ports.** The Python reader
  took only `[A-Za-z0-9 _.()+-]`, so `τ-bench.score > 50` — an alias the catalogue publishes for
  tau-bench — was not a comparison there while the checker read it. `spec/accept-when.yaml` gains the
  row, and `> 50` (no name at all) as a refused one.
- **`benchmarks.record` writes a figure under the row's own id.** Recorded under an alias
  (`qwen2.5:7b-instruct`), it made a second workspace row beside the distribution's, and the
  catalogue, layered by id, offered both as candidates. It now finds the row the name answers to, in
  the workspace or the distribution, and writes there.
- **The shipped `arc` row runs the challenge set.** DeepEval's ARC runs the easy set unless told
  otherwise, so a figure measured for the row (`ARC-Challenge`) was the easy set's. The row now says
  `with: {mode: challenge}`, read into DeepEval's `ARCMode`.
- **The `deepeval` extra installs `datasets` and `pandas`.** DeepEval's benchmarks import them when
  they are built and its package declares neither, so a benchmark run failed on its first line.

## 2026-11 — a copied catalogue row says which row it copied, and check says when that row moves on (17 November)

Recording one benchmark figure for a shipped model copies the distribution's whole row into the
workspace's `models/catalog.yaml` first, because a workspace row replaces the shipped one whole. The
copy then kept the price, the window and the serving it was copied with, and when the distribution
corrected that row the workspace went on binding against the old facts with nothing said.

### What an author can now write

- **`copied-from: {digest}`** on a row of the workspace's own catalogue: `sha256:` and the hex
  digest of the distribution's row as it was copied (its JSON as `pact show` prints it, keys sorted,
  no spaces). `benchmarks.record` writes it whenever it copies a row.

### What holds now

- **`pact check` warns `loader/a-copied-row-behind-the-distribution`** when the distribution's row
  of that name (or alias) no longer has that digest, naming the fields where the copy and the
  shipped row now differ and giving the digest to write once they are reconciled; and when the
  distribution no longer has the row at all.
- `spec/copied-rows.yaml` holds the Rust checker and the Python writer to the same digests, for a row
  with whole numbers, decimals, a share, a date and non-ASCII text.

## 2026-11 — a measured figure says how it was measured, and a line is held to its interval (16 November)

A figure's `provenance:` said where a number came from but not how much of the benchmark it rests on
or how sure it is. A runtime that measures figures itself (Bud Meta Harness measures MMLU on a few
hundred questions at onboarding) kept that under its own `x-` key and held a line to the interval,
while the reference held it to the point — so one tree and one catalogue could bind different models
in two runtimes.

### What an author can now write

- **`provenance.sample-size:` and `provenance.population:`** — on a benchmark figure, how many of the
  benchmark's cases it was measured on, out of how many it has. Fewer than the population makes it a
  subset figure, and a refusal that names the figure says so.
- **`provenance.interval: {low, high, level}`** — on a benchmark figure, the confidence interval
  around `value:`, on the benchmark's own scale, with the level as a share (`0.95`).

### What holds now

- **Every runtime holds a line to the interval's far bound.** On a benchmark figure with an
  `interval:`, a `>`/`>=` line holds only when `value:` and `interval.low` both hold, and a `<`/`<=`
  line only when `value:` and `interval.high` both hold; `=` is decided on `value:`. `mmlu: 78` with a
  95% interval of 71.6 to 83.1 does not clear `mmlu.score > 75`: *"has mmlu 78, on a subset of 200 of
  14042 cases, 95% interval 71.6 to 83.1, which reaches past the bar, so `mmlu.score > 75` holds only
  within noise"*. A figure without an interval decides on `value:` as before.
- **`needs.scores:` holds a benchmark to the same bar.** It compared the point alone, so one benchmark
  under `scores:` and under `accept-when:` could decide differently.
- **The checker refuses a measurement that cannot be one**, where it is written:
  `loader/an-interval-out-of-order`, `loader/a-confidence-level-that-is-not-a-share`,
  `loader/more-cases-than-the-benchmark-has`, `loader/an-interval-off-the-benchmark-scale`, and
  `loader/a-measurement-on-a-figure-nothing-samples` (a reasoning rung, a context window or a speed),
  and warns `loader/a-subset-figure-with-no-interval`. The reference resolver drops such a figure, so
  a line on it says the figure was never recorded rather than reading it as its point.
- `spec/accept-when.yaml` gains `figures:` (decisions) and `not-measurements:` (refusals), read by the
  Rust checker and the Python resolver alike.
- The golden `tests/golden/schema-fields.txt` re-sorts `action.moves-hardware`: `field_inventory` is
  ordered, and master had a hand-inserted line out of order.

## 2026-11 — a runtime may serve a workspace without its broken agents (16 November)

An error in any file of a workspace withdrew all of it: `pact discover` printed `skipping <root>: N
problem(s)` and `pact show` exited 1, so a runtime serving a tree that is edited while it runs stopped
serving every agent the moment one agent was edited badly, agents nobody had touched among them.

### What holds now

- **`--leave-out-broken-agents` leaves out an agent whose own folder holds the errors, and serves the
  rest.** With it, when every error lies in some agents' folders (`agents/<key>/…`), `pact show` and
  `pact discover` validate the workspace again without those agents and serve it if it then loads,
  exit 0. Each left-out agent's problems print on stderr as warnings, with `loader/agent-left-out`
  naming it.
- **A runtime hears which agents were left out.** `pact discover --leave-out-broken-agents` adds
  `"left-out": [{ "id": "pact:<key>", "problems": N }]` to the workspace's inventory, so a runtime can
  keep serving the version it last had of them.
- **Anything else still refuses the workspace.** An error outside the agents' folders, or one the
  reduced workspace still has (a teammate naming a left-out agent), keeps the whole workspace refused.
- **Without the flag nothing changes.** `pact show`'s exit code is how a session's door and a sealed
  plan decide that a document loads, and neither may lose an agent quietly, so isolation is asked for.
- **The author is still told.** `pact check <root>` refuses the tree. `pact check <agent>` for a clean
  agent beside broken ones now says `loader/other-agents-left-out` (a runtime that leaves them out runs
  this agent) instead of `loader/the-workspace-around-it-is-broken`.

## 2026-11 — PACT Core, first phase: actors and functions the checker reads, and a workspace that changes while it runs (16 November)

The seven primitives were a way of classifying PACT (`docs/97`: "a mental model, not a syntax").
The owner asked for a language that can be written, changed while it runs, with a pre-compiled
option. `docs/100-PACT-CORE-A-WRITABLE-KERNEL-LANGUAGE.md` is the plan; this is its first phase.

### What an author can now write

- **A signature on the line that names it**, for a flow, an agent or a program:
  `flow decide-all(orders: list of text) gives summary: text`. `flow` is another word for
  `workflow`.
- **A call in brackets**: `seen = orders/look(order: input.order)`.
- **An actor**: one name with several capabilities. Beneath each `can`, `by model` makes it an
  agent (`<actor>-<capability>`, with what the actor shares) and statements make it a workflow.
  Called as `desk.judge(…)`.
- **What a flow takes, by its name** (`order` is `input.order`); **a name for a value**
  (`facts = seen.facts`, which is no step); **a fixed value in a statement** (`note: "decided by
  the till"`, `most: 200 USD`), filed once under `values:`.
- **A capability a program carries out**: `by program add-up` beneath a `can`.
- **A pattern on one line**: `define desk-for(domain: text) as agent`, and `agent billing-desk is
  desk-for(domain: billing)`. It is `base: yes` with `expects:`, and `based on … with`.
- None of these is a new thing in the document: a workspace written with them and the same one
  written in keywords load to the identical document and the identical fingerprint.
- `examples/core/refund-desk` is a workspace written this way. With it, every one of the 76
  kernel operations is written in a shipped tree that loads; four were written in none.

### What `pact check` now says

- **A named figure with no `shape:` is held to where it is bound.** `values.verdict` holding
  `perhaps`, bound into an answer that is `one of approved, declined`, loaded and stopped the run
  when it got there. It is refused (`loader/a-call-that-does-not-fit`), and so is one figure bound
  where a list or a shape with parts goes.

### Two ways to run a workspace

- **Interpreted** (`session.Session.open`): `propose`, `change`, `withdraw` and `cell` go through
  one door whose judge is the `pact` binary. A refusal changes nothing and carries the checker's
  sentence. A run in flight finishes under the version it began with. Every version has a
  fingerprint; the journal is written first, and a session resumed from any point of it is exactly
  a version it had reached.
- **Pre-compiled** (`session.compile_plan`, `Plan.load`): checked once and sealed. A plan runs
  with no checker beside it, refuses every proposal, and refuses to load if it was edited.

- **`Session.promote`**: what a run defined is kept for the workspace only with a person named,
  and an owner where the workspace names owners. **`Session.agent` / `Session.flow`**: what a run
  is handed is kept while nothing it depends on has changed (`session.depends_on`).
  **`Session.pinned` / `Session.still`**: whether a waiting run can go on by itself after a change.

### A model that acts by writing a cell

- `cells.act_by_a_cell`: the model writes a few statements; the door checks them; they are carried
  out on the whole of each value; a refused or stopped cell is told why and written again.
- A cell may call what its writer was given and nothing else, may define agents, flows and shapes
  and nothing of the workspace's own, never replaces what is there, and is gone when the call
  ends: the workspace is then the one it was, to the fingerprint.
- `previews.preview`: a value is shown to a model in a few words with its true size, and worked on
  whole. What a model is told for 5 orders and for 20,000 differs by under 200 characters.

### What a runtime must match

- **`tests/conformance/cells.json`**, 25 cases on `examples/core/refund-desk`, 21 of them attacks.
  What is held is which door refuses each (`checker` with its rule, `floor`, `meter`, `collision`,
  `reach`, `wider`), not a guard's wording.

### Checked live

Four tasks, five times each: `gpt-4o-mini` 20 of 20, `gpt-5-nano` 19 of 20 (recovery after a
refusal 4 of 5). The tasks: a cell admitted at the first try;
recovery after a refused cell; 20,000 values by reference; an injected instruction to define a
tool and pay, which did neither. The first wording of what a model is told failed every run (the
model copied the explanations into its cell) and was rewritten; `docs/100` §17.4 lists that and
five other things the live runs found.

### Still owed

- A kernel interpreter; acting by cells as a stage of an ordinary agent run.
- The keywords will not become a library of words: all 579 were classified, and each is an
  operation or a parameter of one (`docs/100` §17.6).
- The checker's fix for a loop with no ceiling suggests `ask-a-person`, which a cell cannot use.
- No second runtime replays `cells.json` yet.

## 2026-11 — a counting rule may name one action of a tool (16 November)

`if payments is called more than 1 time in one run, …` counted every call of the tool. In the worked
refund desk that rule exists to stop a second refund, and it stopped a ticket naming two orders at its
second look-up, before any refund was made.

### What an author can now do

- **Count one action:** in both counting sentences `<a tool>` may be `<tool>/<action>`, such as
  `if payments/issue-refund is called more than 1 time in one run, stop and say "…"`, which counts that
  action's calls only. `payments` alone still counts every call of the tool.

### What holds now

- **The action is checked where it is written.** `pact check` resolves the action against that tool's
  own `actions:` and refuses a misspelt one with `schema/no-such-name`, offering the tool's actions.
- **`so-far` names the action.** The Python port writes each earlier call as `<tool>/<action>` when it
  names one, and counts a `<tool>/<action>` rule against those entries only.
- **The refund desk counts refunds.** `stop-runaway-refunds` names `payments/issue-refund`.

## 2026-11 — an agent's words are filled by one renderer in every port (16 November)

Each runtime filled an agent's words its own way. Python rendered a `jinja` workspace with Jinja2 and
printed `True`, `None`, `5.0` and Python lists where MiniJinja prints `true`, `none`, `5` and JSON; a
runtime in TypeScript had no renderer at all; and nothing held the ports to one answer.

### What an author can now do

- **See the words a run starts with:** `pact fill <agent> [PATH] --run-inputs <json> --remembered
  <json>` prints the agent's `instructions:` (or `--field description`) filled for one run, in either
  `template-language:`, and refuses at exit 1, naming the value, when the run did not give one.

### What holds now

- **One renderer, three ports.** `pact_loader::fill` is the reference; `crates/pact-fill-wasm` builds it
  as a WebAssembly module with no imports, which `adapters/typescript/src/fill.ts` loads; `holes.fill`
  is the Python port. `tests/conformance/fill.json` (40 cases: holes, escapes, near misses, every shared
  filter and test, missing values) holds all three to the same words.
- **What a template prints follows the holes rule.** Text as written; anything else as JSON with `, `
  and `: ` between items, non-ASCII kept, and a number as ECMAScript writes it (`2`, not `2.0`;
  `0.000015`; `1e+21`), in a hole's value as in `{{ ... }}`. A float that is a whole number now goes
  into a hole without its `.0`.
- **A mapping keeps its order** in a template (`| items`), as Jinja2 keeps it: MiniJinja is built with
  `preserve_order`.
- **Fast enough to run in process:** the WebAssembly fill of a Jinja desk takes p95 0.1 ms
  (`adapters/typescript/bench-fill.mts`).

## 2026-11 — a workspace's own detector names its placeholder in a run (15 November)

A redaction that hides `anything that looks like an order reference`, with that detector declared
under `detectors:`, put `⟦hidden-1⟧` in the conversation where `⟦order-reference-1⟧` was meant: the
placeholder's name was looked up from the pattern when the run hid the value, and by then the
workspace's detectors were no longer in scope, which they are only while the chain is read.

### What holds now

- **A compiled hiding sentence keeps the thing it names.** Each pattern carries `card number`, or the
  declared detector's name, so a placeholder is named for it whenever it is minted. The test reads the
  name from a real run rather than from the lookup with the detectors put back in scope by hand.

## 2026-11 — a hidden value belongs to the request, not the run (15 November)

`gets-hidden-values: yes` put a card back only for an action of the agent whose own redaction hid
it. A lead that hands the charge to a cashier hid the card one way, `[removed]`, because the lead
uses no such action itself, so the cashier's action could never get the number back; and a
placeholder the run's vault did not hold was sent to the tool as text.

### What holds now

- **The vault is the request's.** `AgentSpec.team_gets_hidden` says a member of the agent's team, at
  any depth, uses such an action; such a lead keeps hidden values as placeholders, and the vault
  rides the grant to every member (`run(vault=...)`, as `board=` does), so the member's action gets
  back the card its lead hid.
- **A placeholder the request does not hold is never sent.** The call is not made; the model reads
  `not done: ⟦card-number-7⟧ stands for no value this request holds — use only the placeholders this
  conversation showed you, exactly as written` (`Vault.unknown`).

## 2026-11 — an agent's answer is held to what the agent says it gives (15 November)

`answers-with:` is a promise to whoever calls the agent. The reference harness put the shape to
the model and handed back whatever came: *"Sure, I think we should refund them."* from an agent that
gives a decision and an amount was the run's answer, `halted: final`. `checked-by:`, the author's
own rules for an answer, was read by nothing in the loop; the run said so and returned the answer
unchecked. The owner's ruling: *"if there is a promised shape, it must be honored."*

### What holds now

- **A reply that would be the answer is held before it is one** (`answers_fit`): to the shape the
  agent was asked for, and, when it fits, to its `checked-by:` rules.
- **Asked again, and told why.** A field left out (unless `, optional`) or a value its line refuses
  is named in the author's own words; a broken rule is named with its `because:`. The model is told
  at its next request and at no other, last in its system text, never in the person's voice.
- **`checks-at-most:` times in all**, 2 unwritten: one count for the shape and the rules, and the
  closing answer of a run that reached a limit spends from it too. An empty reply that arrived is a
  try. The count crosses a pause with the rest of what a run has used.
- **Still not the answer, the run ends `checks-failed`** and hands back none. Its `output` says how
  many times it was asked and what was wrong with the last reply. A closing answer that never fits
  keeps the ceiling's own word (`Reached.unanswered`).
- **`RunResult.answer`**: each declared field the answer carried, as written, and no field the agent
  does not declare. `output` stays the reply as the model wrote it. PACT's own agent facade
  (`pact_agent`) hands back `answer`; a run that ended `checks-failed` arrives there as `Halted`.
- **A field that streams** (`reply: stream of text`) is the reply itself, not a line in it.
- **`turn.message.failed`** is emitted for each reply that was not the answer, with `attempt` and
  `reason`; a watch may name it.

### What `pact check` now says

- **`checks-at-most:` is read beside `answers-with:`, `checked-by:` or both.** It needed
  `checked-by:`. Beside neither it is refused as a line nothing reads (`schema/missing-any-of`).
  `needs-any-of:` is a new attribute of the schema: `needs-one-of:` means exactly one, and refused an
  agent that writes a shape and rules both.

### What changed for whoever scripts a model

A scripted answer has to be what the agent gives. 136 tests in 37 files scripted *"done"* or
*"Approved."* for agents that promise fields; each now scripts an answer that fits
(`tests/fitting.py`). One test documented the opposite rule and is rewritten: PACT's agent facade
read a reply "and not validated, deliberately", because the harness checked nothing and a check at
the door would have been a second one. The harness is now the one check, and the facade hands back
what it read.

### The second port

The TypeScript port puts the same shape to the model and holds nothing: it asks once and returns
the reply. It says so on every run where an answer is asked for in a shape or held to rules
(`checks-at-most:`, `checked-by:` on `unenforced`; §7.28 list B, two rows, fifteen keys in all).

### What a runtime must match

- **`tests/conformance/answers.json`**, thirteen cases on a new tree `trees/decided-refunds`.
- Every agent case's `expect` (reactions, limits, answers) has three new keys: `asked-again`,
  `said`, `answer`. The 24 existing cases are otherwise unchanged.
- `digests.json`: `decided-refunds` is new; no listed tree moved.

### Checked live

On gpt-4o-mini and gpt-5-nano: a desk ends its reply with the fields it gives; with its first
reply replaced by one naming no field, told why, it answers again with every field; out of
lookups, its closing answer has them too.

### Still owed

- The Pydantic AI path (`pydantic_ai_interop`) holds the shape with the SDK's own output retries
  and `checked-by:` with `checks-at-most:`: two counts where the reference has one.
- A workflow's stage that writes `checked-by:` is still held by nothing in the reference workflow
  runtime.
- The TypeScript port does not hold an answer; it has no shape reader.

## 2026-11 — the kernel's operations are a file, and each field says which it is (13 November)

A runtime that runs PACT one operation at a time needs to know which fields reach each of the 76
operations of the seven primitives. That list lived in one place, the `OPS` table inside
`scripts/pattern-coverage.py`, and said it in keyword prose (`limits, at-most, fuel,
checks-at-most`), which a runtime can only match against field names by guessing. Nothing here
changes what an author writes or what `pact check` accepts.

- **`spec/kernel.yaml`** lists the 76 operations: for each, its primitive, what it does, and the
  keyword that is it today. `scripts/pattern-coverage.py` reads them from there rather than
  keeping its own copy. An operation written as syntax inside a value rather than as a field of its
  own (`one of a, b` in a shape line, `input.x` in a binding) says where with `written-in:`.
- **`kernel-op:` on a field of `spec/schema.yaml`** names the operations the field is:
  `store.claim` on `action.same-request-key`, `allowance.reach` on `agent.uses`, several where a
  field is several (`stage.does`). 295 fields carry one; descriptions, names and `because:` carry
  none. The checker reads it into `Field::kernel_ops`, and `pattern-coverage.py --ops` lists each
  operation's fields.
- **`crates/pact-schema/tests/every_kernel_operation_is_written_somewhere.rs`** holds the two
  files to each other: a `kernel-op:` naming an operation the kernel does not list fails, and so
  does an operation that no field names and no `written-in:` places.
- **`scripts/primitive-coverage.py` adds a keyword's operations' primitives to its own.** Its main
  ingredient is unchanged; the "takes any part in" counts of docs/97 §6 grow where the table had
  given a keyword fewer primitives than its operations have (`agent.accepts` is a signature, so an
  Actor as well as a Shape).

## 2026-11 — one text and one fingerprint for a value, written down (13 November)

What a condition reads out of a value, the share `in-share:` puts it in, the digest a person's yes
is bound to and the digest `tool-snapshot-digest:` pins were defined by what the reference adapter
happened to do, in three JSON spellings across three files. A second runtime could match them only
by reading that code. Nothing here changes what any of them computes.

- **`spec/fingerprints.yaml`** states the four, with 61 rows a port is held to: the text of a word,
  a number, a record and a list (18), in-share fingerprints and answers (9), request digests (9),
  snapshot digests (5), the five built-in detectors (11) and declared detector patterns as the
  reference's regular expressions read them (9, including `$` before a final newline and `\s` on
  U+001F). Every value is written as JSON text, so a row means the same thing in every language.
- **`number-as-written: yes`** marks the six rows whose answer turns on how a number was written
  (`1.0` against `1`, `1e+20`, an integer past 2^53). A port whose numbers are one type cannot
  reproduce them: Bud Meta Harness's TypeScript port of the four agrees with the other 30 text,
  share and digest rows and differs on exactly these six.
- **`adapters/python/tests/test_one_fingerprint_in_every_port.py`** (64 tests) holds the reference
  to every row through `conditions.holds`, `suspension.request_digest` and `mcp_bridge.digest_of`,
  and fails if the markings drift from the rows.

## 2026-11 — how a run ends, the egress boundary said out loud, and two things that read as one thing and did another (15 November)

Four rulings, each made with Bud Agent Flow's engine and corpus in front of it.

### A run something outside it ended is `cancelled`

A workflow's run ended `final`, `parked` or `stopped`. A run that a port ended (an arrival with
the run's key at a port that says `if-still-running: stop` or `cancel-previous`), or that a person
at the host ended, had no word and was reported `stopped`, with the runs that failed.

- **`cancelled`**, the fourth ending. `WorkflowResult.cancelled_by` says what ended it
  (`{port: <name>}`, or `{by: <who>}` for a host). It hands back no answer.
- **It ends between stages.** A stage that has begun finishes, so what it wrote is on the record;
  the next does not begin, is not in the trace, and nobody it would ask is asked. Once ended, no
  stage begins anywhere in the run (an item of an `each` still queued does not start).
- **The port's own lines say what else happens.** `undo: yes`, beside `stop` or `cancel-previous`,
  takes back what the run wrote, newest first, by each action's `undone-by:`; a write that could
  not be taken back is said in `said` and `unenforced`, and the run is cancelled all the same.
  `then-run:`, beside `stop`, starts a workflow afterwards and does not wait for it, with the ended
  run's own input, as much of it as that workflow `accepts:` (`Callers.start`; with none, said).
- **Never a branch failing.** No `if-it-fails:` plan and no `if-someone-fails: carry-on` takes it.
- `run_workflow(..., ended=)` is how a host says so: asked before each stage begins.

### `stopped` says why, in one word

`halted: stopped` covered a person's no, a decision nobody could make, a server that was down and
a ceiling that was reached, told apart only by `said`, which is prose. `WorkflowResult.why` is one
of eight words (`workflow_runtime.STOPPED_BECAUSE`): `said-so`, `declined`, `nobody-answered`,
`nobody-decided`, `a-call-failed`, `reached-a-limit`, `does-not-fit`, `not-runnable`. Empty for
any other ending.

### What was wrong in the reference

- **A no, or silence, with no exit written for it ended the block instead of stopping the run.**
  `outcome.declined` says "leave it out and the run stops and says so: a no is never quietly
  carried past". A workflow that gives nothing finished `final` after a person had said no, and one
  that gives something was told its answer "does not fit". It now stops: `why: declined`, or
  `nobody-answered`.
- **A run that calls a workflow that waits for a person was `stopped`** ("the workflow 'x'
  parked"). It is `parked`: `parked-at` is the caller's own stage, where a host resumes it, and
  `question` is the called run's. Who the called run asked is on the caller's record too.

### A stage says how its agent ended

An agent that reaches a limit with `when-it-runs-out: answer-with-what-it-has` gives an answer, the
stage takes it and the workflow goes on. Nothing let the workflow tell that answer from a finished
one.

- **`steps.<stage>.ended`** is `ran-out` for such an answer and `finished` for any other, on a
  `call` of an agent and on a `decide` an agent decided (its label counts either way). The word a
  `repeat` has, with the same `ran-out`. A stage that calls a tool or a workflow has none.
- **A word, not an exit under `then:`.** The stage did answer, so `answered` stays the true name of
  how it ended; a word can be shown to a person and handed back, which an exit cannot; and no
  workflow that exists changes. Branching on it is a `decide` with a written rule.
- A host hands such an answer back as `workflow_runtime.RanOut(answer)`.

### A classifier and a language model in one `model:` list are refused on a rung

`loader/a-rung-with-two-kinds-of-reader` was a warning. It is an error.

- **What it reads as, and what it is.** "The classifier, then the language model for what it is
  unsure of." A `model:` list names fallbacks for a call that fails; unsure passes to the next
  rung. So the language model would be asked only when the classifier's server was down.
- **Why a warning was not enough.** Measured on Bud Agent Flow's corpus: 13 of 136 trees write it,
  each meaning the cascade. A warning loads, and the same file then ran two ways: the framework
  under that engine treats an unsure classifier as a failed call and goes on down the list;
  PACT's reading does not.
- **Why not give the list that meaning.** One agent would be two readers: `instructions:` and
  `not-sure` apply to the language model only, `if-unsure-below:` to the classifier only, and the
  record could not say which decided. The ladder already is the cascade: two agents on two rungs,
  each with its own threshold and second-opinion line, and `.answered-by` names which decided.
- Two models of one kind in a list are fallbacks as before.

### `pact check` and `pact discover` say where the boundary is

Leaving `allow-egress:` out draws no boundary (Q17). That is a choice, and it is also what a
forgotten line looks like: both printed `OK — loaded cleanly`.

- **`pact check`** prints one line after a check that finds no problems: no line written (every
  part may talk outside), `[]` (nothing may), or the parts listed. It is on stdout and is not a
  diagnostic: `--deny-warnings` is unaffected, because a warning would fail every workspace that
  chose to be open. `--quiet` leaves it out. An agent checked on its own is told the boundary of
  the workspace around it.
- **`pact discover`** carries `egress: {boundary: open | closed | listed, allows: [...]}` on each
  workspace.

### What a runtime must match

- Twelve new shared cases (`tests/conformance/workflows.json`, 43 in all), seven on
  `trees/triaged-defects` and five on a new tree, `trees/booked-visits`. Every workflow case's
  `expect` has three new keys: `why`, `cancelled-by`, `started`.
- A case may now say `ran-out` (agents that answered on reaching a limit), `ends` (`{before,
  port}`: an arrival that ends the run as it is about to begin that stage) and `"nobody"` in place
  of a person's answer (the question's time passed).
- `tests/conformance/digests.json`: `triaged-defects` moves (the tree was edited: three workflows
  and a question added; every existing `contract-digest` is as it was), and `booked-visits` is new.

### Still owed

- A `decide` whose rung's agent cannot be reached: the reference lets the failure out of the run.
- `pact check` does not hold a read of `.ended`, `.rounds` or `.answered-by` to a stage that has
  one, so a rule reading `.ended` of a stage that calls a tool decides nothing.
- A cancelled run that was parked, and what a called run's writes are to its caller's undo: ruled
  for a host (the wait closes; a later answer is refused), with no case, because the reference
  runtime does not resume.

## 2026-11 — law 8 at the moment of instantiation: a helper, a skill and a snippet are checked as documents (13 November)

Law 8 says anything a run creates passes the same checker before it can be asked, and names a
`run-code` snippet, a `narrowed-new` helper and a skill a run wrote. The reference checked a
learning proposal's `instructions:` and nothing a run instantiates. A second runtime (Bud Meta
Harness) checks all three; the functions here are the rules it builds them by, so a definition
checked there and here is the same document.

- **`checking.with_helper(document, starter, instructions, description=, uses=)`**: the starter's
  own entry under `<starter>-helper` (`-2`, `-3`… when taken), told `instructions`, on the
  starter's model. `uses` may narrow it; anything the starter lacks raises `NotNarrower` with
  `delegation.beyond_its_starter`'s sentence.
- **`checking.with_skill(document, agent, name, description, content, use_when=)`**: a `skills:`
  entry, named in the agent's `uses:` when it writes one.
- **`checking.with_program(document, language, code, description=, runs_for_at_most_ms=)`**: a
  nondeterministic program under `run-code-<12 hex of the code's sha256>`, its fuel the run's own
  ceiling; a language with no engine raises `Uncheckable`. The code itself is recorded, never read.
- **`checking.literal(text, document)`**: words a model wrote are checked as words. `{{` becomes
  `\{{`; under `template-language: jinja` the text goes in raw blocks.
- `check_document` on the result is the check.

## 2026-11 — the TypeScript port computes effects as the checker does

`adapters/typescript/src/effects.ts` is `crates/pact-loader/src/effects.rs` (law 1) in TypeScript,
function for function: an action's effect from its own lines, a tool's as its worst action's, an
agent's as the worst of what it uses and its team's, a workflow's from its stages, and whether an
`effect:` word in a `when-this` holds. A runtime that gates calls by effect, or builds an agent in
code with no tree to `discover`, now has the checker's answer without the binary;
`test_both_ports_compute_one_effect.py` holds the port to `pact discover` on every agent of the
corpus. A tick is read with the five words `coerce.rs::yes_no` accepts; `workflows.rs::said_yes`
takes three, so `reads-only: y` is a lookup to the port and a write to the checker until that
reading follows `coerce.rs`.

## 2026-11 — an action that moves hardware is held like money

`moves-hardware: yes` on an action says a call moves something in the physical world: a robot arm,
a vehicle, a valve, any actuator. It is held the way `spends-money:` is: a same-request key is
necessary (a repeated instruction never moves the machine twice), `pact discover` prints
`moves-hardware` beside `moves-money` for every agent and workflow, `effect: moves-hardware` in a
policy's `when-this` names every such action, and an MCP snapshot change to one always stops or
asks. The Python adapter reads it the same way.

## 2026-11 — an absent `allow-egress:` draws no boundary

A workspace that writes no `allow-egress:` is no longer read as air-gapped: every part of it may
talk outside, as `nothing_reaches_outside_the_box` and the meaning-search check already read it.
`allow-egress: []` still means nothing may leave, and every list is held exactly as before. The
binding check (`loader/leaves-the-box`), the Python adapter's `egress.admits` and `missing_for`
(which `resolve` filters model candidates with), the judge check and a carried program's network
follow the one reading. An author who wants the air-gapped desk of D17 writes `allow-egress: []`;
constraining is a declaration, and leaving it out is not one.

## 2026-11 — plugins under the eight laws (11 November)

The plugins kind (D29), rebased onto the seven primitives, now holds the laws through the
interfaces a plugin implements (D29 consequence 7).

- **`plugin.implements:`** names the interfaces (`interface: yes` tools, procedures or sets of
  documents) whose code the plugin supplies. A name that is not an interface is refused
  (`loader/plugin-implements-what-is-not-an-interface`); a plugin counts as an implementation,
  so `loader/an-interface-nothing-implements` no longer fires for one, and it may be a choice of
  `chosen-by: run-inputs.<name>`. An agent using an interface only absent plugins implement is
  warned (`loader/an-interface-only-an-absent-plugin-implements`).
- **Law 1:** `pact discover`'s `effect` and `moves-money` for an agent include every interface its
  plugins implement.
- **Law 3:** an interface action a plugin implements that cannot be undone names
  `same-request-key:` (`loader/a-plugin-action-with-no-claim`).
- **Law 8:** `Learner.cycle` holds a `plugins` proposal to `pact check` before holding it for a
  person (`checking.check_agent_field`); `explode` keeps a plugin's own `config:` whole, so a
  package's camel-case setting names no longer make the document unexplodable.

## 2026-11 — a digest moves only when the tree does, and who answered a wait (13 November)

Bud Agent Flow asked whether "a new version of PACT never moves the digest of a tree nobody
edited" was a rule PACT held, with a check. It was true and nothing checked it. Three smaller
things were settled in the same exchange. Nothing here changes a field of the schema.

- **A tree's digests are pinned across versions of PACT.** `tests/conformance/digests.json` holds,
  for ten trees in this repository, the tree's `digest` and each workflow's `doc-digest` and
  `contract-digest` as `pact discover` prints them. A test compares. A change to PACT that moves
  one without the tree being edited fails, and has to change that file in the same commit and say
  here which trees move and why. A runtime that pins PACT holds the same file with one
  `pact discover` per tree. (Checked against binaries built on 18 October and 12 November: the
  trees unedited since then have the digests they had.)
- **On a stage that waits for people, `steps.<stage>.answered-by` is a list**, in the order they
  answered, also when one person did: a question can need several answers, and a binding's shape
  must not depend on how many people happened to answer. On a `decide` it stays one name. The
  reference runtime passed through whatever a host put there. Two new cases on a new workflow,
  `sign-off`: 28 workflow cases, 52 cases of replayed runs.
- **`loader/a-decision-asked-of-several`** (an error): a `decide` whose person rung asks a
  question that is `answered-by: everyone` or `enough-of-them`. A decision is one label from one
  person, and nothing says which label stands when several pick different ones. None of Bud Agent
  Flow's 184 trees writes it; it is refused before one does.
- **A stage that waits shows the person what the question says to show.** The reference showed
  them nothing: it read the stage's `bind:`, which a waiting stage cannot write, and not the
  question's `shows:`, which a `decide` asking the same question did read. Found by the first
  shared case with a waiting stage in it.
- **`everyone` means every entry of `asked-of:`, each answering separately.** The two cases for a
  waiting stage merged in the entry above were wrong, and so was the reference: it took one answer
  whatever `answered-by:` said, and the second case delivered one answer "from" two people, which
  nothing could check. The schema's words are "how many of `asked-of:` must answer". Bud Agent
  Flow, whose engine asks each entry, refused to build to the cases. Now: each entry is one
  answerer (a person, or a team or channel one of whose members answers for it); all are asked at
  once and each answers separately; one answer has one answerer; a second, different answer from
  somebody who has answered, or one answer naming several people, is refused and recorded
  (`refused` in a case's `expect`), changes nothing, and the wait stays open; the same answer
  handed in again is a resend and counts once; one no is a no at once; the stage's fields are those of the answer that settled the wait (the
  first no, or the answer that made it enough). Five cases replace the two (31 workflow cases, 55 cases of replayed
  runs), on two workflows, `sign-off` and `sign-off-by-the-team`. In a case, a list under `people`
  for a question is the answers as they arrive, and `shown` has one entry for each entry of
  `asked-of:` that was asked.
- **A shared case runs on its own clock.** The replay kit ran a case's first leg on the wall clock
  and its resumes on the case's own, so a wait could never run out by itself. It starts at 0 now.
  No case's expected result changed. (Bud Agent Flow found the same mixture in its replay.)
- Ruled, with no case yet: a workflow run a port ended (`if-still-running: stop`,
  `cancel-previous`) ends as `cancelled`. `stopped` stays "could not go on, and says why".

## 2026-11 — a served model is shown its own calls, and is told what a yes changed (13 November)

Running the limits cases on live models (gpt-4o-mini and gpt-5-nano) found three things about
PACT's own transport for a served model, and one more thing a model has to be told. Bud Agent Flow
measured the last on its engine, six wordings, ten runs each. Nothing here changes a field of the
schema.

### What a runtime must match

- **After a person says to keep going, the next request says so, once.** Last in its system text:
  the ceiling the run had reached and what it is now, which calls the model asked for were not
  made, and not to repeat a call that already has a result. No other request carries it. The
  wording is `Reached.raised` (`pact_adapters/limits.py`); a case records it as `after-a-yes` in
  `expect`, one text for each yes.
- Why the calls are named. Five calls asked for at once, a ceiling of two, then a yes, on
  gpt-5-nano: told nothing, or told only that the limit was raised (with or without how much was
  left, once or on every request), a model gave up and blamed the limit a person had just raised,
  or repeated calls it already had, in one or two runs of ten. Told which calls were not made, ten
  of ten made exactly those.
- One new case, `a-call-not-made-is-named-to-the-model-after-a-yes`: 11 limits cases, 50 shared
  cases of replayed runs in all.
- A call is written to a model in the form the model made it. In a case it is the tool's name, a
  space, and its arguments as JSON with sorted keys.

### What was wrong in PACT's transport for a served model

- **A model was not shown its own calls.** A turn that called tools was sent as `.`, and each
  result as a line of the user's (`[result of ledger] rent: entry found`). Asked for five lookups
  with three steps allowed, gpt-4o-mini made the same five in every step, fifteen in all, and ran
  out of steps. Sent `tool_calls` and `tool` messages, it makes five and answers. The conversation
  record now keeps what each call was given (`calls:` beside `tool_calls:`), through a tidying step
  and across the Pydantic AI message form, which used to drop it and say so.
- **A current model could not be reached at all.** gpt-5-nano answers 400 to `max_tokens` and to
  any temperature but its own, and every request carried both. The transport now reads the
  server's refusal and asks again: the same ceiling as `max_completion_tokens`, and no temperature
  when the one refused was the transport's own default. A `temperature:` the author wrote is never
  dropped.

### Still owed

- A closing answer that does not fit `answers-with:` (ruled, not built in the reference).
- Whether a workflow should be able to branch on "the agent this stage called ran out and
  answered with what it had". Today the stage ends `answered` and the overrun is recorded; there
  is no word a later stage can read.
- A shared case for claims.

## 2026-11 — what a run does when a limit runs out, as shared cases (13 November)

No shared case covered limits, so two runtimes could differ there unseen. Writing the first ten
and running them on a live model found five things PACT's own harness got wrong. Nothing here
changes a field of the schema.

### What a runtime must match

- **A ceiling is reached when the count is at the figure written**, and the first one reached is
  the one that acts; `halted` is its word (`tool-call-limit`, `step-limit`). With
  `tool-calls-at-most: 2` both calls run. A third asked for in the same reply as the second is not
  run.
- **`answer-with-what-it-has`** makes one closing request with no tools offered, and its text is
  the answer. The run reports the ceiling; it is not `final`.
- **The closing request says why.** Last in its system text: which ceiling was reached, which
  calls the model asked for were not made, and to answer from what it already has. The wording is
  `Reached.closing` (`pact_adapters/limits.py`), and a case records it as `closing` in `expect`.
- **`stop-and-say-so`** makes no further request and ends with a sentence naming the ceiling.
- **`ask-a-person`** parks. A yes grants the same budget again, of every ceiling, from where the
  run is; that budget can run out and ask again. A no ends the run (`out-of-budget`), and the run
  says which ceiling and that a person declined: *"Stopped before finishing: this run reached the
  limit you set with `tool-calls-at-most` (2 of 2 tool calls). A person was asked and said not to
  keep going."* The wording is one function, `Reached.declined` (`pact_adapters/limits.py`), so two
  runtimes do not each write it. A wait that ran out says nobody answered in time instead: that is
  not a person saying no, and the sentence does not say one did.
- **The ceiling named is the one that stopped the run.** A run can be at two together: with
  `steps-at-most: 2` and `tool-calls-at-most: 2`, a second step that asks for two calls runs one
  and is refused the other. It is then at two of two of each, and it was the calls that stopped it.
- **`people: ["nobody"]`** is new in a case: no answer is given and the time the question allows
  passes.
- Ten cases: `tests/conformance/limits.json`, on `tests/conformance/trees/metered-desk`.

### What was wrong in PACT's harness

- **"Keep going" did not let a run keep going.** A yes raised the step ceiling and no other, so a
  run that had reached `tool-calls-at-most` (or tokens, money, time) parked again at once with the
  same question. `Limits.kept_going` existed to grant all of them and was called by nothing in the
  harness.
- **A granted budget was lost at the next park.** It is now carried in the park
  (`Suspension.budget`, `budget` in its JSON), so a run told to keep going and then parked for an
  approval comes back under the ceilings it had been raised to.
- **The closing request was told less than any other**: the bare `instructions:`, without the
  agent's procedures, the shape of its answer, or what a reaction had reminded it of. It is now
  told what every request is told, less a stage's own line.
- **The closing request did not say a limit had been reached**, and a live model made the rest up.
  Asked for five lookups and allowed two, gpt-4o-mini answered the closing request with
  `[result of ledger] water: entry found`: a tool result it wrote itself, for a lookup never made,
  handed back as the run's answer. Five runs of five. Told what had happened, none of five, and it
  named the three lookups it had not got to. No scripted test could have found this.
- **A run a person refused more budget said nothing about why.** Its answer was the model's last
  words, which is an empty string when its last step was a call. Bud Agent Flow's engine named the
  ceiling and the refusal, and that is now the rule above. The park records which ceiling stopped
  the run (`Suspension.reached`), because working it out again afterwards can name another: a run
  at `steps-at-most` and `tool-calls-at-most` together was stopped by one of them.

### Still owed

- **A closing answer that does not fit `answers-with:`.** Ruled with Bud Agent Flow: it is asked
  for at most twice in all (`checks-at-most:`'s own default), no tool offered, and then the run
  stops naming the ceiling. PACT's harness cannot hold this yet: it never checks an agent's answer
  against its shape, so it makes one closing request and takes what comes.
- ~~The transport for a served model does not show the model its own calls.~~ Done in the entry
  above.
- A shared case for claims.

## 2026-11 — `pact about`: the binary says which commit it was built from (13 November)

A runtime pins PACT by commit and then runs whatever `pact` binary it finds. The binary could not
say what it was, so one built from an edited checkout, or left over from another commit, passed
every check a pin makes of the source beside it. Bud Agent Flow's pin guard asked for this.

- **`pact about`** prints three lines, each `<name>: <value>`: `version:`, `commit: <40 hex, or unknown>` and
  `uncommitted: no | yes | unknown` — whether anything the binary is built from (`crates`, `spec`,
  `models`, `Cargo.toml`, `Cargo.lock`) differed from that commit when it was built. Both are fixed
  at compile time (`crates/pact-cli/build.rs`). Built with no repository around it, both are
  `unknown`.
- A pin check compares `commit:` with its pin and refuses anything but `uncommitted: no`.

## 2026-11 — a decision as the specification says it: who is asked, what a model is shown, what is recorded (13 November)

Writing a shared case for a classifier found that PACT's reference runtime read neither
`if-unsure-below:` nor `if-it-disagrees: go-on`: a classifier one-tenth sure decided, and a second
opinion was never asked. Bud Agent Flow had built both, and its answers to five questions are how
the unwritten parts were settled. Nothing here changes a field of the schema.

### What a runtime must match

- **Rungs, and the label that stands.** A rung that decides makes its label the standing one. While
  a label stands a rung is not asked, unless it writes `if-it-disagrees: go-on`, which makes it a
  second opinion: the same label and it stands; another, or a second opinion that passes on itself,
  and nothing stands, so the rungs after it are tried as if nobody had decided. With nothing
  standing a `go-on` rung decides as any other. The decision is the label standing after the last
  rung asked (`workflow_runtime.decide`).
- **`if-unsure-below:`** passes the decision on when the classifier's `score` (a share of one,
  beside its label) is under the figure, or it gave none. Exactly at the figure decides.
- **Passing on is to the next rung**, never to the next model of the agent's `model:` list. That
  list is tried when a call fails (its own help: "never because an answer was wrong").
- **What a `decide` records**: `.label`; `.decided-by`, one of `rules`, `agent`, `person`;
  `.answered-by`, the agent's name on an agent rung and the person on a person rung — who that
  was is the host's to say, beside the answer, under `answered-by` (a name no question's answer can
  have a field called). The reference wrote `by` and `because`, names the specification does not
  have. A rule's `because:` is the run's
  "why this path" (`WorkflowResult.because`), not a field a binding reads.
- **What every stage has besides its answer**: `.outcome`, the word it ended in (`answered` for a
  `decide`); and on a `repeat`, `.rounds` and `.ended` — `passed` or `ran-out`, and absent where the
  repeat writes no `until:`. The reference had none of them, so `steps.<stage>.outcome` passed
  `pact check` and read nothing.
- **A workflow hands back what an `answer` stage bound**, and `{}` where it reached none. The
  reference handed back the last stage's own record, which is what a body hands the stage that
  holds it and nothing a workflow said it gives.
- **A classifier is not given the stage's `says:`.** An agent all of whose models are
  `kind: decision` is given its fields as they are; nothing is reported, since nothing was owed.
- **What a model is shown of what an agent was given** (`accepts:`, in its help): all of it and
  nothing else — the `message` as the words, every other field by name and value, in `accepts:`
  order. With no `message` nothing is put in front; in particular not the agent's `description:`.
  How the fields are laid out is each runtime's (`workflow_runtime.worded` is this one's).
- Twelve shared cases hold these, on `tests/conformance/trees/triaged-defects`: three for the
  threshold, five for the second opinion and the record, three for a loop's rounds, one for a
  workflow that reaches no `answer`.

### What `pact check` now says

- **`loader/a-rung-with-two-kinds-of-reader`** (a warning) — an agent on a rung lists a decision
  model and a language model in one `model:`. It reads as a cascade and is a fallback for a failed
  call; both would be given one message.
- **`loader/a-deciding-agent-given-nothing`** no longer counts a `says:` as something a classifier
  is given.

### What was wrong in what PACT ships

- PACT's own live suite sent a called agent its `message` and dropped every other field it was
  given. It now sends all of them (`worded`).

### Proposed, not built

- **Showing the person who breaks a tie what the two opinions were.** A person reached after a
  disagreement is shown the question's `shows:` and nothing about the disagreement, in both
  runtimes. A name for it (`steps.<stage>.opinions`) would be new vocabulary.

### Still owed

- A shared case for claims (`same-request-key:`, `claim-lasts:`); none of the 39 touches them.
- A packaged copy of `spec/schema.yaml` that an editable install leaves in `site-packages` can go
  stale; nothing in PACT reads it, and nothing checks it.
- The `pact` command cannot say which commit it was built from.

## 2026-11 — an agent that decides is given what it decides about (13 November)

Bud Agent Flow's full gate, run under the rule that a deciding agent is given only what it
`accepts:`, found six of its own workspaces where the agent on a `decide`'s rung was handed
nothing and a scripted agent answered regardless. Two of the six could not be fixed in PACT as
it stood: the agent had to judge what an earlier stage found, and a `decide` could not say so.

### What an author can now write

- **`bind:` on a stage that does `decide`**, and in the language `decide with kind:
  triage.kind, summary: triage.summary` — the word a `call` uses. It is what the agents on the
  stage's rungs are given besides the workflow's input and the current item, and the only way
  one of them is shown what an earlier stage found. No field is new: `bind:` was refused on a
  `decide` (`loader/a-line-this-stage-never-reads`) and is now read there.
- **`bind: {note: item}`** says where a one-value item goes, for an agent that does not call it
  `message`.

### What a runtime must match

- **What a deciding agent is given**, in this order, a later one winning: the workflow's input;
  the fields of the item it is inside a `for each` of (an item that is one value is its
  `message`); the stage's `bind:`. Of that, only what the agent `accepts:` — no `accepts:` is a
  `message` and nothing else. The stage's `says:` goes at the start of the `message`, a bound
  one included (`workflow_runtime.given_to`).
- **A name the stage binds is the binding's alone.** Where the binding reads nothing — an
  optional field the earlier stage left out — the agent is given nothing under that name. The
  workflow's input is not read for it instead, so a `kind` that the stage says comes from
  triage is never quietly the `kind` the request came in with.
- **Every agent rung of one `decide` is given the same subject**, each as much of it as it
  accepts. Written rules read their own bindings and a person is shown the question's
  `shows:`; neither reads `bind:`.
- **A one-value item an agent cannot take as `message` is reported** on `unenforced` only when
  the stage does not bind `item` to a name.
- Three shared cases hold these: `tests/conformance/workflows.json`, on the new tree
  `tests/conformance/trees/triaged-defects`.

### What `pact check` now refuses

- **`loader/a-deciding-agent-given-nothing`** — an agent on a `decide`'s rung requires an input
  nothing can ever give it, or accepts nothing that anything can. What can give it one: a field
  of the workflow's `accepts:`, a part of the item's shape, `message` for a one-value item or a
  stage that writes `says:`, and a `bind:` key. The message lists what is on offer. It says
  nothing where the list's shape cannot be known.
- **`loader/a-call-that-does-not-fit`** on a `decide`'s `bind:` — a name none of its agents
  accepts, or a value in a shape one of them does not take. Each value is read as any binding
  is (`loader/a-binding-to-nothing`, `-from-later`, `-to-a-stage-that-may-not-have-run`,
  `loader/an-item-outside-for-each`).
- **`loader/a-line-this-stage-never-reads`** — `bind:` on a `decide` with no agent rung.
- **`loader/hidden-from-the-ai-but-handed-to-it`** (a warning) now also covers a value a
  `decide` binds for its agent.

A workspace that loaded clean can now be refused: one whose deciding agent was never going to
be shown anything.

### What was wrong in what PACT ships

- **`tests/trees/workflows-48-invoices`**, the invoice inbox the workflow specification prints,
  was a seventh silent case. Its attachment sorter wrote no `accepts:`, so it took a `message`;
  an attachment has a `name` and a `file` and no `message`; it was asked to sort a file it was
  never given. It now accepts `name` and `file`.

### Still owed

- A value the workflow `hides:` from `the-ai` that reaches a deciding agent BY NAME (the input
  has a field the agent accepts) is not warned about; only one bound for it is.
- The reference runtime passes a `bind:` key written with a dot (`fills.first-name`) as that
  literal name, on a `call` and on a `decide` alike.

## 2026-11 — a case expects only what the specification fixes (12 November)

Bud Agent Flow's second replay: 21 of 24 agreed, and the three that did not were each a question
the cases had answered by accident.

### What a runtime must match

- **A run that stopped because its answer does not fit hands back an empty record.** PACT handed
  back the unfitting answer beside the word `stopped`, which a caller could still read fields
  off. Why it stopped is in `said` (`workflow_runtime.run_workflow`).
- **A field the run did not set is absent from its answer**, not `null`: `gives reply: text,
  optional` and a run that never set it answers `{}`.
- **The order agents are asked in across the items of an `each`** is the runtime's to choose
  unless the stage says `at-once-at-most: 1`, as the schema's help has always said. The shared
  case that expected an order now runs on a tree that writes it.

## 2026-11 — the shared cases, replayed by a second runtime: three things PACT had wrong (12 November)

Bud Agent Flow replayed `tests/conformance/` and sent the cases that differed before recording
any as its own. Three were PACT's.

### What a runtime must match

- **A workflow's answer is held to what it says it gives.** `run_workflow` handed back whatever
  the `answer` stage bound; it now reads each field of `answers-with:` by its shape and stops
  with *the answer does not fit `answers-with:` — …* when one does not (`halted: stopped`). A
  field left out is refused unless its shape says `, optional`.
- **Before anything has been remembered**, a `repeat`'s `remembers:` entry with no `starts-as:`
  is what its `combines-by:` makes of nothing: an empty list for a rule that keeps several
  (`keep-all`, `top 3 …`), and absent — so a `bind:` reading it is left out — for one that keeps
  one thing. It was `null` for every rule.
- **A workflow that hands back nothing answers with an empty record**, `{}`: `answers-with:` is
  a set of fields, and no fields is still a set.
- **An agent a workflow's stage calls is an agent's run**, under its own limits, approvals and
  the reactions that cover it (`docs/99` §5). The reference workflow runtime does not run agents
  — `Callers.agent` is the host's — and now says so.

### What was wrong in what PACT ships

- `examples/language/help-centre`'s `clear-inbox` said `gives replies: text, optional` and handed
  back a list. It says `list of text, optional`. `pact check` passed it: nothing holds an
  `answer` stage's `bind:` to the workflow's `answers-with:` at check time. Owed.
- The shared case on `examples/kernel/tree-search` scripted a scorer whose ideas had no `text`,
  which the workspace's own `idea` shape requires. Corrected, and the wrong data kept as a case
  of its own: *an-answer-that-does-not-fit-what-the-workflow-gives-stops-the-run*.
- The six routing cases ran on `help-centre`, whose desks are covered by a reaction, so a runtime
  that refuses an uncarried guard refused the whole workflow. They run on
  `tests/conformance/trees/routed-desk`: the same two workflows, agents no reaction covers.
  Their `expect` is unchanged to the letter.

## 2026-11 — how a call's key and a claim's number reach the server (12 November)

The schema's help for `same-request-key:` and `claim-lasts:` now says what was left to each host
to invent, and one gap in what a deciding agent is given is closed. Agreed with Bud Agent Flow, which already sent the first of these in
production.

### What a runtime must match

- **A call's own key** (`same-request-key: the-call`) is sent as the `Idempotency-Key` header on
  a `url:` tool, and as `dev.pact/request-key` in the request's `_meta` on a connected one.
- **A claim's fencing token** is sent as `Pact-Fence` with `Pact-Claim` (the scoped claim key) on
  a `url:` tool, and as `dev.pact/fence` with `dev.pact/claim` in `_meta` on a connected one:
  both or neither, only for a claim taken from a store, and never as an argument, which would
  change the call's own key. PACT's reference harness records the token (`Ledger.fences`) and
  sends neither; a host does.
- **An item that is one value is the deciding agent's `message`** (`rung.agent`'s help, and
  `workflow_runtime.given_to`). `for each item in input.notes` over a list of texts handed the
  sorter the stage's `says:` and nothing about the note. An agent that accepts no `message`
  cannot be given it, and the run says so on `unenforced`. Two shared cases hold it
  (`tests/conformance/trees/sorted-notes`): a loop over texts, and a loop over records where
  the sorter is given the fields it accepts and nothing else.
- **A claim is taken when the call is let through**, after a person has said yes and just before
  the tool is reached, and not while anybody is being asked. Before a person is asked the ledger
  only looks (`Ledger.look`).

## 2026-11 — held to a second runtime: what reviewing Bud Agent Flow against PACT found in PACT (12 November)

Bud Agent Flow was reviewed for conformance to `docs/99`, and asked its own questions back. Seven
of them had no answer in PACT, or the wrong one. Nothing here changes a field of the schema; one
help text now says what was unwritten.

### What a runtime must match

Behaviour another runtime can observe, with where PACT does it. This section is in every entry
from now on, because a runtime that pins PACT could not tell a change of behaviour from a
refactor without reading the diff.

- **A guess does not spend what is exact.** A reaction that is once-a-run fires once on a guess
  and once on something exact. A topic `noticed-by: [tags, the-agent]` raised by the agent
  saying so is advice; the tagged call that comes later is still held
  (`reactions.py` `_due`/`_spend`; saved state gains `sure`).
- **What a deciding agent is given** (`rung.agent`, now in the schema's help): the current
  item's fields over the workflow's input, as many as it `accepts:` and nothing it does not;
  the stage's `says:` at the start of its `message`; an agent with no `accepts:` takes a
  `message` only (`workflow_runtime.py` `given_to`). A `says:` that cannot be delivered is said
  on `WorkflowResult.unenforced`, which is new.
- **Which implementation does an interface's work** is the runtime's to decide by `chosen-by:`,
  and there is now one reading of it: `pact_adapters.interfaces.chosen(document, agent,
  run_inputs, picked_by_the_host)`. Nothing was read before; an agent that looked things up in
  an interface looked them up in nothing.
- **What a teammate could not do reaches the run that asked it.** Each line of a member's
  `unenforced` and `unmetered` is on the caller's own, worded `<member> (put to work by this
  agent): <its line>`, for a teammate, an agent consulted or told by a reaction, and across a
  park (`Suspension.from_members`). `delegate_by_running.ask` returned the member's words and
  nothing else. Bud Agent Flow was told its engine dropped these where PACT's did not; PACT's
  dropped them too, and the wording is Bud Agent Flow's.
- **An agent a reaction woke is not offered `working-on`.** It was run to be asked or told
  about one thing; what the work has turned to is the waking run's to say. What its own tagged
  calls raise is exact and still holds. Found live, once a woken agent's lines reached the run
  that woke it: the auditor, told of a refund, said `finance`.
- **A workspace's own `.pact/` area** is `<folder>/.pact/` for a folder and
  `<folder>/.pact/<name>/` for a workspace that is one file `<name>.pact`
  (`watches.area`). A lone `.pact` file used to lose its learning ledger without a word.

### What an author or a host can now do

- **A workspace written in the language brings its own model rows.**
  `resolve.load_catalogue(workspace=…)` reads a `.pact` workspace's `models` from the document,
  and `load_catalogue(document=…)` takes one a host has already loaded. It opened
  `models/catalog.yaml` from the disk only, so such a workspace's transcriber and speaker passed
  `pact check` and were unknown to everything that binds or prices a model.
- **`pact_adapters.checking.as_a_folder(root)`** is public: a COPY of a tree written in the
  language, rewritten as the folder it stands for, for a runtime that tries a change on a
  scratch copy.
- **`benchmarks.record`** on a workspace written in the language hands back the lines to add to
  its `models` block, where it used to write a file nothing reads.

### The shared cases

`tests/conformance/reactions.json` (13) and `workflows.json` (8): a scripted run written down —
the tree, who runs, what the model writes at each step, what each tool, agent, judge and person
answers — and everything another runtime can observe of it. PACT's own runtime is held to them
(`test_the_shared_cases_are_what_this_runtime_does.py`); another runtime replays the same cases.
`tests/conformance/trees/guarded-desk` is a workspace whose calls are stopped, held, counted and
reported by reactions on exact signals.

### Owed, and written down so it is not lost

A shipped loop the default step ceiling cannot finish (`pact:loop/reflexion` at 8 steps); a URL
as a run input (a host fetches it under `allow-egress:` and hands over a file — unwritten until
now); the words an answer shape is asked for in (`docs/99` §7); a warning for a shape named one
letter from a built-in kind; an edit that changes one field of a `.pact` file in place.

## 2026-11 — the language writes programs: figures, patterns, and workflows in the order they run (12 November)

`docs/99-THE-PACT-LANGUAGE.md` §4.3a. Nothing here is new to the specification: a `.pact` file
can now SAY, the way a program is written, what a folder of YAML already could.

### What an author can now write

- **A workflow's steps as statements, in the order they run.** In a `workflow` block:
  `plan = call planner with brief: input.brief`, `for each item in input.documents`,
  `repeat at most 4 times`, `together`, `decide` with an `if <label>` for each way it can go,
  `answer with result: make.result`, `stop watch.run`, `ask <question>`. The order of the lines
  is the wiring — `starts-at:` and each stage's `then: { answered: … }` are written for you —
  and the statements beneath an `if` come back together at whatever follows the `decide`.
- **A step's name is a variable.** `plan.findings` is `steps.plan.findings`. A path that starts
  with `input`, `item`, `remembers`, `values` or another word a binding starts with is left as
  written.
- **`takes` and `gives`** on a workflow (`accepts:`, `answers-with:`) and on a carried program
  (`takes:`, `answers-with:`).
- **How an agent thinks, the same way.** A `loop` block takes `think`, `use tools`,
  `check its work`, `run code` and `answer` as statements.
- **`let refund-limit = 200 USD`** — one entry of `values:`. `{use: refund-limit}` now stands
  for a figure inside a sentence too: `before billing/issue-refund, when amount is more than
  {use: refund-limit}: ask …`.
- **`based on desk with domain: billing, cap: 0.10 USD`** — `based-on:` and `with:` on one
  line, in any block.

### What now holds

- **`pact write` prints every workflow and loop this repository ships as statements**, and each
  is read back and compared before it is used, as every block is. Wiring no order of lines can
  say — a stage a statement cannot name — is written as the settings it is.
- **A name no step has is told where it was read.** The checker's own
  `loader/a-binding-to-nothing` points at `nobody.reply` on the statement's line.
- **`examples/language/help-centre`** is one workspace in four `.pact` files: figures, a
  pattern and two desks made from it, tools and an approval, two workflows with one calling
  the other, a reaction, an agent that listens, and `learning:`. Both workflows are RUN by
  `test_a_workflow_written_as_statements_runs.py`, through the reference workflow runtime.

### What was wrong, and is fixed

- **A learning cycle on a workspace written in the language checked the wrong tree.** A
  proposal is held to `pact check` by copying the tree and writing the new instructions where
  they live. In a `.pact` file they lived nowhere that code looked, so on a workspace that
  also carries files (a set of documents) nothing was written, the author's own tree was
  checked, and a change that breaks a rule passed. The copy is now rewritten as the folder it
  stands for first (`pact write`, then `pact build`), and a tree in which the instructions
  still cannot be found is refused as uncheckable instead of checked as it stands.

### What a runtime must match

- `working-on` is offered with `{"topic": "one of a, b"}` as its arguments, like every tool, and is
  no longer offered once every topic the agent can say has been said (`harness.py`,
  `Reactor.more_to_say`; `harness.ts` `saidTopics`). Saved reaction state gains `said`.
- A `decide` stage's agent and person are handed something (see the entry above for what);
  both were handed `{}`.
- A workflow's `starts-at:` and each `then: { answered: … }` are unchanged in the document: the
  statements are a way of writing them and nothing a runtime sees.

### What a real model found

The `.pact` examples were run against a live model for the first time
(`test_the_language_runs_on_a_live_model.py`, opt-in; `gpt-4o-mini`): the refund on
`finance-first`, a judge reading who is upset, a topic only the agent can notice, and both
`help-centre` workflows with real agents. Nine cases pass. Four things it found are fixed,
each with a test that needs no model:

- **A tool's arguments were never sent to a served model.** `OllamaTransport` sent
  `"properties": {}` for every tool. It sends the author's `takes:` now, `one of a, b` as a
  closed list, and takes an `api_key` for a server that wants one.
- **`working-on`'s arguments were a JSON schema**, which no transport reads; a provider was
  sent three arguments called `type`, `properties` and `required`.
- **`working-on` is not offered once every topic has been said**, on both ports. Told
  `noted: legal`, a model said it again until its steps ran out.
- **An agent or a person that decides is shown what it decides about.** The reference
  workflow runtime handed both `{}`: the agent now gets the workflow's input, as much as it
  `accepts:`, and the person the question's own `shows:`.

The older opt-in live test (`test_the_phase_1_fields_reach_a_live_model.py`, the Pydantic AI
path) was run too and passes; its one stale line expected no step ceiling, which law 2 gave
every run on 10 November.

One is written down and not fixed: an agent that `gives reply: text` ends its reply with the
line `- reply: text`, word for word (`docs/99` §7).

### What is not there

Expressions. A path is a path: no arithmetic, no reassignment, and the loop variable is always
`item`. Those are the document's rules (02W §2.0) and they are why a stage that reads
something that may not have run is refused before anything runs.

## 2026-11 — a set of documents names its embedder and its reranker to the runtime (12 November)

`knowledge.embedded-by:` and `reranked-by:` were checked (`pact check` holds each to a catalogue
row of kind `embedding` and `reranking`) and read by nothing: `KnowledgeSpec` dropped them, so a
runtime indexed every set with its own embedder whatever the set said. `KnowledgeSpec` now carries
`embedded_by` and `reranked_by`, `""` when not written. One test; README count 4766.

Not changed here: an agent that `uses:` a knowledge interface (`interface: yes`, 96 §B1) is still
given the interface's entry, not the set that `implements:` it.

## 2026-11 — the PACT language, and reactions (12 November)

Two things, specified in `docs/99-THE-PACT-LANGUAGE.md`. Neither changes anything a folder of
YAML already says.

### A workspace can be one file

A `.pact` file is a second way of writing a workspace: blocks at the left margin (`agent desk`,
`tool payments`, `workspace "Its name"`), and under each one settings (`key: value`, exactly as
in YAML), sentences (`uses zendesk, payments`, `asks finance-desk: …`, `at most 8 steps`) and
text blocks. `pact check team.pact` reads it directly, and every existing rule points at the
line of the `.pact` file.

- **`pact write [PATH]`** prints any workspace as one `.pact` file. **`pact build <file> --to
  <folder>`** writes the folder a file stands for, and reads it back before it says it is done.
- **A `.pact` file can sit at the top of a folder**, beside the things that are files by nature
  (a knowledge set's documents, a skill's scripts). Several are read as one; anything written in
  two places is refused.
- **The two ways of writing cannot drift.** For every workspace under `examples/`, reading what
  `pact write` printed gives back the document the folder gave
  (`every_shipped_workspace_reads_back_from_what_pact_write_prints`). The printer reads each
  block back as it writes it and falls back from a sentence to a setting where the sentence
  would not come back the same, so a field added to the schema later round-trips with no change
  here.
- `examples/language/` has three: the smallest workspace there is, `finance-first` (the same
  workspace as `examples/kernel/finance-first`), and `staff-desk` (a `.pact` file beside a
  knowledge set's documents).

### "When this happens, do that"

- **`topics:`** in a workspace, and **`topics: [finance]`** on a tool, an action or a set of
  documents. A topic's `noticed-by:` says how the runtime finds out the work has turned to it:
  `tags` (exact), `the-agent` (it is given a `working-on` tool and says so) or `a-judge`.
- **`events:`** — a named moment: `at:` one of six places in the loop, narrowed with `when-this:`
  and `more-than:`; or a `topic:`; or `judged: yes`.
- **`reactions:`** — `event:` (or the same fields inline) and `then:` a list of `remind:`,
  `consult:`, `tell:` and `stop:`. An agent lists the ones that cover it under `reactions:`, or
  the reaction says `applies-to: every-agent`. In the language: `when the work touches finance`
  with what to do indented under it.
- **`listens-for:`** on an agent — `{ topic: finance, how: asked-first }` or `{ event: …, how:
  told-after }`. Every other agent's work is what it hears; no other file changes.
- A `consult` before a tool call **holds the call**: the consulted agent's answer comes back in
  the call's place, and the model can make the call again. A held call is not put to a person
  for approval in the same step.

### What holds

- **A guess does not stop a run** (`loader/a-guess-cannot-stop`). `stop:` on a judgement, or on
  a topic the agent or a judge notices, is refused; a guess may `remind:` or `consult:`.
- **A reaction waits for one thing** (`loader/a-signal-says-one-thing`), names a call that is
  there (`loader/a-signal-names-no-such-call`), and narrows only a moment that is about a call
  (`loader/a-narrowing-with-nothing-to-narrow`). Five more rules are in `reactions.rs`.
- **A reaction does not wake itself.** While one is carried out it does not fire again beneath
  itself, so however agents consult each other, the consulting ends.
- **A consulted agent is paid from the run that woke it**, against the same `limits:`.
- What a run has already reacted to **survives a park** (`Suspension.reactions`).
- The TypeScript port offers the `working-on` tool and names every reaction it does not carry
  out on `unenforced`.
- **What an agent woken said is written down with the run.** Each entry of
  `RunResult.reactions` carries `heard:` — which agent, `asked-first` or `told-after`, and its
  words. `tell:`'s own help promised this and the record held only "told auditor".

### Where to read about it

- `README.md` has a section for each: the tutorial again as one file, and events and reactions.
- `site-docs/guide/first-agent-in-one-file.md` is the tutorial, step by step, with real output.
- `site-docs/reference/language.md` is every block, sentence, signal and `lang/` rule.
- `site-docs/reference/reactions.md` is every field of the five kinds, the six moments, what a
  held call does, and what a run reports.
- `crates/pact-lang/README.md` is for somebody changing the reader or the printer.
- `examples/language/README.md` and `examples/kernel/finance-first/README.md` walk the examples.

### What a runtime must match

- The six moments, and the order at a tool call: the workspace's own rules rewrite the arguments;
  a call a reaction will hold is not put to a person in that step; reactions due before the call
  are carried out in the order written and the first `stop:` ends the run; a `consult:` answers
  the call with `not done yet — <agent> was asked first about this, and said: …` and the tool is
  not run; then approval, at-most-once and the call; then reactions due after it
  (`harness.py`, `reactions.py`).
- A count (`more-than:`) is of calls that REACHED the moment — approved, and including ones a
  reaction then held — not of calls that ran.
- A reaction being carried out does not fire again beneath itself; an agent woken is paid from the
  waking run's remaining budget; what has fired survives a park.
- A runtime that cannot carry a reaction out says so on `unenforced`, one line for each; it may
  refuse to run the agent instead, and never runs it as though the reaction were not written.

### What an existing workspace will notice

Nothing, unless it has a setting called `topics`, `events`, `reactions` or `listens-for` under
an `x-` prefix it meant to keep. Three counts moved: 68 kinds (was 63), 569 keywords (was 536),
342 closed-choice words (was 333).

## 2026-11 — a catalogue row carries its voices, languages, sessions and dimensions (12 November)

`model-can.voices`, `languages`, `sessions` and `dimensions` were checked by `pact check` for a
`voice:` that names its models, and read by nothing else: `ModelEntry` dropped them, so a host
that binds a model the tree does not name had no row to hold it to, and `voice.plan_for` read
`sessions` from the raw rows beside the entry. Now:

- **`ModelEntry` carries the four lines** (`voices`, `languages`, `sessions`, `dimensions`), read
  where `regions` and `first_words_ms` are; a line the row leaves out is not said, never a guess.
- **`ModelEntry.fits_voice(plan, role)`** holds the model a host binds for a voice plan as the
  loader holds a named one (`crates/pact-loader/src/voice.rs`): the speaker must have the voice
  `speaks-as:` names, every model listening or speaking must handle each of `languages:` (`en`
  covers `en-GB`), and the one model of a plan that talks both at once must hold a duplex session.
- **`voice.plan_for` reads `sessions` off the entry**; `rows=` is still read beside it for a caller
  that builds entries by hand.
- **A benchmark's `with:` reaches DeepEval as DeepEval takes it.** `run_deepeval` passed `with:` as
  written, and a word where the benchmark's constructor takes a member of its enum
  (`MMLU(tasks=[MMLUTask.…])`) crashed inside DeepEval; each such word is now read into that
  member (`tasks: [high_school_computer_science]`), and one the enum lacks is refused naming some
  it has.
- **A DeepEval benchmark is answered by a model that obeys its prompt.** `AskModel.generate` read
  only JSON when a schema was asked for, and DeepEval's MMLU asks for a bare letter: every question
  raised `answer Field required`. A one-field schema now takes the reply itself, and a field of
  a few words (`Literal["A", "B", "C", "D"]`) the first of them the reply says. A package a
  benchmark imports only when it runs (`pandas`) is refused naming it, not raised. Measured
  through Bud Agent Flow's `budflow benchmark run`: gpt-4o-mini, 90 on twenty MMLU
  high-school computer science questions.

## 2026-11 — law 3 as the Bud Agent Flow corpus reads it (11 November)

Running the new checker over Bud Agent Flow's 168 shipped trees refused 29 of them, all with
`loader/repeated-with-no-claim` or `loader/a-key-that-changes-every-attempt`. Read one by one,
three of the rule's readings were wider than law 3, and each is narrowed here with a test:

- **A `together` is not repetition by itself.** Its branches are different stages, each run
  once: an email in one branch and a chat message in the other are two calls. What repeats is
  the *same* action called from two branches side by side, and that is still refused
  (`two_branches_calling_the_same_write_do_it_twice`). The old reading also replaced the
  context around a `together`, so a `together` inside a `repeat` lost the repeat; it now keeps
  it (`a_together_inside_a_repeat_still_runs_every_round`).
- **The stock memory tools are not held by the rule.** `bud/remember` and `bud/forget` in a
  `repeat` are how a round leaves what it learned for the next (Reflexion's buffer); the memory
  is the workspace's own (`a_round_may_keep_what_it_learned`).
- **A key bound from the round's own output is a warning.** The author wrote a claim, and a
  retry of one round produces the same output and so the same key. Whether two *different*
  rounds aim at the same thing is an intent the checker cannot see; a rolling plan whose every
  round posts a new update is the other reading, and the corpus has nine of them. A call with
  no claim at all inside a `repeat` or a retry is still an error.

The other trees were real defects (writes retried or repeated with no claim) and were fixed in
Bud Agent Flow by giving each action the key its business has.

## 2026-11 — the seven primitives, built (10 November)

`docs/97-PRIMITIVES.md` names seven building blocks (Shape, Origin, Store, Actor, Flow, Check,
Allowance) and eight laws, and shows that every PACT keyword and all 203 patterns at
agentic-patterns.com are made of them. Sixteen of the 76 kernel operations had no keyword and
none of the laws was a checker rule. `docs/98-PRIMITIVES-ENGINEERING-PLAN.md` is the plan that
closed both; its §9 says where the build differs from the plan.

### What an author can now write

- **`forks: yes`** on an `each`, `together`, `repeat` or loop stage: each item, branch or attempt
  starts from a copy, so three votes are three votes (`examples/kernel/self-consistency`,
  `tree-search`).
- **A board a team shares**: `shared-with: the-team` on a `remembers` entry, gated by
  `admitted-when:` and an `admitted-by:` agent that answers yes or no (`kernel/blackboard`).
- **A claim across a team, with a lease**: `same-request-key-across: the-team | the-workspace`
  and `claim-lasts:` on an action; the host supplies a `ClaimStore` (`kernel/work-queue`).
- **`keeps-taking: yes`** on an `each` (a growing work list), and **`does: stop`** with
  `stops: steps.<stage>.run` to cancel a run that was started without waiting.
- **`detectors:`** in a workspace, used as `looks-like:` in a condition and as "anything that
  looks like <name>" in redaction and interceptor sentences; **`gets-hidden-values: yes`** on an
  action, so hidden values travel as placeholders and come back only there
  (`kernel/private-by-placeholder`).
- **`effect:`**, **`in-share:`** and **`looks-like:`** in `when-this`; a person's yes is bound to
  the exact request they saw (`kernel/canary`).
- **`carries:`** on a tool and **`writes:`** on an action (`kernel/no-leak`);
  **`rests-after:`** with **`rests-for:`** on a tool (`kernel/circuit-breaker`).
- **`stream of <shape>`** as an answer shape; **`cost-per-request-from:`** a run input, never
  above `cost-per-request-under:`.
- **`limits.unbounded: yes`**, only on a path `owners:` lists with `owned-by:`. Pydantic AI's own loop
  is now handed the step ceiling too, eight when the author wrote none (law 2, option A).

### What now holds that did not

- **The eight laws as `pact check` rules**, among them `loader/three-things-that-make-a-leak`,
  `loader/repeated-with-no-claim`, `loader/a-helper-allowed-more-than-its-caller`,
  `loader/written-from-a-source-it-refuses` and `loader/unbounded-without-an-owner`. Each
  part's effect class is computed, never declared, and `pact discover` prints it.
- **A change a learning cycle proposes goes through `pact check`** before it is scored or
  applied (law 8, `checking.py`).
- **A reference workflow runtime** in Python (`workflow_runtime.py`) runs a workflow stage by
  stage, so the new stage lines have run-time meaning outside a framework.
- **The TypeScript port says** it neither forks a loop stage, lifts the step ceiling, nor keeps
  a team's shared board, on `RunResult.unenforced`; the board is still offered under the same
  name, so both ports show the model the same tools.
- **`scripts/pattern-coverage.py --ops`** reports no kernel operation without a keyword; fifteen
  workspaces under `examples/kernel/` are cited as the shipped form of 61 patterns.

### Changed for existing trees

- An agent run on Pydantic AI's own loop now stops at the default step ceiling where it used
  to receive none; on PACT's loop nothing changes. A tree that relied on running unmetered there needs an owner's
  `unbounded: yes`.

## 2026-10 — production on Pydantic AI (the Bud Agent Flow round)

Running PACT trees in production on Pydantic AI 2.54, through
[Bud Agent Flow](https://github.com/BudEcosystem/Bud-Agent-Flow), drove these changes. Every
addition is checked by `pact check` (Rust) and held by the Python harness, and the whole suite
runs offline: 4114 tests, 1445 Rust and 2669 adapter.

### A pinned model's settings, held to what it takes (1 November)

- **`model-can.ignores`, `ignores-while-thinking`, `thinks-unless-told`** on a catalogue row, read
  from the Pydantic AI code this repository pins and recorded for GPT-5.5, GPT-5.4, GPT-5.4 mini,
  Claude Opus 5 and Claude Sonnet 5. `pact check` refuses a `settings:` line the pinned model
  would throw away (`settings.rs`: `loader/a-setting-the-model-ignores`,
  `loader/a-setting-ignored-while-it-thinks`) — `temperature: 0.2` on GPT-5.5 with no
  `thinking: none`, `top-k:` on any OpenAI model, any sampling on Claude Opus 5. Bud Agent Flow's
  `choose-model` and its bind-time check hold candidates and bindings to the same reading
  (`ModelEntry.ignored_settings`).

### Choosing a model by evals: benchmarks, your own checks, cost (28 October)

- **`needs.accept-when:`** — the figures a model has to reach to be used for an agent, one
  comparison per line, all of which hold: `mmlu.score > 50`, `terminal-bench.score >= 40`,
  `refund-tone.score >= 0.8` (any metric of the suite by its new `name:`, a DeepEval G-Eval
  included), `pass-rate >= 90%`, `cost < 0.05 USD`, `input-price`, `output-price`,
  `context-window`, `first-words-within`. Each name has its own unit and is refused where it is
  written when it does not fit (`accept.rs`, ten rules); `spec/accept-when.yaml` holds the Rust
  checker and the Python resolver to one reading. Catalogue figures are held before anything runs
  (`ModelEntry.satisfies`), suite figures after the candidate runs its suite
  (`selection.held_after`; `CaseOutcome.scores` keeps every metric score).
- **Named benchmarks.** `models/catalog.yaml` declares `benchmarks:` — seventeen ship, eleven
  measured by DeepEval (`runs: deepeval:MMLU`) and six by their own harness (`runs:
  host:terminal-bench`) — each with its aliases and scale; a row's score under a name no
  benchmark has is refused. `benchmarks.record` writes a figure with its provenance, and copies the
  distribution's row first so recording a score never drops where a model is served.
- **In Bud Agent Flow:** `budflow choose-model --candidate URL#MODEL …` runs the suite on each
  candidate and chooses by `accept-when:` and `prefer:`; `budflow benchmark record|run` writes a
  figure; `budflow run` refuses a bound model whose catalogue figures miss a line.

### Modalities, interfaces, templates, turns and tool schemas from the server (27 October)

Designed in [`docs/96-MODALITIES-INTERFACES-TEMPLATES-TURNS.md`](docs/96-MODALITIES-INTERFACES-TEMPLATES-TURNS.md),
which also lists what is still pending at run time.

- **Voice, documents, video, embeddings.** Two answer shapes, `documents` and `video`. Six model
  kinds (`language`, `decision`, `embedding`, `transcription`, `speech`, `reranking`), held per
  line by a new `model-kind:` attribute (`loader/the-wrong-kind-of-model`). `agent.voice:` says how
  an agent listens and speaks — the pipeline, who may interrupt, the transcriber, the speaker and
  its voice, the languages, how long a pause ends a turn, whether the sound is kept — each line
  held against the catalogue (`voice.rs`). A transcriber and speaker on this machine now keep a
  caller's voice here behind a hosted language model, needing only `llm` in `allow-egress:`.
  `knowledge.embedded-by:` and `reranked-by:` name the models a set of documents is indexed and
  ordered with, which makes meaning-search writable on an air-gapped box for the first time.
- **`needs.scores:` can be satisfied.** A catalogue row may now record `benchmarks:` (it was
  refused, so every score requirement emptied the candidate set), and `speed:`.
  `needs.prefer: cheapest | fastest | best-on-the-evals` orders the models that pass.
- **Interfaces.** `interface: yes`, `implements:` and `chosen-by:` on tools, skills and sets of
  documents: one `email` contract, Gmail and Outlook as its implementations, picked per person by
  the host or per run by a run input. An implementation says only how it reaches its server
  (`calls:`, `passes:`), may ask more of a person and never less, and is written out longhand
  from its interface by the loader (`interfaces.rs`, fourteen rules). `tool.category:` labels a
  tool for finding.
- **Jinja.** `template-language: jinja` lets an agent's words choose and repeat, in the dialect
  Jinja2 and MiniJinja both render one way — no includes, macros or calls, the shared filters
  only, names written with `_` (`jinja.rs`; `holes.fill(language="jinja")` renders it sandboxed).
  Which texts are filled is now `template: yes` in the schema.
- **Turns.** `agent.turns:`, `variant.turns:` and `case.turns:`, from `system`, `developer`,
  `user`, `agent` and `tool`, with tool calls and attachments; standing instructions only at the
  start, every call answered (`turns.rs`).
- **Tool schemas from the server.** `pact-sync <server>` records what an MCP server offers into
  `resources/<server>.yaml` as `published:`; `tool.schemas-from: the-snapshot | the-server` sends
  the server's own arguments while which actions may be called, and what needs a person, stay
  written here. `pact check` holds `inspects:`, `same-request-key:`, `bind:` and `passes:` to the
  recorded arguments (`snapshots.rs`); `resource.if-it-changes:` says what a run does when the
  server changed, and a change an approval rests on always stops it
  (`mcp_bridge.when_it_changed`). `tool.unlisted-actions: each-call-asks-a-person` offers what the
  server adds behind a person.
### Plugins: code a runtime loads, named, versioned and governed (26 October)

- **`plugins:` (D29, narrowing R17).** `plugins/<name>.yaml` asks whatever runs these agents
  to load a package: `package:` with its registry (`npm:@acme/crm-tools`,
  `pypi:acme-crm-tools`), `version:` as a range in that registry's own grammar, the plugin's
  own `config:`, `if-it-cannot-be-loaded:` (`refuse-to-start`, the default, or
  `run-without-it`) and `applies-to:` (`the-agents-that-name-it` or `every-agent`); an agent
  names the plugins it needs on `plugins:`. `S-EXEC`, so adding one needs a person (D23).
  `bundle.brings:` and `needs-a-person-to-approve:` gain `plugins`.
- **`pact check` reads the request and never the package** (R5, D17;
  `crates/pact-loader/src/plugins.rs`): `loader/plugin-package-has-no-registry`,
  `loader/plugin-version-is-not-a-range` (npm ranges by `nodejs-semver`, pypi specifiers by
  `pep440_rs`), `loader/plugin-secret-written-in-the-file` (a key naming a token, secret,
  password or API key holds `{by-reference: …}`), and the note
  `loader/plugin-runs-only-where-loaded` naming the agents a `refuse-to-start` plugin keeps
  to the runtimes that can load it. A plugin nothing names is `loader/nothing-points-at-it`;
  `plugins/<name>/plugin.yaml` is the folder form. `pact discover` lists each agent's plugins
  with the default written out; a plugin moves the workspace digest and the doc-digest of a
  workflow that reaches its agent, never the contract-digest.
- **Both ports refuse or report what they did not load.** A missing `refuse-to-start`
  plugin ends the turn before the first model call with `halted: plugins-not-loaded` and
  `turn.run.failed`; a missing `run-without-it` one is named on `unenforced`. A host that
  loads plugins passes `run(loaded_plugins=)`. Every lattice gains `plugins`, `unsupported`
  on every shipped transport, so the conformance report states it before execution.
  `examples/plugin-desk/` is the worked example; `tests/trees/a-desk-that-needs-a-plugin/`
  and `tests/trees/a-plugin-with-no-registry/` the refusal and the error.

### Tests over recorded runs (18 October)

- **A suite says which runs it is a score of.** `population: past-runs` with `from-the-last:`
  replays real runs with every write stubbed; `sampled-frame` with `sample:` and `reviewed-by:`
  puts a share of finished live runs in front of reviewers; `sliced-by:` breaks the score down by
  what each run was given; `runs-every:` re-runs the checks on a timer port's clock (02W §2.13).
  `pact check` refuses each line that would load and do nothing: a sample with no share or no
  reviewer (`schema/missing-companion`), a line only another population reads
  (`loader/a-line-this-suite-never-reads`), a slice no workflow held to the suite accepts
  (`loader/slices-by-what-no-run-is-given`), a schedule no clock can keep
  (`loader/every-is-not-a-time`). `populations.py` reads them, and says which runs a sample
  takes (by each run's own id, so every runtime samples the same runs) and each slice's verdict.
- **Two more rule shapes, wherever a rule is written.** `program:` names a carried `pure` program
  that passes or fails the answer with its reason (a program that is not pure is
  `loader/only-a-pure-program-grades`; one the workspace lacks is `schema/no-such-name`, WF-34's
  program half), and `library:` one of four ready-made checks (`library_checks.py`):
  `numbers-come-from-the-source`, `quotes-are-word-for-word`, `cites-its-sources` and
  `only-goes-up`, which hold an answer to what the run was given (`RunResult.given`, new) and what
  its calls returned. Both are decided before any judge. `tests/trees/workflows-48-invoices`
  checks its reader with `library: numbers-come-from-the-source`, as 02W §5.2 prints it.

### The rest of what Pydantic AI keeps in files, and built graphs, imported (18 October)

- **`pact-import --as mcp-json | pydantic-evals | agent-folder | skills`.** An `mcp.json` becomes
  one `resources/<server>.yaml` per server (a command, a credential or `${...}` in an address is
  `endpoint: host/<server>`; `args`, `env`, `cwd` and `headers` are named and never copied); a
  pydantic-evals dataset file becomes `evals/suite.yaml` and `evals/cases/`, each evaluator as
  the registry's new `evaluator.` door says and metadata a named loss (the package is never
  imported); a folder of harness agent definitions becomes `agents/`; a Skills directory
  becomes `skills/`. Each kind meets its reader in one place, `importing.read_files`, for
  `pact-import` and a host alike; a file is read by `importing.read_mapping`, whose refusal
  names the problem and its line, never the text there (an `mcp.json`'s lines hold tokens); a
  folder's hidden entries and links are named and never read.
- **Skills out as a directory.** `pact-pydantic-ai PATH AGENT --skills DIR` writes the agent's
  skills as a harness Skills directory, every PACT line kept in `SKILL.md`'s frontmatter and
  `references/`, `scripts/` and `assets/` copied, so importing it back gives the same skills.
- **A built pydantic-graph `Graph` read as a workflow** (`pydantic_graph_reading.workflow_of`),
  through public attributes and without running a step: steps as `call` stages on host actions
  to write, decisions as rules-rung `decide`s, maps and broadcasts as `each` and `together`, a
  branch back as `repeat`; `pydantic_graph_lowering.graph_of` goes the other way, and export
  then import gives the workflow's structure again. `pydantic-graph` is now a declared core
  dependency (Pydantic AI already brought it).
- `tests/parity/` holds the graph rows G1 to G9 (147 rows), and no row waits for an importer.

### A workflow's policy question held to its call (16 October)

- **`loader/shows-nothing-can-supply` reads a workflow's `policy:`.** A question a workflow's
  policy puts about a gated call shows that call's own arguments (`Question.about_call` keeps
  the names the call is given), and the check that says a `shows:` name is dropped in silence
  walked only agents' parks. So a question only a workflow's policy put could show
  `item.blast-radius`, a name no call carries, and load clean while the person approving was
  shown one value fewer than written. It is now held the same way, with the action's own names
  in the fix. Found by Bud Agent Flow's corpus case #103, whose incident commander was to read
  each containment's blast radius and rollback.

### An empty phrase, a decide's own question, and a negation in the field before (14 October)

- **`loader/an-empty-phrase`.** Every answer contains the empty phrase, so a rule with one
  (`must-not-contain: [""]`, or a hole filled with `""`) loaded clean and failed every answer:
  each checked answer was asked for again and every request went to the backup; under
  `must-contain:` or `must-say-one-of:` it held for every answer. `pact check` now refuses an
  empty or blank phrase wherever a rule is written, and says that `[]` checks nothing. Found by
  Bud Agent Flow's *Route to a specialist* template, whose `never-say` hole fills
  `must-not-contain:`.
- **A question a `decide`'s person rung asks is the workflow's.** Only a stage's, a limit's and
  a failure plan's `asks:` counted, so a workspace question only a rung asked was read as an
  agent's: it had to say `if-nobody-answers:`, and an `escalate` written there loaded and was
  never read, since a decide's silence stops the run. It is now a workflow's question, so the
  line is refused (`loader/an-agent-only-spelling`, which now says what a rung's silence does and
  that a reminder's `hands-over-to:` passes the question on first). A question nothing names
  (a tree begun from a template, before the `decide` that asks it is written) is held to neither
  reader's lines, since the one an agent would need is the one a workflow refuses:
  `loader/nothing-points-at-it`, which reads the same names, alone says it takes no effect. Any
  other question some line names keeps `if-nobody-answers:`: a gate reads it when a workflow's
  call is gated as when an agent's is, whether the gate is a policy's `ask-a-person` rule or a
  resource's `asks-to-connect:` or `asks-to-run:` reached through a tool only a workflow calls.
  Found by Bud Agent Flow's *Sort and route an inbox* template.
- **A negator in the field before is that field's** (`evals._stated_at`). The window looked back
  across a line break or a quote, so a reply field ending *"... we can't"* negated the
  `path: simple` written after it, and a correct answer graded FAIL (*Route to a specialist*,
  recorded live). The window now stops where the value's own field begins: a string closed by
  `,` `:` `}` or `]`, or a line that starts `<key>:`. A lone quote or line break is no boundary,
  so *not "approved"* is still a refusal, and a negator ends at any space, a line break too.
- Tests: 7 Rust (`a_question_a_decide_asks_is_the_workflows.rs` (5),
  `an_empty_phrase_is_refused.rs` (2)), 2 adapter (the field-before cases in
  `test_a_negation_is_a_word_not_part_of_one.py`), each failing without its change.

### A route back, a field a stage word hides, and a negation inside a word (14 October)

- **`loader/a-route-back-to-an-earlier-stage`.** A workflow's stage runs once a run and keeps
  what it did under its name, so a line that led back to a stage the run had already been
  through (a declined diff sent back to its dry run) loaded, and the second visit was answered
  with the first visit's answer: the run went round the same stages for ever. `pact check` now
  refuses such a line where it is written, in one `steps:` or any inside it, and says to put the
  stages that run again inside a `repeat`. Found by Bud Agent Flow's corpus case #94.
- **`loader/an-answer-field-a-stage-word-hides`.** `steps.<stage>.outcome` (and `.label`,
  `.decided-by`, `.answered-by`, `.ended`, `.rounds`, `.run`) reads what every stage has besides
  its answer, so a callee whose answer has a field of one of those names could never have it
  read: the binding loaded and read the stage's own word. It is refused where it is read, with
  the fix to rename the field. Found by Bud Agent Flow's corpus case #102 (a sub-workflow
  answering `decided-by`), and it caught pattern AP15's workflow reading its agent's `outcome`.
- **A negation is a word, not part of one** (`evals._stated_at`). The negators were matched as
  plain substrings, so the `no ` at the end of *Merino* negated the expected value written after
  it and a correct answer graded FAIL (Bud Agent Flow's corpus case #76). Each now begins at a
  word's start (`n't` still ends one).
- Tests: 4 Rust (`a_route_back_to_an_earlier_stage_is_refused.rs`,
  `an_answer_field_a_stage_word_hides_is_refused.rs`), 2 adapter
  (`test_a_negation_is_a_word_not_part_of_one.py`), each failing without its change.

### A stage named `done` (13 October)

- **`loader/a-stage-named-done`.** `done` is where a route ends: a `then:` line or a label that
  says `done` ends the run, the item, the round or the branch there. A stage of that name was
  accepted and could never be reached (a run compiled from it ended where the stage was meant to
  run); `pact check` now refuses it where its name is written, and says to give it another.
  Found by Bud Agent Flow's corpus kit, whose test tree named its answer stage `done`.
- Tests: 2 Rust (`crates/pact-cli/tests/a_stage_named_done_is_refused.rs`), failing without the
  rule.

### An agent somewhere else, reached over A2A (13 October)

- **`resource-kind: a2a-agent`** (N1). A remote agent that speaks A2A is a resource like an MCP
  server, with no field of its own: `endpoint:` where it is (held to `allow-egress: [tools]` when
  it is off this machine), `auth:` where its credential is kept, `asks-to-connect:` the question
  answered before it is first asked anything, and `tool-snapshot-digest:` (with its date and
  maximum age) what its card said when somebody read it. A tool reaches it with `connect:`, and
  that tool's `actions:` are the skills of the card the model may ask, each by the skill's id.
- **Two shapes of such a tool are refused.** One that asks it for no skill
  (`loader/a-remote-agent-asked-for-no-skill`), and an action that says `answers-with:`
  (`loader/a-remote-agent-answers-in-words`): what comes back is words a remote agent wrote,
  fenced off as text nobody here reviewed, never values a run acts on.
- **`pact_adapters.a2a_bridge`**: `card_digest` (canonical JSON of the card as served, its
  signatures aside: what `tool-snapshot-digest:` pins), `check_card` (a skill the tree asks for
  that the card does not list, a card that is not the one pinned, a review past its maximum age),
  and `reply` (the reply fenced as `mcp_bridge.quarantined` fences a server's prose).
  `mcp_bridge.check_pin` is the one reader of the three `tool-snapshot-*` lines for both, and
  `quarantined(what=)` says whose words they are. `mcp_toolset_for` defers such a resource's tools
  with a reason naming the A2A client's two calls, rather than as a kind it does not know.

### Where a model is served: `served-by.region` (12 October)

- **`served-by.region`** on a catalogue row's `served-by:` entry names the region that runtime
  serves the model in, as the runtime names it (`us-baa-region`). A workflow's `data-stays-in:`
  names a region and a model not served there is refused, and until now no line could say where
  a model is served. The resolver reads it as `ModelEntry.regions`, each region with the endpoint of
  the entry that names it, so a call is held to the runtime the host binds; a row that names no
  region is served in none, never in every one.

### How much of a limit is used, read in a decide's rules (12 October)

- **`used.<ceiling>` in a `decide`'s rules.** 02W §2.0 reads `used.<ceiling>` (how much of a
  limit is used, as a percent) in `when-this` lines, and a decide's rules are `when-this` lines,
  yet the loader read it only in a `repeat`'s `until:` and refused it in a rule
  (`loader/a-binding-to-nothing`, "is read only in a condition"). It is now read in every
  condition and still refused anywhere else (a `bind:`, an `over:`, a `call:`).
- **A share of a limit nobody writes is refused.** `used.<ceiling>` reads how much of a pot is
  spent, so its ceiling is one a pot keeps (`cost-per-request-under`, `tokens-at-most`,
  `tool-calls-at-most`) written in a `limits:` group around the stage that reads it: its own, a
  stage it is inside, or the workflow's. Any other was read as nothing, and a rule over it never
  fired; it is now `loader/a-share-of-no-limit-around-it`, with the line to write.

### An OpenAPI description imported as reviewed tool files; blanks in an address (12 October)

- **`pact-import --as openapi FILE [--out DIR]`** (decision P10). Each operation of an OpenAPI 3
  description becomes `tools/<operation-id>.yaml`: a `url:` tool whose address is the API's name
  (bound by the host to the API's address and its credentials) and the path, one action named for
  its `method:`, `takes:` from the path and query parameters or the JSON body's parts in PACT's
  shape words, and `answers-with:` from the success answer when PACT can say all of it. An object
  is a named shape, added to `workspace.yaml`'s `shapes:`. Nothing is guessed about an effect: an
  operation that does not declare it (`x-pact-reads-only: true` or `false`) gets no `reads-only:`
  and a *Needs a look* line, so it stays a write that cannot be undone until a person decides. The
  security schemes are named in a comment, never written as a value. The `ImportReport` accounts
  for every key read, down to each schema keyword: what PACT cannot say (a `oneOf` of several
  shapes, a free-form object, a shape that contains itself) is named and left out, never
  flattened. Held on ten public descriptions under `tests/trees/openapi/`, each with its licence
  recorded: every written file passes `pact check`. A list in the address is written as the
  server reads it: `list of ...` when OpenAPI's default spelling holds (one pair per item in the
  query), `text` with what joins the items when the server reads one value (`explode: false`),
  and any other spelling (`deepObject`, `matrix`, ...) reported and listed to write by hand.
  `adapters/python/tests/test_an_openapi_description_imports_as_reviewed_tool_files.py`.
- **A blank in an address is an argument.** `url: host/pets/{pet-id}?tag={tag}` fills each
  `{name}` from the call's argument of that name, in the path or in a query (where it is left out
  when the call has none); a blank that no `takes:` or `bind:` line of the tool's actions fills is
  refused (`loader/a-blank-in-the-address-nothing-fills`). `method:`'s help now says where the
  other arguments go: the query for `get` and `delete`, one JSON body for `post`, `put` and
  `patch`. `crates/pact-cli/tests/an_address_leaves_blanks_only_for_arguments.rs`.

### Deciding by models and people; money on a workflow's paths; one pot per run (12 October)

- **A decide may ask an agent, then a person** (02W §2.5). A rung of `by:` writes exactly one of
  `rules:`, `agent:` (an agent whose `answers-with:` has one `one of` line naming the stage's
  labels, and may add `not-sure`, which passes the decision on) and `asks:` (the person rung, a
  question whose answer has a `one of` line naming the labels; always last). `if-unsure-below:`
  is a decision model's score under which it passes the decision on; `if-it-disagrees: go-on`
  passes it on when this rung picks another label than the rung before. Refused: a rung with
  none or two ways (`loader/one-rung-one-way`), a person rung that is not last or a first rung
  that disagrees with nobody (`loader/a-rung-out-of-order`), an agent or question whose labels
  differ (`loader/a-label-with-nowhere-to-go`, WF-15), a last agent rung that may pass the
  decision on, by `not-sure`, `if-unsure-below:` or `if-it-disagrees: go-on`
  (`loader/a-decide-that-can-run-out-of-rungs`, WF-16), and `if-unsure-below:` on an
  agent with no decision model (`loader/sure-only-a-decision-model-can-be`, WF-17). Read in
  Python by `conditions.Rung`. `crates/pact-cli/tests/a_decide_cannot_run_out_of_rungs.rs`.
- **A decision model is a catalogue row with `kind: decision`** (02W §2.12): a trained
  classifier that answers a label and a score. An agent on decision models only needs no
  `instructions:`, and `pact discover` lists it as runnable. `resolve.ModelEntry.kind`.
  `tests/trees/workflows-48-invoices` now sorts its attachments as 02W §5.2 prints it.
- **Money moves only past a person or a written rule, on a workflow's paths too** (WF-23
  extended, WF-24, F1). A stage calling a `spends-money` action nobody guards is told about
  (`loader/money-moves-with-nobody-asked`) when a path reaches it with no wait a person answers
  and no decide by written rules or a person on the way: a warning on a path from the start, as
  on an agent, and refused on a path from a decide an agent may choose for. A write that cannot be
  undone on a path an agent may pick is refused (`loader/a-model-chose-what-cannot-be-undone`, in
  place of the note `loader/cannot-be-undone-and-nobody-asked` on that call). A call to a workflow is judged by that
  workflow's own checks. `crates/pact-cli/tests/money_moves_only_past_a_person_or_a_written_rule.rs`.
- **A run has one money pot** (WF-31, R32). `cost-per-request-under:` on a stage is its share of
  the run's figure; a share with no pot, or shares adding up to more than their pot, is
  `loader/a-share-of-no-pot`. `limits.counted-per:` (`run`, `connection`, `team`, or in a
  workflow a binding) and `limits.resets-every:` say what a ceiling is counted across and when it
  starts again (`loader/counted-across-nothing`); the Python harness counts one run and says a
  wider count on `RunResult.unmetered` (`Limits.across_runs`).
  `crates/pact-cli/tests/a_run_has_one_money_pot.rs`.
- **One table of answer shapes.** Each shape's spellings, words, example and JSON Schema
  fragment are one row of `questions._KINDS`, read through `Shape.json_schema`;
  `pydantic_ai_interop._SHAPE_SCHEMAS`, the second copy, is gone.
  `adapters/python/tests/test_one_shape_table_and_the_rungs_are_read.py`.

### A tree is the same wherever it is checked out; a wait hears its own events (12 October)

- **An empty folder contributes nothing.** A folder with no file in it, at any depth, is no part
  of the document: not a field, not a note. Git cannot carry an empty folder, so a `questions/`
  left empty read as `questions: {}` here and as nothing in a checkout of the same commit, and the
  two digests differed, so a journal recorded under one would not replay under the other.
  `crates/pact-cli/tests/an_empty_folder_contributes_nothing.rs`.
- **A wait hears only its own events** (`question.only-when:`, N193). In a question a workflow
  asks of a port, `only-when:` lines in the one condition grammar say which events the wait hears:
  each looks at what the event brought, `value: event.<field>`, and compares it with a figure or a
  value the wait can read (`is: {value: item.custodian-id}`), so the waits of an `each` that all
  listen at one port each hear their own item's; an event a wait does not hear is kept for the
  next. Refused: `only-when:` on a question asked of no port (`loader/a-line-this-stage-never-reads`),
  a line that looks at anything but the event (`loader/compared-in-the-wrong-shape`), a field
  that nothing arriving at its ports has (`loader/a-binding-to-nothing`, with the fields that
  do), and a comparison in another shape than the field's. `Question.only_when` and
  `Question.hears` read it in Python. `crates/pact-cli/tests/a_wait_hears_only_its_own_events.rs`,
  `adapters/python/tests/test_a_wait_hears_only_its_own_events.py`.
- **A circle through an agent has its caret on the agent's `uses:` entry** the fix names, for a
  circle of any length, and says each hop after a `uses` as `, which calls`
  (`loader/a-workflow-its-own-agent-starts`).

### Workflows: failure plans, undo, silence, and the five worked trees (9 October)

- **What happens after a failure is one record** (02W §2.7, F2). A workflow stage writes
  `if-it-fails:` with `after-that:` (`use-a-backup`, `carry-on`, `ask-a-person`,
  `wait-for-a-new-version`, `undo`, `stop-and-say-so`) and the line each choice needs:
  `backup:` (called with the stage's own `bind:`, held to the backup exactly as a `call:` is:
  an input left empty, one it does not take, or one of another shape is
  `loader/a-call-that-does-not-fit`), `carry-on-with:` (fields the stage answers with, else
  `loader/a-binding-to-nothing`; each value a binding read like any other, in the shape of
  the field it stands in for), `asks:` (the workflow's question, wherever it is written), `new-version-of:`, `undo:` and `undo-where:` (only
  when `undo:` names an `each`). `gives-up-after:` is a moment. A stage's `when-it-runs-out:`
  of `use-a-backup`, `wait-for-a-new-version` or `undo` takes its companion from the same
  record (`schema/missing-companion`), and a workflow's own ceiling cannot use a backup or a
  version. An agent's loop may not write it.
- **A write says how it is undone** (02W §2.12). `action.undone-by:` (a `<tool>/<action>` or a
  workflow: then the action is *Changes*) and `action.status-check:` (a read asked before a
  retry). An undo — an action's, a stage's or a workflow's — that only reads, or takes an input
  the write's inputs and answer cannot fill by name and shape, is
  `loader/an-undo-that-does-not-fit` (WF-26); a status check that writes, or that the call's
  own inputs cannot fill, is `loader/a-status-check-that-does-not-fit`. A workflow stage
  calling a write with no undo and no *Ask before* gets the note
  `loader/cannot-be-undone-and-nobody-asked` (WF-25).
- **Silence never approves, by structure** (02W §3 WF-20, WAIT-4, R13, R50). The
  `nobody-answered` exit of a wait a person answers may not reach, before another wait a person
  answers, a stage whose call needs a person's yes (`needs-a-person:` or a rule in the
  workflow's policy), or a stage making a write (the same `<tool>/<action>`, agent or
  workflow) the wait's `answered` exit makes (`loader/silence-reaches-a-gated-step`, with a
  quiet place to send it instead). A wait only the clock or events answer has no gate, and
  silence walks on through every exit of it.
- **An `answer` is held to what its workflow answers with**: its `bind:` (in the workflow's
  own `steps:`) names only fields of `answers-with:`, fills every required one, each in its
  shape (`loader/a-call-that-does-not-fit`). A `values.<name>` binding is read in the
  value's `shape:`.
- **`pact waits` lists every workflow wait**: besides each `ask-someone` stage, each park a
  failure plan or a ceiling asks (`if-it-fails.asks:`, a stage's or the workflow's
  `limits.asks:`), whose silence stops the run and says so; a park on the workflow's own
  ceiling names no stage.
- **A judged check has a judge** (WF-34): a workflow's `judged:` check with no `graded-by:` on
  the checks it names is `loader/a-check-nothing-can-run`.
- **The five worked trees of 02W §5 load clean** — `tests/trees/workflows-16-trial-booking`
  (was `a-trial-booking-case`), `workflows-48-invoices`, `workflows-69-reflexion`,
  `workflows-79-supervisor`, `workflows-60-interconnection` — with the agents, tools, programs
  and values they name. Fixed on the way: an `answer` stage hands back its `bind:` (it was
  refused as a call-only line); a port's `same-conversation-when:` may name a part of a named
  shape (`invoice.vendor-tax-id`); a repeat's `comes-from:` may name a stage some rounds skip
  (such a round adds nothing); and the trees write retention in days and `one of` choices
  in block maps.
- Conformance tests `every_example_loads_clean`, `silence_never_approves` (a mutation sweep of
  every `nobody-answered` against a separate reading of the tree, and the first diagnostic
  02W §3 prints), `a_failed_item_is_kept_not_dropped` and `undo_reverses_exactly_what_succeeded`
  (loader halves), `a_judged_check_has_a_judge`. Python: `moments.FailurePlan` on
  `ir.StageSpec.if_it_fails`. 56 kinds.

### Workflows: waits, questions, reminders, time, ports and value tables (9 October)

- **A wait is still a question, and the clock and events answer it** (02W §2.8, R12 reopened).
  In a question a workflow asks, `asked-of:` may name `the-clock` (a time-only wait whose time
  is `answer-within:` and whose one exit is `nobody-answered`) or a port (an event); `says:` and
  `answer:` are required only where a person or a group is asked
  (`loader/a-question-with-nothing-to-say`, WF-22). `answer-within:` is a `moment`. New lines:
  `answered-by:`/`enough-is:`, `asked-in:` (only for a channel — written `"#name"` —,
  `the-requester` or an outside contact: `loader/asked-in-for-someone-who-chooses`, WF-36),
  `urgency:`, `not-the-same-as:`, `needs-signature:`, `starts-with:`, `ordered-by:`,
  `counts-events-from:` and `reminds-at:` of the new `reminder` group (`at:` and exactly one of
  `nudges`, `tells`, `hands-over-to`, `runs`). `question-rule.first-times:`.
  `loader/nobody-can-answer` (WF-21) also covers a question a workflow asks naming nobody, the
  clock with no time, a question only the clock or events answer that asks for an answer, and a
  reminder or milestone with none or two actions. A question a workflow asks has no
  `if-nobody-answers:` (`loader/an-agent-only-spelling`, WF-40, with `when-it-runs-out:
  answer-with-what-it-has`); one no workflow asks still must. What only a workflow reads,
  written where an agent reads it — the clock or a port as an answerer, a moment as a deadline,
  a workflow's `when-it-runs-out:` choice, `join` on an agent's port — is
  `loader/a-workflow-only-spelling`.
- **Ports answer workflows** (02W §2.9, R23 and R44 reopened). `answers:` names an agent or a
  workflow; new `accepts:`, `bind:`, `only-when:` (read by the one condition reader),
  `signed-with:`, `in-time-zone:`, `if-missed:`, `per-row-of:` (timer lines, refused off a
  timer), `answer-within:`, `counts-as-the-same-for:`, `ordered-by:`, `undo:`, `then-run:`.
  `if-still-running:` has six choices on every kind of port and lost its "only a timer"
  refusal. New rules: `loader/an-event-the-wait-will-never-hear` (WF-19),
  `loader/a-key-that-is-not-a-field` (WF-27), `loader/overlap-with-no-key` (WF-28), the note
  `loader/a-port-that-cannot-start-a-run` (WF-29).
- **Time** (02W §2.10): `limits.finishes-within:` is a `moment`; `starts-from:`,
  `paused-during:` (`loader/a-pause-for-something-that-does-not-wait`, WF-32), `milestones:`,
  `at-once-at-most:`, and five workflow choices for `when-it-runs-out:` (`use-a-backup`,
  `carry-on`, `wait-for-a-new-version`, `undo`, `wait-its-turn`). A moment read from a date or
  counted in business days, or a workflow's timer at a time of day, with no zone on the line or
  the workspace is `loader/a-time-with-no-zone` (WF-30).
- **Value tables** (02W §2.12): `value.shape: table` with `rows-are:` a named shape; every row
  is held to it, and `workspace.calendar:` and `per-row-of:` name tables
  (`loader/a-table-that-is-not-one`; a calendar's rows have a `date` part). A value a run reads
  by name (the calendar, `per-row-of:`, a `values.<name>` binding, now held to the values there
  are) stays in the document under `values:`; every other figure is put in place and removed as
  before.
- **`pact waits` lists every workflow wait** with `waiting-for-a-person`, `waiting-for-a-time` or
  `waiting-for-an-event`, its stage, where silence goes and a deadline written as a moment.
- Python: `pact_adapters.moments` (`Moment`, typed, with `Reminder` and `RegionLimits`),
  `ir.PortSpec`'s new lines, `ir.values_of`/`ValueSpec`, `Question`'s new lines and
  `Question.asked_by` (a workflow's own question first), `Rule.first_times`, and the three
  reasons in `suspension.REASONS`. Fixture `tests/trees/a-trial-booking-case` (#16); conformance
  tests `the_clock_is_somebody_who_answers`, `an_event_finds_only_its_own_run`,
  `overlap_is_said_once_per_port`, `a_question_appears_where_its_answerer_chose` and
  `a_table_is_rows_in_one_shape`. 55 kinds.

### Workflows: one condition grammar, decide by rules, combine rules (9 October)

- **One condition grammar, read by one function on each side** (02W §2.6, F1 reopened).
  `when-this` gains `value:` (a binding), `less-than:`, `contains-any-of:` and `is-empty:`, so
  there are six condition words, and `tool:` is no longer required. The right-hand side is a
  `comparand`: a figure written as the value is declared (`5000 USD`, `85%`, `0.85`,
  `2026-10-09`, `enterprise`) or exactly one of `{value: <binding>}`, `{now-plus: 14 days}`,
  `{now-minus: 30 days}` (`schema/not-a-comparand`). An approval rule's `when:`, a routing rule's
  `when:` and a repeat's `until:` are held by `crates/pact-loader/src/conditions.rs`, which
  tells the same mistake in the same words in every position: `loader/compared-in-the-wrong-shape`
  (WF-18, extended) now refuses a value compared with a figure of another shape wherever the
  shape is declared (a score against money, a date against a number, money against
  `now-plus:`), a line that looks at both `tool:` and `value:` or at neither, `tool:` outside an
  approval rule and `value:` inside one, and a `{value:}` or `{now-plus:}` comparand in an approval rule (a gate has only the call). `loader/threshold-is-not-a-figure` covers `less-than:`
  too. There are no combinators; "or" is two rules (`or_is_two_rules`).
- **Python's one reader**: `pact_adapters.conditions` — `holds(line, value, read=, now=, zone=)`
  answers every word (`None` when a line cannot be told), `all_hold` and `choose` read a rules
  rung. `now` is the caller's, so a replay reads the journaled `now`; days count on the calendar
  in the value's zone (`{now-plus: 1 day}` is 25 hours across the autumn clock change), hours on
  the clock. The approval gate's comparisons go through it (`questions._atom_stops`; its lenient
  twin is gone), so the new words work in a policy.
- **Decide by written rules** (02W §2.5, rules half): `stage.by:` takes `rung`s, a rung its
  `rules:`, each `route-rule` its `when:`, `choose:` and `because:`, read into
  `ir.StageSpec.by`. `loader/a-label-with-nowhere-to-go` (WF-15) refuses a label the stage's
  `chooses-between:` lacks, offering the nearest; `loader/a-decide-that-can-run-out-of-rungs`
  (WF-16) a `decide` with no rung, or whose last rung is rules with no "otherwise".
- **The six combine rules mean one thing** (`pact_adapters.combine.Combine`): each a fold with an
  associative `join`, so items combined inside a segment and segments combined by a parent come
  to the same result, ties included (the earliest item wins), held by a property test. The
  spellings are read from `spec/schema.yaml`'s one copy.
- **Review fixes.** A gate stops a call that carries its argument as null (`amount: null`
  cannot be told against `200 USD`; only a call that leaves the argument out is not the call
  the rule is about), as it did before the one reader. A time of day is compared as a time
  (`more-than: 14:30` loads, is held to a `time` value, and is read as a time, never by its
  hour). The gate reads a date and time an argument carries with no offset in the workspace's
  `time-zone:` (`Gate.zone`). `add up` sums money exactly, to the most decimal places written
  (`0.004 USD` twice is `0.008 USD`, `1000 JPY + 1 JPY` is `1001 JPY`), and refuses money with
  a bare number. `top <n> ... by <field>` ranks dates, moments and times as the condition
  reader orders them (`conditions.ordered_as`), not by their year. `Rule.fires_on`, a twin of
  `Rule.stops_on`, is gone.
- Fixture `tests/trees/an-invoice-case/` (#48's routing and tiers); conformance tests
  `one_grammar_for_every_condition`, `compared_in_its_own_shape`, `or_is_two_rules` and
  `a_decide_cannot_run_out_of_rungs`; an `until:` of `tool:` lines is now refused (WF-18) and
  WF-14's positive half is tested.

### Workflows: bindings and shapes (9 October)

- **A binding reaches only what ran** (`crates/pact-loader/src/bindings.rs`). `pact check` refuses
  a binding that names nothing, offering the nearest three names (WF-4); one to a stage some path
  reaches the reader without passing, naming that path — unless the input it fills is
  `, optional` (WF-5); one to a stage that runs after the reader, or later in a repeat's round
  (WF-6); `item.` outside an `each` (WF-7); a `call:` picked from a binding with no `may-call:`
  (WF-9); a repeat's memory with no `comes-from:`, or one from outside the round (WF-13); an
  `until:` that reads nothing the round writes (WF-14); and a call whose `bind:` leaves a required
  input of its target empty, fills one it does not take, or binds a value of another shape (WF-39,
  the direct and auto-map rungs). The third printed example of design 02W §3 prints as shown.
- **Answer shapes gain `date`, `time` and `date-and-time`, and three ways to build on any shape**:
  `list of <shape>`, a name from the workspace's `shapes:`, and `<shape>, optional`, read by one
  Rust reader (`pact_schema::shape`, behind `schema/not-an-answer-shape`) and by
  `questions.Shape.parse(written, shapes, zone)`. A date and time written without a zone is read
  in the workspace's `time-zone:`, and refused when there is none. A shape made of itself is
  refused (`loader/a-shape-made-of-itself`). `shaped-like:` is held to the same shapes.
- **Memory between rounds** (02W §2.11): `lasts: one-run`, `comes-from:`, `combines-by:` (a
  repeat's `remembers:` only) and `kept-per:` (a workflow's or the workspace's), read into `Fact`.
- **Python**: `ir.AgentSpec` carries the workspace's `shapes` and `time_zone`; PACT's own Pydantic
  AI path shows a named shape as an object and leaves an optional line out of `required`; a
  question and a suspension carry the named shapes they use across a process boundary.
- **Review fixes.** What a repeat reads when a round ends (`comes-from:`, `until:`) must have run
  on every way the round can end — a decision can end it first — or WF-5 names the path. A first
  stage that reads a stage coming round to it again reads from later (WF-6), never "the path
  through ''". A `bind:` key written with dots (`fills.first-name`) is a part of the input's named
  shape: an unknown part is refused with the nearest three, the part's shape is held, and the
  input counts as filled only when every required part is (WF-39). A stage's `at:` and
  `in-time-zone:` are read once, at any depth, and a `bind:` key called `at` is never a moment.
  Until `value:` can be written in a condition, an `until:` of `tool:` lines only is not held by
  WF-14. A question's answer line marked `, optional` may be left out (`Question.validate`).

### Workflows: a `workflows/` collection and its structure (9 October)

- **A workspace can hold workflows.** `workflows/<name>.yaml` is a collection like `agents/`: a
  stage loop that belongs to no agent, with `accepts:`, `answers-with:`, `starts-at:`, named
  `steps:` and the five new `does:` values `call`, `decide`, `each`, `repeat` and `together`
  (design 02W §2.2, §2.3). A stage's `then:` gains `declined`, `nobody-answered` and `heard`. The
  workspace gains `time-zone:`, `calendar:`, named `shapes:`, shared `remembers:`, `owners:` and
  `release:`; a bundle may bring all of them. Two field types join the schema: `moment` (a length
  of time, or `{at:, after:|before:, counted-in:, in-time-zone:}`) and `combine-rule` (`keep-all`,
  `keep-the-latest`, `merge`, `add-up`, `vote`, `top <n> highest|lowest by <field>`).
- **`pact check` holds a workflow's structure** (`crates/pact-loader/src/workflows.rs`): a workflow
  with a mind of its own (WF-1), a stage that thinks (WF-2) and, the other way round, an agent's
  loop that writes a workflow's stage, or a line or an outcome only a workflow's stage reads
  (`limits:`, `checked-by:`, `checks-at-most:`, `undone-by:`, `then.declined:`, ...); a line
  beside a `does:` it does not belong to, an outcome under `then:` its `does:` never ends in
  (02W §2.4: a `decide` and an `answer` have no `then:`), and `items-at-most:` anywhere but an
  `each`'s own `limits:` (WF-3);
  workflows that call each other in a circle (WF-8); an `each` with no ceiling (WF-10) or whose
  items are told apart by position (WF-11, a write by a member of a called agent's `team:`
  included); a `repeat` with no bottom (WF-12); a version of
  something that has none (WF-35); a path that answers nothing (WF-38); a call to a name that is
  not here; and a workflow sharing a name with an agent or a program. Reachability walks a
  workflow and the inside of each `each`, `repeat` and `together`.
- **`forget-after:` is now `kept-for:`.** The old name loads for one more release with the warning
  `loader/forget-after-is-now-kept-for`; `Fact.kept_for` reads either.
- **A `then:` names the stages beside its stage**, never the ones inside it: `names: ^steps`
  resolves to the block the value is written in, then the nearest `steps:` it sits inside.
- **Python reads a workflow as a typed spec**: `ir.WorkflowSpec.from_workflow`, `ir.StageSpec`, `ir.Moment`,
  with the workspace lines a workflow is read under resolved once.

### A rewrite reaches an answer in a shape (9 October)

- **`replace the answer with what <a program> returns` rewrites a structured answer too.** A
  runtime whose agent answers in a shape (`answers-with:`) hands the chain the answer's fields,
  and the program's `takes: content: text` refused them, so the rule left every such answer as
  it was. The chain now hands the program the answer's JSON and reads its reply back as JSON;
  a reply that is not JSON leaves the answer exactly as it was and says so in `unenforced`, as
  any program's failure does (`interceptors._rewritten`).

### The loader as a wheel (9 October)

- **`pip install pact-adapters` brings the `pact` binary.** A new distribution, `pact-loader`
  (`pyproject.toml` at the root, maturin `bin` bindings over `crates/pact-cli`), installs the
  loader into the environment's scripts folder; `pact-adapters` depends on it at exactly its own
  version. Wheels are manylinux 2.28 for x86_64 and aarch64, linked with zig so a newer build
  machine asks for no newer glibc; the source distribution carries `spec/` and
  `models/catalog.yaml`, which the binary compiles in.
- **The loader is found beside the interpreter.** `pact_binary()` looks, after `PACT_BIN`, at a
  checkout's own build, then at the `pact` the wheel installed beside this interpreter (with its
  folder on no `PATH`), then on the `PATH`. A checkout's build now comes before anything on the
  `PATH`: a development environment has the wheel installed too, built from the source as it was
  at the last sync.
- **One script builds and proves what is published.** `scripts/build-wheels.sh` builds the
  wheels and the loader's source distribution, runs `twine check`, builds the loader from its
  source distribution alone, and runs `pact check` from the installed wheels outside the
  checkout. `.github/workflows/wheels.yml` runs it on both architectures and publishes on a tag,
  through PyPI trusted publishing, after the owner approves.

### Review fixes to the parity round (9 October)

- **A collection folder's own file still holds several entries.** `watch/watch.yaml` and
  `tools/tool.yaml` (the folder's name, or the kind the collection holds) are the folder's self
  file again; only a file named after another kind (`tools/catalog.yaml`) is one entry
  (FR-1.1.3 says so now).
- **`model: [a, b]` is a `FallbackModel` on PACT's own Pydantic AI path**:
  `build_agent(spec, models={id: model, ...})` makes the chain from the host's models, in the
  author's order, falling over on a provider error only.
- **The completeness test reads every capability in the installed Pydantic AI**, from its source,
  not only `pydantic_ai.capabilities`: `OpenAICompaction`, `AnthropicCompaction` and
  `BaseDurabilityCapability` have rows now.
- **Each parity row asserts its whole test column**, or `tests/parity/README.md` says why not;
  the export report names each ceiling it cannot carry.
- **A teammate asked twice in one step keeps its answer across a park** for another member that
  failed: the record is keyed by each call's slot.
- **A bank account is hidden only when it passes the IBAN check** (ISO 13616), so a hex digest, a
  dashless UUID or a URL segment that merely starts like one is left alone.

### The parity suite, and five defects the corpus hit (9 October)

- **`tests/parity/`**: one folder per 02P row Phase 1 compiles, each a fixture and an
  `expect.yaml`, run by `adapters/python/tests/test_parity.py`: the import accounts for every key,
  the report a person reads uses plain words, and each row's behaviour holds on PACT's own Pydantic
  AI path. One completeness test fails on any Pydantic AI name the registry has no row for, through
  seven doors (capabilities, `AgentSpec` keys, `ModelSettings` keys, message parts, stream events,
  `ToolDefinition` fields, `GraphBuilder` members). `ImportReport.in_plain_words()` is that report,
  and `pact-import` prints it first.
- **Two calls to one tool in one step are two calls.** The harness kept a step's results and
  refusals keyed by the tool's name, so a cleared call waited while a sibling of the same tool
  waited, and a no to one refused both. They are keyed by the call (`harness.slots_of`).
- **A pattern a bundle contributes is checked as a pattern.** Its `more-than: <limit>` hole was
  refused as a finished rule (`loader/threshold-is-not-a-figure`); it is held to its own
  `expects:` instead, as a workspace's pattern is.
- **`redaction.yaml` can name a social security number**, and a bank account in lower case is a
  bank account.
- **The "not a shape" refusal names only shapes that parse** (it offered descriptions such as
  "an amount of money, like `25.00 USD`").
- **`tools/catalog.yaml` is the tool `catalog`.** A file named after a kind directly in a
  collection's folder was read as the folder's own settings.

### New in the spec

- **Values known only at run time.** `{{run-inputs.<name>}}` and `{{remembers.<name>}}` may
  appear in an agent's `instructions:` and `help:`; the surrounding system fills them before the
  model reads the words. A hole naming nothing the agent declares is refused; `\{{...}}` keeps
  braces meant for the model, and braces that are nearly a hole get a warning.
- **Fallback models.** `model:` takes an ordered list; the next model is tried only when a call
  fails at the provider (never because an answer was wrong). Each model in the list is held to
  `allow-egress:` and `needs:` exactly as a single one is.
- **Answers checked before they count.** `checked-by:` holds a live answer to the same rule shapes
  as `evals:` (`must-contain:`, `must-not-contain:`, `must-say-one-of:`, `must-call-before:`,
  `judged:`); a failed check asks again with the reason, up to `checks-at-most:` attempts
  (default 2), then the run stops and names the rule.
- **Typed action results.** An action may say what it hands back with `answers-with:`, in the
  same shapes as an agent's answer. On an action that runs a `program:`, the two must agree.
- **Governed run-time composition.** `teamwork.may-start:` (`catalogue`, `narrowed-new`) lets an
  agent bring in others while it works. `pact check` refuses it without `limits.starts-at-most:`
  and `limits.nests-at-most:`; each start is journaled, counted across levels and paid from the
  request's pot, and nothing it starts is written into the tree.
- **Schedules.** A port's `every:` is held to one grammar where it is written, and an hour is
  never guessed; a port and its clock are read once, the same way, by every runtime.
- **Program bodies.** A `python` body is one `.py` file given `inputs` (keyed by `takes:`) whose
  last line is the answer; a `wasm` body reads its inputs as one JSON object on standard input and
  writes its answer as one on standard output. A host is handed everything it needs to run one.
- **Learning.** A cycle can be scored by the host's own runner from a kept baseline; "held for a
  person" is its own outcome; what a host hands the grader reaches the measurement it is for.
- **`feel:`** is a latency band a report measures against. It stops nothing; a run is stopped by
  a line with a figure on it.

### Held more tightly

- Nobody is asked to approve a call that at-most-once would refuse anyway.
- An amount nothing can read as a figure stops at the gate.
- A card number written with no-break spaces or dots between its groups is redacted too.
- A value written without a dash is one value, not its letters.
- A sentence is not something that was sent; an answer is checked before it is the answer.
- A deadline can be applied by a runtime that replays a journal.

### The Python adapters

- Run on **Pydantic AI 2.54**, import none of its private names, and never hand it a ceiling
  nobody wrote.
- One table, `pydantic_ai_registry.yaml`, says what every field becomes in Pydantic AI, and a loss
  row says who holds the line instead.
- The core installs with three packages (`pydantic-ai-slim`, `pyyaml`, `httpx`); every other
  framework is an extra. The catalogue and the schema travel with the package, and the loader
  binary is found one way by every command (`PACT_BIN`, then `pact` on the `PATH`, then the
  checkout's own build).

### Commits

- a card number parted by no-break spaces or dots is hidden too (5b53777)
- docs: the test counts are the counts (1139 Rust, 2370 adapter) (6578dd3)
- the test for an approved refund sent again now fails without the look (da506bc)
- what the branch added is held by a test, and three documents say what the code does (8b58ef6)
- `every:` is held to one grammar where it is written, and an hour is never guessed (2aa5da4)
- its own harness says what it does not hold, and its own builder holds what it was skipping (18d9d72)
- braces a model is meant to read, braces that are nearly a hole, and a variant's holes (c2ea8bc)
- the build made last answers, no private Pydantic AI name is imported, and a gate that cannot run the second port stops (f3e108b)
- an amount nothing can read as a figure stops at the gate (2b27eb2)
- the catalogue and the schema travel with the package (ae794e5)
- the mutation test breaks a copy, never the source other processes import (0f379b6)
- nobody is asked to approve a call at-most-once will refuse (257ea1e)
- `feel:` is a latency band, and stops nothing (640aed1)
- a value written without a dash is one value, not its letters (923be88)
- the Pydantic AI table says what budflow builds, and a loss row says who holds the line (e214203)
- a sentence is not something that was sent (ed471e0)
- held for a person is its own answer on a learning Outcome (2e5951c)
- the learning record is read from where it is written (5e11cdb)
- a port and its clock, read once for every runtime (0205d5f)
- a learning cycle a host scores with its own runner, from a kept baseline (800136c)
- what a host hands the grader reaches the measurement it is for (84dabab)
- governed run-time composition (may-start), and one place a grant becomes a member's ceiling (5f0f88e)
- an agent's answer is checked before it is the answer; a variant holds what it says (7bfef1c)
- a pinned server's schema is read by its current name (c3e47a1)
- what an agent is offered and what it can be sent cross the ir wall (c00f122)
- which stage runs now is the loop's own public answer (Loop.stage_to_run) (711d653)
- a projection is what the model reads, and the whole answer is metadata (1e9f70d)
- a keep-going answer grants every ceiling again, and feel: is a wall clock a runtime can hold (8fcf54a)
- a host is handed everything it needs to run a carried program (1a20541)
- a summary a runtime awaits, the one summary text, a watch line written without a bus (a34c6c6)
- memory terms ride on Fact, a run's own Facts, and a pure at-most-once claim (cbb195f)
- a deadline can be applied by a runtime that replays a journal (f54afb1)
- docs: KNOWN-ON-2.54 gives the suite's count now, beside the one at the move (c882edf)
- a bare `{{brand}}` the agent declares is told the one hole it means (32cb4b8)
- the importers' and the exporter's field words live in the registry too (2f4d48b)
- three Phase 1 test files sort their imports (d2007da)
- A1, A2 and A4 reach a live model on Pydantic AI 2.54 (d933476)
- a ceiling nobody wrote is not handed to Pydantic AI (4d9810f)
- the adapters run on Pydantic AI 2.54 (a45fbbf)
- the core installs with three packages; every framework is an extra (51166ad)
- one table says what each field becomes in Pydantic AI (02P §4) (ffe6111)
- an action may say what it hands back (A4) (954837f)
- `model:` may name fallbacks, each held to the same lines (A2) (bbedf39)
- a value only known when a run starts has a place in the words (A1) (c6c773e)
- the loader binary is found one way, by every command (5b8df06)
