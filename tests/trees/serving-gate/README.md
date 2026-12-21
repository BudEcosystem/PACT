# serving-gate — the eval gate (docs/101 §7.1, §11 phase 4; docs/102 §6.11)

Laid over a copy of `examples/serving`.

- `bindings/refund-desk.yaml` binds the refund desk's three agents
  (`examples/refund-desk`) to `chat-model-b`, with the digest of the
  workspace, the digest of its suite, its six cases, its bar (`must-pass:
  70%`) and its judge (`graded-by: qwen2.5-14b-instruct`). A test computes
  each from `examples/refund-desk` and holds the values here equal, so they
  cannot drift.
- `deployments/chat-b-pd` is revision **r2** of the worked deployment: the
  same lines with the writers' weights held in `fp8`, so `write-answer` is
  derived `approximate`. Revision **r1**, what runs before it, is
  `examples/serving/deployments/chat-b-pd` itself; the tests compile it and
  store it in an observed state.

r1 → r2 makes work approximate (class U): the gate is the full suite, dark.
The plan is held at its gate, naming `refund-desk`, until a verdict filed
under the computed key says the suite passed. No verdict is committed here:
the tests write `verdicts/<name>.yaml` (simulated runs) with the key they
compute, passed or failed, and with a part changed to see it go stale.

The catalogue checks clean either way (`pact check --deny-warnings`): the
gate is what holds the change, not the checker.
