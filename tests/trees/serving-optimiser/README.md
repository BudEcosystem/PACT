# serving-optimiser — the optimiser interface (docs/102 §7.5, §15 tests 37–38)

Laid over a copy of `examples/serving` (phases 5-6, slice S4).

- `deployments/tuned-chat` is chat-a's shape with values the optimiser may
  move on its own and one it may not:
  - `replicas.pools.together.at-least` and `.at-most` are **tuned** within
    `[1, 3]` and `[2, 8]` — counts, so a patch inside the range needs no gate
    and lands on its base; two such patches on one base merge;
  - `pools.together.settings.batch.max-running` is **tuned** within
    `[32, 256]` — a setting the work's numerics read, so a patch lands only
    once a passing verdict covers the patched revision;
  - `route.admits.memory-under` is **free** within 5% of the best plan for
    `first-reply-within` — it lands on its own only when a named predictor
    says that promise stays within the margin;
  - `pools.together.models` is decided by nobody: any change goes to its
    owner, after the full suite, dark.
  - `revision.worth-it-over: 0.1`: a proposal predicted to save less than a
    tenth of what is minimised is not put to its owner.
- `rewrites/` holds one rewrite per case: `raise-the-ceiling` and
  `keep-a-floor` (tuned counts, `exact`), `bigger-batches` (a tuned setting,
  `refines-within`), `another-model` (`models`, `approximate`),
  `looser-admission` (the free value, `exact`) and `quicker-picker` (a record
  patch into `records/scorers/load`, the platform team's).
- `observed/busy.yaml` holds the metrics every rewrite's condition reads. A
  metric is of one revision, whose label moves with the specification, so
  the tests write `REVISION` over with the one they compute.
- `ledgers/turned-down-once.yaml` is a ledger in the format
  `pact_ir::optimise::read_ledger` reads; the tests write its `BASE` and
  `PATCH` over with a proposal's.

`observed/` and `ledgers/` are run-time state beside the catalogue, not of it
(`.pactignore`). No verdict is committed: a verdict is filed under the patched
revision's key, which moves with the specification, so the tests write one.

A binding patch (L0, the pushdown opt-in) needs a workspace bound through
`served-as`; the binding and workspace targets are measured with candidates
made by hand (`each_level_proposes_into_its_own_target`).

The catalogue checks clean (`pact check --deny-warnings`).
