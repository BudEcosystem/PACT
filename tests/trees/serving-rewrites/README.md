# serving-rewrites — rewrites as data (docs/102 §7.5; phases 5-6, S3)

Laid over a copy of `examples/serving`. It checks clean
(`pact check --deny-warnings`).

- `rewrites/decode-to-wide-ep.yaml` and `rewrites/capture-graphs.yaml` are
  the worked catalogue's two rewrites, each with the `fixtures:` line this
  tree adds (a test holds every other line equal to the worked copy).
- `deployments/moe-narrow` is what `decode-to-wide-ep` finds: moe-model-a's
  answers written on a pool of eight devices split by tensor, no package
  used. `deployments/moe-wide` is what its patch must leave: the same
  deployment using `wide-ep@1`.
- `deployments/chat-b-graphs` is what `capture-graphs` must leave of the
  worked `chat-b-pd`: its writing pool replaying captured graphs.
- `rewrites/pin-experts.yaml` is `status: research`: it checks and
  is never enumerated.

The edge cases are written by the tests into a copy, one change each:

| Edge case | Rule or outcome | Test |
|---|---|---|
| a match that names only an operation (a level does not narrow) | `serving/a-rewrite-that-matches-everything` | `a_rewrite_that_matches_everything_is_refused` |
| a patch that is missing or empty | `serving/an-ir-only-rewrite`; `pact_ir::rewrite::records` leaves it out | `an_ir_only_rewrite_is_refused` |
| `bind:x*2`, `bind:` of an unbound name, `fact.x+1` as a bound name, `2*bind:x` | `serving/a-bind-that-is-not-a-name` | `a_bind_is_a_name_never_arithmetic` |
| no condition; a measured value with no window, a percentile with no `at`, `present: no` on a measured value, an expression as a value | `serving/a-rewrite-condition-that-is-not-one-atom` | `a_rewrite_record_is_checked` |
| an operation, a plugin name, a record or a fixture that names nothing | `serving/a-name-for-nothing` | `a_rewrite_record_is_checked` |
| a deployment field no deployment has; a binding line beyond `served-as`; a host-only field in a workspace | `serving/a-rewrite-patch-outside-its-target` | `a_rewrite_record_is_checked` |
| a measured value that is missing, `null`, of another window, quantile or revision, or of an unlocked deployment | unknown, never holds: no candidate | `applies_when_never_passes_an_unknown_value` |
| a rewrite that matches no node | no candidate | `a_rewrite_that_matches_nothing_proposes_nothing` |
| a patch onto a deployment, record or binding the catalogue does not hold | `ir/a-patch-whose-target-is-not-there` | `rewrite_apply` |

Every figure is illustrative.
