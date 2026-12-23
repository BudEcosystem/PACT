#!/usr/bin/env python3
"""Every pattern at agentic-patterns.com, and the primitives it is built from.

The evidence behind docs/97-PRIMITIVES.md section 5.4 and Appendix B. It loads
the snapshot of the site's catalogue taken on 2026-11-10 (203 patterns,
research/extracts/agentic-patterns-2026-11-10.json), gives every pattern a
recipe in the seven primitives, and refuses to finish if a pattern in the
snapshot has no recipe or a recipe names a pattern that is not in the snapshot.
A pattern the site adds is therefore a failure here until someone decides what
it is made of, rather than a pattern that silently went uncounted.

    python3 scripts/pattern-coverage.py            # counts
    python3 scripts/pattern-coverage.py --table    # one row per pattern
    python3 scripts/pattern-coverage.py --kind practice   # one kind only

Every pattern gets a construction. Each also carries a kind that says where
the construction's edge is:

  mechanism  Everything the pattern does runs inside the agent. 175 of the 203.
  training   The construction is the pipeline (dataset Store, grader Check,
             trainer Actor, catalogue write under law 8). The weight update
             happens inside the trainer Actor, the way a payment happens inside
             the payments tool. 7 of the 203.
  practice   The construction is the pattern's mechanical part (a port, a gate,
             a Store, a release rule); the decision that the pattern is really
             about is taken by people outside any runtime. 18 of the 203.
  pact       The construction is a PACT tree. 3 of the 203.

Three checks run on every recipe, and the script fails if any fails:

  1. Every pattern in the snapshot has a recipe, and no recipe is orphaned.
  2. Every operation a recipe names is in OPS, the closed operation vocabulary
     of the seven primitives (docs/97-PRIMITIVES.md section 2 and 5.4). A
     recipe is therefore typed against the kernel, not free prose.
  3. Every operation in OPS is used by at least one pattern. An operation no
     pattern needs would be a candidate for removal. One kind is excused, and
     only by computation (`catalogue_only`): an operation every field of which
     belongs to a host's catalogue, so that no agent's own files could write
     it. There is no list of excused operations to add to.

OPS is read from spec/kernel.yaml, which also records, for each operation, the
PACT keyword that is that operation today. `--ops` prints it, with the fields
of spec/schema.yaml whose `kernel-op:` names it.
`--check-shipped` runs `pact check` on every shipped example a recipe cites.
"""
import json, re, sys, collections, pathlib
import yaml

SNAPSHOT = pathlib.Path(__file__).resolve().parent.parent / "research/extracts/agentic-patterns-2026-11-10.json"

# The kernel: every operation of the seven primitives, read from spec/kernel.yaml (one copy, which
# the schema's `kernel-op:` lines are held to). id: (primitive, meaning, keyword today)
OPS = {op: (e["primitive"], e["meaning"], e["keyword"])
       for op, e in yaml.safe_load((SNAPSHOT.parent.parent.parent / "spec/kernel.yaml").read_text())["ops"].items()}

M, T, P, PACT = "mechanism", "training", "practice", "pact"

# slug: (kind, primitives, recipe). Primitives: the ones the recipe leans on, main first.
R = {
 # ---------------------------------------------------------------- Context & Memory
 "agent-powered-codebase-qa-onboarding": (M, "Store+Actor+Shape",
  "A knowledge Store over the code (`knowledge:`), indexed by a program Actor into embeddings and a code graph; `find` by meaning and by graph; ask a model with the passages; `must-cite`."),
 "context-budget-as-a-governed-resource": (M, "Allowance+Check+Flow",
  "Allowance on context tokens, `counted-per` source; a Check aggregate over past runs for the trend, with a handler that alerts; item ceilings on every split (law 2)."),
 "context-window-anxiety-management": (M, "Allowance+Shape",
  "A context Allowance set below the model's window; the remaining figure is a Store value rendered into the instructions (Shape render) so the model can read its own budget."),
 "context-window-auto-compaction": (M, "Flow+Store+Allowance",
  "`context-policy.when-full`: a failure handler on 'context full' tidies the conversation Store (summarise-older, keep pins), a Check confirms it fits under the headroom Allowance, then the ask is retried."),
 "context-minimization-pattern": (M, "Origin+Store+Shape",
  "Values with origin Origin customer or tool output are parsed into a Shape-typed record and written to a Store; the raw entries are then forgotten by Origin (`drop-parts`), so later asks see only the structured value."),
 "cross-agent-lesson-sharing": (M, "Store+Origin+Flow",
  "A workspace-scope Store backed by a repo (versioned), `find` by words before a debug ask, written by a handler after a fix. Lessons carry the model's-own-words Origin, so they reach the next agent as data (law 7)."),
 "curated-code-context-window": (M, "Flow+Actor+Store",
  "Ask a search Actor in a forked, isolated conversation; its answer is a Shape list of snippets written to a Store; the main ask reads only that Store, never the search transcript."),
 "dynamic-context-injection": (M, "Store+Origin+Shape",
  "A person Actor writes files or saved prompts into the conversation Store with origin Origin person; a saved prompt is reviewed-definition text, so it may instruct; an attached file is data."),
 "episodic-memory-retrieval-injection": (M, "Store+Flow+Origin",
  "A workspace Store of episode records (Shape), written by an after-handler at the end of each run; `find` top-k by meaning at the start of the next; model-written records are fenced as data."),
 "filesystem-based-agent-state": (M, "Store+Flow",
  "Stores with `durability: checkpoint` or `durable-execution`; resume is a fork from a recorded version and the Flow continuing at that step's label."),
 "layered-configuration-context": (M, "Store+Flow",
  "Enterprise, user, project and local files are four `based-on:` overlays merged into the definition Store at load time, in that order (law 8)."),
 "memory-synthesis-from-execution-logs": (M, "Store+Flow+Allowance",
  "Each run writes a diary entry to a Store; a `starts-when` on the clock runs a synthesis Flow: `find`, ask a synthesiser, write rules to the definition Store under `needs-a-person-to-approve` and law 5."),
 "proactive-agent-state-externalization": (M, "Shape+Check+Store",
  "A note template is a Shape record; an after-handler Checks the required parts are present (completeness); an external memory Store with `find` is the fallback."),
 "progressive-disclosure-large-files": (M, "Store+Actor+Allowance",
  "Files live in a Store; only their metadata is rendered into the ask; load, peek and extract are tool Actors over that Store, with a read Allowance."),
 "prompt-caching-via-exact-prefix-preservation": (M, "Store+Shape",
  "The conversation Store merges append-only with the static entries pinned first; the render order is fixed; the digest of the rendered prefix is the cache key the host uses."),
 "schema-guided-graph-retrieval": (M, "Shape+Store+Actor",
  "One domain Shape is shared by the index-building program Actor, the query-decomposition ask and the typed `find` over the graph Store."),
 "self-identity-accumulation": (M, "Store+Flow+Origin",
  "A pinned identity record in a workspace Store; a scope handler at session start reads it into the conversation, one at session end asks a reflector and writes back; model-written text is data (law 7)."),
 "semantic-context-filtering": (M, "Actor+Shape+Origin",
  "A program Actor projects raw tool output (`projects-with`) to a small Shape before the model sees it; the tool-output Origin travels with the projection."),
 "session-scoped-context-runtime-for-agent-tools": (M, "Store+Actor+Shape",
  "A conversation-scope Store keyed by the digest of each read; an ask checks the Store first; a program Actor normalises tool output to one Shape."),
 "surface-scoped-system-prompt": (M, "Flow+Check+Actor",
  "`variants:` chosen by a Check over the run input that names the surface (interactive, headless, task); each variant has its own instructions."),
 "tool-search-lazy-loading": (M, "Store+Actor+Allowance",
  "The tool catalogue is a Store; `find` by meaning returns Actor references; the Allowance grants reach to the tools found, not to all of them."),
 "working-memory-via-todos": (M, "Store+Shape+Actor",
  "A task Store of records {title, status, blocker, next}, written by the model through a tool action, rendered to the person, pinned through tidying."),
 # ---------------------------------------------------------------- Feedback Loops
 "ai-assisted-code-review-verification": (M, "Flow+Actor+Shape",
  "Ask a critic Actor for a Shape list of findings and an intent summary; ask a person (`ask-someone`) with the findings shown as quoted data."),
 "background-agent-ci": (M, "Flow+Store+Check",
  "`starts-when` a CI result arrives for this branch (correlation key); a fork of the repo Store is the branch; repeat, metered: ask the coder, ask the CI tool, until a Check says green or a handler says blocked."),
 "deterministic-grader-in-the-loop": (M, "Actor+Check+Flow",
  "`eval-rule.program`: a pure program Actor scores and answers a Shape of raw counts; a Check sets the threshold; repeat until it passes, metered."),
 "dogfooding-with-rapid-iteration-for-agent-improvement": (P, "Store+Flow",
  "A feedback port writes a Store (the low-friction channel); `evals.population: past-runs` grades the team's own runs; a `release` handler with a person Actor gates each change to the definition Store. Deciding to use the agent daily is a team's choice."),
 "graph-of-thoughts": (M, "Store+Flow+Check",
  "Tree-of-Thought (fork per node, frontier Store merged top-n) plus an aggregating ask over several frontier entries that writes one result back."),
 "incident-to-eval-synthesis": (M, "Flow+Store+Check",
  "`starts-when` an incident is written; ask a synthesiser for a case; Check its Shape; write it to the eval cases Store in the `quarantine` split until reviewed; `must-pass` gates release."),
 "inference-healed-code-review-reward": (M, "Actor+Check+Shape",
  "Ask a critic Actor for a Shape of per-criterion scores with reasons (`evals.metrics`, `graded-by`); a pure program combines them; a Check sets the bar."),
 "iterative-prompt-skill-refinement": (M, "Flow+Store+Allowance",
  "A feedback port writes a Store; the learning Flow proposes changes limited to `phrasing` and `skill-notes` (`may-improve-on-its-own`), kept only if evals improve; anything else needs a person."),
 "reflection": (M, "Flow+Check+Actor",
  "Repeat, metered: ask the generator; ask the critic with a rubric Shape; until a Check says the score clears the threshold."),
 "rendered-ui-finish-gate": (M, "Check+Actor+Shape",
  "A renderer tool Actor produces the page; the design contract is a Shape; each required state is a closed `one of`, each Checked; the gate is `must-pass` before release."),
 "rich-feedback-loops": (M, "Actor+Store+Flow",
  "Tool Actors answer with compiler, test and lint output as a Shape written to the conversation Store; the next turn of the ReAct Flow reads it."),
 "self-critique-evaluator-loop": (T, "Actor+Store+Check",
  "A judge Actor compares candidate answers and writes preference records to a Store; a trainer tool Actor reads that Store and writes a new judge model to the catalogue Store; law 8 makes the new judge pass the evals before it becomes `graded-by`. The weight update is inside the trainer Actor."),
 "spec-as-test-feedback-loop": (M, "Flow+Check+Actor",
  "`starts-when` a commit arrives; ask a test generator; ask the test runner tool; Check; route by outcome to a fixer ask or to `ask-someone` about an unclear spec clause."),
 "tool-use-incentivization-via-reward-shaping": (T, "Check+Actor",
  "The reward is a Check aggregate over the run record (counts of compile, lint and test asks per episode) written to a Store; a trainer tool Actor consumes it and writes a new model to the catalogue Store under law 8."),
 # ---------------------------------------------------------------- Learning & Adaptation
 "agent-reinforcement-fine-tuning": (T, "Actor+Check+Store",
  "Episodes run under a sandbox Actor and are recorded in the run record; graders are eval Checks or program Actors; a trainer tool Actor reads both and writes a new model Actor to the catalogue Store with figures from the eval run; law 8 gates its use."),
 "commitment-ledger-reality-gated-credit": (M, "Store+Flow+Check",
  "A Store of promises {claim, outcome Check, credit}; an `await` on the external outcome arriving before the credit field is written; `find` ranks by credit."),
 "compounding-engineering-pattern": (M, "Flow+Store+Allowance",
  "After each run, the learning Flow writes skill notes, handlers (hooks) and helpers to the definition Store, under `needs-a-person-to-approve` and law 5."),
 "frontier-focused-development": (P, "Actor+Check",
  "The model is an Actor referenced by requirement: `needs:` with `prefer: best-on-the-evals`, resolved against the catalogue Store by a Check over benchmark figures; no model name is pinned. Choosing to rework often is a strategy."),
 "memory-reinforcement-learning-memrl": (M, "Store+Actor+Flow",
  "Store entries carry a utility score; `find` by meaning, then `reranked-by` a pure program over utility; an after-handler writes score updates with the add-up merge rule."),
 "merged-code-language-skill-model": (T, "Actor+Flow",
  "Two trainer asks in a split (`together`), each writing a specialist to the catalogue Store; a merge program Actor writes the merged model; evals Check it before `needs:` may resolve to it."),
 "persistent-test-memory-feedback-loop": (M, "Store+Check+Flow",
  "A workspace Store of test lessons, `kept-for` with a forget when a staleness Check holds; `find` before running tests; written after."),
 "self-discover-reasoning-structures": (M, "Store+Flow+Shape",
  "A Store of reasoning modules (reviewed definition); the model picks a subset and an order from a closed `one of`; the result is instantiated as a Flow (law 8) and run."),
 "shipping-as-research": (P, "Store+Check",
  "Each feature is a definition Store version; a `choose` by digest routes a slice of runs to it; evals over past runs feed a Check; a person decides through `release` whether the version stays or the previous one is written back."),
 "skill-library-evolution": (M, "Store+Actor+Check",
  "Ask the model for a program; ask the sandbox to test it; Check the tests pass; write it to the definition Store (Allowance: pure programs only); later asks `find` it on demand."),
 "variance-based-rl-sample-selection": (T, "Flow+Check+Store",
  "Split N asks from one fork per sample; a Check over the variance of the scores keeps a sample only when it is neither always right nor always wrong; the kept set is a Store the trainer tool Actor reads."),
 # ---------------------------------------------------------------- Orchestration & Control
 "402-first-machine-payments": (M, "Allowance+Check+Store",
  "Ask the tool; the outcome `price-quoted` carries an amount; a Check compares it with the remaining money Allowance; claim a payment key; ask pay; ask again with the receipt."),
 "action-selector-pattern": (M, "Shape+Allowance+Origin",
  "The model answers a closed `one of` pre-approved action ids with Shape-validated parameters; the Flow asks that action; its answer carries the tool-output Origin and the selector has no Allowance to see it."),
 "agent-modes-by-model-personality": (M, "Flow+Check+Allowance",
  "One `variants:` entry per mode with its own instructions, `may-use` and settings; chosen by a Check on the run input that names the mode."),
 "agent-driven-research": (M, "Flow+Actor+Check",
  "Repeat, metered: ask a planner for a Shape list of queries; split each search tool; join; ask a reflector for gaps; until a Check says none; answer with `must-cite`."),
 "multi-step-analysis-pipeline-orchestration": (M, "Flow+Actor+Store",
  "Split each analysis program Actor; each writes a Shape report to a Store; join; ask a merger over the Store."),
 "autonomous-workflow-agent-architecture": (M, "Actor+Store+Flow",
  "A sandbox Actor (`runs-in`), a checkpoint Store, `await` with deadlines for the monitoring sleeps, and failure handlers with `carry-on-with` and `undo`."),
 "board-mediated-inter-agent-coordination": (M, "Store+Flow+Origin",
  "A team-scope board Store of cards with comment threads (merge keep-all); a prefixed write also creates an inbox entry; the target Flow `await`s its inbox."),
 "budget-aware-model-routing-with-hard-cost-caps": (M, "Flow+Allowance+Check",
  "`choose` by rungs, cheapest model first (`prefer: cheapest`); a quality Check gates each rung; escalate only on failure; a money Allowance is the hard cap."),
 "burn-the-boats": (P, "Store+Check",
  "The old feature is a definition version with `locked-until` the announced date; a clock `starts-when` on that date writes the removal and a Check refuses references to it afterwards. Announcing the date is a decision."),
 "capability-escrow-receipt": (M, "Allowance+Store+Actor",
  "The capability listing is an Actor description signed by its identity; escrow is an Allowance value moved into a Store by a claim atomic with the hire ask; the receipt is a signed run-record entry; a Check on it releases the funds."),
 "classify-then-act-for-background-agents": (M, "Flow+Check+Store",
  "`choose` one of {has-default, needs-intent, out-of-scope} by rungs; only has-default is built, in a sandbox fork; the result is written to a review queue Store for a person Actor."),
 "parallel-tool-execution": (M, "Check+Flow+Actor",
  "A Check reads the effect class of every requested action; all reads-only runs them `together`, otherwise one after another; the join keeps request order (`ordered-by`)."),
 "continuous-autonomous-task-loop-pattern": (M, "Store+Flow+Allowance",
  "Repeat, metered: take (claim then forget) the top task from a Store; ask a worker in a fresh fork; commit through a tool; a rate-limit outcome routes to an `await` whose length is an Allowance per period."),
 "cross-cycle-consensus-relay": (M, "Store+Shape+Flow",
  "The relay document is one Store entry {decisions, questions, next action}; each cycle reads it, works, and writes it back by compare-and-swap claim, so the write is atomic."),
 "cross-domain-agent-conflict-resolution": (M, "Store+Check+Actor",
  "Recommendations are written to a Store keyed by resource; a Check finds two that disagree on one key; a pure program policy picks one of a closed set, else `ask-someone`."),
 "custom-sandboxed-background-agent": (M, "Actor+Shape+Flow",
  "A sandbox Actor; progress is a `stream of` parts to a port; repeat on compiler and test feedback, metered."),
 "declarative-multi-agent-topology-definition": (PACT, "Flow+Actor+Allowance",
  "This is a PACT workspace: agents, workflows, gates (Checks and questions) and hooks (handlers) in one tree, lowered by adapters to each framework."),
 "design-time-file-partition": (M, "Store+Check+Flow",
  "Each task declares its write set (a Shape list of Store paths); a Check for overlap between pending tasks adds an `await` on the other's completion; a claim on each path enforces it at run time."),
 "deterministic-zero-llm-orchestration": (M, "Actor+Flow+Check",
  "A program Actor is the coordinator (`decided-by`); one model ask for the decomposition; split each coding Actor; a Check on the tests; a commit tool."),
 "discrete-phase-separation": (M, "Flow+Store+Shape",
  "Three scopes, each with an isolated conversation fork; only Shape-typed Store writes (the distilled output) cross from one to the next."),
 "disposable-scaffolding-over-durable-features": (P, "Flow+Check",
  "Scaffolding is a `variants:` entry; evals run both variants over the same cases; when a Check says the plain model passes without it, the variant is removed by a write to the definition Store under `release`."),
 "distributed-execution-cloud-workers": (M, "Flow+Store+Actor",
  "Split each over a plan Store with an `await` on each task's dependencies being written; each branch is a fork of the repo Store (a worktree) on a remote Actor; join; a merge tool; approval gates are `ask-someone`."),
 "dual-llm-pattern": (M, "Origin+Allowance+Actor",
  "The privileged model may see only values whose Origin is reviewed definition or customer; the quarantined model has no reach to tools; its answers carry the tool-output Origin and are fenced (law 7)."),
 "dual-rail-message-delivery": (M, "Store+Flow+Check",
  "One write fans out to two Stores (the rails); the receiver `await`s both; a Check that they agree, with an alert handler when they do not; the ACK is a write back, awaited with a deadline."),
 "explicit-posterior-sampling-planner": (M, "Store+Actor+Check",
  "The posterior is a Store value; sampling is a nondeterministic program Actor; plan and act are asks; a Check reads the reward from the outcome; a merge program writes the update."),
 "factory-over-assistant": (M, "Flow+Allowance+Store",
  "Split each worker with a fork and a narrowed Allowance, detached with run references; `starts-when` test and build arrivals feed each; a person reviews later from the run registry."),
 "fair-share-task-queues-with-heartbeat-leases": (M, "Store+Flow+Check",
  "A task Store with claim and lease; a clock `starts-when` renews the lease (heartbeat); an expired lease forgets the claim so the task reappears; a pure program picks the next by weighted deficit; a Check on the failure count moves a task to a dead-letter Store."),
 "feature-list-as-immutable-contract": (M, "Store+Origin+Check",
  "The feature list is a Store with the reviewed-definition Origin; a status write is admitted only when a Check finds a verification entry for that feature in the run record, never from the model's word alone."),
 "hybrid-llm-code-workflow-coordinator": (M, "Actor+Flow",
  "The coordinator of a Flow is an Actor chosen per workflow: a model or a program (`decided-by`), with the same Shape signature either way."),
 "inference-time-scaling": (M, "Flow+Store+Check",
  "A composition: split N from one fork with a vote merge; `settings.thinking`; repeat with a critic; Tree-of-Thought; a verifier Check."),
 "initializer-maintainer-dual-agent": (M, "Store+Flow",
  "A workspace-scope claim 'initialised' guards the one-time Flow; a durable Store holds the feature list and progress; the maintainer Flow takes one feature per run."),
 "inversion-of-control": (M, "Flow+Allowance+Actor",
  "The ReAct Flow: tools as Actors, the objective as input, guardrails as Allowances and handlers; the model orders the asks inside them; people set the policy and review the run record."),
 "iterative-multi-agent-brainstorming": (M, "Flow+Store",
  "Split N asks from one fork, each with different instructions; join everyone; ask a merger (`combines-by`)."),
 "judge-gated-finding-exchange-between-sub-agents": (M, "Store+Actor+Origin",
  "An append-only board Store; a small judge Actor decides admission from a closed `one of` and sets a recipient Origin on each note; a retraction is a later write whose merge rule supersedes by key."),
 "llm-map-reduce-pattern": (M, "Flow+Origin+Actor",
  "Split each document into its own fork with a quarantined Actor and a constrained Shape answer; a program Actor aggregates (`combines-by` a program)."),
 "lane-based-execution-queueing": (M, "Allowance+Store+Flow",
  "A concurrency Allowance `counted-per` lane (a Store key); the run registry with `if-still-running: queue`."),
 "language-agent-tree-search-lats": (M, "Store+Flow+Actor",
  "Tree-of-Thought plus a visits-and-value Store merged by add-up (back-propagation) and a pure program for the selection rule."),
 "markdown-polis-coordination": (M, "Store+Origin+Check",
  "Capability cards and work contracts are versioned Store entries with the reviewed Origin; routing is a pure program over a Store of settled outcomes (the bandit), choosing from a closed set (law 6)."),
 "multi-model-orchestration-for-complex-edits": (M, "Flow+Actor",
  "`then`: a retrieval model ask, a large model ask, then split each hunk to a small apply model."),
 "non-generative-judgment-routing": (M, "Flow+Actor+Check",
  "A `choose` rung with a decision-kind model Actor answering a typed `one of`; `if-unsure-below` sends the rest to the next rung, the LLM; a batch is split each question."),
 "opponent-processor-multi-agent-debate": (M, "Flow+Store+Origin",
  "Split the sides from one fork; each round writes a shared transcript Store; ask a judge; metered."),
 "oracle-and-worker-multi-model": (M, "Flow+Check+Allowance",
  "The worker model runs the Flow; a Check 'stuck' (n failed attempts in the run record) routes to an oracle ask; a money Allowance on oracle calls."),
 "parallel-tool-call-learning": (T, "Actor",
  "Training data is the run record filtered by a Check for independent asks; a trainer tool Actor writes the new model; at run time the capability is `model-can.tool-calling: parallel` and `together` in the Flow."),
 "plan-then-execute-pattern": (M, "Store+Origin+Check",
  "The plan is written to a Store before any tool ask; tool outputs carry the tool-output Origin and may fill only Shape-typed parameters, never choose a step (laws 6 and 7)."),
 "planner-worker-separation-for-long-running-agents": (M, "Flow+Store+Actor",
  "A planner writes a task Store; workers are split each in isolated forks; a judge ask answers `one of` continue or stop; repeat, metered."),
 "progressive-autonomy-with-model-evolution": (P, "Check+Flow",
  "On each catalogue Store change (`starts-when`), evals run every variant against the new model Actor; a Check compares scores; variants the new model no longer needs are proposed for removal and a person approves through `release`."),
 "progressive-complexity-escalation": (M, "Allowance+Check+Actor",
  "Tiers are Allowance levels; a Check over metrics plus a person's approval through `release` widens the Allowance. The owner sits above the agent, so law 5 allows it."),
 "recursive-best-of-n-delegation": (M, "Flow+Check+Allowance",
  "Split each subtask into N candidate workers, recursively within `nests-at-most`; tests and a judge score; the merge rule keeps the top one and it moves up."),
 "self-rewriting-meta-prompt-loop": (M, "Flow+Store+Allowance",
  "The learning recipe with proposals limited to `phrasing`; guardrails are Checks and law 5; the new version is written to the definition Store."),
 "signal-driven-agent-activation": (M, "Flow+Check+Allowance",
  "`starts-when` a Check over a watched Store crosses its threshold; the cooldown is an Allowance on starts per period; the rules are Checks."),
 "specification-driven-agent-development": (PACT, "Store",
  "The PACT tree is the spec; `based-on: name@version` links every copy back to the clause it came from."),
 "stop-hook-auto-continue-pattern": (M, "Flow+Check+Allowance",
  "A handler at the end of the scope Checks the success criteria; if they fail, `then` routes back to work; the Allowance on repeats bounds it."),
 "sub-agent-spawning": (M, "Flow+Allowance+Store",
  "Split each helper with a fork (fresh context) and a narrowed `may-use` Allowance; join; `combines-by`."),
 "subject-hygiene": (M, "Shape+Check",
  "A Shape rule on the delegation's subject (action plus target as required record parts), Checked at ask time."),
 "swarm-migration-pattern": (M, "Flow+Store+Allowance",
  "Split each chunk under an item ceiling; each worker is a fork with a claim on its disjoint write set; join everyone; a merge tool."),
 "three-stage-perception-architecture": (M, "Flow+Actor+Shape",
  "Three named Flows (so, three Actors) in sequence, each with its own Shape signature and its own evals."),
 "tool-capability-compartmentalization": (M, "Allowance+Origin+Check",
  "Tool classes are Allowances (read, process, write); private data and untrusted input are Origins; a reachability Check over the tree refuses any path that combines all three."),
 "tool-selection-guide": (P, "Actor",
  "Instructions in the reviewed definition (Origin: reviewed, so they instruct) plus each skill's `use-when` and `do-not-use-when`, which are Checks a `choose` rung reads before any model is asked."),
 "tracker-as-desired-state-reconciliation": (M, "Flow+Check+Store",
  "A clock `starts-when` re-reads the tracker Store every tick (level-triggered: a Check that actual differs from desired); only a short-lease claim is kept locally; missed events heal on the next tick."),
 "tree-of-thought-reasoning": (M, "Store+Flow+Check",
  "A frontier Store merged top-n by score; repeat to depth d: split each node in a fork from its snapshot, ask for children, ask an evaluator, write back. Pruning is the merge rule."),
 "workspace-native-multi-agent-orchestration": (M, "Store+Flow+Actor",
  "The host Stores (the workspace's memory, directory and inbox) plus ports as `starts-when`; the platform's integrations are tool Actors."),
 # ---------------------------------------------------------------- Reliability & Eval
 "action-caching-replay": (M, "Store+Actor+Flow",
  "A Store of recorded actions keyed by the step's digest; a replay Actor answers from it first; a failure outcome routes to the model as `backup`."),
 "adaptive-sandbox-fanout-controller": (M, "Flow+Check+Allowance",
  "Split in batches over a Store that grows; join; a Check over the aggregates (success rate, variance) chooses scale up, stop or rewrite the prompt; metered."),
 "agent-circuit-breaker": (M, "Check+Allowance+Flow",
  "A Check on the failure rate over the last k asks of one tool in the run record revokes that tool's Allowance for a period; a handler routes to a backup meanwhile."),
 "anti-reward-hacking-grader-design": (M, "Check+Actor+Store",
  "The grader is several Checks and judge Actors combined by a pure program; `must-pass`; hardening is adding cases to the eval Store, as incident-to-eval does."),
 "approval-bound-transactional-write": (M, "Check+Store+Flow",
  "The approval record carries the digest of the plan version; the Allowance condition is a Check that the digest matches and has not expired; claim the idempotency key, ask the write, Check the postcondition; on failure undo and forget the claim."),
 "asynchronous-coding-agent-pipeline": (M, "Store+Flow+Actor",
  "The queues are Stores with claim; each stage is a Flow started by `starts-when` an item arrives; workers run detached."),
 "canary-rollout-and-automatic-rollback-for-agent-policy-changes": (M, "Store+Check+Flow",
  "Definition versions; `choose` the version by a Check `digest(run id) mod 100 < slice`; a Check on guardrail metrics over past runs; a handler writes the previous version back through `release`."),
 "criticgpt-style-evaluation": (M, "Actor+Check+Flow",
  "Ask a critic Actor for a Shape of findings; a Check on severity routes to a regenerate ask."),
 "dead-mans-switch-for-scheduled-agent-jobs": (M, "Store+Flow+Check",
  "The job writes a sentinel to a Store; a second `starts-when` on the clock Checks the sentinel is missing or stale, then `ask-someone` or writes a task."),
 "evidence-layered-evaluation-for-interactive-agents": (M, "Check+Store+Shape",
  "Eval cases with an outcome Check; the run record holds the actions, screenshots (image Shape), network and messages, linked by run reference."),
 "extended-coherence-work-sessions": (M, "Store+Flow+Allowance",
  "Context-policy handlers for compaction, a pinned prefix for caching, and durable Stores for persisted state."),
 "failover-aware-model-fallback": (M, "Flow+Shape+Actor",
  "The failure reason is an outcome label (a closed `one of`); `then` routes retryable ones to a backup model and auth, billing and abort to stop-and-say-so."),
 "llm-observability": (M, "Store+Actor",
  "The run record Store, read and exported to a tool Actor; a span is an ask; cost and latency are Actor figures recorded on each."),
 "no-token-limit-magic": (M, "Allowance",
  "A prototyping profile sets the Allowances very high. The checker still requires one (law 2): the limit is large, not absent."),
 "orchestration-prompt-writing-benchmark": (M, "Check+Actor+Shape",
  "Evals over the orchestrator's delegation asks: the sub-prompt is a Shape graded by a judge Actor; the metric is separate from task success."),
 "out-of-process-provider-boundary-replay": (M, "Actor+Store+Flow",
  "An interceptor on model asks replaces the model Actor with a replay Actor that answers from a Store recorded at the provider boundary."),
 "output-verification-loop": (M, "Flow+Check+Store",
  "Ask an extractor for a Shape list of claims; split each: `find` evidence in a Store and ask a verifier for a score; combine; a Check on the threshold before acting."),
 "own-check-fault-injection": (M, "Flow+Check+Store",
  "An interceptor with `change-the-answer` plants the fault; three Checks over the run record look for a detection, a reaction and a recovery entry, each its own verdict."),
 "rlaif-reinforcement-learning-from-ai-feedback": (T, "Actor+Store+Origin",
  "The principles are reviewed-definition text (Origin: reviewed); a judge model Actor writes preference labels to a Store; a trainer tool Actor reads it and writes a reward model, then a policy, to the catalogue Store under law 8."),
 "reasoning-token-firewall": (M, "Shape+Store",
  "The answer is a `stream of` parts and each part carries a kind (answer, reasoning, tool call); the result is combined from answer-kind parts only, by the merge rule, never by stripping text."),
 "wfgy-reliability-problem-map": (M, "Check+Flow+Store",
  "A Flow of sixteen Checks per incident, each mapping to a repair action from a closed set; the failing case is re-run from the eval Store."),
 "schema-validation-retry-cross-step-learning": (M, "Shape+Flow+Store",
  "A Shape validation failure is an outcome carrying the error; `if-it-fails` retries with the error in the conversation; a Store of recent errors is read into later asks."),
 "skill-activation-as-precision-recall": (M, "Check+Store",
  "Eval cases of labelled prompt to expected skill; precision and recall are metrics; `must-pass` thresholds fail the release."),
 "structured-output-specification": (M, "Shape",
  "`answers-with` a Shape, enforced by `answers-with-mode` (native schema, tool or prompted) on the chosen model."),
 "subagent-compilation-checker": (M, "Flow+Actor+Shape",
  "Split each module to a helper in a fork with the compiler tool; the helper answers a short Shape error list or a Store reference; join."),
 "tier-auto-apply-by-mechanical-impact": (M, "Check+Store+Allowance",
  "The learning Flow diffs the proposed change into which parts changed; a Check against a tier table Store (paths by change kind) decides auto-apply or `needs-a-person-to-approve`."),
 "versioned-constitution-governance": (M, "Store+Flow+Allowance",
  "The definition Store is signed and versioned; `learning.enabled: propose-only`; the `release` handler asks reviewers and a CI Check before the version goes live."),
 "workflow-evals-with-mocked-tools": (M, "Check+Actor+Flow",
  "Evals run the Flow with tool Actors replaced by replay Actors; `must-call-before` Checks the call order; `graded-by` a judge for quality."),
 # ---------------------------------------------------------------- Security & Safety
 "authenticated-authority-channel": (M, "Origin+Allowance",
  "Law 7: only text with the reviewed-definition or person Origin may instruct; retrieved content reaches the model fenced as data and can inform but not command."),
 "black-box-skill-invocation": (M, "Actor+Shape+Allowance",
  "A remote Actor exposed by its Shape signature only (`published-as: tool`); the caller's Allowance sees inputs and outputs, never the body."),
 "consequence-family-coverage-audit": (M, "Check+Flow",
  "A checker rule: for each effect class and consequence family, a reachability Check that some handler or policy covers it."),
 "cryptographic-governance-audit-trail": (M, "Flow+Store+Check",
  "Every ask passes a policy Check in a handler; the run-record entry is signed by the Actor's identity and chained by the digest of the previous entry."),
 "denial-tracking-permission-escalation": (M, "Check+Flow+Allowance",
  "A Check on the count of refusals in the run record reaching n; a handler asks a person for a wider Allowance or routes to a fallback Flow."),
 "deterministic-security-scanning-build-loop": (M, "Actor+Check+Flow",
  "Scanner tool Actors in a repeat; a Check on each exit code; `must-pass` before the answer."),
 "deterministic-threat-rule-scanning": (M, "Check+Flow",
  "A before-handler on tool asks and on skill text with a Check that matches author-declared detectors (the regex rules)."),
 "evidence-questions-not-verdict-questions": (M, "Check+Shape+Actor",
  "Law 6 exactly: models answer narrow, typed Shape questions; a Check or pure program reduces the answers to allow, ask or block."),
 "exact-action-authorization-binding": (M, "Check+Store+Shape",
  "The approval record carries the digest of the complete ask as shown to the reviewer; at the acting boundary a Check recomputes it and compares; `kept-for` makes it short-lived."),
 "external-credential-sync": (M, "Allowance+Store",
  "A credential reference (Allowance: use without seeing) resolved from a host Store with a lifetime; a claim is the refresh fence."),
 "hook-based-safety-guard-rails": (M, "Flow+Check",
  "Before and after handlers on tool asks; a Check matching declared detectors blocks a destructive command (`stop-the-run`) or lints an edit (`change-the-request`)."),
 "isolated-vm-per-rl-rollout": (M, "Flow+Actor+Allowance",
  "Each branch of the split is a fork with its own sandbox Actor location; the Allowance confines reach to that sandbox."),
 "lethal-trifecta-threat-model": (M, "Origin+Allowance+Check",
  "Private data is an Origin; exposure to untrusted content is an Origin; external communication is an Allowance to reach; a reachability Check refuses any path that has all three."),
 "local-first-credential-broker": (M, "Allowance+Origin+Store",
  "The secret stays in a host Store; the Actor holds a placeholder reference it may use without seeing; the host restores the real value at the network boundary."),
 "non-custodial-spending-controls": (M, "Flow+Check+Allowance",
  "A before-handler on spending asks: a Check against the allowlist, a money Allowance and a rate per period; fails closed (law 4)."),
 "one-os-user-per-agent": (M, "Actor+Allowance",
  "The Actor's identity and location are supplied by the host; its Allowance is the OS user's."),
 "pii-tokenization": (M, "Origin+Flow+Allowance",
  "A detector Check stamps the value *sensitive* (Origin); the handler replaces the value with a host-issued placeholder; on an outgoing tool ask with use-without-seeing, the host restores it."),
 "policy-gated-tool-proxy": (M, "Flow+Check+Store",
  "A handler on every tool ask at workspace scope (`applies-to: every-agent`) with a policy Check; the run record is the immutable audit."),
 "sandboxed-tool-authorization": (M, "Allowance",
  "Deny-first allow and deny patterns are an Allowance; profiles are named Allowances; helpers inherit by attenuation (law 5)."),
 "soulbound-identity-verification": (M, "Actor+Store+Check",
  "A non-transferable identity is a host-issued reference on the Actor; signed state changes go to a Store chained by digest; a Check tests continuity."),
 "transitive-vouch-chain-trust": (M, "Store+Actor+Check",
  "A Store graph of signed vouches; a pure program derives trust with decay per hop; a Check on the threshold decides reach."),
 "zero-knowledge-verified-agent-egress": (M, "Flow+Actor+Check",
  "A before-handler on egress asks asks a prover Actor over the private Store; a Check on the proof; refuse when it fails."),
 "zero-trust-agent-mesh": (M, "Actor+Allowance+Check",
  "Every remote ask carries the Actor's identity, an attenuated Allowance value (the delegation token) and the nesting depth (`nests-at-most`), each Checked at the receiver."),
 # ---------------------------------------------------------------- Tool Use & Environment
 "ai-web-search-agent-loop": (M, "Flow+Actor+Check",
  "Ask a query translator; split each search worker by domain and time range; join; a Check for gaps; repeat; answer with citations."),
 "agent-sdk-for-programmatic-control": (M, "Actor+Allowance+Flow",
  "A named Flow is an Actor callable from code (`published-as: api`), with the Allowance set by the caller."),
 "agent-first-tool-discovery": (M, "Store+Actor",
  "A tool catalogue Store whose `find` is ranked by a pure program over the Actors' figures."),
 "agent-first-tooling-and-logging": (P, "Actor+Store",
  "Tool Actors whose answers are a Shape (JSON), with exit codes as outcome labels; the run record Store is the one log stream and a tool Actor exports it."),
 "agentic-search-over-vector-embeddings": (M, "Flow+Actor+Store",
  "`find` by words through grep-and-read tool Actors inside a ReAct repeat, instead of an embedding index."),
 "cli-first-skill-design": (P, "Actor+Shape",
  "A skill's scripts are program Actors with a Shape signature; the exit code is the outcome label the Flow routes by; the same Actor is asked by a person from a shell and by a model from a Flow."),
 "cli-native-agent-orchestration": (M, "Flow+Shape",
  "The Flow runs headless from a port; it answers a Shape of JSON; the exit code is its outcome label."),
 "code-first-tool-interface-pattern": (M, "Actor+Allowance+Flow",
  "A `run-code` Actor (typescript engine, fuel) whose Allowance reaches the MCP tool Actors; only the program's result returns to the conversation."),
 "code-over-api-pattern": (M, "Actor+Allowance+Shape",
  "`run-code` in a sandbox with reach to the tools; the program answers summaries and samples as a Shape."),
 "code-then-execute-pattern": (M, "Actor+Origin+Check",
  "Ask the model for a program; before it may be asked (law 8) the checker runs the Origin flow Check over it (the taint check); then a sandbox Actor with fuel runs it."),
 "cross-protocol-agent-discovery": (M, "Store+Actor",
  "A directory Store aggregating Actor descriptions (A2A cards, MCP listings); references by requirement resolve against it."),
 "dual-use-tool-design": (P, "Actor+Allowance",
  "One tool Actor with one Shape, one Allowance and one run record entry per ask, whether the asker is a person Actor or a model Actor; the Origin stamp says which."),
 "egress-lockdown-no-exfiltration-channel": (M, "Allowance",
  "Law 4: egress is the union of the addresses of reachable Actors; everything else is refused."),
 "filesystem-mediated-host-delegation": (M, "Store+Flow+Check",
  "A spool Store; a host Flow `starts-when` a request is written, Checks it against the allowlist, claims it for idempotency and writes the result; the agent `await`s it."),
 "intelligent-bash-tool-execution": (M, "Actor+Flow+Allowance",
  "A tool Actor whose mode is a closed `one of` chosen by a Check; background jobs are detached asks with run references; signals are cancel; approvals are `needs-a-person`."),
 "llm-friendly-api-design": (P, "Actor+Shape",
  "The API is a tool Actor: Shape describe publishes its arguments; versions are Store versions; errors are outcome labels with reasons the Flow can route by."),
 "mcp-pattern-injection": (M, "Store+Origin+Actor",
  "An MCP server resource; its patterns are Store entries with the server-prose Origin, so they reach the model fenced as data."),
 "multi-platform-communication-aggregation": (M, "Flow+Shape+Actor",
  "Split each adapter tool Actor with one shared Shape; join everyone; a program merges, de-duplicates and ranks."),
 "multi-platform-webhook-triggers": (M, "Flow+Check+Store",
  "One port (`starts-when`) per platform; `signed-with` is a Check; `counts-as-the-same-for` is the idempotency key; `every:` is the schedule."),
 "patch-steering-via-prompted-tool-selection": (P, "Actor+Flow",
  "Reviewed-definition instructions naming the edit tool Actor and examples; the negative rules are Checks in a before-handler; the fallback order is `if-it-fails.backup`."),
 "precomputed-code-graph-lookup": (M, "Store+Actor+Shape",
  "A program Actor builds a graph Store; `find` by typed queries whose verbs are a closed `one of`."),
 "progressive-tool-discovery": (M, "Store+Shape+Allowance",
  "The catalogue Store is a hierarchy; `find` returns names, then descriptions, then full Shapes (Shape describe) on demand."),
 "static-service-manifest-for-agents": (M, "Store+Origin+Allowance",
  "A resource's `published` description, a Store entry with the server Origin, read before any ask; its limits become Allowances."),
 "tool-use-steering-via-prompting": (P, "Actor",
  "Reviewed-definition instructions for the model Actor; a shorthand that maps to a tool sequence is a named Flow (an Actor) the model may ask; `use-when` Checks route to it."),
 "unified-tool-gateway": (M, "Flow+Allowance+Store",
  "Every tool ask passes one handler at workspace scope that resolves the Actor, Checks the Allowance and credential, and records the cost in the run record."),
 "virtual-machine-operator-agent": (M, "Actor+Allowance",
  "A `resource-kind: sandbox` Actor with its program engines; the Allowance says what it may reach."),
 "visual-ai-multimodal-integration": (M, "Shape+Actor",
  "Image, video and audio Shapes; `model-can.modality-in`; the model Actor chosen by `needs:`."),
 # ---------------------------------------------------------------- UX & Collaboration
 "ai-accelerated-learning-and-skill-development": (P, "Actor+Store",
  "A tutor model Actor; the learner's level is a workspace Store written after each session; `variants:` chosen by a Check on that level fade the support."),
 "abstracted-code-representation-for-review": (M, "Actor+Shape+Store",
  "Ask a summariser for a Shape {pseudocode, intent, logical diff}; show it to the person (`question.shows`) with a Store reference for the drill-down."),
 "agent-assisted-scaffolding": (M, "Actor+Shape+Allowance",
  "Ask the model for a Shape file tree; a tool Actor writes the files within a write Allowance on those paths."),
 "agent-friendly-workflow-design": (P, "Shape+Flow",
  "The goal and the result are Shapes; the plan is written to a Store and shown to a person (`ask-someone`) before the execute scope runs; the model chooses the steps inside its Allowance."),
 "chain-of-thought-monitoring-interruption": (M, "Shape+Flow+Store",
  "A `stream of` parts (kind reasoning or tool call) to a port; a person's arrival in the inbox cancels the scope and writes the redirection to the conversation Store."),
 "codebase-optimization-for-agents": (P, "Actor",
  "The verify loop is one tool Actor with a Shape answer; tests and docs are Store entries the model `find`s; a Check on the tool's outcome gates `answer`."),
 "democratization-of-tooling-via-agents": (M, "Actor+Flow+Store",
  "The skill-library recipe with a person Actor in the loop: ask for a program, test it, show it, write it to the definition Store."),
 "dev-tooling-assumptions-reset": (P, "Flow",
  "Dispatch is `starts-when` an arrival, not a ticket; variations are a split of N forks; the review is a Check over test outcomes plus one person Actor at `release`. Removing the ceremony is the team's decision."),
 "human-in-loop-approval-framework": (M, "Flow+Check+Actor",
  "Policy handlers with Checks on the high-risk asks route to questions for person Actors (`asked-in` several channels); the run record is the audit trail."),
 "latent-demand-product-discovery": (P, "Store",
  "Usage is the run record Store; a scheduled Flow `find`s repeated workarounds (a Check on counts over past runs) and writes candidates to a Store a person reads. Building the feature is a decision."),
 "milestone-escrow-agent-funding": (M, "Allowance+Store+Check",
  "An Allowance value held in a Store; each release is a claim per milestone gated by a Check on an independent verifier Actor's verdict."),
 "proactive-trigger-vocabulary": (M, "Check+Flow+Store",
  "Each skill's `use-when` phrases are a Check (`contains-any-of`, or a declared detector) in a `choose` rung; proactive activation is `starts-when` an arrival matches."),
 "seamless-background-to-foreground-handoff": (M, "Store+Actor+Flow",
  "The run reference and the conversation Store are handed to a person Actor, who becomes the caller; the branch and PR are Store references."),
 "shell-command-contextualization": (M, "Actor+Store+Origin",
  "The person asks a tool Actor directly; the command and its output are written to the conversation Store with the person and tool-output Origins."),
 "spectrum-of-control-blended-initiative": (M, "Allowance+Flow+Check",
  "Modes are `variants:` with different Allowances (everything `needs-a-person`, or background); chosen per task by a Check on the input."),
 "team-shared-agent-configuration": (PACT, "Store",
  "The PACT tree in version control, reviewed through pull requests."),
 "verbose-reasoning-transparency": (M, "Store+Shape+Allowance",
  "The run record rendered on demand (Shape render); the person's Allowance to see it."),
}

# Operations each recipe leans on. Checked against OPS; every OPS entry must appear at least once.
O = {
 "agent-powered-codebase-qa-onboarding": "store.find actor.program actor.model shape.record",
 "context-budget-as-a-governed-resource": "allowance.quantity allowance.period check.aggregate flow.handler",
 "context-window-anxiety-management": "allowance.quantity store.read shape.render",
 "context-window-auto-compaction": "flow.handler store.forget store.pin check.compare allowance.quantity flow.then",
 "context-minimization-pattern": "label.origin shape.parse store.write store.forget",
 "cross-agent-lesson-sharing": "store.scope store.version store.find flow.handler label.origin label.fence",
 "curated-code-context-window": "flow.ask store.fork shape.record store.write store.read",
 "dynamic-context-injection": "store.write label.origin label.fence shape.render",
 "episodic-memory-retrieval-injection": "store.scope flow.handler store.find label.fence",
 "filesystem-based-agent-state": "store.durability store.version store.fork flow.then",
 "layered-configuration-context": "store.version store.merge actor.instantiate",
 "memory-synthesis-from-execution-logs": "store.write flow.starts-when store.find flow.ask allowance.write allowance.pass",
 "proactive-agent-state-externalization": "shape.record check.compare flow.handler store.find",
 "progressive-disclosure-large-files": "store.read shape.render actor.tool allowance.see",
 "prompt-caching-via-exact-prefix-preservation": "store.merge store.pin shape.render shape.digest",
 "schema-guided-graph-retrieval": "shape.record actor.program store.find",
 "self-identity-accumulation": "store.pin flow.handler flow.ask store.write label.fence",
 "semantic-context-filtering": "actor.program shape.record label.propagate",
 "session-scoped-context-runtime-for-agent-tools": "store.scope shape.digest store.read actor.program",
 "surface-scoped-system-prompt": "flow.choose check.compare actor.model",
 "tool-search-lazy-loading": "store.find shape.reference allowance.reach",
 "working-memory-via-todos": "store.write shape.record actor.tool store.pin shape.render",
 "ai-assisted-code-review-verification": "flow.ask actor.model shape.record actor.person label.fence",
 "background-agent-ci": "flow.starts-when store.fork flow.then allowance.quantity actor.tool check.compare",
 "deterministic-grader-in-the-loop": "actor.program shape.record check.compare flow.then allowance.quantity",
 "dogfooding-with-rapid-iteration-for-agent-improvement": "flow.starts-when store.write store.host flow.handler actor.person allowance.write",
 "graph-of-thoughts": "store.fork store.merge flow.split flow.join flow.ask check.compare",
 "incident-to-eval-synthesis": "flow.starts-when flow.ask shape.validate store.write check.aggregate",
 "inference-healed-code-review-reward": "actor.model shape.record actor.program check.compare",
 "iterative-prompt-skill-refinement": "flow.starts-when store.write allowance.write check.aggregate actor.person",
 "reflection": "flow.then allowance.quantity flow.ask shape.record check.compare",
 "rendered-ui-finish-gate": "actor.tool shape.one-of check.combine check.aggregate",
 "rich-feedback-loops": "actor.tool shape.record store.write store.host flow.then",
 "self-critique-evaluator-loop": "actor.model store.write actor.tool store.host actor.instantiate check.aggregate",
 "spec-as-test-feedback-loop": "flow.starts-when flow.ask actor.tool check.compare flow.then actor.person",
 "tool-use-incentivization-via-reward-shaping": "check.count check.aggregate store.write actor.tool store.host",
 "agent-reinforcement-fine-tuning": "actor.location store.host check.aggregate actor.program actor.tool actor.figures actor.instantiate",
 "commitment-ledger-reality-gated-credit": "store.write flow.await check.compare store.find",
 "compounding-engineering-pattern": "flow.handler store.write flow.handler allowance.write allowance.pass",
 "frontier-focused-development": "actor.by-requirement store.host check.compare actor.figures",
 "memory-reinforcement-learning-memrl": "store.find actor.program flow.handler store.merge",
 "merged-code-language-skill-model": "flow.split actor.tool store.host actor.program check.aggregate actor.by-requirement",
 "persistent-test-memory-feedback-loop": "store.scope store.lifetime store.forget check.compare store.find store.write",
 "self-discover-reasoning-structures": "store.read shape.one-of actor.instantiate flow.name",
 "shipping-as-research": "store.version flow.choose shape.digest check.aggregate actor.person allowance.write",
 "skill-library-evolution": "flow.ask actor.tool check.compare store.write allowance.write store.find actor.instantiate",
 "variance-based-rl-sample-selection": "flow.split store.fork check.aggregate store.write actor.tool",
 "402-first-machine-payments": "flow.ask flow.then check.typed allowance.quantity store.claim",
 "action-selector-pattern": "shape.one-of shape.validate flow.ask label.origin allowance.see",
 "agent-modes-by-model-personality": "flow.choose check.compare allowance.reach actor.model",
 "agent-driven-research": "flow.then allowance.quantity flow.ask shape.record flow.split flow.join check.compare",
 "multi-step-analysis-pipeline-orchestration": "flow.split actor.program shape.record store.write flow.join flow.ask",
 "autonomous-workflow-agent-architecture": "actor.location store.durability flow.await flow.handler allowance.pause",
 "board-mediated-inter-agent-coordination": "store.scope store.merge store.write flow.await store.host",
 "budget-aware-model-routing-with-hard-cost-caps": "flow.choose actor.by-requirement check.compare allowance.quantity",
 "burn-the-boats": "store.version allowance.revoke flow.starts-when store.write check.reachability",
 "capability-escrow-receipt": "actor.identity allowance.value store.claim flow.ask store.host check.digest",
 "classify-then-act-for-background-agents": "flow.choose shape.one-of store.fork store.write actor.person",
 "parallel-tool-execution": "actor.effect check.compare flow.split flow.join flow.then",
 "continuous-autonomous-task-loop-pattern": "flow.then allowance.quantity store.claim store.forget store.fork actor.tool flow.await allowance.period",
 "cross-cycle-consensus-relay": "shape.record store.read store.claim store.write",
 "cross-domain-agent-conflict-resolution": "store.write check.compare actor.program shape.one-of actor.person",
 "custom-sandboxed-background-agent": "actor.location shape.stream flow.starts-when flow.then allowance.quantity",
 "declarative-multi-agent-topology-definition": "flow.name actor.composite flow.handler check.compare allowance.reach",
 "design-time-file-partition": "actor.write-set check.compare flow.await store.claim",
 "deterministic-zero-llm-orchestration": "actor.program flow.choose flow.ask flow.split check.compare actor.tool",
 "discrete-phase-separation": "flow.scope store.fork store.write shape.record",
 "disposable-scaffolding-over-durable-features": "flow.choose check.aggregate store.write allowance.write",
 "distributed-execution-cloud-workers": "flow.split flow.await store.fork actor.remote flow.join actor.tool actor.person",
 "dual-llm-pattern": "allowance.see label.origin allowance.reach label.propagate label.fence",
 "dual-rail-message-delivery": "store.write flow.await check.compare flow.handler",
 "explicit-posterior-sampling-planner": "store.read actor.program flow.ask check.compare store.merge",
 "factory-over-assistant": "flow.split store.fork allowance.pass flow.detach flow.starts-when store.host",
 "fair-share-task-queues-with-heartbeat-leases": "store.claim flow.starts-when store.forget actor.program check.count store.write",
 "feature-list-as-immutable-contract": "label.origin check.count allowance.write store.write",
 "hybrid-llm-code-workflow-coordinator": "actor.model actor.program actor.signature flow.choose",
 "inference-time-scaling": "flow.split store.fork store.merge actor.model flow.then check.compare",
 "initializer-maintainer-dual-agent": "store.claim store.durability flow.name store.claim store.forget",
 "inversion-of-control": "flow.ask actor.tool allowance.reach flow.handler actor.model store.host",
 "iterative-multi-agent-brainstorming": "flow.split store.fork flow.join store.merge",
 "judge-gated-finding-exchange-between-sub-agents": "store.merge actor.model shape.one-of allowance.see store.write",
 "llm-map-reduce-pattern": "flow.split store.fork allowance.reach shape.validate actor.program store.merge",
 "lane-based-execution-queueing": "allowance.quantity allowance.period store.host flow.starts-when",
 "language-agent-tree-search-lats": "store.fork store.merge actor.program flow.split flow.join",
 "markdown-polis-coordination": "store.version label.origin actor.program store.read flow.choose shape.one-of",
 "multi-model-orchestration-for-complex-edits": "flow.then actor.model flow.split",
 "non-generative-judgment-routing": "flow.choose actor.model shape.one-of flow.split",
 "opponent-processor-multi-agent-debate": "flow.split store.fork store.write flow.ask allowance.quantity",
 "oracle-and-worker-multi-model": "actor.model check.count flow.then allowance.quantity",
 "parallel-tool-call-learning": "store.host check.count actor.tool actor.model flow.split",
 "plan-then-execute-pattern": "store.write label.origin shape.validate check.origin flow.then",
 "planner-worker-separation-for-long-running-agents": "store.write flow.split store.fork flow.ask shape.one-of flow.then allowance.quantity",
 "progressive-autonomy-with-model-evolution": "flow.starts-when check.aggregate actor.person allowance.write",
 "progressive-complexity-escalation": "allowance.quantity check.aggregate actor.person allowance.write allowance.pass",
 "recursive-best-of-n-delegation": "flow.split allowance.start check.compare store.merge",
 "self-rewriting-meta-prompt-loop": "flow.ask check.compare allowance.pass store.write store.version",
 "signal-driven-agent-activation": "flow.starts-when check.compare allowance.period allowance.start",
 "specification-driven-agent-development": "store.version store.host",
 "stop-hook-auto-continue-pattern": "flow.handler check.compare flow.then allowance.quantity",
 "sub-agent-spawning": "flow.split store.fork allowance.pass flow.join store.merge",
 "subject-hygiene": "shape.record shape.validate",
 "swarm-migration-pattern": "flow.split allowance.quantity store.fork store.claim actor.write-set flow.join actor.tool",
 "three-stage-perception-architecture": "flow.name actor.composite actor.signature check.aggregate",
 "tool-capability-compartmentalization": "allowance.reach label.origin label.sensitivity check.reachability",
 "tool-selection-guide": "label.fence check.compare flow.choose",
 "tracker-as-desired-state-reconciliation": "flow.starts-when store.read check.compare store.claim",
 "tree-of-thought-reasoning": "store.merge flow.then store.fork flow.split flow.ask check.compare",
 "workspace-native-multi-agent-orchestration": "store.host flow.starts-when actor.tool",
 "action-caching-replay": "shape.digest store.read actor.program flow.then flow.handler",
 "adaptive-sandbox-fanout-controller": "flow.split flow.join check.aggregate flow.choose allowance.quantity",
 "agent-circuit-breaker": "check.count check.aggregate allowance.revoke flow.handler",
 "anti-reward-hacking-grader-design": "check.combine actor.model actor.program check.aggregate store.write",
 "approval-bound-transactional-write": "shape.digest check.digest store.lifetime store.claim flow.ask check.compare flow.handler store.forget",
 "asynchronous-coding-agent-pipeline": "store.claim flow.starts-when flow.detach",
 "canary-rollout-and-automatic-rollback-for-agent-policy-changes": "store.version flow.choose shape.digest check.compare check.aggregate flow.handler store.write",
 "criticgpt-style-evaluation": "flow.ask actor.model shape.record check.compare flow.then",
 "dead-mans-switch-for-scheduled-agent-jobs": "store.write flow.starts-when check.typed actor.person",
 "evidence-layered-evaluation-for-interactive-agents": "check.compare store.host shape.scalar shape.reference",
 "extended-coherence-work-sessions": "flow.handler store.pin store.durability",
 "failover-aware-model-fallback": "flow.then shape.one-of flow.handler actor.model",
 "llm-observability": "store.host store.read actor.tool actor.figures",
 "no-token-limit-magic": "allowance.quantity",
 "orchestration-prompt-writing-benchmark": "check.aggregate shape.record actor.model",
 "out-of-process-provider-boundary-replay": "flow.handler actor.program store.read",
 "output-verification-loop": "flow.ask shape.record flow.split store.find check.compare store.merge",
 "own-check-fault-injection": "flow.handler check.count check.combine",
 "rlaif-reinforcement-learning-from-ai-feedback": "label.fence actor.model store.write actor.tool store.host",
 "reasoning-token-firewall": "shape.stream store.merge",
 "wfgy-reliability-problem-map": "check.combine flow.choose shape.one-of store.read",
 "schema-validation-retry-cross-step-learning": "shape.validate flow.then flow.handler store.write store.read",
 "skill-activation-as-precision-recall": "check.aggregate store.host flow.handler",
 "structured-output-specification": "shape.record shape.validate shape.describe",
 "subagent-compilation-checker": "flow.split store.fork actor.tool shape.record shape.reference flow.join",
 "tier-auto-apply-by-mechanical-impact": "store.version check.compare store.read allowance.write",
 "versioned-constitution-governance": "store.version actor.identity allowance.write flow.handler actor.person check.compare",
 "workflow-evals-with-mocked-tools": "actor.program check.count check.aggregate actor.model",
 "authenticated-authority-channel": "label.origin label.fence allowance.see",
 "black-box-skill-invocation": "actor.remote actor.signature shape.describe allowance.see",
 "consequence-family-coverage-audit": "check.reachability actor.effect flow.handler",
 "cryptographic-governance-audit-trail": "flow.handler check.compare actor.identity store.host shape.digest",
 "denial-tracking-permission-escalation": "check.count flow.handler actor.person allowance.reach",
 "deterministic-security-scanning-build-loop": "actor.tool flow.then check.compare check.aggregate",
 "deterministic-threat-rule-scanning": "flow.handler check.detector",
 "evidence-questions-not-verdict-questions": "shape.one-of actor.model check.combine actor.program",
 "exact-action-authorization-binding": "shape.digest check.digest store.lifetime store.host",
 "external-credential-sync": "allowance.use-without-seeing store.lifetime store.claim store.host",
 "hook-based-safety-guard-rails": "flow.handler check.detector",
 "isolated-vm-per-rl-rollout": "flow.split store.fork actor.location allowance.reach",
 "lethal-trifecta-threat-model": "label.sensitivity label.origin allowance.reach check.reachability",
 "local-first-credential-broker": "label.placeholder allowance.use-without-seeing store.host label.region",
 "non-custodial-spending-controls": "flow.handler check.compare allowance.quantity allowance.period allowance.reach",
 "one-os-user-per-agent": "actor.identity actor.location allowance.reach",
 "pii-tokenization": "check.detector label.sensitivity label.placeholder flow.handler allowance.use-without-seeing",
 "policy-gated-tool-proxy": "flow.handler flow.scope check.combine store.host",
 "sandboxed-tool-authorization": "allowance.reach allowance.pass",
 "soulbound-identity-verification": "actor.identity shape.reference store.write shape.digest check.compare",
 "transitive-vouch-chain-trust": "store.write actor.program check.compare allowance.reach actor.identity",
 "zero-knowledge-verified-agent-egress": "flow.handler flow.ask check.compare allowance.reach",
 "zero-trust-agent-mesh": "actor.identity allowance.value allowance.start check.compare allowance.pass",
 "ai-web-search-agent-loop": "flow.ask flow.split flow.join check.compare flow.then",
 "agent-sdk-for-programmatic-control": "flow.name actor.composite allowance.pass",
 "agent-first-tool-discovery": "store.find actor.program actor.figures",
 "agent-first-tooling-and-logging": "actor.tool shape.record flow.then store.host",
 "agentic-search-over-vector-embeddings": "store.find actor.tool flow.then allowance.quantity",
 "cli-first-skill-design": "actor.program actor.signature flow.then actor.person",
 "cli-native-agent-orchestration": "flow.starts-when shape.record flow.then",
 "code-first-tool-interface-pattern": "actor.program allowance.quantity allowance.reach actor.tool",
 "code-over-api-pattern": "actor.program actor.location allowance.reach shape.record",
 "code-then-execute-pattern": "flow.ask actor.instantiate label.propagate check.origin actor.location allowance.quantity",
 "cross-protocol-agent-discovery": "store.host store.find actor.by-requirement",
 "dual-use-tool-design": "actor.tool actor.signature allowance.reach store.host label.origin",
 "egress-lockdown-no-exfiltration-channel": "allowance.reach check.reachability label.region",
 "filesystem-mediated-host-delegation": "store.write flow.starts-when check.compare store.claim flow.await",
 "intelligent-bash-tool-execution": "actor.tool shape.one-of flow.choose flow.detach flow.cancel flow.handler",
 "llm-friendly-api-design": "actor.tool shape.describe store.version flow.then",
 "mcp-pattern-injection": "actor.tool store.read label.origin label.fence",
 "multi-platform-communication-aggregation": "flow.split actor.tool shape.record flow.join actor.program",
 "multi-platform-webhook-triggers": "flow.starts-when check.compare store.claim",
 "patch-steering-via-prompted-tool-selection": "label.fence flow.handler check.detector flow.handler",
 "precomputed-code-graph-lookup": "actor.program store.write store.find shape.one-of",
 "progressive-tool-discovery": "store.find shape.describe allowance.reach",
 "static-service-manifest-for-agents": "store.read label.origin allowance.quantity",
 "tool-use-steering-via-prompting": "label.fence flow.name check.compare flow.choose",
 "unified-tool-gateway": "flow.handler flow.scope actor.by-requirement allowance.reach allowance.use-without-seeing store.host",
 "virtual-machine-operator-agent": "actor.location actor.program allowance.reach",
 "visual-ai-multimodal-integration": "shape.scalar actor.by-requirement actor.model",
 "ai-accelerated-learning-and-skill-development": "actor.model store.write flow.choose check.compare",
 "abstracted-code-representation-for-review": "flow.ask shape.record allowance.see shape.reference actor.person",
 "agent-assisted-scaffolding": "flow.ask shape.record actor.tool allowance.write",
 "agent-friendly-workflow-design": "shape.record store.write actor.person flow.scope allowance.reach",
 "chain-of-thought-monitoring-interruption": "shape.stream flow.handler flow.cancel store.write store.host",
 "codebase-optimization-for-agents": "actor.tool shape.record store.find check.compare",
 "democratization-of-tooling-via-agents": "flow.ask actor.tool check.compare actor.person store.write actor.instantiate",
 "dev-tooling-assumptions-reset": "flow.starts-when flow.split store.fork check.compare actor.person",
 "human-in-loop-approval-framework": "flow.handler check.compare actor.person actor.park store.host allowance.pause",
 "latent-demand-product-discovery": "store.host flow.starts-when store.find check.count store.write",
 "milestone-escrow-agent-funding": "allowance.value store.write store.claim check.compare actor.model",
 "proactive-trigger-vocabulary": "check.compare check.detector flow.choose flow.starts-when",
 "seamless-background-to-foreground-handoff": "shape.reference store.host actor.person flow.detach",
 "shell-command-contextualization": "actor.tool store.write label.origin",
 "spectrum-of-control-blended-initiative": "flow.choose allowance.reach actor.park check.compare",
 "team-shared-agent-configuration": "store.version actor.person allowance.write",
 "verbose-reasoning-transparency": "store.host shape.render allowance.see",
}

# Shipped PACT artifacts that are this pattern, or its core. Each path must exist; --check-shipped runs `pact check` on it.
SHIPPED = {
 "opponent-processor-multi-agent-debate": "examples/patterns/debate",
 "human-in-loop-approval-framework": "examples/refund-desk",
 "hook-based-safety-guard-rails": "examples/refund-desk",
 "structured-output-specification": "examples/refund-desk",
 "sub-agent-spawning": "examples/patterns/swarm",
 "inversion-of-control": "spec/loops/react.yaml",
 "reflection": "spec/loops/reflexion.yaml",
 "tree-of-thought-reasoning": "spec/loops/tree-of-thought.yaml",
 "agent-powered-codebase-qa-onboarding": "examples/answers-from-documents",
 "mcp-pattern-injection": "examples/mcp-desk",
 "unified-tool-gateway": "examples/mcp-desk",
 "schema-validation-retry-cross-step-learning": "examples/kernel/fallback",
 "oracle-and-worker-multi-model": "examples/kernel/fallback",
 "non-generative-judgment-routing": "examples/kernel/triage",
 "action-selector-pattern": "examples/kernel/triage",
 "evidence-questions-not-verdict-questions": "examples/kernel/triage",
 "discrete-phase-separation": "examples/kernel/phases",
 "lane-based-execution-queueing": "examples/kernel/lanes",
 "multi-platform-webhook-triggers": "examples/kernel/lanes",
 "signal-driven-agent-activation": "examples/kernel/lanes",
 "versioned-constitution-governance": "examples/kernel/governed-change",
 "self-rewriting-meta-prompt-loop": "examples/kernel/governed-change",
 "iterative-prompt-skill-refinement": "examples/kernel/governed-change",
 "tier-auto-apply-by-mechanical-impact": "examples/kernel/governed-change",
 "workflow-evals-with-mocked-tools": "examples/kernel/governed-change",
 "canary-rollout-and-automatic-rollback-for-agent-policy-changes": "examples/kernel/canary",
 "llm-map-reduce-pattern": "examples/kernel/map-reduce",
 "subagent-compilation-checker": "examples/kernel/map-reduce",
 "multi-platform-communication-aggregation": "examples/kernel/map-reduce",
 "parallel-tool-execution": "examples/kernel/map-reduce",
 "tracker-as-desired-state-reconciliation": "examples/kernel/reconcile",
 "dead-mans-switch-for-scheduled-agent-jobs": "examples/kernel/reconcile",
 "working-memory-via-todos": "examples/kernel/reconcile",
 "context-window-auto-compaction": "examples/refund-desk/context-policies/long-threads.yaml",
 "extended-coherence-work-sessions": "examples/refund-desk/context-policies/long-threads.yaml",
 "surface-scoped-system-prompt": "examples/refund-desk/agents/refund-desk/agent.yaml",
 "agent-modes-by-model-personality": "examples/refund-desk/agents/refund-desk/agent.yaml",
 "spectrum-of-control-blended-initiative": "examples/refund-desk/agents/refund-desk/agent.yaml",
 "pii-tokenization": "examples/kernel/private-by-placeholder",
 "egress-lockdown-no-exfiltration-channel": "examples/refund-desk/workspace.yaml",
 "sandboxed-tool-authorization": "examples/refund-desk/agents/refund-desk/agent.yaml",
 "episodic-memory-retrieval-injection": "examples/refund-desk/agents/refund-desk/agent.yaml",
 "context-minimization-pattern": "examples/refund-desk/agents/refund-desk/agent.yaml",
 "llm-observability": "examples/refund-desk/watch/tool-calls.yaml",
 "agent-circuit-breaker": "examples/kernel/circuit-breaker",
 "stop-hook-auto-continue-pattern": "examples/refund-desk/loops/careful.yaml",
 "incident-to-eval-synthesis": "examples/refund-desk/evals/suite.yaml",
 "deterministic-grader-in-the-loop": "examples/refund-desk/evals/suite.yaml",
 "compounding-engineering-pattern": "examples/refund-desk/learning.yaml",
 "skill-library-evolution": "examples/refund-desk/skills/refund-policy",
 "progressive-tool-discovery": "examples/refund-desk/skills/refund-policy",
 "exact-action-authorization-binding": "examples/refund-desk/policies/approvals.yaml",
 "non-custodial-spending-controls": "examples/refund-desk/policies/approvals.yaml",
 "approval-bound-transactional-write": "examples/refund-desk/tools/payments.yaml",
 "denial-tracking-permission-escalation": "examples/refund-desk/questions/keep-going.yaml",
 "rich-feedback-loops": "spec/loops/react.yaml",
 "agent-driven-research": "spec/loops/react.yaml",
 "board-mediated-inter-agent-coordination": "examples/kernel/blackboard",
 "language-agent-tree-search-lats": "examples/kernel/tree-search",
 "lethal-trifecta-threat-model": "examples/kernel/no-leak",
 "fair-share-task-queues-with-heartbeat-leases": "examples/kernel/work-queue",
}

def catalogue_only(groups):
    """The operations only a host's catalogue can write, worked out from the schema.

    The groups an agent's own files reach are walked from `workspace`, never through a
    `host-only: yes` line and never into `catalog` (the document a host's `catalog.yaml` is, and
    what a workspace's `models/` holds a copy of). An operation is the catalogue's when it has
    fields and every one is outside that walk. One written as syntax inside a value has no field
    and is never excused; nor is one with a single field an agent's files can hold.
    """
    def held_in(kind): return re.findall(r"group:([a-z0-9-]+)", str(kind))
    agents, todo = set(), ["workspace"]
    while todo:
        g = todo.pop()
        if g in agents or g == "catalog": continue
        agents.add(g)
        todo += [x for f in groups[g]["fields"].values() if not f.get("host-only") for x in held_in(f.get("type"))]
    assert "agent" in agents and "deployment" not in agents, "the walk from `workspace` went wrong"
    where = collections.defaultdict(list)
    for g, gv in groups.items():
        for f in (gv.get("fields") or {}).values():
            ops = f.get("kernel-op", [])
            for op in [ops] if isinstance(ops, str) else ops: where[op].append(g in agents and not f.get("host-only"))
    return {op for op, by_an_agent in where.items() if not any(by_an_agent)}


def main(argv):
    pats = json.loads(SNAPSHOT.read_text())["patterns"]
    slugs = {p["slug"] for p in pats}
    missing = sorted(slugs - set(R)); extra = sorted(set(R) - slugs)
    assert not missing and not extra, (missing, extra)
    # check 2: every operation a recipe names is in the kernel; check 3: every kernel op is used
    assert set(O) == set(R), (set(O) ^ set(R))
    used = collections.Counter()
    for slug, ops in O.items():
        for op in ops.split():
            assert op in OPS, (slug, op)
            used[op] += 1
    schema = yaml.safe_load((SNAPSHOT.parent.parent.parent / "spec/schema.yaml").read_text())
    hosts = catalogue_only(schema["groups"]) - set(used)
    unused = sorted(set(OPS) - set(used) - hosts)
    assert not unused, f"used by no pattern, and an agent's files can write them: {unused}"
    for slug, path in SHIPPED.items():
        assert slug in R, slug
        assert (SNAPSHOT.parent.parent.parent / path).exists(), path
    kinds = collections.Counter(k for k,_,_ in R.values())
    prim = collections.Counter(); first = collections.Counter()
    for k,ps,_ in R.values():
        parts = ps.split("+"); first[parts[0]] += 1
        for p in parts: prim[p] += 1
    print("patterns in snapshot:", len(pats), "recipes:", len(R), "unmapped:", len(missing))
    print("kernel operations:", len(OPS), "used by a pattern:", len(used), "only in a host's catalogue:", len(hosts), "proposed (no keyword yet):", sum(1 for v in OPS.values() if "proposed" in v[2]))
    print("only in a host's catalogue:", ", ".join(sorted(hosts)))
    print("shipped PACT artifacts cited:", len(SHIPPED), "covering", len(set(SHIPPED)), "patterns")
    print("by kind:", dict(kinds.most_common()))
    print("main primitive:", dict(first.most_common()))
    print("any part:", dict(prim.most_common()))
    bycat = collections.defaultdict(collections.Counter)
    for p in pats: bycat[p["category"]][R[p["slug"]][0]] += 1
    for c in sorted(bycat): print(f"  {c}: {dict(bycat[c])}")
    if "--ops" in argv:
        fields = collections.defaultdict(list)
        for g, gv in schema["groups"].items():
            for f, fv in (gv.get("fields") or {}).items():
                ops = fv.get("kernel-op", []) if isinstance(fv, dict) else []
                for op in [ops] if isinstance(ops, str) else ops: fields[op].append(f"{g}.{f}")
        print("\n| Operation | Primitive | What it does | PACT keyword today | Fields |\n|---|---|---|---|---|")
        for k,(prim,what,kw) in OPS.items(): print(f"| `{k}` | {prim} | {what} | {kw} | {', '.join(f'`{x}`' for x in fields[k])} |")
    if "--check-shipped" in argv:
        import subprocess, shutil
        root = SNAPSHOT.parent.parent.parent
        pact = max((root / c for c in ("target/release/pact","target/debug/pact") if (root / c).exists()), key=lambda b: b.stat().st_mtime, default=None)  # the newest build, never a stale one
        assert pact, "build pact first: cargo build --bin pact"
        for path in sorted(set(SHIPPED.values())):
            target = root / path
            if target.is_file() or not (target / "workspace.yaml").exists():
                # a file, or a folder inside a workspace: find the workspace that holds it and check that
                ws = target if target.is_dir() else target.parent
                while ws != root and not (ws / "workspace.yaml").exists(): ws = ws.parent
                if ws == root:
                    print(f"  {path}: a stock loop, loaded by every workspace that names it; checked via examples/refund-desk"); continue
                target = ws
            r = subprocess.run([str(pact), "check", str(target), "--quiet"], capture_output=True, text=True)
            print(f"  {path}: {'OK' if r.returncode == 0 else 'FAILED'}")
            assert r.returncode == 0, r.stdout + r.stderr
    only = None
    if "--kind" in argv: only = argv[argv.index("--kind")+1]
    if "--table" in argv or only:
        pats.sort(key=lambda p: (p["category"], p["title"]))
        cat = None
        for p in pats:
            k, ps, recipe = R[p["slug"]]
            if only and k != only: continue
            if p["category"] != cat:
                cat = p["category"]; print(f"\n**{cat}**\n\n| Pattern | Kind | Built from | Recipe | Operations | Shipped |\n|---|---|---|---|---|---|")
            ops = ", ".join(f"`{o}`" for o in dict.fromkeys(O[p["slug"]].split()))
            sh = f"`{SHIPPED[p['slug']]}`" if p["slug"] in SHIPPED else ""
            print(f"| {p['title']} | {k} | {ps.replace('+', ' + ')} | {recipe} | {ops} | {sh} |")

if __name__ == "__main__":
    main(sys.argv[1:])
