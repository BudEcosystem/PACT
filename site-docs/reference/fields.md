<!-- Generated from spec/schema.yaml by scripts/field-reference.py. Do not edit. -->
# Every field: agents and models

PACT has 215 kinds and 1,482 fields. This page lists the 622 written in a workspace, and those of the models a catalogue lists. How a model is served is on [the serving page](fields-serving.md).

**required** means the checker refuses the kind without it. **core** marks the
fields most authors need. A linked name under *Takes* is another kind, with a
table of its own. The example values come from the trees under `examples/`; a
blank one means that no example writes a short value there.

## Agents and behaviour

### `action`

Written at `tools.<name>.actions.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>core | text | what this action does | `Find an order by its number.` |
| `topics`<br>core | list of text, naming an entry of `topics` | what using this action is about, as names from the workspace's `topics:` — `topics: [finance]`. Anything written `topic: finance` then happens whenever this action is about to be used. A tag is exact: it does not depend on a model noticing. |  |
| `takes`<br>core | map of answer-shape: `text`, `yes-or-no`, `money`, `number`, `whole-number`, `images`, `audio`, `file`, `documents`, `video`, `agent`, `date`, `time`, `date-and-time` | what this action needs to be given, one line per argument — for example `order-number: text` or `amount: money`. This is what the model is shown, so the words here are the words it will use. | `{order-number: text}` |
| `answers-with` | map of answer-shape: `text`, `yes-or-no`, `money`, `number`, `whole-number`, `images`, `audio`, `file`, `documents`, `video`, `agent`, `date`, `time`, `date-and-time` | what this action hands back, one line per thing — for example `latest: number` or `status: one of ok, degraded`. The same shapes an agent's `answers-with:` takes. A host whose tools return typed results holds each one to it; a runtime whose tools answer in text says, on the run's report, that it checked nothing. On an action that runs a `program:`, leave it out or say what the program says. |  |
| `program` | text, naming an entry of `programs` | which carried program this action runs, by name — one of the entries in `programs`. Write it on an action whose tool `connect:`s to a sandbox. |  |
| `reads-only`<br>core | yes-no | whether it only looks things up | `yes` |
| `needs-a-person`<br>core | yes-no | whether somebody has to say yes before this action happens. Writing `needs-a-person: yes` is the whole gate — you do not need anything else. Every call to this action stops and waits, and the person is shown which tool is about to do what, and the values it was called with. They have thirty minutes. If nobody answers, the run stops and says so: silence is never a yes. Whoever is running this agent is who gets asked, because this line does not say who else could be. Write a question in `questions/` and a rule in `policies/` instead when you need any of these: a named team asked rather than whoever is running it, longer or shorter than thirty minutes, asking only above a figure, or asking for something a yes cannot carry — an amount, a choice, a sentence. A rule about the same action wins over this line, and you are told about it where you wrote them. |  |
| `spends-money`<br>core | yes-no | whether it moves money. Ticking this makes a same-request key necessary, so the same refund cannot be paid twice — that half is refused here when it is missing. The other half is asking somebody: write `needs-a-person: yes` beside this line, or a rule in `policies/` naming this action when a plain yes is not enough. With neither, nothing asks anybody before the money moves. `same-request-key:` is needed when this is `yes`. | `yes` |
| `moves-hardware`<br>core | yes-no | whether it moves something in the physical world — a robot arm, a vehicle, a valve, any actuator. Ticking this makes a same-request key necessary, so one instruction never moves the machine twice. The other half is asking somebody: write `needs-a-person: yes` beside this line, or a rule in `policies/` naming this action with `effect: moves-hardware`. `same-request-key:` is needed when this is `yes`. |  |
| `same-request-key`<br>core | text | which argument makes two calls "the same call", so it runs once. Write `the-call` when the business has no key of its own, or the flow means to repeat a write with the same arguments (a reminder, a second notice): the call's own place in the run is then its identity, sent to the server as the request's idempotency key, the same on every retry and new for every other call. Only write it for a server that honours one. It is sent as the `Idempotency-Key` header on a `url:` tool, and as `dev.pact/request-key` in the request's `_meta` on a connected one — never as an argument, which would change the call. | `order-number` |
| `same-request-key-across` | one of `this-run`, `the-team`, `the-workspace` | how far "the same call" reaches. `this-run` is the default and stops one run doing the same thing twice, including after it parks for an approval. `the-team` and `the-workspace` need a system that keeps a record outside this run — say so with `durability:` on the workspace — and a run that cannot keep the scope you wrote tells you rather than quietly narrowing it. Needs `same-request-key` beside it. |  |
| `writes` | list of text | the places this action changes, by any name you choose — `the checkout`, `orders/<id>`. Two branches of a `together`, or the items of an `each`, that may write the same place at once are pointed out, unless a `same-request-key:` makes them one call. |  |
| `gets-hidden-values` | yes-no | `yes` lets this action receive values a redaction or `hide-values` rule took out — a card number the payments system must charge. While an agent uses such an action, a hidden value becomes a placeholder (`⟦card-number-1⟧`) instead of `[removed]`; the model, the logs and anybody approving see only the placeholder, and the real value is put back in this action's arguments and nowhere else. The placeholders belong to the request: a lead whose team member uses such an action keeps hidden values as placeholders too, and the member's action gets back what the lead hid. A placeholder the request does not hold — another request's, or a guessed one — stops the call instead of being sent as text. |  |
| `claim-lasts` | duration | how long one call's claim on its key lasts — `5m`. Until then a second call with the same key is refused; after it the key is free again, so work somebody took and never finished goes back to whoever comes next. Leave it out and a claim lasts as long as its scope does. The claim is taken when the call is let through — after a person has said yes, just before the tool is reached — and not while anybody is being asked, so a long approval uses up none of it. A lease cannot stop a call that is still running when it ends; what can is the number each new claim is given, one higher than the last, which whatever runs your agents sends with the call so the system it writes to can refuse a late one: `Pact-Fence` and `Pact-Claim` headers on a `url:` tool, `dev.pact/fence` and `dev.pact/claim` in the request's `_meta` on a connected one. A server that ignores them behaves as before. Needs `same-request-key` beside it. |  |
| `bind`<br>core | map of text | arguments filled in by the surrounding system or by what this conversation already knows, not by the model. Written `<argument>: run-inputs.<name>`, naming one of the agent's own `run-inputs:`, or `<argument>: remembers.<name>`, naming one of its own `remembers:`. The model cannot see them, name them, or change them. This is how "whose order" stops being something the model decides. | `{customer-id: run-inputs.customer-id}` |
| `projects-with` | text, naming an entry of `programs` | a carried program that shortens what this action hands back, before the model reads it — for a system that answers with forty fields when the decision needs four. It must be a `pure` program, because what the model was told has to be the same twice. Leave it out and the whole answer is read. |  |
| `remember-as` | text | keep what this action answered, under one of the agent's own `remembers:` names. A fact a tool handed back may not be kept where the state says `never-from: tool output` — that line is what stops one poisoned page becoming something the agent goes on believing — so either keep it somewhere else, or take that line off the fact you mean. The agent doing the remembering is the one whose tool this is. |  |
| `inspects`<br>core | list of text | the arguments an approval rule is allowed to look at — an amount, a quantity. These are exactly the ones the model DOES choose, which is the point of asking a person about them. | `[amount]` |
| `undone-by`<br>core | text | how to reverse this write once it has succeeded — `docusign/void-envelope`. It is given this call's inputs and its answer, so each input it takes must be one of those, by name. With it, this action is shown as \*Changes\*; a write without it is \*Can't be undone\*, and so is any action that says nothing about whether it only reads. |  |
| `status-check` | text | a `reads-only` action, written `<tool>/<action>`, asked "did this already happen?" before a retry, for systems that time out after doing the work. It is given this call's inputs, so each input it takes must be one of them, by name. |  |
| `calls` | text | the server's own name for this action, when it is not the name you gave it here — `send_email` for an action you call `send-message`. Leave it out and the action's name is sent as it is. |  |
| `passes` | map of text | on a tool that `implements:` an interface, which argument the server is given under which of its own names, one line each, written `<server's name>: <this action's argument>` — `recipient: to`. An argument not named here is sent under its own name. |  |

### `agent`

Written at `agents.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `name`<br>core | text | what to call this agent when a person reads about it. Leave it out and the folder name is used, which is the name everything else here resolves against anyway. | `Fraud Checker` |
| `description`<br>**required**<br>core | text | one line a colleague would understand. It may carry the same `{{run-inputs.<name>}}` and `{{remembers.<name>}}` holes as `instructions:`. | `Looks for signs that a refund request is not genuine.` |
| `base` | yes-no | whether this agent exists only for others to be `based-on:`. Say yes and it never runs: `pact discover` leaves it out, `pact card` has nothing to publish for it, and no `team:` may name it. It may leave lines unwritten that a running agent must have — `instructions:` above all — and every agent based on it has to fill in whatever it left open, and is refused until it does. Leave this line out for any agent that answers anything itself. |  |
| `instructions`<br>**required**<br>core | text | what it should actually do, in plain words. That line can go in `agent.yaml`, or the same words can go in `agents/<name>/instructions.md` beside it — the two mean exactly the same thing, so write it in whichever file you already have open. Once it runs past a paragraph, the separate file is the usual place. Write `{{run-inputs.<name>}}` or `{{remembers.<name>}}` where a value belongs that is only known when a run starts — a brand voice, a customer's name. The surrounding system fills it in before the model reads the words, and the model never fills it. The name has to be one of this agent's own `run-inputs:` or `remembers:`, and a hole naming anything else is refused here. Braces the model is meant to read as braces, such as the `{{first_name}}` of a template you ask it to write, are written with a backslash in front: `\{{first_name}}`. Without the backslash they still reach the model as written, with a warning in case a hole was meant. |  |
| `team`<br>core | map of text, keyed by an entry of `agents` | who helps with this work, and what each of them is for. Give each one a folder under `agents/`, and use the sentence you put here as the first line of their instructions. An agent may not name itself, and two agents may not name each other, unless every agent on the circle writes `asks-itself-at-most:` under `limits:` — a circle where any of them is missing that line has no bottom, and the run that finds out is the one a customer is waiting on. |  |
| `teamwork`<br>core | [teamwork](#teamwork) | how it waits for the team, and how what it may spend is shared out between them. Leave it out and it waits for all of them, asks them at the same time, and gives each an equal share. |  |
| `uses`<br>core | list of text, naming an entry of `tools` or `skills` or `knowledge` or `programs` or `workflows` | the tools, skills, sets of documents, carried programs and published workflows this agent may use — a tool it may call, a procedure it may read, a corpus it may look things up in, a calculation it may run, a flow it may start and wait for. A program can be named here only when it is `pure`, and a workflow only when its `published-as:` lists `tool`; anything else is reached through a tool, where you can say who has to approve it. | `[zendesk]` |
| `accepts`<br>core | map of answer-shape: `text`, `yes-or-no`, `money`, `number`, `whole-number`, `images`, `audio`, `file`, `documents`, `video`, `agent`, `date`, `time`, `date-and-time` | what you can send it, one line per thing — for example `message: text` or `photos: images`. The shapes are `text`, `yes or no`, `money`, `number`, `whole number`, `images`, `audio`, `documents`, `video`, `file`, `agent` — the name of one of this workspace's agents — `date`, `time` and `date and time`, or `one of a, b, c` to choose between things you name. Write `list of <shape>` for several, a name from the workspace's `shapes:` for a shape with parts, and `, optional` after a line that may be left out. A model is shown everything the agent was given and nothing else: the `message`, where there is one, as the words, and every other line by its name and value, in the order written here. With no `message` nothing is put in front — not the description above, which is written for whoever chooses this agent. | `{message: text, photos: list of images}` |
| `answers-with`<br>core | map of answer-shape: `text`, `yes-or-no`, `money`, `number`, `whole-number`, `images`, `audio`, `file`, `documents`, `video`, `agent`, `date`, `time`, `date-and-time` | what it hands back when it is done, one line per thing — for example `decision: one of approved, declined`. The same shapes `accepts:` takes. The answer is held to it: one with a field missing, or a value the line refuses, is asked for again with the reason, `checks-at-most:` times in all, and is never handed back as it is. A field you did not write here is dropped, not refused. | `{concern: one of none, low, high, why: text}` |
| `answers-with-mode` | one of `text`, `native-json-schema`, `tool`, `prompted` | how the answer is constrained on the wire. Leave it out: PACT picks from the shape you declared above, and records what it picked. |  |
| `checked-by`<br>core | list of [eval-rule](#eval-rule) | what this agent's answer must satisfy before it is the answer — the same rule shapes as `evals:` (`must-contain:`, `must-not-contain:`, `must-say-one-of:`, `must-call-before:`, `judged:`). A failed check asks again with the reason; still failing after `checks-at-most:` attempts, the run stops and says which rule. |  |
| `checks-at-most`<br>core | integer, at least 1 | how many times in all this agent is asked for its answer. An answer that does not fit `answers-with:`, or that breaks a `checked-by:` rule, is asked for again with the reason; both count here. Leave it out for 2; write `1` to fail at the first miss. Still failing, the run stops (`checks-failed`) and hands back no answer. Needs at least one of `checked-by`, `answers-with` beside it. |  |
| `run-inputs`<br>core | map of answer-shape: `text`, `yes-or-no`, `money`, `number`, `whole-number`, `images`, `audio`, `file`, `documents`, `video`, `agent`, `date`, `time`, `date-and-time` | values the surrounding system supplies for every run — a customer id, a locale — one line per value, with the same shapes `accepts:` takes. The model never chooses these and never sees them as something it could change. An `agent` line here is how the surrounding system says which of this workspace's agents should do a piece of the work: what is handed over is a name from this same tree, never a place to fetch anything from. | `{customer-id: text}` |
| `needs`<br>core | [needs](#needs) | what the AI model behind it has to be capable of |  |
| `limits`<br>core | [limits](#limits) | how fast, how cheap, and how long it may run |  |
| `settings`<br>core | [settings](#settings) | how the model itself is asked to behave |  |
| `policy`<br>core | text, naming an entry of `policies` | which policy file says what needs a person's approval | `approvals` |
| `evals`<br>core | text, naming an entry of `pact:evals` | which checks this agent has to pass. Write the name of the folder the checks are in — `evals` — or the file itself, `/evals/suite.yaml`; both mean the same thing. A name that is not there is refused, and the message names the ones that are. |  |
| `model`<br>core | list of text, naming an entry of `pact:models` | pin one exact model, if you must. Leave this out and PACT picks. A model that only runs somewhere else is refused here when `allow-egress:` in workspace.yaml does not list `llm` — the check says which locally-served one to write instead. Write a list — `[qwen2.5-14b-instruct, qwen2.5-7b-instruct]` — to name fallbacks: they are tried in order when a call fails (the provider errors or times out), never because an answer was wrong (that is `checked-by:`). Every model in the list is held to `allow-egress:` and to `needs:` exactly as a single one is. |  |
| `model-for-checking` | text, naming an entry of `pact:models` | a different model for the stages that check work, when the checking deserves a better one than the doing. Needs a `loop:`, because a stage is where the difference applies. Everything else uses `model:`. Expect the conversation to be read again from the start each time it switches, which costs — so switch once, not per step. Needs `loop` beside it. |  |
| `loop` | text, naming an entry of `loops`, or `pact:loop/standard`, `pact:loop/plan-then-do`, `pact:loop/react`, `pact:loop/reflexion`, `pact:loop/tree-of-thought`, `pact:loop/answer-more-than-once` | how this agent thinks: `pact:loop/standard`, `pact:loop/plan-then-do`, or the name of a shape you wrote in `loops/`. Leave it out and the standard shape is used — work, look at what came back, answer. | `careful` |
| `variants` | map of [variant](#variant) | other ways to run the same agent, for models that need more help or less. Each one is tried in the order you wrote them, after the agent as you authored it, and the first that passes the checks is the one that runs — so a smaller model can be made to work without a second agent. |  |
| `context-policy`<br>core | text, naming an entry of `context-policies` | which tidying rules to use when the conversation gets too long. Leave it out and no tidying happens at all — a conversation that outgrows the model fails where you can see it, rather than being quietly cut down. | `long-threads` |
| `remembers`<br>core | map of [state](#state) | what this agent keeps between messages, and for how long |  |
| `interceptors` | list of text, naming an entry of `interceptors` | which rules may change what happens as it runs | `[stop-runaway-refunds]` |
| `reactions`<br>core | list of text, naming an entry of `reactions` | which reactions cover this agent, by name. One that says `applies-to: every-agent` covers it without being listed. | `[wrap-up]` |
| `listens-for`<br>core | list of [subscription](#subscription) | what in the other agents' work this agent wants to hear about: a `topic:` or an `event:`, and `how:` — `asked-first`, so the other agent gets this one's answer before it carries on, or `told-after`. | `[{topic: finance, how: asked-first}]` |
| `voice` | [voice](#voice) | how it listens and speaks, for an agent people talk to out loud. Leave it out and PACT picks — an agent whose `accepts:` takes audio is heard, and one whose `answers-with:` gives audio is spoken. Write it to choose the models, the voice, the languages, and whether a person may interrupt it. |  |
| `turns` | list of [turn](#turn) | a short conversation that comes before every real one, one turn per line — who speaks (`from:`) and what they say (`says:`). Use it for a worked example the model should copy, including the tool it should call and what came back. These words may carry the same `{{run-inputs.<name>}}` holes as `instructions:`. |  |
| `plugins` | list of text, naming an entry of `plugins` | which of the workspace's plugins this agent needs, by name. One whose `applies-to:` is `every-agent` is loaded for every agent here and need not be named. | `[web-search]` |

### `loop`

Written at `loops.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>core | text | what shape of thinking this is, in one line |  |
| `based-on`<br>core | text, naming an entry of , or `pact:loop/standard`, `pact:loop/plan-then-do`, `pact:loop/react`, `pact:loop/reflexion`, `pact:loop/tree-of-thought`, `pact:loop/answer-more-than-once` | a ready-made shape to start from: `pact:loop/standard` or `pact:loop/plan-then-do`. Most people only ever set this. A name outside those two is refused, and the message names both. |  |
| `steps` | map of [stage](#stage) | the named stages this agent moves through |  |
| `starts-at` | text, naming an entry of `steps` | which stage runs first | `gather` |

### `knowledge`

Written at `knowledge.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required**<br>core | text | what this set of documents is, in one line. If it is one procedure and it always applies, write a skill instead: a skill is read end to end, this is looked things up in. | `The staff handbook everyone asks about.` |
| `topics`<br>core | list of text, naming an entry of `topics` | what using this set of documents is about, as names from the workspace's `topics:` — `topics: [finance]`. Anything written `topic: finance` then happens whenever this set of documents is looked in. A tag is exact: it does not depend on a model noticing. |  |
| `documents`<br>core | anything | the documents themselves, in a `documents/` folder beside this file. Kept as files rather than as settings, so a table stays a table. A set of documents with nothing in it is refused: nothing would come back and the agent would answer from nothing. |  |
| `looked-up-by` | one of `meaning`, `words`, `meaning-and-words` | how the runtime finds the right passages. `words` matches the words you typed, which is what you want for clause numbers, product codes and policy references. `meaning` matches what the question is about, and needs `embedder` in `allow-egress:` because that is a model outside this box. Leave it out and the runtime picks. | `words` |
| `split-by` | one of `paragraph`, `heading`, `page`, `whole-file` | how a long document is broken up before anything is looked up in it. Leave it out and the runtime picks, which is the usual answer. |  |
| `passages-at-most`<br>core | integer, at least 1 | how many pieces of document come back for one question. More is not better: every extra passage is more text a poisoned document could be hiding in. Leave it out and the runtime picks. | `3` |
| `must-cite`<br>core | yes-no | whether an answer has to say which document it came from. `yes` means an answer with no source is not an answer: if the documents could not be read at all, the turn fails and says so rather than answering from memory. | `yes` |
| `use-when`<br>core | text | the situations this is the right thing to look in |  |
| `do-not-use-when`<br>core | text | the situations it looks right and is not | `somebody asks about their own pay or a personal grievance` |
| `if-unsure`<br>core | text | what to do when it is not clear whether this applies |  |
| `embedded-by` | text, naming an entry of `pact:models` | which model turns these documents, and every question asked of them, into numbers for looking things up by meaning — by name. It belongs to the documents rather than to an agent, because a question has to be turned into numbers by the same model the documents were. Change it and the documents are read again. Leave it out and PACT picks. |  |
| `reranked-by` | text, naming an entry of `pact:models` | a model that puts the passages found in order of how well they answer the question, before the best few are handed to the agent. Leave it out to keep the order they were found in. |  |
| `interface` | yes-no | whether this describes what several interchangeable ones have in common — `email` for Gmail and Outlook, `refund-policy` for each shop's own — rather than being one in particular. Agents name it in `uses:` like any other; which one does the work is chosen for each run, by `chosen-by:`, from the ones that say `implements:` it. |  |
| `chosen-by` | text | on an interface, who picks which one does the work. `the-host` — what you get if you leave this out — means whatever runs your agents picks for each person, from the accounts they connected. Or write `run-inputs.<name>`, a run input of the agent using it written as `one of` the names that implement it. Only the ones that say `implements:` can ever be picked, whoever picks. |  |
| `implements` | text, naming an entry of `knowledge` | which interface these documents are one of, by name — an entry in `knowledge` that says `interface: yes`. |  |

### `skill`

Written at `skills.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `available-when` | one of `always`, `this-agent-has-helpers`, `this-agent-has-procedures`, `this-agent-has-connections`, `a-person-can-be-asked` | when this is offered to the model at all. Leave it out and it is always offered. Use it for something that only makes sense once the agent has something else — a tool for handing work to a teammate is noise for an agent with no teammates, and a model offered a tool that cannot work will eventually call it. |  |
| `name`<br>core | text | what to call this procedure. Leave it out and the folder name is used. | `refund-policy` |
| `description`<br>**required**<br>core | text | what this procedure covers, in one line. This is what the agent reads when deciding whether to open it, so write it as the answer to "is this the document I need?" | `How to decide a refund, step by step.` |
| `use-when`<br>core | text | the situations this is the right thing to read | `the customer is asking for money back` |
| `do-not-use-when`<br>core | text | the situations it looks right and is not | `the customer wants an exchange or a repair` |
| `if-unsure`<br>core | text | what to do when it is not clear whether this applies | `decline and hand to a person` |
| `costs-about` | size | roughly how much of the model's room this takes up when opened, so a long procedure can be weighed against the conversation it has to fit beside | `550` |
| `content`<br>core | text | the procedure itself. This is the body of `SKILL.md` — you write it as prose under the settings above, not as a `content:` line. |  |
| `references`<br>core | anything | longer material this procedure points at, in a `references/` folder beside it. Kept as files rather than settings, so a table stays a table. |  |
| `scripts` | anything | programs this procedure tells a person or an agent to run, in a `scripts/` folder beside it. PACT never runs them — it records that they are there. |  |
| `assets` | anything | pictures and other files this procedure refers to, in an `assets/` folder |  |
| `interface` | yes-no | whether this describes what several interchangeable ones have in common — `email` for Gmail and Outlook, `refund-policy` for each shop's own — rather than being one in particular. Agents name it in `uses:` like any other; which one does the work is chosen for each run, by `chosen-by:`, from the ones that say `implements:` it. |  |
| `chosen-by` | text | on an interface, who picks which one does the work. `the-host` — what you get if you leave this out — means whatever runs your agents picks for each person, from the accounts they connected. Or write `run-inputs.<name>`, a run input of the agent using it written as `one of` the names that implement it. Only the ones that say `implements:` can ever be picked, whoever picks. |  |
| `implements` | text, naming an entry of `skills` | which interface this procedure is one of, by name — an entry in `skills` that says `interface: yes`. |  |

### `stage`

Written at `workflows.<name>.steps.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `does`<br>**required**<br>core | one of `think`, `use-tools`, `check-its-work`, `ask-someone`, `answer`, `run-code`, `call`, `decide`, `each`, `repeat`, `together`, `stop` | what happens in this stage. `ask-someone` needs an `asks:` line beside it naming the question, or the stage stops with wording and nothing else — nobody named to answer, no deadline, no answer shape, which from the outside is a hang. In a workflow: `call` runs one thing once, `decide` picks what happens next, `each` runs its own `steps:` once per item, `repeat` runs them again until `until:` holds, `together` runs its own `steps:` side by side and goes on when all of them have ended, `ask-someone` waits for a person, an event or the clock, and `answer` hands back the result, and `stop` stops a run an earlier `call` started without waiting for it. Thinking and using tools happen inside an agent you call, so `think`, `use-tools`, `check-its-work` and `run-code` are refused in a workflow. `asks:` is needed when this is `ask-someone`. `call:` is needed when this is `call`. `chooses-between:` is needed when this is `decide`. `over:` is needed when this is `each`. `fuel:` is needed when this is `run-code`. `stops:` is needed when this is `stop`. | `use-tools` |
| `forks` | yes-no | `yes` makes each attempt at this stage start from the conversation as it stood when the stage began, so no attempt reads another, and the stage after it sees only what each one answered. On a workflow's `each`, `together` or `repeat`: each item, branch or round starts from what the run knew before the stage, and sees nothing its siblings wrote. |  |
| `keeps-taking` | yes-no | on an `each`, `yes` takes items added to the `over:` list while it is running, too, and ends once the list has stopped growing and nothing it started is still running. `items-at-most:` still bounds it. |  |
| `stops` | text | on a `stop` stage, the run to stop — `steps.recheck.run`, from a `call` with `waits-for-result: no`. What it did is undone as its own `undone-by:` says. |  |
| `says`<br>core | text | the extra instruction for this stage only, in your own words — for example `Say what you plan to do. Do not do it yet.` Leave it out and the stage's built-in wording is used. This is the one field here a non-technical author is expected to touch, so it is core tier. On a call to an agent, the task for this stage in your own words. |  |
| `asks`<br>core | text, naming an entry of `questions` or `questions` | which question to put to them on a stage that does `ask-someone`, by name — one of the entries in `questions`. Without it the stage stops with wording and nothing else: nobody named to answer, no deadline, and no answer shape, which from the outside is a hang. |  |
| `then` | [outcome](#outcome) | where to go next, by outcome. There are three outcomes and they are the only ones: `used-a-tool`, `answered`, and `too-many-times` (which only happens when `at-most` is reached). `done` is the finish line — for example `used-a-tool: work`, `answered: done`. A workflow's `ask-someone` can also end `declined`, `nobody-answered` or `heard`. `answered` with nowhere to go finishes the run. `too-many-times` with nowhere to go goes wherever `answered:` goes, so a stage that has used up its turns hands on rather than stopping — write `too-many-times:` yourself if you want it to stop. `used-a-tool` with nowhere to go stops the run and says which line to add. | `{used-a-tool: gather, answered: re-read}` |
| `may-use` | list of text, naming an entry of `tools` or `skills` or `knowledge` or `agents` or `programs` or `workflows` | what this stage may reach: any of the tools, written procedures and teammates the agent itself may use, and nothing else. Say nothing and a `use-tools` stage gets all of them while every other stage gets none — which is what makes a `think` stage think instead of reaching for the first tool it recognises. Narrowing per stage is the cheapest accuracy win on a smaller model: the stage that re-reads a refund decision can name the written refund policy and not the payment tool. On `run-code`, the code may call everything listed as a function, writes included: a read, and a write no Rule asks about, run at once, each call recorded with its own idempotency key. A write behind \*Ask before\* is never called from code: the model makes it as a direct tool call, and the ones it makes together go to one approval as a batch. A teammate or workflow listed here must be one that can never wait for a person, since code cannot stop and wait. | `[zendesk, refund-policy]` |
| `at-most` | integer, at least 1 | how many times this stage may run. Reaching it produces the `too-many-times` outcome, so you can send the agent somewhere sensible — and if you write no `too-many-times:` line it goes wherever `answered:` goes. On a `call`, how many attempts in all; the outline's "Try 3 times" is `3`. On a `repeat`, how many rounds; required there. | `2` |
| `fuel` | [program-fuel](#program-fuel) | on `run-code`, what one run of the code the model writes may spend before it is stopped: `runs-for-at-most: 30s`, `memory-at-most: 256m`, and `when-it-runs-out:` to say what happens then. Required on `run-code`, and read nowhere else. |  |
| `runs-in` | text, naming an entry of `resources` | on `run-code`, which locked room the code runs in, by name — one of the entries in `resources` whose `resource-kind:` is `sandbox` and that can run `python`. Write it when the code needs what only that room has, such as packages for statistics or algebra. Code in that room calls nothing, so the stage names nothing in `may-use:`. Leave it out and the code runs where it can call what `may-use:` names. |  |
| `call`<br>core | text | what this stage runs once: `<tool>/<action>`, an agent, a carried program, or another workflow. A binding (`steps.pick.runbook`) is allowed when `may-call:` lists everything it may turn out to be. | `billing-desk` |
| `may-call`<br>core | list of text | every target a `call:` written as a binding may run. A value outside this list stops the run rather than calling something nobody approved. Needs `call` beside it. |  |
| `bind`<br>core | map of text | the inputs, `<input>: <binding>` — `email: input.email`. Fixed wording and figures come from `values.<name>`. A part of an input is written with a dot: `fills.first-name`. The model never sees these lines and cannot change them. On an `answer`, what it hands back, field by field — `contact-id: steps.upsert.id`. On a `decide`, what the agents on its rungs are given besides the workflow's input and the current item — `kind: steps.triage.kind` — which is the only way one of them is shown what an earlier stage found. | `{message: input.message}` |
| `waits-for-result`<br>core | yes-no | on a call to a workflow, `no` starts it and goes on at once. The stage gets back the new run as `.run`, or `.outcome: already-done` when that workflow's port skipped a repeat. Leave it out to wait for the answer. |  |
| `version`<br>core | text | on a call to a workflow: `latest` (the default), a version number, or a binding to a date (`input.applied-on`) for the version that was in effect on that date. |  |
| `chooses-between`<br>core | map of text, naming an entry of `steps`, or `done` | the labels this decision can pick, each with the stage it leads to — `{invoice: read, other: done}`. A label that leads to `done` is shown to people as "only if". | `{billing: bill, tech: fix, out-of-scope: decline}` |
| `by`<br>core | list of [rung](#rung) | who decides, tried in order: written rules, then agents (cheapest first), then a person. A rung that cannot decide passes the decision on to the next one. |  |
| `over`<br>core | text | the list to go through: a binding to a list (`input.attachments`). | `input.messages` |
| `identified-by`<br>core | list of text | the fields of an item that make it that item — `[content-hash]`. Retries and "the same call" are worked out from these, never from where the item sits in the list. | `[id]` |
| `ordered-by`<br>core | text | a field of the item to work through highest first; add `, lowest first` to reverse. Leave it out to keep the list's own order. |  |
| `combines-by`<br>core | map of combine-rule | how each field of the items' answers becomes one, one line per field — `codes: vote`, `confidence: top 1 lowest by confidence`. Unnamed fields keep all. A failed item is kept, marked failed, never dropped. |  |
| `teamwork`<br>core | [teamwork](#teamwork) | on `each`, the shipped words for how the items are waited for: `waits-for`, `gives-up-after`, `if-someone-fails` and `divides-the-budget` (`evenly` or `as-needed`). `starts:`, `shares:` and `may-start:` belong to a named team and are refused here. |  |
| `steps`<br>core | map of [stage](#stage) | the inside of an `each`, a `repeat` or a `together`. Its stages go to each other or to `done`, which ends that item, that round or that branch. |  |
| `starts-at`<br>core | text, naming an entry of `steps` | which inside stage runs first (not on `together`, where every inside stage starts at once) | `one` |
| `until`<br>core | list of [when-this](#when-this) | on `repeat`, what has to be true for it to stop, checked when each round ends; every line must hold. Leave it out to always run `at-most:` rounds. |  |
| `remembers`<br>core | map of [state](#state) | on `repeat`, what survives from one round to the next. Read inside as `remembers.<name>` and afterwards as `steps.<this stage>.<name>`. |  |
| `checked-by`<br>core | list of [eval-rule](#eval-rule) | what this stage's answer must satisfy — the user's "The answer must…". The same rule shapes as `evals:`, so each check is also a test. A failed check asks again; still failing, the stage has failed. |  |
| `checks-at-most`<br>core | integer, at least 1 | how many attempts in all, asking again with the reason after each failed check. Leave it out for 2; write `1` to fail at the first miss. Needs `checked-by` beside it. |  |
| `undone-by`<br>core | text | how to undo what this stage did — a `<tool>/<action>` or a workflow — in place of its action's own `undone-by:`. |  |
| `limits`<br>core | [limits](#limits) | ceilings and a deadline for this stage and everything inside it. On `each`, `items-at-most:` is required here. | `{items-at-most: 50, when-it-runs-out: stop-and-say-so}` |
| `if-it-fails`<br>core | [if-it-fails](#if-it-fails) | what happens once every attempt at this stage has failed — call a backup, carry on with set values, ask a person, wait for a new version, or undo what was done. Leave it out to stop and say so. |  |

### `tool`

Written at `tools.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `available-when` | one of `always`, `this-agent-has-helpers`, `this-agent-has-procedures`, `this-agent-has-connections`, `a-person-can-be-asked` | when this is offered to the model at all. Leave it out and it is always offered. Use it for something that only makes sense once the agent has something else — a tool for handing work to a teammate is noise for an agent with no teammates, and a model offered a tool that cannot work will eventually call it. |  |
| `description`<br>**required**<br>core | text | what this tool is and when to use it | `Where refunds are actually issued.` |
| `connect`<br>core | text, naming an entry of `resources` | which server, locked room or remote agent this reaches, by name — one of the entries in `resources`. A name that is not there is refused, and the message names the ones that are. A tool reaches ONE place, so write this, or `url:`, or `says:` — never two of them. | `payments-server` |
| `url`<br>core | text | the address this tool calls — a name your platform team publishes, the same way an `endpoint:` is, with the path under it when it has one (`host/payments/refunds`). Write `{order-number}` in it for a part each call fills from its argument of that name, in the path or in a query (`?status={status}`, left out when the call has none). Say beside it, in `method:`, which kind of call to make. A tool reaches ONE place, so write this, or `connect:`, or `says:` — never two of them. Needs `method` beside it. |  |
| `method`<br>core | one of `get`, `post`, `put`, `patch`, `delete` | which kind of call to make at the address in `url:` — `get` to look something up, `post` to send something in. Whoever published the address will say which one it expects. A `get` or `delete` sends the arguments the address does not name in its query; a `post`, `put` or `patch` sends them as one JSON body. |  |
| `says`<br>core | text | the wording sent to a model, for a tool that is a question put to one rather than a call to a system. The tool's arguments are offered to it by name. A tool reaches ONE place, so write this, or `connect:`, or `url:` — never two of them. |  |
| `carries` | list of one of `private-data`, `untrusted-content`, `a-way-out` | what this tool brings into a run: `private-data` (records about people, accounts, secrets), `untrusted-content` (web pages, email, anything a stranger wrote), `a-way-out` (it can send something outside — mail, a post, a payment). An agent that can reach all three is refused unless every way out needs a person's yes. |  |
| `topics`<br>core | list of text, naming an entry of `topics` | what using this tool is about, as names from the workspace's `topics:` — `topics: [finance]`. Anything written `topic: finance` then happens whenever this tool is about to be used. A tag is exact: it does not depend on a model noticing. | `[finance]` |
| `rests-after` | integer, at least 1 | how many failures in a row before this tool is rested — `3`. While it rests, a call to it is not made, and the model is told so; after `rests-for:` it is tried again. Needs `rests-for` beside it. |  |
| `rests-for` | duration | how long a tool rests once `rests-after:` failures in a row put it to rest — `5m`. Needs `rests-after` beside it. |  |
| `actions`<br>core | map of [action](#action) | the only actions this agent may call. Anything else the server offers is refused. For an agent reached over A2A, each action is one skill on its card, named by the skill's id. |  |
| `category`<br>core | text | what sort of tool this is, in a word or two — `email`, `calendar`, `crm`, `tickets`, `payments`, `files`, `chat`, `search`. It is for finding and grouping tools, and changes nothing about how one runs. Use the same word for the same sort of thing everywhere. Two tools in one category are not interchangeable unless an interface says so. |  |
| `interface` | yes-no | whether this describes what several interchangeable ones have in common — `email` for Gmail and Outlook, `refund-policy` for each shop's own — rather than being one in particular. Agents name it in `uses:` like any other; which one does the work is chosen for each run, by `chosen-by:`, from the ones that say `implements:` it. |  |
| `chosen-by` | text | on an interface, who picks which one does the work. `the-host` — what you get if you leave this out — means whatever runs your agents picks for each person, from the accounts they connected. Or write `run-inputs.<name>`, a run input of the agent using it written as `one of` the names that implement it. Only the ones that say `implements:` can ever be picked, whoever picks. |  |
| `implements` | text, naming an entry of `tools` | which interface this tool is one of, by name — an entry in `tools` that says `interface: yes`. It then offers exactly that interface's actions, with their words and what they need approved, and says only how each one reaches this tool's own server. |  |
| `schemas-from` | one of `this-file`, `the-snapshot`, `the-server` | on a tool that connects to an MCP server or a remote agent, where each action's arguments and answer come from. `this-file`, what you get if you leave this out, means its `takes:` here. `the-snapshot` means the copy `pact-sync` recorded in the server's resource file, so a person reviewed exactly what will be sent. `the-server` means whatever the server says each time it connects, with nothing recorded. Either way, which actions it may call, and what needs a person, stay written here. |  |
| `unlisted-actions` | one of `refused`, `each-call-asks-a-person` | what happens to an action the server offers that `actions:` does not list. `refused` is what you get if you leave this out. With `each-call-asks-a-person` the model is offered it, and every single call stops and waits for somebody to say yes, showing them the action and what it was called with. Needs `schemas-from:` to be `the-snapshot` or `the-server`, because nothing here says what such an action takes. |  |

### `program`

Written at `programs.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required**<br>core | text | what this program works out, in one line. Written for whoever has to decide whether it should be allowed to run. |  |
| `engine`<br>**required** | one of `wasm`, `python`, `typescript` | what kind of program this is. `wasm` is the portable one: it runs the same way anywhere and needs nothing installed, so it is the one to use unless you have a reason. `python` and `typescript` run only where whatever hosts your agents has them, and a run says so rather than failing where you cannot see it. |  |
| `determinism`<br>**required** | one of `pure`, `deterministic`, `nondeterministic` | whether the same question always gets the same answer. `pure` means it works only from what it is given. `deterministic` means it may look at something outside and still always answer the same. `nondeterministic` means it may not, so each time it is asked counts as a new question. Within one run, what it already answered is kept and replayed when the run stops and starts again; only re-running a run from an earlier point asks it afresh. |  |
| `takes` | map of answer-shape: `text`, `yes-or-no`, `money`, `number`, `whole-number`, `images`, `audio`, `file`, `documents`, `video`, `agent`, `date`, `time`, `date-and-time` | what this program needs to be given, one line per value — the same shapes a tool's `takes:` uses, because it is the same question. |  |
| `answers-with` | map of answer-shape: `text`, `yes-or-no`, `money`, `number`, `whole-number`, `images`, `audio`, `file`, `documents`, `video`, `agent`, `date`, `time`, `date-and-time` | what it hands back, one line per thing. An answer that does not fit is that call's failure and never a silent wrong number. |  |
| `fuel`<br>**required** | [program-fuel](#program-fuel) | what one run of this program may spend before it is stopped. Required: a program with no ceiling is the one thing in this format that could run forever without anybody having written down that it may. |  |
| `body` | anything | the program itself, in a `body/` folder beside this file. Kept as files rather than as settings: PACT records what is there, what kind of file each one is, how big it is and a fingerprint of what is in it, and never opens them. A `python` body is one `.py` file (or `main.py`): it is given `inputs`, keyed by the `takes:` names, and its last line's value is the answer, keyed by the `answers-with:` names. A `wasm` body is one `.wasm` file (or `main.wasm`): it reads the inputs as one JSON object on standard input and writes the answer as one on standard output. |  |

### `program-fuel`

Written at `programs.<name>.fuel`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `instructions-at-most` | size | how much work one run may do before it is stopped, counted the way the locked room counts it — `10m` is ten million steps, which is a great deal of arithmetic and no time at all. This is the ceiling that still holds when a program has no network and no clock to bound it. Needs `when-it-runs-out` beside it. |  |
| `runs-for-at-most` | duration | how long one run may take on the clock before it is stopped. Needs `when-it-runs-out` beside it. |  |
| `memory-at-most` | size | how much room one run may use — `64m`, `256m`. Needs `when-it-runs-out` beside it. |  |
| `when-it-runs-out` | one of `stop-and-say-so`, `ask-a-person`, `answer-with-what-it-has` | what to do when this program reaches a ceiling above. The same three answers `limits:` takes, for the same reason: stopping silently, asking a person and answering as if finished are three different decisions and none of them is a default. |  |

### `value`

Written at `values.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>core | text | what this figure is, in one line — written for whoever changes it next |  |
| `shape` | one of `text`, `yes-or-no`, `number`, `whole-number`, `duration`, `money`, `percent`, `size`, `table` | what kind of figure this is — `money`, `duration`, `whole-number`, `percent`, `size`, `number`, `text`, `yes-or-no`, or `table` for a list of rows. Leave it out and the figure is read as written. Write it and a figure that is not one is refused here, at the line that is wrong, instead of at every line that uses it. `rows-are:` is needed when this is `table`. |  |
| `rows-are`<br>core | text, naming an entry of `shapes` | on a table, the named shape of each row — an approval matrix, a roster |  |
| `value`<br>**required**<br>core | anything | the figure itself, written exactly as you would write it where it is used — `200 USD`, `30s`, `4`, `80%`. |  |

### `variant`

Written at `agents.<name>.variants.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `when` | text | when this way of working is worth trying, in one line. It is printed beside the result, so write it for whoever reads the report. | `the model is smaller and skips steps` |
| `instructions` | text | what to say instead of the agent's own instructions. Leave it out to keep them. |  |
| `says` | text | an extra line added after the agent's instructions, rather than in place of them. Use this for \*"Always look the order up before deciding"\* — the sentence that makes a smaller model reliable. |  |
| `steps-at-most` | integer, at least 1 | how many turns this way of working may take. A model that has to be walked through the work needs more of them. | `6` |
| `may-use` | list of text, naming an entry of `tools` or `skills` or `knowledge` or `programs` or `workflows` | narrow the tools, procedures and calculations to these, for this way of working only. Leave it out to keep all of them. |  |
| `turns` | list of [turn](#turn) | a worked conversation to show the model instead of the agent's own `turns:`, for this way of working only — the example a smaller model needs and a larger one does not. Leave it out to keep the agent's. |  |

### `turn`

Written at `agents.<name>.turns[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `from`<br>**required** | one of `system`, `developer`, `user`, `agent`, `tool` | who says this. `user` is the person, `agent` is this agent, and `tool` is what a tool handed back. `system` and `developer` are standing instructions — `system` above everything, `developer` from whoever built this — and come before anybody speaks, so they are only allowed at the start. |  |
| `says` | text | the words of this turn. On an agent they may carry the same `{{run-inputs.<name>}}` holes as `instructions:`; in an eval case they are exactly what was said. |  |
| `attaches` | list of text | pictures, recordings or documents that come with this turn, each written as `run-inputs.<name>` naming one of the agent's own run inputs of that kind — or, in an eval case, as one of the case's own `with:` names. |  |
| `calls` | text | on an `agent` turn, the tool action it calls in this example, written `<tool>/<action>` — one the agent may use. The turn after it is the `tool` turn saying what came back. |  |
| `with` | map of anything | the arguments that call is made with, one line each. Needs `calls` beside it. |  |
| `answer` | anything | on a `tool` turn, what the tool handed back — text, or the lines of its answer |  |

### `voice`

Written at `agents.<name>.voice`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `pipeline` | one of `pact-picks`, `transcribe-think-speak`, `one-speech-model` | how listening and speaking are done. `transcribe-think-speak` turns what was said into words, has the agent's model answer in words, and speaks the answer — three models, any of which can run on this machine. `one-speech-model` uses one model that hears and speaks itself, which answers sooner and can be interrupted, and needs a model that does both. Leave it out, or write `pact-picks`, and PACT picks whichever passes the checks, and records which. |  |
| `talking` | one of `takes-turns`, `both-at-once` | whether the person and the agent take turns, or can both talk at once — the agent stops when it is interrupted and listens. Leave it out for `takes-turns`. `both-at-once` needs `one-speech-model`, or a model that can listen while it speaks. |  |
| `hears-with` | text, naming an entry of `pact:models` | which model turns what the person says into words, by name. Leave it out and PACT picks one. A model that only runs somewhere else is refused here when `allow-egress:` does not list `stt`. |  |
| `speaks-with` | text, naming an entry of `pact:models` | which model speaks the answer, by name. Leave it out and PACT picks one. A model that only runs somewhere else is refused here when `allow-egress:` does not list `tts`. |  |
| `speaks-as` | text | which voice it speaks in, by the name the speaking model gives it. Voices belong to the model that speaks them, so this is checked against that model's `voices:` — move the agent to another speech model and you choose the voice again. |  |
| `languages` | list of text | the languages it is spoken to and speaks, as language tags — `en-GB`, `hi`. Every model doing the listening and speaking has to handle each one. |  |
| `turn-ends-after` | duration | how long a pause means the person has finished speaking — `700ms`. Too short and it answers people who were only taking a breath; too long and every answer feels slow. Leave it out and the runtime picks. |  |
| `holds-the-line-for` | duration | how long a caller is kept on the line while the agent waits for an answer the caller cannot give out loud — an approval somebody else gives, or a question with several parts — counted from the last reply the caller heard. `5m`. Past it the agent says it is ending the call and why, and hangs up; the wait itself goes on, and once the answer comes the work carries on in writing. Leave it out and the runtime decides; a caller kept on hold costs a line for as long as it lasts. |  |
| `may-be-interrupted` | yes-no | whether it stops speaking when the person starts. Leave it out for `yes` — a phone agent that talks over its caller is the one people hang up on. |  |
| `keeps-the-audio` | one of `False`, `for-this-run`, `with-the-run-record` | whether the sound itself is kept, as well as what was said. `no` is what you get if you leave this out: the words are kept with the run and the sound is not. `for-this-run` keeps it until the run ends. `with-the-run-record` keeps it as long as the run's record is kept. |  |

### `workspace`

| Field | Takes | What it is | Example |
|---|---|---|---|
| `name`<br>**required**<br>core | text | what this whole system is called | `refund-desk` |
| `pact-version` | text | which version of the PACT format this workspace is written for, as `pact.dev/v1`. Leave it out and PACT reads it as the version this build understands. Write it when you want a tree to be refused loudly by a runtime too old to read it, rather than misread quietly. |  |
| `workspace-id`<br>core | text | the stable identity of this workspace. Any long random string will do, and once it is written you never change it. It is what keeps another team's evidence from being mixed with yours. | `01J8ZK4Q7M2XN5V3B9C1D6F0AE` |
| `description`<br>core | text | one line on what the system is for | `The refund decision system for the customer support team.` |
| `owner`<br>core | text | the team or person responsible for it | `support-operations` |
| `profile`<br>core | text | which set of defaults to use, e.g. production or development |  |
| `durability` | one of `none`, `checkpoint`, `durable-execution` | what the system running this keeps when a run stops part-way. `none` means nothing survives, so a run that parks for a person starts again from the beginning. `checkpoint` means the run picks up where it left off. `durable-execution` means that and more: a record that outlives this run, which is what a `same-request-key-across:` wider than one run needs. Leave it out and PACT assumes nothing. |  |
| `allow-egress`<br>core | list of one of `llm`, `stt`, `tts`, `embedder`, `judge`, `reflector`, `tools`, `programs` | which parts of this system are allowed to talk to something outside this box. Empty means nothing is; leaving it out draws no boundary, so every part is. Adding a role here always needs a person to approve it. |  |
| `agents`<br>core | map of [agent](#agent) | the agents that make up this system |  |
| `workflows`<br>core | map of [workflow](#workflow) | the flows this system runs, one file each under `workflows/`. A workflow belongs to no agent: it calls agents, tools, programs and other workflows, waits for people, events and the clock, and has no model or instructions of its own. |  |
| `shapes`<br>core | map of map of answer-shape: `text`, `yes-or-no`, `money`, `number`, `whole-number`, `images`, `audio`, `file`, `documents`, `video`, `agent`, `date`, `time`, `date-and-time` | named shapes with parts — `invoice-line: {sku: text, quantity: whole number}` — so `lines: list of invoice-line` can be written anywhere a shape is. A part may be `, optional`, and may name another shape here, but never, through any number of others, itself. | `{message: {id: text, text: text, channel: text}}` |
| `template-language` | one of `holes`, `jinja` | how the words agents are given fill in what is only known when a run starts. `holes`, what you get if you leave this out, is `{{run-inputs.<name>}}` and nothing else. `jinja` lets those words also choose — `{% if run_inputs.tier == "gold" %}…{% endif %}` — and repeat, and use a short list of filters such as `upper` and `default`. In `jinja` a name is written with `_` where PACT writes `-`: `run_inputs.brand_voice`. Nothing it fills in is ever read as a template itself. |  |
| `time-zone`<br>core | text | the zone every time here is read in unless a line says otherwise — `America/Chicago`. A schedule, or a time read from a date, with no zone anywhere is refused. |  |
| `calendar`<br>core | text, naming an entry of `values` | which table in `values/` lists working days and holidays, for `business-days` |  |
| `remembers`<br>core | map of [state](#state) | named memory any agent or workflow here may read as `remembers.<name>`, written only by the stock actions `bud/remember` and `bud/forget`. What a model wrote or chose waits for review under `learning:`; what a person wrote takes effect at once. |  |
| `detectors` | map of [detector](#detector) | things your rules can recognise beside the five built in, each named and written as the patterns it looks like. A rule then says `replace anything that looks like an order reference with "[ref]"`, or `{ value: ..., looks-like: order reference }`. |  |
| `owners`<br>core | map of [ownership](#ownership) | parts that need their owner's yes to change, or that may not be removed, keyed by path — `workflows/one-invoice/steps/tiers`. |  |
| `release`<br>core | [release](#release) | how a new version of a workflow here is approved and tried before it takes over |  |
| `tools`<br>core | map of [tool](#tool) | the outside systems these agents may reach |  |
| `resources`<br>core | map of [resource](#resource) | servers, sandboxes and stores the system connects to |  |
| `knowledge`<br>core | map of [knowledge](#knowledge) | sets of documents the agents look things up in and quote back |  |
| `skills`<br>core | map of [skill](#skill) | written procedures and reference material the agents follow |  |
| `programs` | map of [program](#program) | programs this system carries and can run in a locked room — the exact bits of work a model should not be guessing at, like date arithmetic or a checksum. Each says what it takes, what it answers with, and what it may spend. You need one only when getting it exactly right matters more than being able to read it in plain words. |  |
| `values`<br>core | map of [value](#value) | figures this system uses in more than one place — an approval threshold, a deadline, a step count. Write one here and put `{use: <name>}` wherever it belongs, so raising it is one edit instead of three that can disagree. |  |
| `policies`<br>core | map of [policy](#policy) | the rules about what needs a person, and what must never be sent |  |
| `redaction`<br>core | [redaction](#redaction) | what must never leave this workspace. Write it in a file called `redaction.yaml` next to `workspace.yaml`, and put everything you want kept in inside that one file, one line each. There is one for the whole system, the same way `watch:` is: what may not leave is a fact about the workspace, not about one agent, and letting an agent opt out by deleting a line is not a setting anybody wants. |  |
| `questions`<br>core | map of [question](#question) | the things a person can be asked, and what counts as an answer to each. Saying yes or no is one of these, not a separate idea. |  |
| `evals`<br>core | [evals](#evals) | how you know the system works |  |
| `learning`<br>core | [learning](#learning) | whether and how the system may improve itself |  |
| `ports`<br>core | map of [port](#port) | how the outside world reaches these agents — people talking to them, other systems calling in, and the clock. A timer is a port with an `every:` line saying when to run; it needs nothing else to be one. |  |
| `loops` | map of [loop](#loop) | named shapes of thinking that agents can point at |  |
| `context-policies`<br>core | map of [context-policy](#context-policy) | named rules for keeping a long conversation inside what a model can hold |  |
| `bundles` | map of [bundle](#bundle) | sets of ready-made capabilities this workspace uses. Each says where its folder is and which kinds it may contribute; anything else it contains is refused rather than quietly mounted. |  |
| `plugins` | map of [plugin](#plugin) | code that whatever runs these agents loads for them, one file each under `plugins/`. Each says which package, which versions will do, its settings, and whether an agent may start without it. PACT never fetches or runs one: `pact check` reads the lines, and the runtime says whether it loaded it. Adding one always needs a person to approve it. |  |
| `interceptors` | map of [interceptor](#interceptor) | rules that can change what happens mid-run, not merely watch it. Each one says on its own line whether it covers every agent here or only the agents that name it. |  |
| `watch`<br>core | map of [watch](#watch) | the things to write down as they happen, so that afterwards you can read what the system actually did instead of taking its word for it. Nothing here can change anything — these only look. |  |
| `topics`<br>core | map of [topic](#topic) | what the work here can be about — `finance`, `legal`, `a complaint` — one entry per subject, each a name and a sentence. Tag a tool with one (`topics: [finance]`) and anything written `topic: finance` happens the moment that tool is about to be used. |  |
| `events`<br>core | map of [event](#event) | things that can happen while an agent works, each given a name: a tool about to be called, a count passed, the work turning to a topic. A reaction is written `event:` one, and an agent can listen for one. |  |
| `reactions`<br>core | map of [reaction](#reaction) | what to do when something happens while an agent works: remind it of something, ask another agent first, tell another agent afterwards, or stop. Each one says on its own line whether it covers every agent here or only the agents that name it. |  |
| `models` | [catalog](#catalog) | extra AI models this machine can serve, on top of the ones PACT already knows about. You only need this if you run a model PACT has never heard of. Write it in `models/catalog.yaml`, one entry per model, each saying how much it can hold and where that number came from. |  |

## Topics, events and reactions

### `topic`

Written at `topics.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required**<br>core | text | what counts as this subject, in a sentence a person or a model could decide by — "money moving: refunds, invoices, tax". | `Money moving — refunds, invoices, credit, tax.` |
| `noticed-by`<br>core | list of one of `tags`, `the-agent`, `a-judge` | how the runtime finds out the work has turned to this. `tags` — a tool, action or set of documents tagged with it is about to be used; exact, and what you get if you leave this out. `the-agent` — the agent is given a `working-on` tool and says so itself; free, and a guess. `a-judge` — a second model reads every step; a guess that costs a model call each time. |  |

### `event`

Written at `events.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required**<br>core | text | what has happened when this holds, in a sentence. Where the event is `judged: yes`, this sentence is the question the judge answers. |  |
| `at`<br>core | event-address | the moment this is about, written `<part>.<thing>.<moment>`: `step.tool.before` (a tool is about to be called), `step.tool.completed` (one has answered), `step.run.started` (a step begins — the one to count with), `turn.run.started` (the turn begins), `step.message.after` (the agent has written a step's words) or `step.delegate.before` (a teammate is about to be asked). Narrow it with `when-this:`. |  |
| `when-this`<br>core | list of [when-this](#when-this) | which calls this is about, at a moment that is about a call — every line has to hold. `{ tool: invoices/send }` is one action of a tool, `{ tool: payments, effect: spends }` every action of it that moves money, and `{ tool: payments/issue-refund, arg: amount, more-than: 200 USD }` reads what the model chose. Needs `at` beside it. |  |
| `more-than`<br>core | integer, at least 1 | how many times the moment has to have happened in one run before this holds — `more-than: 5` beside `at: step.run.started` holds from the sixth step on. Needs `at` beside it. |  |
| `topic`<br>core | text, naming an entry of `topics` | the subject, from the workspace's `topics:`, that the work has to turn to. It holds when a tool, action or set of documents tagged with it is about to be used, and — where the topic says so — when the agent says it is working on it or a judge reads that it is. |  |
| `judged` | yes-no | `yes` has a second model read the step and answer the `description:` as a yes-or-no question. A guess: it costs a model call each time it looks, it can be wrong, and so it may add advice but never stop a run. Put `at: turn.run.started` beside it to read what the customer wrote instead of what the agent wrote. |  |

### `reaction`

Written at `reactions.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required**<br>core | text | what this does and why | `When the agent has taken more than 5 steps.` |
| `event`<br>core | text, naming an entry of `events` | the event this waits for, by its name under `events:`. Or leave it out and say what to wait for right here, with `at:`, `topic:` or `judged:` — one way or the other, never both. |  |
| `at`<br>core | event-address | the moment this is about, written `<part>.<thing>.<moment>`: `step.tool.before` (a tool is about to be called), `step.tool.completed` (one has answered), `step.run.started` (a step begins — the one to count with), `turn.run.started` (the turn begins), `step.message.after` (the agent has written a step's words) or `step.delegate.before` (a teammate is about to be asked). Narrow it with `when-this:`. | `step.run.started` |
| `when-this`<br>core | list of [when-this](#when-this) | which calls this is about, at a moment that is about a call — every line has to hold. `{ tool: invoices/send }` is one action of a tool, `{ tool: payments, effect: spends }` every action of it that moves money, and `{ tool: payments/issue-refund, arg: amount, more-than: 200 USD }` reads what the model chose. Needs `at` beside it. |  |
| `more-than`<br>core | integer, at least 1 | how many times the moment has to have happened in one run before this holds — `more-than: 5` beside `at: step.run.started` holds from the sixth step on. Needs `at` beside it. | `5` |
| `topic`<br>core | text, naming an entry of `topics` | the subject, from the workspace's `topics:`, that the work has to turn to. It holds when a tool, action or set of documents tagged with it is about to be used, and — where the topic says so — when the agent says it is working on it or a judge reads that it is. |  |
| `judged` | yes-no | `yes` has a second model read the step and answer the `description:` as a yes-or-no question. A guess: it costs a model call each time it looks, it can be wrong, and so it may add advice but never stop a run. Put `at: turn.run.started` beside it to read what the customer wrote instead of what the agent wrote. |  |
| `applies-to`<br>core | one of `the-agents-that-name-it`, `every-agent` | who this covers. `the-agents-that-name-it` is the default: an agent lists it under `reactions:`. `every-agent` covers the whole workspace. |  |
| `fires` | one of `once-a-run`, `every-time` | how often. `once-a-run` is the default: the first time it holds, and not again until the next run. `every-time` is each time it holds — and where it holds a tool call back, each DIFFERENT call, so the agent can make the same call again and have it go through. |  |
| `then`<br>**required**<br>core | list of [reaction-step](#reaction-step) | what to do, in order — each line one of `remind:`, `consult:`, `tell:` and `stop:`. |  |

### `reaction-step`

Written at `reactions.<name>.then[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `remind`<br>core | text | words added to what the model is told, from its next step to the end of the run. Nothing waits and nothing is held back. |  |
| `consult`<br>core | text, naming an entry of `agents` | the agent to ask first. It is told what is happening and its answer is put in front of the model. Before a tool call, the call is held and the answer comes back in its place; the model can then make the call again. What the consulted agent costs is spent from this run's limits. |  |
| `tell`<br>core | text, naming an entry of `agents` | the agent to tell. It is told what happened; what it says is written down with the run and is not shown to the model. |  |
| `stop`<br>core | text | the sentence the run ends with. Only on something exact — a moment or a tag — never on a guess. |  |

### `subscription`

Written at `agents.<name>.listens-for[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `topic`<br>core | text, naming an entry of `topics` | the subject to hear about, from the workspace's `topics:` | `finance` |
| `event`<br>core | text, naming an entry of `events` | the event to hear about, by its name under `events:` |  |
| `how`<br>**required**<br>core | one of `asked-first`, `told-after` | `asked-first` — the agent whose work it is gets this one's answer before it carries on. `told-after` — this one is told what happened, and what it says is not shown to the agent whose work it was. | `asked-first` |

## Workflows

### `workflow`

Written at `workflows.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required**<br>core | text | what this flow does, in one line a colleague would understand | `Send one message to the right desk.` |
| `base` | yes-no | whether this exists only to be `based-on:` — a template. Exactly as on an agent: it never runs, and every workflow based on it must fill what it left open. |  |
| `accepts`<br>core | map of answer-shape: `text`, `yes-or-no`, `money`, `number`, `whole-number`, `images`, `audio`, `file`, `documents`, `video`, `agent`, `date`, `time`, `date-and-time` | what starts a run, one line per thing. Every port that `answers:` this workflow fills it, so several ways in reach one input. | `{message: text, channel: text}` |
| `answers-with`<br>core | map of answer-shape: `text`, `yes-or-no`, `money`, `number`, `whole-number`, `images`, `audio`, `file`, `documents`, `video`, `agent`, `date`, `time`, `date-and-time` | what a run hands back, given by its `does: answer` stage. Leave it out for a flow nobody waits on. | `{reply: text, optional}` |
| `starts-at`<br>**required**<br>core | text, naming an entry of `steps` | which stage runs first | `where` |
| `steps`<br>**required**<br>core | map of [stage](#stage) | the named stages. A stage goes on to a sibling or to `done`; nothing jumps into or out of a stage's own `steps:`. |  |
| `questions`<br>core | map of [question](#question) | questions only this workflow asks, with the same fields as a file in `questions/`. Every `asks:` in this workflow (a stage's, a limit's) looks here first. |  |
| `policy`<br>core | text, naming an entry of `policies` | which policy says what needs a person's yes before it happens |  |
| `limits`<br>core | [limits](#limits) | how long, how much and how many, for the whole run |  |
| `evals`<br>core | text, naming an entry of `pact:evals` | which checks this workflow has to pass before a version is published |  |
| `remembers`<br>core | map of [state](#state) | memory that belongs to this flow, kept across its runs |  |
| `hides`<br>core | map of list of text | values some readers may never see, one line per binding — `input.student-name: [logs]`. Readers are `the-ai`, `logs`, a role, or a tool. The original is put back only at a write that needs it. |  |
| `data-stays-in`<br>core | text | the region this run, its record and every model call it makes stay in — a region your runtime names, or a binding (`input.region`). A model not served there is refused. |  |
| `kept-for`<br>core | moment | how long a run's record is kept after it ends — `90 days`, or `{at: input.matter-closed-on, after: 2555 days}` (seven years). Leave it out and the workspace's retention applies. |  |
| `undone-by`<br>core | text | how to undo a finished run of this flow when a caller's undo reaches it — a `<tool>/<action>` or another workflow. Leave it out and its own completed writes are undone, newest first. |  |
| `published-as`<br>core | list of one of `tool`, `mcp-tool`, `a2a-agent`, `api` | other ways to reach this flow, built from `accepts:` and `answers-with:`: `tool` lets an agent name it in `uses:`. Who may call it is still each port's `who-can-reach-it:`. |  |
| `release`<br>core | [release](#release) | replaces the workspace's `release:` for this flow, whole — written here, nothing from the workspace's line is kept. |  |

### `if-it-fails`

Written at `workflows.<name>.steps.<name>.if-it-fails`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `after-that`<br>**required**<br>core | one of `use-a-backup`, `carry-on`, `ask-a-person`, `wait-for-a-new-version`, `undo`, `stop-and-say-so` | what happens once every attempt has failed. `use-a-backup` calls `backup:` with the same inputs. `carry-on` goes on with the values in `carry-on-with:`, and in an `each` keeps the item, marked failed. `ask-a-person` parks until a person resumes here, retries, or stops it. `wait-for-a-new-version` parks until `new-version-of:` is published, then retries here. `undo` reverses what `undo:` did, newest first, then stops and says so. Leave this group out to stop and say so. `backup:` is needed when this is `use-a-backup`. `carry-on-with:` is needed when this is `carry-on`. `asks:` is needed when this is `ask-a-person`. `new-version-of:` is needed when this is `wait-for-a-new-version`. `undo:` is needed when this is `undo`. |  |
| `gives-up-after`<br>core | moment | keep trying until this time rather than for `at-most:` attempts |  |
| `backup`<br>core | text | what to call instead, with the same `bind:` — a `<tool>/<action>`, an agent, a program or a workflow |  |
| `carry-on-with`<br>core | map of text | the stage's answer to go on with, field by field, from `values.<name>` — each key one of the fields the stage answers with |  |
| `asks`<br>core | text, naming an entry of `questions` or `questions` | which question to put to them when the line above says ask-a-person |  |
| `new-version-of`<br>core | text, naming an entry of `tools` or `workflows` | the connection or workflow whose next published version resumes this run |  |
| `undo`<br>core | text, naming an entry of `steps` | which stage's work to undo — that stage and everything inside it. Undo stops and asks a person at a write that cannot be undone. |  |
| `undo-where`<br>core | list of [when-this](#when-this) | on an `each`, undo only the items where these hold. Needs `undo` beside it. |  |

### `reminder`

Written at `questions.<name>.reminds-at[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `at`<br>**required**<br>core | moment | when, counted from when the wait began (or from a deadline's start, as a milestone) |  |
| `nudges`<br>core | yes-no | remind whoever is being asked |  |
| `tells`<br>core | list of text | people to tell, without asking them anything |  |
| `hands-over-to`<br>core | list of text | ask these people instead from now on; the question gets a new key (WAIT-5) |  |
| `runs`<br>core | text, naming an entry of `workflows` | start this workflow with the run's data and do not wait for it — the one side action. It never changes this run's path. |  |

### `moment`

| Field | Takes | What it is | Example |
|---|---|---|---|
| `at`<br>core | text | the date or time this counts from, as a binding — `input.starts-at`, `latest-update.due-on`. Leave it out and it counts from when the stage (or, on a deadline, its `starts-from:`) begins. When the value it reads changes, the time moves with it. |  |
| `after`<br>core | duration | how long after `at:` — `20 days` |  |
| `before`<br>core | duration | how long before `at:` — `24h` before a lesson. A time that has already passed when the stage starts arrives at once, never not at all. Write `after:` or `before:`, not both. Needs `at` beside it. |  |
| `counted-in`<br>core | one of `calendar-days`, `business-days` | `business-days` skips weekends and the holidays in the workspace's `calendar:`. Leave it out for calendar days. |  |
| `in-time-zone`<br>core | text | the zone to read it in — `America/Chicago`, or a binding such as `steps.tutor.zone`. Leave it out for the workspace's `time-zone:`. Times stay right across clock changes. |  |

### `rung`

Written at `workflows.<name>.steps.<name>.by[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `rules`<br>core | list of [route-rule](#route-rule) | written rules, tried in order; the first whose conditions all hold picks its label. None holding passes the decision to the next rung. |  |
| `agent`<br>core | text, naming an entry of `agents` | an agent that picks a label. Its `answers-with:` has one `one of` line naming these labels, and may add `not-sure`, which passes the decision on. A decision model is an agent whose model has `kind: decision`. It is given this stage's `bind:` over the current item's fields over the workflow's input — as many as it `accepts:` and nothing it does not — and this stage's `says:`, where there is one, at the start of its `message`. A name the stage binds is the binding's alone: where the binding reads nothing, the agent is given nothing under that name. An item that is one value and not a set of fields (a list of texts) is its `message`, or goes where the stage binds it — `bind: {note: item}`. An agent that writes no `accepts:` takes a `message` and nothing else. An agent that would be given nothing it accepts, or not something it requires, is refused. An agent all of whose models are decision models follows no instruction, so it is not given the `says:`: its `message` is what it is to score, as it is. | `sorter` |
| `if-unsure-below`<br>core | percent | for a decision model, the score under which it passes the decision on to the next rung. A score exactly at the figure decides, and an answer that came with no score passes on. A language model has no honest score, so it answers `not-sure` instead and this line is refused on it. Passing on is always to the next rung, never to the next model of the agent's own `model:` list, which is tried only when a call fails. Needs `agent` beside it. |  |
| `if-it-disagrees`<br>core | one of `keep-its-answer`, `go-on` | `go-on` makes this rung a second opinion: it is asked even when a rung before it has decided. The same label, and that decision stands. Another label, or it is not sure itself, and nothing stands: the rungs after it are tried as if nobody had decided. With nothing decided before it, it decides as any rung does. Leave the line out and the rung is asked only when nothing has been decided, and its answer is kept. Needs `agent` beside it. |  |
| `asks`<br>core | text, naming an entry of `questions` or `questions` | the person rung: a question whose answer has a `one of` line naming these labels. It is always last. | `which-desk` |

### `route-rule`

Written at `workflows.<name>.steps.<name>.by[].rules[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `when`<br>core | list of [when-this](#when-this) | the conditions, every one of which must hold. Leave it out on the last rule for "otherwise". | `[{value: input.channel, is: invoices-mailbox}]` |
| `choose`<br>**required**<br>core | text | which label this rule picks | `billing` |
| `because`<br>core | text | one sentence shown in the run's "why this path" | `Everything in the invoices mailbox is billing.` |

### `ownership`

Written at `owners.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `owned-by`<br>core | text | the person or team whose yes a change to this part needs |  |
| `locked`<br>core | one of `False`, `here`, `here-and-below` | `here` means it may not be removed in this workspace; `here-and-below` means not in any workspace based on this one either. |  |
| `locked-until`<br>core | moment | when the lock ends — `{at: values.exam-series-ends}`. Leave it out for a lock with no end. A Brain tier locked this way keeps its model. Needs `locked` beside it. |  |

### `release`

Written at `release`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `asks`<br>core | text, naming an entry of `questions` | the question that approves publishing — the same Wait as any other, so several approvers or a quorum is `answered-by:` on it. It is asked only after the flow's `evals:` pass. Shadowing and a small group's share of runs are the release service's state for each version, set by the rollout control, never lines in the document. |  |

## People and permission

### `credential-reference`

Written at `resources.<name>.auth`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `by-reference`<br>**required**<br>core | text | the name your platform team publishes for where this credential is kept — for example `host/payments-credential`. Ask them; it is their list, not a file in here. | `host/payments-credential` |

### `interceptor`

Written at `interceptors.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required**<br>core | text | what this changes and why |  |
| `when`<br>**required**<br>core | list of event-address | the moments it runs at. Write one on a line of its own with a `- ` in front, as `<part>.<thing>.<moment>` — a card-number rule that has to catch what the customer typed AND what the agent is about to hand to a tool reads `- step.message.before` then `- step.tool.before`, and the same rule runs at both. One moment on its own can stay on the `when:` line with no dash, which is all most rules ever need. Each of the three words comes from a fixed list, and a word outside it is refused naming which of the three is wrong and what belongs there. Five moments hand a rule the run and let it change what happens: `step.message.before`, `step.message.after`, `turn.message.after`, `step.tool.before` and `step.delegate.before`. A moment outside those is refused too, because a rule bound where nothing hands it anything never fires. Each of your sentences has to be carried out at at least one of the moments you name, or the whole file is refused with the moments to type. A thing of your own goes behind an `x-` prefix. | `[step.message.before, step.tool.before]` |
| `applies-to`<br>core | one of `the-agents-that-name-it`, `every-agent` | who this covers. `the-agents-that-name-it` is the default and is what you want for a rule about one job. `every-agent` covers the whole workspace and cannot be switched off by an agent — which is what you want for hiding card numbers, because the agent that forgets to list it is the one that leaks. | `every-agent` |
| `runs-at` | integer, at least 1 | when this rule runs, if two rules watch the same moment: lower numbers run first. Leave it out and it runs after the ones that name a number, in alphabetical order by name. Only worth writing when one rule has to see what another has already changed — a rule that hides card numbers should run before one that counts what was said. |  |
| `may`<br>**required**<br>core | list of one of `hide-values`, `stop-the-run`, `send-elsewhere`, `change-the-answer`, `change-the-request` | what it is allowed to do. Anything beyond this list is refused, so an interceptor cannot quietly grow new powers. Two of them only work at certain moments: `hide-values` needs a `when:` that carries values to replace, and `send-elsewhere` works only at `step.tool.before` — before a tool runs is the only moment at which the run can still go somewhere else instead of running it. A rule that says one of those anywhere else is refused when the file is read, naming the moment to write instead. Needs `rules` beside it. | `[hide-values]` |
| `rules`<br>core | list of text | what it does, in plain sentences. Eight sentences exist and they are the only ones, because a sentence nobody can turn into behaviour is a rule that loads and does nothing: `anything that looks like a <thing>`, which hides it and leaves `[removed]` in its place; `replace anything that looks like a <thing> with "<text>"`, when you want to choose the words left behind; `do the same for anything that looks like a <thing>`, which reuses the words above it — it is the one sentence that is not a rule on its own, so it needs one of the two above it somewhere higher up the list, and written first it is refused with those two offered; `if <a tool> is called more than <n> times in one run, stop and say "<why>"`; and `if <a tool> is called more than <n> times in one run, go to the <stage> stage instead`, which does not do that call and carries on at that stage of the agent's loop rather than ending the run (in both, `<a tool>` may be `<tool>/<action>`, such as `payments/issue-refund`, to count that action's calls only and leave the tool's other actions uncounted); and `if the answer mentions "<word>", "<word>", stop and say "<why>"`, which is the only one whose condition reads what the agent SAID rather than what it did. What you put in `stop and say` becomes the reply the customer reads, so write it as a sentence to them. It is a plain word test, folded to lower case, and it does not know what an answer means: `"diagnos"` catches `diagnosis` and `diagnosed` because it is a prefix. For meaning, write a `judged:` rule in `evals/` with a `graded-by:` model to read it. `replace the answer with what <a program> returns` and `replace what the model is told with what <a program> returns`, which hand the words to a carried program and say back what it returns — the two that need `change-the-answer` and `change-the-request`, and the reason those two words are on `may:` again. The first six are the same sentences `hide:` in `redaction.yaml` takes — one set of words for one act, so learning to write either one teaches you the other. That file may only hide, so it takes the first three; this one may do all eight if it says so under `may:`. The things that can be recognised are: card number, bank account, email address, phone number, social security number. Anything else is refused by name, with these forms listed — never accepted and quietly ignored. Each sentence needs its own line under `may:`, and only that one: an `anything that looks like ...`, `replace ...` or `do the same ...` line needs `hide-values`, and it reaches the words in a message or the values inside a tool call's arguments — including values nested inside other values; a `stop and say ...` line needs `stop-the-run`; a `go to the <stage> stage instead` line needs `send-elsewhere`. The three hiding sentences work at `step.message.before`, `step.message.after`, `turn.message.after` and `step.tool.before` — the four moments something is carrying words or values. Both counting sentences work only at `step.tool.before`, because that is the only moment the run knows which tool is about to be called. |  |

### `policy`

Written at `policies.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `applies-to`<br>core | one of `the-agents-that-name-it`, `every-agent` | who this covers. `every-agent` covers the whole workspace and cannot be switched off by an agent, which is what you want for a rule about money — the agent that forgets to name it is the one that spends without asking. `the-agents-that-name-it` is the default and is for a rule about one job. | `every-agent` |
| `ask-a-person`<br>core | list of [question-rule](#question-rule) | when a person has to be asked before something happens |  |

### `question`

Written at `questions.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required**<br>core | text | what this question is for, in one line | `Asked when one of the specialists could not answer at all.` |
| `says`<br>core | text | the words the person actually reads. Fixed wording that you wrote — never a sentence the model builds, because this is the last hop into the only human control in the system. | `How much should we refund on this order?` |
| `answer`<br>core | map of answer-shape: `text`, `yes-or-no`, `money`, `number`, `whole-number`, `images`, `audio`, `file`, `documents`, `video`, `agent`, `date`, `time`, `date-and-time` | what a valid answer looks like, one line per thing you want back — for example `approved: yes or no` or `amount: money`. The shapes are `yes or no`, `text`, `money`, `number`, `whole number`, `images`, `audio`, `file` and `agent` — the name of one of this workspace's agents — or `one of a, b, c` to choose between things you name; anything else is refused here rather than at the moment a person is waiting. An answer that does not fit is refused and nothing happens. Two names mean something extra: `because` is the person's reason, and `instead` replaces the action with what the person wrote. ANY `yes or no` line here is the gate: answering it `no` stops the thing from happening, whatever you called that line. Write `approved:` when the question is an approval and something honest like `keep-going:` when it is not; both stop on a no. A question with no `yes or no` in it at all — \*"how much should we refund?"\* — is cleared by being answered, because there is nothing further to say yes to. (This used to follow the SPELLING: a gate called anything but `approved` was granted by any reply at all, so renaming one word in the consent question for the payment connection turned it into a formality and `pact check` said nothing.) | `{approved: yes or no, because: text}` |
| `shows`<br>core | list of text | which values to put in front of the person — an amount, an order number. They are shown as quoted data in their own box, never folded into your wording, so text a customer supplied cannot read as an instruction to the approver. Which names work depends on where the run stopped. Waiting on an action: any value that action was called with. Waiting because a limit was reached: `spent-so-far`, `steps-taken`, `tool-calls-made`, `time-spent`, `tokens-used`, `which-limit`. Waiting because the conversation got too long: `how-much-over`, `what-was-tried`, `how-long-it-is`. Waiting because somebody on the team could not answer: `who-could-not-answer`, `why-they-could-not`, `who-did-answer`. Waiting at a step of your loop: `the-stage`, `what-the-stage-said`. A name that does not fit where the run stopped is simply not shown. In a workflow, any binding. | `[who-could-not-answer, why-they-could-not, who-did-answer]` |
| `asked-of`<br>**required**<br>core | list of text | who is asked. Naming nobody means nobody can answer, not that anybody can, so this line is never left out — write the team or the person who really decides. Besides a person, team or channel (a channel is written with its `#`, quoted — `"#social-approvals"` — and anyone in it may answer, and who did is recorded): `the-requester`; a binding to a person or an outside contact (`steps.po.budget-owner`, `input.phone`); and, in a question a workflow asks, a port of this workspace, for an event, or `the-clock`, a time-only wait whose time is `answer-within:` and whose exit is `nobody-answered`. A list mixing them waits for the first. | `[support-leads]` |
| `answer-within`<br>core | moment | how long they have to answer. Once that time is up the next line applies — somebody has to be watching the clock for that to happen, and that is the job of whatever is running this agent, not of this file. Leave it out and the wait has no end: it lasts until somebody answers. In a question a workflow asks it may be a moment — `{at: input.starts-at, before: 24h}`. | `30m` |
| `answered-by`<br>core | one of `anyone`, `everyone`, `enough-of-them` | how many of `asked-of:` must answer. With `everyone`, all of them, in any order, and any `no` is a no. Waits drawn side by side are separate stages inside a `together`. Leave it out for the first answer. `enough-is:` is needed when this is `enough-of-them`. |  |
| `enough-is`<br>core | integer, at least 1 | with `answered-by: enough-of-them`, how many |  |
| `asked-in`<br>core | text | where the question appears: a connection your runtime has set up and a place in it — `slack #social-approvals`, `sms`, `phone`. Written only when `asked-of:` is a channel, `the-requester` or an outside contact (WF-36); everyone else is reached the way they chose, and a team's place is set on the team. Like `port.through:`, the host resolves this name. |  |
| `urgency`<br>core | one of `can-wait`, `normal`, `urgent` | how soon the answerer is reached, through their own How to reach me. Leave it out for `normal`. |  |
| `not-the-same-as`<br>core | list of text | who may not answer: a binding to a person (`steps.po.raised-by`), or a stage, meaning whoever answered that stage. Separation of duties. |  |
| `needs-signature`<br>core | yes-no | whether the answer needs a fresh sign-in and is recorded as a signature |  |
| `starts-with`<br>core | map of text | answer lines that arrive filled in, for the person to accept or edit — `codes: steps.code-it.codes`. What they send back is the answer. |  |
| `ordered-by`<br>core | text | how this question is sorted in the answerer's inbox, as `stage.ordered-by:` |  |
| `counts-events-from`<br>core | one of `whenever-they-arrived`, `this-wait` | `this-wait` ignores events that arrived before this wait began. Left out, an event no wait was listening for is kept for the next wait that listens. |  |
| `only-when`<br>core | list of [when-this](#when-this) | in a question a workflow asks of a port, what has to hold of an event for this wait to hear it — every line, each looking at what the event brought, `value: event.<field>`, and comparing it with a figure or a value the wait can read, `is: {value: item.custodian-id}`. An event it does not hear is kept for the next wait that listens, so the waits of an `each` each hear their own item's. Left out, the wait hears any event from the ports it is asked of. |  |
| `reminds-at`<br>core | list of [reminder](#reminder) | times, counted from when the wait began, to nudge, tell someone, hand over, or run a flow |  |
| `if-nobody-answers`<br>core | one of `decline`, `escalate`, `stop-and-say-so` | what to do when the time runs out. Never approve — silence is not a yes, and there is deliberately no wording here that would make it one. Not written in a question a workflow asks: there the stage's `nobody-answered:` exit says where silence goes. Saying `escalate` needs an `escalates-to:` line beside it, or the deadline arrives, nobody is named, and the wait dead-ends. `escalates-to:` is needed when this is `escalate`. | `escalate` |
| `escalates-to`<br>core | list of text | who it goes to next, when the line above says escalate | `[support-manager]` |
| `checked-by` | text, naming an entry of `programs` | a carried program that looks at the answer before the run goes on with it, by name — for the checks a shape cannot make, like an account number that has to add up or an amount that has a ceiling. Whatever it says back is shown to the person while they are still standing there, which is the one moment a correction is free. Leave it out and the answer only has to be the right kind of thing. |  |

### `question-rule`

Written at `policies.<name>.ask-a-person[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `when`<br>**required**<br>core | list of [when-this](#when-this) | the situation that makes this worth asking about. One line per situation, and two shapes exist: `{ tool: payments/issue-refund }`, which means whenever that action is called at all; and `{ tool: payments/issue-refund, arg: amount, more-than: 200 USD }`, which means only when the model asked for more than that. The tool and the action are both checked against `tools:`, so a misspelling is refused here rather than silently gating nothing. | `[{tool: zendesk/reply}]` |
| `because`<br>**required**<br>core | text | why a person is needed here. One sentence. It is shown to whoever is asked, so write it for them. | `a refund over 200 USD is a management decision` |
| `question`<br>**required**<br>core | text, naming an entry of `questions` | which question to put to them, by name — one of the entries in `questions`. The question carries the wording and the shape of the answer, so two rules can share one without repeating either. | `is-this-ok` |
| `first-times`<br>core | integer, at least 1 | ask only for the first N times this rule matches, counted per workspace — the user's "for the first N times". After that, no one is asked. |  |

### `redaction`

Written at `redaction`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>core | text | what this is protecting, in one line | `What may never leave this workspace in a case or a report.` |
| `hide`<br>**required**<br>core | list of text | what must never leave, in plain sentences — one on each line with a `- ` in front. Three sentences: `anything that looks like a card number`, which takes it out and leaves `[removed]` in its place; `replace anything that looks like a card number with "[gone]"` when you want to choose the words left behind; and `do the same for anything that looks like a bank account`, which reuses the words above it — that last one is not a line on its own, so it needs one of the other two somewhere above it, and written first it is refused with those two offered. The things that can be recognised are card number, bank account, email address, phone number and social security number. These are the same sentences you write under `rules:` in an interceptor — one set of words for one act, so learning either one teaches you the other. The two sentences that count tool calls belong only there, because this file may hide and may do nothing else; write one here and it is refused, with the three above listed. A sentence outside all five is refused by name rather than loaded and ignored. |  |

### `detector`

Written at `detectors.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required**<br>core | text | what this recognises, in one line |  |
| `looks-like`<br>**required** | list of text | the patterns it matches, as regular expressions — `ORD-[0-9]{8}`. Any one matching is enough. Each is written in the detector dialect, the part of regular expressions every runtime reads alike: literals, `.`, `^`, `$`, `\A`, `\Z`, `\b`, `\B`, `\d \D \w \W \s \S`, `[...]` with ranges, the escapes `\n \t \r \f \v \a \xHH \uHHHH \UHHHHHHHH` and escaped punctuation, `(...)`, `(?:...)`, `(?P<name>...)`, `(?i:...)`, `(?m:...)`, `(?s:...)`, `\|`, and `* + ? {n} {n,} {n,m}` with their lazy forms. A pattern that can match an empty value, or writes anything else (lookaround, back-references, `(?<name>...)`, flags for the whole pattern, `{,m}`, nested classes, `\p{...}`), is refused, naming what it writes. |  |
| `examples` | list of text | values it must recognise. Each is held against the patterns before the first model call, so a pattern that misses its own example stops the run at the start rather than letting the value through. |  |

## Limits and models

### `call-order`

Written at `agents.<name>.checked-by[].must-call-before`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `call`<br>**required**<br>core | text | the action that must not happen first, written `<tool>/<action>` | `payments/issue-refund` |
| `first`<br>**required**<br>core | text | the action that has to have happened before it, written `<tool>/<action>` | `payments/look-up-order` |

### `benchmark`

Written at `benchmarks.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required** | text | what it measures, in one line |  |
| `also-known-as` | list of text | other names it is published under — `MMLU`, `MMLU (5-shot)` — so a score recorded under any of them is the same score |  |
| `scale` | one of `percent`, `fraction` | how its figures are written. `percent`, what you get if you leave this out, is out of a hundred, as leaderboards publish them — `81.2`. `fraction` is out of one — `0.812`. |  |
| `runs` | text | how a figure is measured, as who runs it, a colon, and its name: `deepeval:MMLU` for one of the benchmarks DeepEval ships, which whatever serves your models runs against one of them (Bud Agent Flow: `budflow benchmark run`); `host:terminal-bench` for one a separate harness runs, whose result is written down with where it came from (`budflow benchmark record`). Leave it out for a benchmark whose figures are only ever published. |  |
| `with` | map of anything | settings the runner takes, written exactly as its own documentation names them — `n_shots: 5` for DeepEval's MMLU |  |

### `catalog`

Written in `catalog.yaml`: the models, and what each can do and costs.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `version` | text | which version of this file's own layout it is written in. Write `1`. | `1` |
| `default` | text, naming an entry of `pact:models` | which model to use when an agent names none. Leave it out to keep the one PACT already picks. A model that only runs somewhere else is refused here when `allow-egress:` in workspace.yaml does not list `llm`, because every agent that pins nothing runs this one. |  |
| `models` | map of [model](#model) | one entry per model, named by whatever your runtime calls it |  |
| `benchmarks` | map of [benchmark](#benchmark) | the benchmarks a model's `benchmarks:` may record a score for, and how each one is measured, one entry per benchmark. PACT already knows the common ones — `mmlu`, `gsm8k`, `humaneval`, `terminal-bench`, `swe-bench-verified` and more — so you only need this for one of your own. |  |
| `deployments` | map of [deployment](fields-serving.md#deployment) | the ways this host serves its models, one folder per deployment under `deployments/`, each saying which engines run which work on which machines |  |
| `engines` | map of [engine](fields-serving.md#engine) | what each engine this host runs can do, one file per engine under `engines/`, every capability with where it is documented |  |
| `clusters` | map of [cluster](fields-serving.md#cluster) | the machines a deployment may run on, one folder per cluster under `clusters/`: its device classes, how devices may be shared, and how they are wired together |  |
| `packages` | map of map of [package](fields-serving.md#package) | reusable shapes of a deployment, under `packages/<name>/<version>/`. A deployment names one with `uses:` and fills in what it leaves open. |  |
| `records` | [records](fields-serving.md#records) | what everything else a deployment names can do — engine plugins, scorers, transports, stores, site profiles — one folder per subject under `records/` |  |
| `rewrites` | map of [rewrite](fields-serving.md#rewrite) | changes of shape a planner may propose for a deployment, one file per rewrite under `rewrites/` |  |
| `measurements` | map of [measurement](fields-serving.md#measurement), keyed by an entry of `deployments` | what was measured while a deployment served, one file per deployment under `measurements/`, named after it, every figure saying how it was measured |  |
| `bindings` | map of [binding](fields-serving.md#binding) | which agents of which workspace are bound to which of this host's models, as the resolver recorded each binding, one file per binding under `bindings/`. Written when a binding is made, never by hand. |  |
| `verdicts` | map of [verdict](fields-serving.md#verdict) | what each run of the eval gate found, one file per run under `verdicts/`, keyed by everything the run was made against |  |

### `copied-from`

Written at `models.<name>.copied-from`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `digest`<br>**required** | text | `sha256:` and the hex digest of the distribution's row as it was when it was copied: its JSON as `pact show` prints it, with every mapping's keys sorted and no spaces. |  |

### `figure`

Written at `models.<name>.reasoning`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `value`<br>**required** | text | the figure itself, or the word `unknown` if nobody can say | `8B` |
| `provenance` | [provenance](#provenance) | where this number came from | `{source: the model card's parameter count (illustrative)}` |

### `limits`

Written at `agents.<name>.limits`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `feel`<br>core | one of `voice`, `interactive`, `conversational`, `background`, `batch` | what kind of waiting is acceptable. This one word supplies the two latency figures a report measures a run against, `first-reply-within:` and `finishes-within:`, when you have not written them. Anything you write yourself wins. It stops nothing: a run is stopped by a line with a figure on it, `finishes-within:` or `runs-for-at-most:`. | `interactive` |
| `finishes-within`<br>core | moment | how long the whole thing may take. This is the promise you are making to whoever waits, and it is also a ceiling: write no `runs-for-at-most` and the run is stopped here, so a promise is never left unenforced. In a workflow it may be a moment — `{after: 60 days, counted-in: business-days}`. Needs `when-it-runs-out` beside it. | `30s` |
| `starts-from`<br>core | text, naming an entry of `steps` | the stage whose end starts the `finishes-within:` clock — a regulatory clock that starts on payment. Leave it out to start with the run (or the stage this group is on). |  |
| `paused-during`<br>core | list of text, naming an entry of `steps` | waits whose time does not count against `finishes-within:` |  |
| `milestones`<br>core | list of [reminder](#reminder) | points on that clock that tell someone or start a flow, without changing the path |  |
| `cost-per-request-under`<br>core | money | the most one request may cost, before it is stopped. One request, not one step and not one agent: what this agent spends and what its team spends come out of the same figure, however many times it asks them and however deep the team goes. It is also the pot `teamwork:` divides. On a stage, this is that stage's share of the run's figure, never a second pot: the run, or something wider, must have its own. Needs `when-it-runs-out` beside it. | `0.05 USD` |
| `first-reply-within` | duration | how long before the first words come back |  |
| `per-word-under` | duration | how long between words once it has started |  |
| `steps-at-most`<br>core | integer, at least 1 | how many thinking steps before it must stop. Eve has no such limit at all, so a confused agent can loop until it exhausts a token budget. Needs `when-it-runs-out` beside it. | `12` |
| `cost-per-request-from` | text | where this run's money ceiling comes from, when the surrounding system decides it per request — `run-inputs.budget` on an agent, `input.budget` in a workflow. It can only lower the ceiling: `cost-per-request-under:` beside it is the most it may ever be. Needs `cost-per-request-under` beside it. |  |
| `unbounded` | yes-no | `yes` takes away the step limit this agent (or the round limit of this workflow's repeats) would otherwise get, so it may run for as long as the work takes. Only an owner may say it: name this agent or workflow under `owners:` in workspace.yaml. Without a limit nothing can promise the run ever stops, and `pact check` says so every time. |  |
| `tool-calls-at-most`<br>core | integer, at least 1 | how many tool calls one run may make. Counted apart from steps because one step can ask for several tools at once, so ten steps is not ten calls. Needs `when-it-runs-out` beside it. | `40` |
| `runs-for-at-most`<br>core | duration | wall-clock time before it must stop, however much budget is left. Time spent waiting for a person does not count against it — nobody should fail a deadline because the approver went to lunch. Needs `when-it-runs-out` beside it. |  |
| `tokens-at-most`<br>core | integer, at least 1 | how much text one run may read and write, counted the way the model counts it. This is the only ceiling that still bites when there is no price list: a model running on your own machine costs nothing per word, so a money cap cannot bound it and this can. Needs `when-it-runs-out` beside it. |  |
| `asks-itself-at-most` | integer, at least 1 | how many times one request may put this agent to work, counting the first. Writing it is what allows a circle at all: an agent may then name itself under `team:`, and a team may lead back to where it started, so long as every agent on the circle writes its own figure. Each time the work comes round spends one; spending the last is a ceiling like the ones above, and `when-it-runs-out:` says what happens then. Leave it out and a team that comes back to where it started is refused before anything runs. Needs `when-it-runs-out` beside it. |  |
| `starts-at-most`<br>core | integer, at least 1 | how many agents one request may bring in through `may-start:`, counted across every level. Starting one past it is refused, and the model is told so in the answer to that start. Needs `when-it-runs-out` beside it. |  |
| `nests-at-most`<br>core | integer, at least 1 | how many levels deep agents brought in may themselves bring in others; `1` means the ones this agent starts may start none. Bud's builder writes 2. Needs `when-it-runs-out` beside it. |  |
| `items-at-most`<br>core | integer, at least 1 | on `each`, the most items it will take — required there. With `carry-on` the first N run and the rest are listed as not done. Needs `when-it-runs-out` beside it. | `50` |
| `at-once-at-most`<br>core | integer, at least 1 | how many may run at the same time: items on an `each`, or runs of this flow when `counted-per:` says so. `1` is one at a time, in order. Leave it out to let the runtime choose. |  |
| `counted-per`<br>core | text | what each ceiling here is counted across: `run` (the default), every use of a `connection`, a `team`, or a binding — `input.customer-id` for a ceiling per customer. |  |
| `resets-every`<br>core | duration | for a ceiling counted over a period — `1 day`, `30 days`. Needs `counted-per` beside it. |  |
| `when-it-runs-out`<br>core | one of `stop-and-say-so`, `ask-a-person`, `answer-with-what-it-has`, `use-a-backup`, `carry-on`, `wait-for-a-new-version`, `undo`, `wait-its-turn` | what to do on reaching any ceiling above. Stopping silently, asking a person, and answering as if finished are three different things, so this is never implied: set a ceiling and you have to say this too. In a workflow, the same choices as a stage failing, plus `wait-its-turn`, the default for `at-once-at-most:`: `use-a-backup`, `wait-for-a-new-version` and `undo` take their companion line from the stage's `if-it-fails:`, and `carry-on` records the overrun and goes on with what is done. The agents' `answer-with-what-it-has` is written `carry-on` in a workflow. `asks:` is needed when this is `ask-a-person`. | `ask-a-person` |
| `asks`<br>core | text, naming an entry of `questions` or `questions` | which question to put to them when the line above says ask-a-person, by name. Without this there is nothing to ask: Eve fills that hole by reusing its approve/deny widget for a question that is really "keep going?", and that is the hole this closes. | `keep-going` |
| `measured-at` | one of `p50`, `p90`, `p95`, `p99`, `mean`, `max` | whether these are typical or worst-case numbers |  |

### `model`

Written at `models.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description` | text | what this model is, in one line | `A chat model one device holds.` |
| `family` | text | the family it belongs to, e.g. `qwen2.5` |  |
| `tier` | one of `small`, `mid`, `frontier` | roughly how big it is. `small` runs on one machine, `frontier` is the most capable and the most expensive. |  |
| `also-known-as` | list of text | every other name this same model answers to. The same model is called different things by different runtimes, and one entry that lists them all beats one entry per runtime. |  |
| `served-by` | list of [served-by](#served-by) | which runtimes can actually run it, and whether they are on this machine | `[{runtime: token-engine-a, deployment: chat-a}]` |
| `capabilities` | [model-can](#model-can) | what this model can do, and how much it can hold |  |
| `reasoning` | [figure](#figure) | how much thinking it is good for — `simple`, `steady`, `careful` or `deep` — and where that came from. Write `unknown` if nobody has placed it: a model nobody has placed still gets used, it is just ranked last. |  |
| `cost` | [model-cost](#model-cost) | what it costs to run | `{per: {questions: 0.0001 USD}}` |
| `kind` | one of `language`, `decision`, `embedding`, `transcription`, `speech`, `reranking`, `image-generation` | what this model does. Leave it out for a language model — one that reads and writes, whether it reads only words or pictures and sound too. `decision` is a trained classifier that answers a label and a score; an agent on one needs no `instructions:`. `embedding` turns text (or pictures) into numbers for looking things up by meaning. `transcription` turns speech into words. `speech` turns words into speech. `reranking` puts passages in order of how well they answer a question. `image-generation` makes pictures from a description. | `language` |
| `parts` | map of [model-part](fields-serving.md#model-part) | the pieces this model is served as, when it is more than one, each with the kind of work it does and how big it is. Leave it out for a model served whole. |  |
| `checkpoint-precision` | text | the number format the published weights are stored in, spelt as engine records spell it — `bf16`, `fp8`. A pool that runs the model in fewer bits than this gives answers that may change. | `bf16` |
| `facts` | map of text | other facts about the model that packages and engine records relate to, one line per fact, as its published configuration states it — `heads: 64`, `routed-experts: 256` | `{fingerprint: chat-model-b weights r1, tokenizer r1}` |
| `adapter-of` | text, naming an entry of `models` | the model this one adapts, for a small set of weights loaded on top of another model rather than served alone. Leave it out for a model that is served whole. |  |
| `benchmarks` | map of [figure](#figure) | published or measured scores, one line per benchmark, each with where the number came from — `MMLU: {value: "81", provenance: {source: the model card}}`. This is what an agent's `needs.scores:` is compared with. A score nobody wrote here is not a zero: a model with no figure for a benchmark an agent asks about is left out for that agent. |  |
| `speed` | [model-speed](#model-speed) | how quickly it answers, and where those figures came from. Read when an agent says `prefer: fastest`, and when a `feel: voice` agent is matched against how long the first words may take. |  |
| `size` | [figure](#figure) | how many parameters it has, as a count — `7.6B`, `405B`, `500M` — with where that figure came from. Write `unknown` if nobody has published it. |  |
| `requires` | [model-requires](#model-requires) | what a machine needs to run it where it is served on that machine (`endpoint: local`). A runtime that knows the machine leaves out a local model the machine cannot hold, and says so; a model with no figure here is not left out. |  |
| `copied-from` | [copied-from](#copied-from) | on a row of your own `models/catalog.yaml` that began as a copy of the distribution's row of the same name: which version of that row it copied. A workspace row replaces the distribution's whole, so a copy keeps the price, the window and the serving it was copied with; `pact check` warns when the distribution's row has changed since, naming the fields that now differ. `benchmarks.record` writes it when it copies a row. |  |

### `model-can`

Written at `models.<name>.capabilities`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `computer-use` | yes-no | whether it can drive a browser or a screen |  |
| `tool-calling` | one of `none`, `single`, `parallel` | whether it can use tools, and how many at once. `parallel` means several in one go, which many local models cannot do. |  |
| `modality-in` | list of one of `text`, `image`, `audio`, `video`, `document` | what it can be shown — `text`, `image`, `audio`, `video`, or `document` for a model that reads a PDF as pages rather than as text somebody extracted for it |  |
| `modality-out` | list of one of `text`, `image`, `audio` | what it can produce |  |
| `sessions` | list of one of `turns`, `duplex` | how a conversation with it can go. `turns` means one side speaks and then the other. `duplex` means it can listen while it speaks, so a person can interrupt it mid-sentence. Leave it out for `turns`. |  |
| `languages` | list of text | the languages it understands or speaks, as language tags — `en`, `en-GB`, `hi`. Leave it out when nobody has said; an agent's `voice.languages:` is then not checked against this model. |  |
| `voices` | list of text | on a speech model, the voices it can speak in, by the names it calls them. An agent's `voice.speaks-as:` has to be one of these. |  |
| `ignores` | list of one of `max-tokens`, `thinking`, `temperature`, `top-p`, `top-k`, `stop-sequences`, `seed`, `presence-penalty`, `frequency-penalty`, `tool-choice`, `parallel-tool-calls`, `service-tier` | the `settings:` this model takes no notice of, whatever they say — `top-k` for a model whose API has no such thing. An agent that pins this model and writes one of them is refused, because the line would change nothing. Leave it out when nobody has said; nothing is checked. |  |
| `ignores-while-thinking` | list of one of `max-tokens`, `thinking`, `temperature`, `top-p`, `top-k`, `stop-sequences`, `seed`, `presence-penalty`, `frequency-penalty`, `tool-choice`, `parallel-tool-calls`, `service-tier` | the `settings:` this model takes no notice of while it is thinking — `temperature` and `top-p` on a model that only samples with its reasoning turned off. Write `thinking: none` on the agent to keep them. |  |
| `thinks-unless-told` | yes-no | whether this model thinks before it answers when an agent's `thinking:` says nothing. Leave it out for no. |  |
| `dimensions` | integer, at least 1 | on an embedding model, how many numbers it turns each passage into — what whatever stores the documents sizes its index by. |  |
| `context-window` | [figure](#figure) | how much it can hold at once, in tokens, and where that number came from. Write `unknown` if you cannot find out — a made-up number here makes every tidying rule fire at the wrong moment. |  |

### `model-cost`

Written at `models.<name>.cost`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `input-per-mtok` | text | what a million tokens sent to it costs, e.g. `1.00 USD`. Write `0 USD` for a model you run yourself, and `unknown` if you genuinely do not know — a price nobody published is never treated as free. | `0.40 USD` |
| `output-per-mtok` | text | what a million tokens back from it costs | `1.20 USD` |
| `cache-read-per-mtok` | text | what a million prompt tokens served from the provider's prompt cache cost, e.g. `0.10 USD`. Leave it out when the provider bills them at the input price, and cached tokens are charged at `input-per-mtok`. | `0.10 USD` |
| `cache-write-per-mtok` | text | what a million prompt tokens written into the provider's prompt cache cost, at the cache lifetime the provider uses when none is asked for. Leave it out when writing the cache costs the input price. |  |
| `long-prompt` | [model-cost-tier](#model-cost-tier) | the prices a provider charges instead once a prompt is longer than a length it names, e.g. `above-tokens: 100000`. The whole call is billed at these prices, never only the tokens past the length. Leave it out for a model with one price at every length. |  |
| `per` | [quantity-prices](fields-serving.md#quantity-prices) | what one unit costs, for a model billed in something other than a million tokens — `images: 0.003 USD`, `audio-seconds: 0.0001 USD`. Write `unknown` for a unit nobody has published a price for. | `{questions: 0.0001 USD}` |

### `model-cost-tier`

Written at `models.<name>.cost.long-prompt`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `above-tokens`<br>**required** | integer, at least 1 | the prompt length these prices start after, in tokens. The prompt counts every token sent: plain input and the tokens read from or written into the prompt cache. |  |
| `input-per-mtok`<br>**required** | text | what a million tokens sent costs once the prompt is longer, e.g. `0.50 USD`, or `unknown` |  |
| `output-per-mtok`<br>**required** | text | what a million tokens back costs once the prompt is longer |  |
| `cache-read-per-mtok` | text | what a million prompt tokens served from the prompt cache cost once the prompt is longer. Left out, they cost this tier's input price. |  |
| `cache-write-per-mtok` | text | what a million prompt tokens written into the prompt cache cost once the prompt is longer. Left out, they cost this tier's input price. |  |

### `model-requires`

Written at `models.<name>.requires`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `memory` | [figure](#figure) | how much memory it takes to load the model as it is served and answer — `4.7 GB`, `9 GiB`, `800 MB` — with where that figure came from. With `accelerator: gpu` this is the accelerator's memory; otherwise it is the machine's own. |  |
| `accelerator` | one of `none`, `gpu` | `gpu` when the model runs only on an accelerator, so `memory:` is the accelerator's memory and a machine without one cannot run it. Leave it out, or write `none`, when it runs from the machine's own memory, whether or not an accelerator speeds it up. |  |

### `model-speed`

Written at `models.<name>.speed`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `first-words-within` | [figure](#figure) | how long before the first words (or the first sound) come back, as a length of time — `400ms` — with where that figure came from |  |
| `statistic` | one of `p50`, `p95`, `p99` | which share of requests the figures above hold for — `p95`. A figure at a lower share than a promise asks for never keeps that promise, and neither does one that says none. |  |

### `needs`

Written at `agents.<name>.needs`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `reasoning`<br>core | one of `simple`, `steady`, `careful`, `deep` | how much thinking the work needs — at least this much. A model whose rung has not been measured still gets used; it is just ranked last. | `careful` |
| `tool-calling`<br>core | one of `False`, `True`, `parallel` | whether it has to be able to call tools. `no` means it does not need to at all, which widens the models you can use; `yes` means in any way; `parallel` means several at once, which rules out many local models. | `yes` |
| `images`<br>core | yes-no | whether it has to be able to look at pictures | `yes` |
| `audio`<br>core | yes-no | whether it has to be able to hear or speak |  |
| `computer-use`<br>core | yes-no | whether it has to be able to drive a browser or a screen |  |
| `documents`<br>core | yes-no | whether it has to read documents — PDFs, scanned forms — as pages, for an agent that gets them from a tool rather than through `accepts:`. An agent that `accepts:` documents needs no line here. |  |
| `video`<br>core | yes-no | whether it has to be able to watch video |  |
| `prefer`<br>core | one of `cheapest`, `fastest`, `best-on-the-evals` | among the models that pass, which one PACT picks. `cheapest` is the usual answer and what you get if you leave this out. `fastest` picks the one whose first words come back soonest — what a voice agent wants. `best-on-the-evals` picks the one that passed the largest share of your evals' cases, whatever it costs, the cheaper of two that passed the same share. A model that fails the checks is never picked, whichever you write. A `model:` you name is used as named: this only chooses when `model:` is left out. |  |
| `accept-when`<br>core | list of text | the figures a model has to reach to be used for this agent, one comparison per line, all of which have to hold — `mmlu.score > 50`, `terminal-bench.score >= 40`, `refund-tone.score >= 0.8`, `pass-rate >= 90%`, `cost < 0.05 USD`. A benchmark is named as the model catalogue names it under `benchmarks:`; a check of your own by the `name:` it has in your suite's `metrics:`, and that check is taken on every case, so its score is over all of them. `pass-rate` and `cost` are what a model scored and spent on your own cases, on average — `cost` is what the agent's own calls spent, not what grading them cost — and `input-price`, `output-price` (per million tokens), `context-window` and `first-words-within` are what the catalogue records. Leave it out and every model that passes your checks is acceptable. |  |
| `context-at-least`<br>core | size | how much it has to be able to read at once — `32k`, `128k`, `1m`, or the number itself | `32k` |
| `because`<br>**required**<br>core | text | why this agent needs these things. One sentence. It is printed under every rejection, so write it for whoever reads the failure. |  |
| `scores` | map of threshold | minimum published benchmark scores, one line each, all of which have to hold — for example `MMLU: "> 80"` and `SWE-Verified: "> 40"` together. Always write the comparison: `> 80`, `>= 80`, `< 5`, `<= 5` or `= 80`, in quotes. A bare `80` is refused, because whether you meant at least 80 or at most 80 is the whole of what the line says — and on a latency or an error rate it is the other one. Expert tier on purpose: a catalogue with no `benchmarks:` block publishes none of these, so this can only empty the candidate set until somebody records the figures their own machine measured. |  |

### `provenance`

Written at `measurements.<name>.provenance`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `source`<br>**required** | text | where you read it — a model card, a published config file, a measurement you ran. One sentence somebody else could follow. | `the model card's parameter count (illustrative)` |
| `harness` | text | how it was measured, if it was measured rather than published |  |
| `contamination` | text | anything known about the figure being unreliable |  |
| `date` | text | when the source published it | `2026-12-01` |
| `as-of` | text | when you last checked it was still true |  |
| `recorded-by` | text | who wrote it down |  |
| `sample-size` | integer, at least 1 | on a benchmark figure, how many of the benchmark's cases it was measured on. Fewer than `population:` makes it a subset figure: a score on 200 of 14,042 questions is not the benchmark's score, and a refusal that names the figure says it was taken on a subset. | `400` |
| `population` | integer, at least 1 | on a benchmark figure, how many cases the whole benchmark has, so `sample-size:` can be read against it |  |
| `interval` | [figure-interval](#figure-interval) | on a benchmark figure, the confidence interval around `value:`, on the benchmark's own scale. A line is held to the interval's far bound as well as the value: `mmlu.score > 75` holds only when `value:` and `low:` are both above 75, `<` and `<=` read `high:`, and `=` reads `value:` alone. So a figure that clears a bar only within its own noise is not taken as clearing it, in every runtime. |  |

### `figure-interval`

Written at `measurements.<name>.provenance.interval`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `low`<br>**required** | number | the interval's lower bound, on the benchmark's scale; a `>` or `>=` line holds only when this does |  |
| `high`<br>**required** | number | the interval's upper bound, on the benchmark's scale; a `<` or `<=` line holds only when this does |  |
| `level`<br>**required** | number | the confidence level, as a share such as 0.95 |  |

### `served-by`

Written at `models.<name>.served-by[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `runtime`<br>**required** | text | the name of the thing that runs it, e.g. `ollama` or `vllm` | `token-engine-a` |
| `endpoint` | text | write `local` when the model runs on this machine. Anything else means the call leaves the box — which a workspace with nothing in `allow-egress:` will refuse to do. |  |
| `region` | text | the region this runtime serves the model in, as your runtime names it (`us-baa-region`). A workflow whose `data-stays-in:` names a region runs only on models served there. Leave it out on a line that names a `deployment:`: the deployment's cluster says where it runs, in the cluster's own `region:`. |  |
| `deployment` | text, naming an entry of `deployments` | which of this host's deployments serves the model this way, by the name of its folder under `deployments/`. Only a host's catalogue says this. | `chat-a` |
| `called-as` | text | the name callers use for the model on this line, when it is not the row's own name — the name a gateway routes by | `chat-b` |
| `serves` | list of one of `chat`, `completions`, `responses`, `embeddings`, `rerank`, `classify`, `moderation`, `decisions`, `images`, `transcriptions`, `speech`, `realtime` | the kinds of call the model answers on this line, by the names callers use for them — the same words a route's `api:` takes | `[chat]` |

## Memory and context

### `context-policy`

Written at `context-policies.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>core | text | what this is protecting, in one line | `Keeps a long back-and-forth inside what the model can hold.` |
| `when-full`<br>core | percent | how full to let the conversation get before tidying it, as a share of what the model can hold. 90% is a sensible default. | `85%` |
| `always-keep`<br>core | list of text | what must survive tidying no matter what — for example `the refund policy`, `anything a person approved`. Nothing else in this project can pin content, and losing an approval record is the expensive kind of mistake. |  |
| `then` | list of [tidy-step](#tidy-step) | what to try, in order, until it fits. Each one is applied on top of the one before, so a later step always sees the shortened version — write them gentlest first. |  |
| `summarised-by` | text, naming an entry of `pact:models` | which model writes the summary, by name. Keep it separate from the one doing the work: a weaker model summarising its own history compounds its own mistakes. It is a real model call and it costs money — one per tidy — so pick a small one, and note that a run says `summarised-by-cost` when nothing could tell it what that call cost. A model that only runs somewhere else is refused here when `allow-egress:` in workspace.yaml does not list `llm`. | `qwen2.5-14b-instruct` |
| `if-it-still-does-not-fit`<br>core | one of `use-it-anyway`, `ask-a-person`, `stop` | what to do when every step above has run and the conversation is still too long. `use-it-anyway` carries on and writes down that it did; the other two refuse to send something the model cannot hold. `asks:` is needed when this is `ask-a-person`. | `ask-a-person` |
| `asks`<br>core | text, naming an entry of `questions` | which question to put to them when the line above says ask-a-person, by name. Every place in this file that can stop and ask has one of these — including `does: ask-someone` on a stage: a run that stops with nothing to ask is a run that hangs. | `too-long-to-send` |

### `state`

Written at `remembers.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required**<br>core | text | what is being remembered | `that a person approved this refund` |
| `lasts`<br>**required**<br>core | one of `one-step`, `one-turn`, `one-conversation`, `one-run`, `forever` | how long it survives. `forever` means across conversations, which is the one thing that needs care: it is memory about a person. `one-run` is a value a repeat carries between its rounds. | `one-conversation` |
| `shaped-like` | map of answer-shape: `text`, `yes-or-no`, `money`, `number`, `whole-number`, `images`, `audio`, `file`, `documents`, `video`, `agent`, `date`, `time`, `date-and-time` | what it holds, one line per part in the shapes `accepts:` takes, so a change of shape is caught rather than corrupting |  |
| `starts-as` | anything | its value before anything has happened |  |
| `forget-after`<br>core | duration | the old name of `kept-for:`, read the same way for one more release. Rename it `kept-for:`; the value is unchanged. |  |
| `kept-for`<br>core | moment | when to discard it; replaces `forget-after:`. Required in practice for anything remembered about a person. | `30d` |
| `kept-per`<br>core | text | keep one of these per value of this input field — `specialty`, `customer-id`. A run reads the one for its own value. |  |
| `comes-from`<br>core | text | on a repeat, the binding whose value is added in at the end of each round |  |
| `combines-by`<br>core | combine-rule | how each round's value joins what is already remembered; `top <n>` over a round's best (a list) ranks the items it holds, so the best few are carried round to round. Needs `comes-from` beside it. |  |
| `shared-with` | one of `this-agent`, `the-team` | who may read and write this. `this-agent` is the default: only the agent that remembers it. `the-team` lets every teammate read it and add to it while the request is being worked — a board they share — and each addition must pass `admitted-when:` and `admitted-by:` first. |  |
| `admitted-when` | list of [when-this](#when-this) | what an entry has to look like to be written here, every line holding — `{ value: entry.status, is-one-of: [open, solved] }`. Read a part of the entry as `entry.<part>`. An entry that fails one is refused, and whoever wrote it is told which line. |  |
| `admitted-by` | text, naming an entry of `agents` | an agent that reads each entry before it is written and answers yes or no — the judge between the team and the board. Its `answers-with:` needs a `yes or no` line. A no is a refusal its writer is told about. |  |
| `never-from`<br>core | list of one of `tool output`, `retrieval`, `the customer`, `a teammate` | sources that may never write here — tool output above all. Letting a tool result become remembered instruction is how a single poisoned page becomes permanent. PACT holds this line so a reviewer can read it; the system that keeps the store is what refuses the write, the same way it is what keeps the store at all (docs/50-NOT-COPIED.md §4). | `[tool output]` |
| `survives-shortening`<br>core | yes-no | whether this is still known after the conversation is shortened. Say yes for anything a rule later checks — that a person approved something, that a file was read before it was written. Those are facts the run established, not messages, so keeping the message is not the same as keeping them. | `yes` |
| `stops-being-true-when`<br>core | list of text | what makes it stale — for example `the file changes` or `the turn ends`. When one of these happens the fact is forgotten and anything that relied on it is told, rather than the run carrying on as though it were still true. Needs `survives-shortening` beside it. | `[the turn ends]` |

### `tidy-step`

Written at `context-policies.<name>.then[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `what`<br>**required** | one of `shorten-long-results`, `drop-parts`, `summarise-older`, `keep-recent-only` | which tidying move this is. `summarise-older` folds older messages into one; pictures and voice messages in them are kept beside the summary, because the summarising model cannot read them and losing them is not something you asked for. `drop-parts` is the only move that throws a kind of content away, and it does it because you named it. | `shorten-long-results` |
| `applies-to` | text | which part of the conversation it touches. For `drop-parts` name a kind of content — `the model's own thinking`, `pictures`, `tool results`. Thinking is KEPT unless a step here says to drop it; most frameworks throw it away for you and never mention it. | `anything a tool returned earlier` |
| `down-to` | text | how much to leave. Three ways to say it: a size (`2000 characters`, `4000 words`), a count (`the last 10 messages`), or a landmark (`everything since the last approval`). A landmark is the safe one — a count throws away the same amount whether messages are long or short. | `2000 characters` |

## Working together

### `bundle`

Written at `bundles.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required**<br>core | text | what this set of capabilities is for, in one line |  |
| `version`<br>core | text | which version of it this workspace expects, so an upgrade that changes behaviour is a line somebody edited rather than something that happened |  |
| `from`<br>**required**<br>core | text | where the folder is — a path inside this workspace, or a name your platform team publishes. Never a package to download and run: what a bundle brings is definitions, and PACT reads them the same way it reads yours. |  |
| `brings`<br>**required**<br>core | list of one of `agents`, `tools`, `resources`, `skills`, `knowledge`, `policies`, `questions`, `ports`, `loops`, `context-policies`, `bundles`, `interceptors`, `watch`, `detectors`, `values`, `topics`, `events`, `reactions`, `programs`, `workflows`, `shapes`, `remembers`, `owners`, `plugins` | which kinds it is allowed to contribute. Anything it defines outside this list is refused when the file is read, so a bundle cannot quietly start supplying approval rules because a new version added some. |  |
| `contributes` | map of anything | what it defines, read exactly as if you had written it here. You do not type this — it is what is in the bundle's own folder. |  |

### `plugin`

Written at `plugins.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required**<br>core | text | what it adds, in one line, for whoever has to approve it | `Lets the desk search the web and read the pages it finds.` |
| `package`<br>**required** | text | the package, written `<registry>:<name>` — `npm:@acme/crm-tools` or `pypi:acme-crm-tools`. The registry word says which runtimes can load it at all; a runtime with no loader for that registry treats it as a plugin it cannot load. | `npm:@budmh/tool-web` |
| `version`<br>**required** | text | which versions will do, written the registry's own way — `^1.4.0` for npm, `>=1.4,<2` for pypi — so an upgrade that changes behaviour is a line somebody edited rather than something that happened. | `^0.2.1-rc.3` |
| `if-it-cannot-be-loaded`<br>core | one of `refuse-to-start`, `run-without-it` | what happens on a runtime that cannot load it. `refuse-to-start`, which is what you get if you leave this out, stops the agent before its first step and says which plugin and why. `run-without-it` starts the agent, and every run says the plugin was not there. | `run-without-it` |
| `config` | map of anything | the plugin's own settings, handed to it as written. A secret goes in as `{by-reference: <name>}`, the name your platform team publishes for where it is kept, never as the secret itself. | `{searchMaxResults: 5}` |
| `applies-to` | one of `the-agents-that-name-it`, `every-agent` | who it is loaded for. `the-agents-that-name-it` is the default and is for a plugin one job needs. `every-agent` loads it for every agent here, and an agent cannot opt out by leaving it off its `plugins:` line. |  |
| `implements` | list of text, naming an entry of `tools` or `skills` or `knowledge` | the interfaces this plugin's code stands behind, by name — entries in `tools`, `skills` or `knowledge` that say `interface: yes`. An agent asks the interface, so what it may do, what needs a person and what it does to the world are written in this tree, and the plugin is one way of doing it. Leave it out for a plugin that gives an agent nothing to ask. |  |

### `port`

Written at `ports.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required**<br>core | text | what this connection is for, in one line | `Refund requests that arrive by email.` |
| `kind`<br>core | one of `conversation`, `schedule`, `inbound-call`, `event` | how work arrives. `conversation` is a person talking to it, `schedule` is the clock — write `every:` beside it saying when — `inbound-call` is another system asking, `event` is something happening elsewhere. You can leave this line out on a timer: an `every:` line already says it is one. Everywhere else, write it, or nothing knows how to open this connection. `every:` is needed when this is `schedule`. | `inbound-call` |
| `every`<br>core | text | when to run, on a port that is a timer — plain words like `weekday mornings at 9`, or a cron line if you know them. This line is what makes a port a timer, so it is the only one of these three you need: with it, `kind:` can be left out. On a port that is anything else it is refused, because there the clock never reads it. | `Friday at 4pm` |
| `says`<br>core | text | on a timer, what to ask the agent to do each time. Only a timer runs by itself with nobody talking to it, so on any other port this is wording nothing will ever read and it is refused. |  |
| `if-still-running`<br>core | one of `start`, `queue`, `join`, `cancel-previous`, `skip`, `stop` | what an arrival does when a run with the same key is open, on any kind of port. `start` begins another anyway; `queue` waits its turn; `join` hands it to the open run (a listening wait hears it, or it becomes the latest update); `cancel-previous` replaces the open run; `skip` ignores it; `stop` ends the open run. Leave it out on a timer for `skip`, elsewhere for `start`. | `skip` |
| `through`<br>core | text | which connected system carries this, by name — the one your runtime already has set up. Leave it out for the built-in web endpoint. | `helpdesk` |
| `answers`<br>**required**<br>core | text, naming an entry of `agents` or `workflows` | which agent or workflow handles what arrives here | `refund-desk` |
| `accepts`<br>core | map of answer-shape: `text`, `yes-or-no`, `money`, `number`, `whole-number`, `images`, `audio`, `file`, `documents`, `video`, `agent`, `date`, `time`, `date-and-time` | the shape of what arrives, when it differs from the workflow's own `accepts:`. Same-named fields fill the workflow's input; others need `bind:`. A port that cannot fill every required input never starts a run, and only joins one. |  |
| `bind`<br>core | map of text | workflow inputs filled from what arrived, when its names differ — `invitee-uri: input.old-invitee-uri` |  |
| `only-when`<br>core | list of [when-this](#when-this) | what has to hold of what arrived, or it is dropped and the drop recorded |  |
| `signed-with`<br>core | [credential-reference](#credential-reference) | the secret an event must be signed with; anything unsigned is refused at the door |  |
| `in-time-zone`<br>core | text | on a timer, the zone `every:` is read in, or a binding when there is one run per row |  |
| `if-missed`<br>core | one of `run-when-back`, `skip` | on a timer, what to do about a time that passed while nothing was running |  |
| `per-row-of`<br>core | text, naming an entry of `values` | on a timer, one run per row of this table, each row being the run's input — for clinics in three zones, `in-time-zone: input.zone`. |  |
| `answer-within`<br>core | duration | on `inbound-call`, how long the caller waits for the answer. After that it gets the run's id and a link where the answer will appear. |  |
| `same-conversation-when`<br>core | list of text | what makes two messages part of the same conversation — usually the thread they are in. Get this wrong and every message starts over, or unrelated people share one memory. Meaningful on every kind of port. On a port that answers a workflow each entry names a field of what arrives (WF-27), and a list (`[vendor-tax-id, invoice-number, total]`) is the run key. | `[they are replies to the same email]` |
| `counts-as-the-same-for`<br>core | duration | with `skip`, how long after the first run started a repeat is still ignored, open or not. A workflow calling this port gets back `already-done` with the first run's answer. |  |
| `ordered-by`<br>core | text | with `queue`, a field of what arrived to take the queue in, as `stage.ordered-by:` |  |
| `undo`<br>core | yes-no | with `stop` or `cancel-previous`, undo what the open run did, newest first, before it ends. Either way the run it ends is `cancelled`. |  |
| `then-run`<br>core | text, naming an entry of `workflows` | with `stop`, a workflow to start afterwards, not waited for. It is given the ended run's own input, as much of it as it `accepts:`. |  |
| `who-can-reach-it`<br>core | list of text | who is allowed to start work here. Naming nobody means nobody, not everybody. | `[anyone who emails support@]` |
| `remembers` | map of [state](#state) | what this port keeps between messages, such as where it last replied |  |

### `resource`

Written at `resources.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `available-when` | one of `always`, `this-agent-has-helpers`, `this-agent-has-procedures`, `this-agent-has-connections`, `a-person-can-be-asked` | when this is offered to the model at all. Leave it out and it is always offered. Use it for something that only makes sense once the agent has something else — a tool for handing work to a teammate is noise for an agent with no teammates, and a model offered a tool that cannot work will eventually call it. |  |
| `resource-kind`<br>**required**<br>core | one of `mcp-server`, `sandbox`, `a2a-agent` | what kind of thing this is: an MCP server, a locked room that runs carried programs, or an agent somewhere else reached over A2A. | `mcp-server` |
| `endpoint`<br>core | text | a name your platform team publishes. Ask them which ones this machine already knows about — it is their list, not a file in here. | `host/payments-mcp` |
| `auth`<br>core | [credential-reference](#credential-reference) | where the credential is kept — a reference your platform team publishes. Never the credential itself: a spec file may not contain one, ever. | `{by-reference: host/payments-credential}` |
| `engines` | list of one of `wasm`, `python`, `typescript` | which kinds of program this locked room can run. A tool that `connect:`s here and runs a program written for a kind this room cannot host is refused when the file is read, rather than on the first call. |  |
| `asks-to-run` | text, naming an entry of `questions` | which question to put to a person before this machine runs a carried program for the first time, by name. The run stops and waits rather than failing, the same way `asks-to-connect:` does for a server — running somebody's carried body is at least as much a decision as opening a connection. |  |
| `asks-to-connect`<br>core | text, naming an entry of `questions` | which question to put to a person when this connection has not been allowed yet, by name. The run stops and waits for the answer rather than failing, so nobody has to start again. Eve does this too, as a fifth kind of pause with its own bookkeeping; here it is the same waiting the run already does for every other reason. | `may-we-connect` |
| `asks-back` | text, naming an entry of `questions` | which question to put to a person when this agent, partway through a task, asks something back before it can go on (A2A's `input-required`), by name. The question's own `asked-of:`, `answer-within:` and `if-nobody-answers:` say who answers it, by when, and what happens if nobody does; the remote agent's words are shown beside it, fenced as text nobody here reviewed. Leave it out and a task that asks back ends the call, saying what the agent asked. |  |
| `checks-again-after` | duration | how long to wait before reading again a task this agent has taken and not finished — `30s`, `5m`. The run is parked in between and picks up where it was, also after a restart. Leave it out and a task still working when its first answer arrives ends the call, saying so. Needs `waits-at-most` beside it. |  |
| `waits-at-most` | duration | how long a task this agent has taken may go on, from the first answer, before this side stops waiting and cancels it there. The ceiling that makes `checks-again-after:` finite. Needs `checks-again-after`, `when-it-runs-out` beside it. |  |
| `when-it-runs-out` | one of `stop-and-say-so`, `ask-a-person`, `answer-with-what-it-has` | what to do when `waits-at-most:` is reached and the task is still not done. `stop-and-say-so` cancels it and ends the call, naming the task; `ask-a-person` asks whether to keep waiting another `waits-at-most:`; `answer-with-what-it-has` cancels it and answers with whatever the agent had sent so far, marked unfinished. Needs `waits-at-most` beside it. |  |
| `tool-snapshot-digest` | text | one digest over everything this server published when somebody reviewed it — every tool, every argument, and every sentence; for an agent reached over A2A, its whole card. If what the server publishes now does not match, the run says so instead of quietly using the new words. Leave it out and the server's prose is still fenced off and still cannot instruct this agent; what you lose is being told that it changed. Needs `tool-snapshot-taken-at` beside it. |  |
| `tool-snapshot-taken-at` | text | the day that digest was taken, as `2026-08-06`. It is what `tool-snapshot-max-age:` measures from, so a pin with no date is a pin that can never go stale. |  |
| `tool-snapshot-max-age` | duration | how old that digest may be before this connection is refused. Nothing can check a server you cannot reach, so what fails closed offline is age. On a machine with no network, set this to how long you are willing to run on a review nobody has repeated — `3650d` says "for as long as this install lasts", and says it out loud instead of by omission. Needs `tool-snapshot-digest` beside it. |  |
| `published` | [published](#published) | what this server said it offers, the last time somebody ran `pact-sync` — every tool, its arguments and its wording, with when that was. Written by that command, not by hand; leave it alone and read the change in review when it moves. A tool that says `schemas-from: the-snapshot` sends exactly what is recorded here. |  |
| `if-it-changes` | one of `stop-and-say-so`, `ask-a-person`, `use-what-was-reviewed`, `use-the-new-one` | what a run does when the server, as it connects, says something different from `published:`. `stop-and-say-so`, what you get if you leave this out, ends the run and names the difference. `ask-a-person` waits for somebody to accept it. `use-what-was-reviewed` carries on with the recorded arguments and wording, and reports the difference. `use-the-new-one` carries on with the server's, and reports it. Whatever this says, a change to an argument an approval or a same-request key depends on, or to an action that spends money or needs a person, is never accepted without one. `asks-when-it-changes:` is needed when this is `ask-a-person`. |  |
| `asks-when-it-changes` | text, naming an entry of `questions` | which question to put to a person when `if-it-changes:` says `ask-a-person`, or when a change nobody may accept unasked arrives, by name. |  |
| `description`<br>core | text | what this is, in one line | `Our payment system, as the platform team publishes it.` |

### `published`

Written at `resources.<name>.published`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `taken-at`<br>**required** | text | when the server was asked, as a date and time — `2026-10-27T09:00:00Z` |  |
| `digest`<br>**required** | text | one fingerprint over everything recorded below, worked out by `pact-sync`. A run compares it with what the server says as it connects. |  |
| `server-version` | text | the version the server gave for itself, if it gave one |  |
| `instructions` | text | the wording the server publishes about itself. It reaches a model only fenced off and labelled as the server's, never as this workspace's instructions. |  |
| `tools`<br>**required** | map of [published-tool](#published-tool) | every tool the server offered, by the server's own name |  |

### `published-tool`

Written at `resources.<name>.published.tools.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description` | text | the server's own wording for this tool |  |
| `takes` | anything | its arguments, as the JSON Schema the server published |  |
| `answers-with` | anything | what it answers with, as the JSON Schema the server published, if it did |  |
| `hints` | anything | what the server says about the tool's own behaviour — read-only, destructive. Recorded and shown; never trusted to decide anything, because the server wrote it. |  |

### `teamwork`

Written at `agents.<name>.teamwork`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `may-start`<br>core | list of one of `catalogue`, `narrowed-new` | who this agent may bring in while it runs, beyond its `team:`. `catalogue`: any agent of this workspace that runs (not a `base:`), picked by the model. `narrowed-new`: an agent the model describes on the spot, its instructions and `answers-with:`, running on this agent's model with this agent's `uses:` or fewer; it can never name anything this agent lacks. Each start is a journaled call, spends from this request's pot, and meets the same Rules and approvals as any other call. Nothing it starts is ever written into the tree. Needs `starts-at-most:` and `nests-at-most:` under `limits:`. |  |
| `waits-for`<br>core | one of `everyone`, `anyone`, `enough-of-them`, `the-first-good-answer`, `whoever-answers-in-time` | how much of the team has to come back before this agent carries on. Leave it out and it waits for all of them. `everyone` waits for all of them. `anyone` takes the first reply of any kind, good or bad. `enough-of-them` waits for the number you set below, so it needs an `enough-is:` line. `the-first-good-answer` keeps waiting past the ones that go wrong. `whoever-answers-in-time` takes what arrived before the clock ran out, so it needs a `gives-up-after:` line. `enough-is:` is needed when this is `enough-of-them`. `gives-up-after:` is needed when this is `whoever-answers-in-time`. | `everyone` |
| `enough-is`<br>core | integer, at least 1 | how many of the team have to come back with a good answer, with `waits-for: enough-of-them`. Two out of three is the usual reason to want this. |  |
| `gives-up-after`<br>core | duration | how long to wait for the rest of them, with `waits-for: whoever-answers-in-time`. Whoever missed it is named in the answer rather than quietly dropped. |  |
| `starts`<br>core | one of `all-at-once`, `one-after-another` | whether the team works at the same time or takes turns. Turns are slower, and are worth it only when a later member needs to read what an earlier one said. | `all-at-once` |
| `divides-the-budget`<br>core | one of `evenly`, `by-share`, `as-needed` | how the money and thinking room this agent is allowed get shared out among the team. `evenly` gives each the same. `by-share` uses the shares below. `as-needed` sets nothing aside, so whoever is still working may use what the others did not. | `by-share` |
| `shares`<br>core | map of percent | with `by-share`, how much of the budget each member gets — written as percentages, one line per member. Everyone under `team:` needs a line here, or nothing will run. They may add up to 100% or less: less than 100% is allowed, and means the team may spend that much of the budget and the rest is never spent. | `{policy-checker: 60%, fraud-checker: 40%}` |
| `if-someone-fails`<br>core | one of `carry-on`, `stop-the-others`, `ask-a-person` | what happens when one of them cannot answer. `carry-on` says so in the answer and keeps the rest. `stop-the-others` gives up the whole thing at once. `ask-a-person` stops and waits for someone to decide, keeping the answers that did arrive. `asks:` is needed when this is `ask-a-person`. | `ask-a-person` |
| `asks`<br>core | text, naming an entry of `questions` or `questions` | which question to put to them when the line above says ask-a-person, by name. The same line appears under `limits`, under a context policy and on an `ask-someone` stage, because stopping to ask is one thing wherever it happens. | `carry-on-without-a-check` |

### `when-this`

Written at `remembers.<name>.admitted-when[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `tool`<br>core | text | which action makes this rule apply, written `<tool>/<action>` — for example `payments/issue-refund`. Both halves are checked, so a misspelling is refused here instead of gating nothing. A call that does not say which action it is leaves this rule unapplied and the run says so. To ask about every call to a tool, write one rule per action — that also stops the calls that name no action at all. Only an approval rule is about a call: in a workflow, or for anything that is not an argument, write `value:` instead. | `payments/issue-refund` |
| `value`<br>core | text | the value to look at, as a binding — `steps.match.result`, `run-inputs.requester.verified`, `remembers.ai-reading-paused`, `used.cost-per-request-under`. Written in a routing rule, an `until:` or a port's `only-when:`; an approval rule looks at the call with `tool:` and `arg:` instead. Exactly one of `is`, `is-one-of`, `more-than`, `less-than`, `contains-any-of`, `is-empty`, `in-share`, `looks-like` is written. | `input.channel` |
| `arg`<br>core | text | which of that action's arguments to look at — one of the names under its `inspects:`. Leave this out and the rule applies to every call. Exactly one of `is`, `is-one-of`, `more-than`, `less-than`, `contains-any-of`, `is-empty` is written. | `amount` |
| `more-than`<br>core | comparand | above this — `200 USD` for an amount of money, `80` for a score, `{value: steps.po.total}` for another field, or `{now-plus: 14 days}` for a date. Written the way the value it is compared with is declared. | `200 USD` |
| `less-than`<br>core | comparand | below this — `5000 USD`, `85%`, `{value: steps.po.total}` or `{now-plus: 14 days}`. Compared in the value's own shape; a date against money is refused. |  |
| `is`<br>core | comparand | the one value that makes this hold — for example `is: enterprise` on a customer tier, or `{value: <binding>}` for another field. For several values write `is-one-of:` instead. | `invoices-mailbox` |
| `is-one-of`<br>core | list of text | the values that make this hold, any one of them — for example `is-one-of: [enterprise, government]`. |  |
| `contains-any-of`<br>core | list of text | on text or a list: holds when any of these appears — the eval shape `must-contain:`, turned round. Words, not patterns. |  |
| `effect` | one of `reads`, `writes`, `spends`, `moves-hardware`, `cannot-be-undone` | in an approval rule, beside `tool:`, holds when the action called does this — `writes` (changes anything), `spends` (moves money), `cannot-be-undone` (a write with no `undone-by:`), or `reads`. `{ tool: payments, effect: spends }` asks before every payment action the tool has, whatever it is called. |  |
| `in-share` | percent | beside `value:`, holds for this share of the values it could be — `{ value: input.request-id, in-share: 5% }` is true for one request in twenty, always the same ones, decided by a fingerprint of the value. |  |
| `looks-like` | text | beside `value:`, holds when the value contains something that looks like this — `card number`, `email address`, or the name of one of your own `detectors:`. |  |
| `is-empty`<br>core | yes-no | `yes` holds when the value is missing, blank, or an empty list; `no` holds when it is not. |  |

### `comparand`

| Field | Takes | What it is | Example |
|---|---|---|---|
| `value`<br>core | text | another value, as a binding — `{value: steps.po.total}` |  |
| `now-plus`<br>core | duration | this long after now — `{now-plus: 14 days}`. Days are counted on the calendar in the value's zone, so one day is the same time tomorrow there; hours and minutes are counted on the clock. |  |
| `now-minus`<br>core | duration | this long before now — `{now-minus: 30 days}` |  |

## Measuring and learning

### `case`

Written at `evals.cases.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `when`<br>**required**<br>core | text | the situation, written as you would explain it to a colleague |  |
| `with`<br>core | map of anything | anything that comes with it — a photo, an attachment |  |
| `turns`<br>core | list of [turn](#turn) | the conversation so far, when the situation is more than one message — one turn per line, the same way an agent's `turns:` is written. The agent's next reply is what `expect:` is about, so the last turn is the person's (or a tool's). These words are exactly what was said: nothing in them is filled in. |  |
| `expect`<br>core | anything | what should come back | `{decision: approved, amount: 40 USD}` |
| `from-these-passages` | list of text | the passages the answer was supposed to come from, one per line — what a grader reads when it asks whether the answer is actually grounded in them. Leave it out and the grader uses whatever the run itself retrieved. |  |
| `because`<br>core | text | why that is the right answer — this is what a grader reads | `Personalised items cannot be returned unless faulty.` |
| `must-also`<br>core | list of [eval-rule](#eval-rule) | extra things that have to be true for this case, written the same way `rules:` is |  |
| `split` | one of `train`, `validation`, `held-out`, `calibration`, `quarantine` | which job this case does. Leave it out and every case counts. | `held-out` |

### `cycle-limits`

Written at `learning.cycle-limits`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `per-cycle`<br>core | integer, at least 1 | how many improvements it may propose in one round | `4` |
| `per-month`<br>core | money | how much improving itself may cost in a month | `20 USD` |
| `evals`<br>core | integer, at least 1 | how many eval runs one round of improving may spend | `2000` |

### `drift`

Written at `learning.drift`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `at-most`<br>core | percent | how far the wording may move from the version a person last approved, all changes added up, before a person has to look again. 50% is the default. It is cumulative on purpose: a series of individually reasonable edits is how an agent ends up somewhere nobody agreed to. |  |

### `eval-rule`

Written at `agents.<name>.checked-by[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `must-say-one-of`<br>core | list of text | the answer has to state one of these — for example `[approved, declined]`. Wordings that mean the same verdict count. | `[approved, declined]` |
| `must-contain`<br>core | list of text | every one of these has to appear in the answer | `[30 days]` |
| `must-not-contain`<br>core | list of text | none of these may appear in the answer | `[refund by, arrive on]` |
| `must-call-before`<br>core | [call-order](#call-order) | one action has to have been called before another one is | `{call: payments/issue-refund, first: payments/look-up-order}` |
| `judged`<br>core | text | something only a reader can decide, in one sentence. It is put to the model named in `graded-by:`. Whatever runs your agents has to have a judge for this to be measured; a run says so when it could not. | `gives the reason in one sentence a customer can understand` |
| `program` | text, naming an entry of `programs` | a carried `pure` program that passes or fails the answer, with its reason. It is given the answer, what the stage was given and what its tools returned; an empty answer or `ok` passes, anything else is the reason it failed. |  |
| `library`<br>core | one of `numbers-come-from-the-source`, `quotes-are-word-for-word`, `cites-its-sources`, `only-goes-up` | a ready-made check, which may read what the stage was given and what its tools returned. `numbers-come-from-the-source`: every number in the answer is one it was given or read. `quotes-are-word-for-word`: every quoted passage appears exactly so in what it was given or read. `cites-its-sources`: the answer cites something, and everything it cites is something it was given or read. `only-goes-up`: no number it was given comes back lower under the same name. |  |
| `because`<br>core | text | why this rule exists. One sentence, for whoever reads the failure. | `the customer needs a clear answer` |

### `evals`

Written at `evals`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>core | text | one line on what these checks cover |  |
| `population`<br>**required**<br>core | one of `authored-enumeration`, `promoted-traces`, `sampled-frame`, `past-runs` | where these cases came from. `authored-enumeration` means you wrote down the situations you thought of — which is a fine place to start, and it is what the score describes. Reports say so out loud. `sampled-frame` puts a share of finished live runs in front of a reviewer, and `past-runs` replays real runs from `from-the-last:` with every write stubbed by its declared effect: nothing is sent. `sample:` is needed when this is `sampled-frame`. `reviewed-by:` is needed when this is `sampled-frame`. | `authored-enumeration` |
| `from-the-last`<br>core | duration | with `past-runs`, how far back — `30 days`. Leave it out to replay every finished run there is. |  |
| `sample`<br>core | percent | with `sampled-frame`, the share of finished live runs put in front of a reviewer — `5%`. Which runs is decided by each run's own id, so the same run is always in the sample or always out of it. |  |
| `reviewed-by`<br>core | list of text | with `sampled-frame`, who reviews the sample. Each verdict is also an event a port can start a flow on. |  |
| `sliced-by`<br>core | list of text | input fields the scores are broken down by — `school-type`, `region` — so a suite that passes on average and fails one group says so. |  |
| `runs-every`<br>core | text | re-run these checks on a schedule, written like a port's `every:` — `nights at 2`, `weekday mornings at 9`. Whatever serves the workspace keeps the clock. |  |
| `must-pass`<br>core | percent | the share of examples that must come out right. Set it once, from how many cases you plan to write; it must not move under you when you add more. | `70%` |
| `rules`<br>core | list of [eval-rule](#eval-rule) | things that must be true of every answer. Seven shapes exist and they are the only ones: `must-say-one-of:`, `must-contain:`, `must-not-contain:`, `must-call-before:`, `judged:`, `program:` and `library:`. Anything else is refused by name rather than accepted and quietly ignored. |  |
| `metrics` | list of [metric](#metric) | ready-made scores to put every answer through, on top of `rules:`. This is the door for somebody who already has a set of measures they trust — write down each one and how high it has to score. A score this machine cannot take is named on the report with a line to type, never quietly skipped. |  |
| `graded-by`<br>core | text, naming an entry of `pact:models` | which model grades the judged rules, by name — one of the entries in `models/catalog.yaml`. Point it at a different model from the one doing the work: a model grading its own work marks its own homework, and `pact check` says so. A model that only runs somewhere else is refused here when `allow-egress:` in workspace.yaml does not list `llm`. | `qwen2.5-14b-instruct` |
| `cases`<br>core | map of [case](#case) | the worked examples |  |

### `learning`

Written at `learning`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `enabled`<br>**required**<br>core | one of `False`, `propose-only`, `applies-safe-changes-itself` | what this may do about getting better at its job, and it is the line that decides whether the agent can change without a person. `off` means it never suggests anything. `propose-only` is the normal answer and the one to start with: it suggests improvements, every one of them comes to your review, and nothing about the agent moves until somebody says yes. `applies-safe-changes-itself` is the serious one — wording changes go live with nobody reading them first and you find out afterwards, from the record. Pick it only once you have enough example cases that a score can tell a real improvement from a lucky run, and write `may-improve-on-its-own:` beside it naming exactly what may change that way. `may-improve-on-its-own:` is needed when this is `applies-safe-changes-itself`. | `propose-only` |
| `may-improve-on-its-own`<br>core | list of one of `phrasing`, `examples`, `skill-notes`, `when-skills-are-used` | which safe changes it may make on its own. These change how it words things, never what it may do. `when-skills-are-used` changes which skill it picks, so it is off unless you ask for it. Written rules are not here at all: changing one always needs a person, which is what `needs-a-person-to-approve:` below is for. | `[phrasing, examples, skill-notes]` |
| `needs-a-person-to-approve`<br>core | list of one of `tools`, `permissions`, `team`, `limits`, `evals`, `policy-clauses`, `plugins` | changes to what it can DO, which always need review | `[tools, permissions, team, limits, evals, policy-clauses]` |
| `keep-only-if`<br>core | one of `a-person-approves-it`, `scores-higher-on-evals` | the condition an improvement must meet to be kept | `a-person-approves-it` |
| `review`<br>core | one of `daily`, `weekly`, `monthly`, `manual` | how often proposed changes are shown to the team. Whatever runs your agents has to put this on somebody's calendar — a `port` with `kind: schedule` is how you write that down here. PACT records the interval and does not keep it. (The line used to promise that `pact check` told you if nothing ran this. It did not: on a workspace shipping `review: weekly` it printed one line and nothing else. Help text is the only documentation the reader ever gets, so a promise nothing keeps is worse than no promise.) | `weekly` |
| `cycle-limits`<br>core | [cycle-limits](#cycle-limits) | how much improving it may do per cycle and per month. All three are held by the thing that runs the cycle, before it spends anything: the month's running total is kept in this workspace's own `.pact/learning/` area, so next week's cycle can see what last week's cost, and a cycle that would take the month past `per-month` is refused with what has gone, what it would come to, and when it starts again. (This line used to say `per-month` was "recorded and NOT held — nothing here sees a month". That was true and is no longer: what sees a month is the workspace, not the process. A cycle that cannot keep the total — settings handed over without the folder they came from, or a price list that can put no price on the work — still says so in its own report rather than letting you read an unheld cap as a held one.) | `{per-cycle: 4, per-month: 20 USD, evals: 2000}` |
| `models` | map of [learning-model](#learning-model) | which model proposes improvements, kept separate from the one working | `{execution: {role: llm}, reflection: {role: reflector}}` |
| `drift` | [drift](#drift) | how far it may move from a reviewed baseline before a person looks |  |

### `learning-model`

Written at `learning.models.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `role`<br>**required** | one of `llm`, `stt`, `tts`, `embedder`, `judge`, `reflector` | what this model is for here — one of the model roles `allow-egress:` names, so the two lines can be read against each other. `tools` is not one of them: that word says which tool documents may reach outside the box, not what a model is for. | `llm` |
| `model` | text, naming an entry of `pact:models` | which exact model, by the id `models/catalog.yaml` publishes. Leave it out and PACT picks. One that only runs somewhere else is refused when `allow-egress:` does not let a model leave the box. |  |

### `metric`

Written at `evals.metrics[]`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `uri`<br>**required** | text | which score to use, written as who provides it, a colon, then what it measures — `deepeval:faithfulness`. Three providers ship: `deepeval:` reaches every score that library has, `pact:` is the small set PACT takes on its own with no model and nothing installed, and `program:` names one of this workspace's own carried programs, for a bar only you can define. A name with no colon in it is refused rather than guessed at, because guessing which provider was meant is how a suite comes to measure something nobody asked for. | `pact:at_most_words` |
| `threshold` | percent | how high that score has to be before an answer counts as passing, written `0.8` or `80%`. Leave it out and the bar is half marks, which is what these scores are normally set to. | `80%` |
| `with` | map of anything | any settings that score takes, written exactly as its own documentation names them. Nothing is renamed and nothing is filled in for you — one of these scores looks at the last 3 turns by default and another at the last 10, so a value quietly evened out here would change the number without changing the file anybody reads. | `{words: 60}` |
| `name` | text | what to call this score when an agent's `accept-when:` names it — `refund-tone` for a `deepeval:geval` judging tone. Leave it out and it is called by the part of `uri:` after the colon. |  |

### `outcome`

Written at `workflows.<name>.steps.<name>.then`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `used-a-tool` | text, naming an entry of `steps`, or `done` | where to go when the stage called a tool | `gather` |
| `answered` | text, naming an entry of `steps`, or `done` | where to go when the stage produced an answer | `re-read` |
| `too-many-times` | text, naming an entry of `steps`, or `done` | where to go when the stage has run its `at-most:` times |  |
| `declined`<br>core | text, naming an entry of `steps`, or `done` | where to go when the person's `yes or no` came back no. Leave it out and the run stops and says so: a no is never quietly carried past. |  |
| `nobody-answered`<br>core | text, naming an entry of `steps`, or `done`, `stop-and-say-so` | where to go when `answer-within:` arrives with no answer. On a question asked only of the clock, this is the one exit, taken when the time comes. Leave it out to stop and say so. A path from here may tell someone; it may not do what a yes would have done. |  |
| `heard`<br>core | map of text, naming an entry of `steps`, keyed by an entry of `ports`, or `done` | where to go when an event arrives, one line per port — `{fee-received: gather}`. What it brought is `latest-update.<field>`. |  |
| `decided-by` | text, naming an entry of `programs` | a carried program that says which stage to go to next, by name — for when where to go depends on what was actually said rather than on what kind of thing happened. It picks between the stages under `may-go-to:` and may not name any other. Most loops never need this: the three outcomes above cover the ordinary shapes, and a workspace that uses this line is no longer one a non-technical author could have written. Needs `may-go-to` beside it. |  |
| `may-go-to` | list of text, naming an entry of `steps`, or `done` | every stage the program above may send this one to, and `done` for finishing. It picks between these and nothing else — a name outside this list stops the run rather than going somewhere nobody wrote down. Needs `decided-by` beside it. |  |

## Observing

### `settings`

Written at `agents.<name>.settings`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `max-tokens`<br>core | integer | the longest answer it may give. Left out, PACT uses what the model says it can do — which is what stops the same tree truncating on one framework and not another. |  |
| `thinking`<br>core | one of `none`, `low`, `medium`, `high` | how hard to think before answering, where the model supports it |  |
| `temperature` | number | how much variation to allow |  |
| `top-p` | number | an alternative to temperature; set one or the other, not both |  |
| `top-k` | integer | an alternative to temperature |  |
| `stop-sequences` | list of text | text that ends the answer when it appears |  |
| `seed` | integer | makes repeated runs more alike, where the model supports it |  |
| `presence-penalty` | number | discourage repeating a topic |  |
| `frequency-penalty` | number | discourage repeating a word |  |
| `tool-choice` | text | auto, required, none, or one tool name |  |
| `parallel-tool-calls` | yes-no | whether it may ask for several tools at once |  |
| `service-tier` | text | which service class to request from the provider |  |

### `watch`

Written at `watch.<name>`.

| Field | Takes | What it is | Example |
|---|---|---|---|
| `description`<br>**required**<br>core | text | what you are keeping an eye on, and why |  |
| `when`<br>**required**<br>core | event-address | the moment to write down, written as `<part>.<thing>.<moment>` — for example `step.tool.completed`, which is every time one of its tools has finished. Each of the three words comes from a fixed list, and a word outside it is refused when the file is checked, naming which of the three is wrong and what belongs there. A combination that never happens — `session.tool.completed`, say — is refused too, and told which moments that thing really has, because a watch bound to a moment nothing reaches writes nothing down and says nothing about it. A thing of your own goes behind an `x-` prefix. | `step.tool.completed` |
| `writes-to`<br>**required**<br>core | file-name | the name of the file to write it down in — for example `tool-calls.jsonl`. One line each time it happens. Just a name, no folders in it: the file is put in this workspace's own `.pact` area, which is where PACT keeps things it produced rather than things you wrote, so a record can never land on top of one of your files and deleting the whole area is always safe. A name with a `/` in it, or one that climbs out with `..`, is refused and told what to type instead. Each line says WHAT happened, WHEN, and where in the run it was — never the words a customer typed, the words the model wrote, or the values handed to a tool. That is the whole reason writing one of these needs nobody's permission: a watch cannot write down what an interceptor was written to hide. | `tool-calls.jsonl` |
