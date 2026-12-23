# serving-ir-agent — the optimiser IR's upper levels (docs/102 §7.1 rows L0 and L1, §7.3)

A host's catalogue of its own (not laid over `examples/serving`), with the
workspace it serves beside it. Every name is neutral and every figure
illustrative.

- `desk/` is the workspace: a `solver` that answers three times (its loop's
  `attempt` stage forks, `at-most: 3`) on `text-model-a`, a `helper` that
  looks the records up on `text-model-b`, one tool and one workflow that asks
  both at once. `.pactignore` keeps it, and its trace `desk-run.json`, out of
  the catalogue; `pact check desk --deny-warnings` checks it on its own.
- `deployments/tries-a` serves `text-model-a`: the input read on one pool
  and handed over a link class of the cluster, three attempts started
  together on the other and joined, and the start of each prompt kept on the
  writers' devices and found again by its prefix (the prompt-cache edge's
  other end). `measurements/tries-a.yaml` measured it at the 95th
  percentile; the cluster records each device's price and power.
- `deployments/plain-b` serves `text-model-b`, so the helper's call is a
  call `tries-a` does not serve.
- `bindings/desk.yaml` binds both agents. `digest:` is the desk as it is now
  (a test holds it equal); the solver's `served-as` was agreed against an
  older desk, so the IR refuses the reference
  (`ir/a-reference-whose-workspace-moved`) and the solver runs its own loop.
  A test writes the desk's digest into `workspace-digest` to see the loop
  lowered onto `tries-a`'s fork.

The catalogue checks clean (`pact check --deny-warnings`): a moved
reference is the IR's to refuse, not the checker's.
