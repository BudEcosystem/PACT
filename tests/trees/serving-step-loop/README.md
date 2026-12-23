# serving-step-loop — step-loop architectures and L5–L6 (docs/102 §5.4 (2), (3), §7.1 rows L5–L6, §14 row 6)

Laid over a copy of `examples/serving`.

- `engines/step-engine.yaml` is a token engine like `token-engine-b` that
  lists no member kinds under `unit-members:`, no `activations` payload and no
  change `resize` or `resize-unit`: what the two research packages require.
- `deployments/afd-one` uses `afd-split@1` (one unit of an attention member
  and a feed-forward member, activations handed every layer);
  `deployments/experts-elastic` uses `elastic-ep@1` (experts resized while
  the unit serves). Both check, with notes saying what each package waits
  for, and neither is bound.
- `.laid-in/` is not read by `pact check` (a dot-folder). A test lays
  `.laid-in/records/engine-plugins/attend-ffn.yaml` or `elastic-experts.yaml`
  into a copy to list the tokens at `plugin` exposure, and the research gate
  lifts; at an exposure below it (`dev-flag`) it stays shut.
  `.laid-in/rewrites/capture-sizes.yaml` is the L6 capture-size rewrite.
- `.profiles/afd-one.yaml` is what a profiler observed of `afd-one` (`pact ir
  --profile`), and `.profiles/servers.describe.json` what its engine said of
  itself (`--describe`).

The catalogue checks with `--deny-warnings`: what a research package waits
for is a note.
