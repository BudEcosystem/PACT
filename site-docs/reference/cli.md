# Command line

Seven verbs. None of them ever executes author code, and six are
**read-only** — `pact build` is the one that writes, and only into a folder
that is not there yet.

!!! quote "Why the CLI cannot run your agent"
    *"Validation that runs the thing being validated is not validation, it is a
    supply-chain hazard."* Running models is the adapters' job, and the command
    that scores a suite lives there for that reason.

```
pact check    [PATH]  Load the agent tree and report any problems
pact show     [PATH]  Print the loaded document as JSON
pact waits    [PATH]  Print every wait this tree can produce, with the
                      deadline a runtime must set a timer for
pact discover [PATH]  Find every PACT workspace under PATH and print an
                      inventory a runtime can index (no build step)
pact card <agent> [PATH]
                      Print one agent's A2A Agent Card
pact write    [PATH]  Print the workspace as one PACT-language file
pact build <FILE> --to <FOLDER>
                      Write the folder a PACT-language file stands for
pact about            Say which commit this `pact` was built from
pact help             Show this message
```

`PATH` defaults to the current directory.

---

## `pact check`

The one you run constantly.

```console
$ pact check examples/refund-desk
OK — examples/refund-desk loaded cleanly (541 settings).
Egress: `allow-egress: []`, so nothing here may talk to anything outside this box.
```

The second line says where the workspace draws its boundary: which parts of it
may talk to something outside the machine. It is printed after every check that
finds no problems, and it has three forms:

| `workspace.yaml` writes | The line says |
|---|---|
| no `allow-egress:` line | no boundary is drawn, so every part may talk outside |
| `allow-egress: []` | nothing may |
| `allow-egress: [llm, tools]` | only those parts may |

Leaving the line out is a choice an author may make, and it is also what a
forgotten line looks like, so the tool says which one it read. It is not a
warning: it does not count as one and `--deny-warnings` does not fail on it.
`--quiet` leaves it out. An agent checked on its own (`pact check
agents/desk`) is told the boundary of the workspace around it.

Every problem it reports names the file, the line, what is wrong, and a fix you
can type:

```
error: 'model-for-checking' is set, but 'loop' is not.
  fix: Add a line next to it: `loop: ...` — how this agent thinks:
       `pact:loop/standard`, `pact:loop/plan-then-do`, `pact:loop/react`,
       `pact:loop/reflexion`, `pact:loop/tree-of-thought`,
       `pact:loop/answer-more-than-once`, or the name of a shape
       you wrote in `loops/`.
```

## `pact show`

The loaded document as JSON — what every adapter actually receives. Useful for
seeing what the [Expansion Rule](../concepts/expansion-rule.md) produced from
your tree, and what a `based-on:` inherited.

With `--leave-out-broken-agents`, a workspace whose problems all lie in some
agents' own folders (`agents/<key>/…`) is printed without those agents, and
each one left out is named on stderr (`loader/agent-left-out`). Without it, one
problem anywhere exits 1, which is how a session's door and a sealed plan know
a document loads.

## `pact waits`

Every point where a run can stop and wait for a person, with the deadline a
runtime must set a timer for. JSON on stdout, warnings on stderr, so the record
stays machine-readable.

This exists because a wait nobody schedules a timer for is a run that waits
forever — which is exactly as long as one without a deadline waits.

## `pact discover`

Every workspace under a path, as an inventory a runtime can index. No build
step, so a host can find and load agents without executing anything.

Each workspace carries its `digest` (the canonical document's), and each of
its workflows under `workflows` carries two more, the ones a waiting run is
pinned to:

- `doc-digest` moves when anything the workflow's run relies on changes: the
  workflow itself, a workflow it calls, or anything of the workspace outside
  its workflows (tools, agents, programs, policies, settings). An edit to a
  workflow it never reaches, to the owners and release settings, or to the
  eval suite and its cases (they grade a run and govern none), leaves it as
  it was, so a run waiting on this workflow can still be resumed.
- `contract-digest` moves only with what its callers rely on: `accepts:`,
  `answers-with:`, `published-as:`, and each port that answers it with its
  `same-conversation-when:` and `if-still-running:`.

Each workspace also carries `egress`, the same boundary `pact check` states,
for a runtime deciding whether to take the tree: `boundary` is `open` (no
`allow-egress:` line, so everything may talk outside), `closed` (`[]`) or
`listed`, and `allows` is the parts written. An absent line and an empty list
are opposite answers, and `allows` is empty for both: read `boundary`.

A runtime serving a tree that is edited while it runs passes
`--leave-out-broken-agents`, so that one agent's bad edit does not take the
workspace's other agents out of service. A workspace whose problems all lie in
some agents' own folders is then listed without those agents, with
`"left-out": [{ "id": "pact:<key>", "problems": N }]` naming each one, and the
runtime can keep serving the version it last had of them. A problem anywhere
else, or one the workspace still has without them (a teammate naming a
left-out agent), skips the workspace as before.

```console
$ pact discover tests/trees/workflows-16-trial-booking
[{ …, "digest": "sha256:…",
   "workflows": [
     { "name": "parent-contact", "doc-digest": "sha256:…", "contract-digest": "sha256:…" },
     { "name": "trial-booking", "doc-digest": "sha256:…", "contract-digest": "sha256:…" } ] }]
```

## `pact card`

One agent's **A2A Agent Card** — the interoperability protocol Vercel Eve does
not implement at all (`a2a`, `agent-card` and `acp` match zero files in its
source).

```console
$ pact card refund-desk examples/refund-desk
{
  "protocolVersion": "1.0",
  "name": "Refund Desk",
  "description": "Decides whether a customer's refund request should be approved.",
  "skills": [ { "id": "zendesk", "name": "zendesk", … } ]
}
```

An agent's `card:` (P24) is published in the card's own shape: its `skills:` in
place of the ones read off `uses:` and `team:` (`takes:` and `gives:` as
`inputModes` and `outputModes`), `made-by:` as `provider` (`organization`,
`url`), and `documentation:` and `icon:` as `documentationUrl` and `iconUrl`.

```console
$ pact card desk path/to/workspace
{
  "protocolVersion": "1.0",
  "name": "desk",
  "skills": [ { "id": "triage", "name": "Triage a ticket", "tags": ["support"],
                "inputModes": ["text/plain"], "outputModes": ["application/json"], … } ],
  "provider": { "organization": "Example Support", "url": "https://support.example.com" },
  "documentationUrl": "https://support.example.com/desk",
  …
}
```

---

## Scoring an eval suite

Not a CLI verb, deliberately — it runs models:

```bash
./scripts/pact-eval <PATH>
```

`scripts/pact-eval` is a wrapper that finds an interpreter with this adapter's
dependencies. The same thing, spelled out:

```bash
cd adapters/python && uv run python -m pact_adapters.evals <PATH>
```

`pact_adapters.scoring` is where the scoring machinery lives, and it is not the
command — running it directly would load a second copy of every case and verdict
class. It says so if you try.

`pact check` tells you whether a suite is **well-formed**. This tells you whether
it **passes**.

## Options

| Option | Effect |
|---|---|
| `--quiet` | only print problems, not the summary |
| `--json` | the problems as one JSON object, for a program to read: see [Diagnostics as data](#diagnostics-as-data) |
| `--target <table.yaml>` | for `pact check`: what a host keeps of every field the tree writes, against the host's own table: see [What a host keeps](#what-a-host-keeps) |
| `--deny-warnings` | fail on a warning as well as on a problem |
| `--leave-out-broken-agents` | for `show` and `discover`: serve the agents whose own folders are clean |
| `--unsafe-spec` | validate against `$PACT_SPEC` instead of the compiled-in specification. Development builds only, and the source is named on every run that uses it |

## Diagnostics as data

A program that stands between an author and PACT — a product that shows the
problems in its own screens, blocks on an error, and marks the agent each one is
about — reads them with `--json`, never by parsing the text. The text is written
for a person and its sentences are reworded whenever one reads badly; the `rule`
is the stable part, and here it is a field of its own.

`pact check --json PATH` prints one object on stdout, in place of its report:

```json
{
  "diagnostics": [
    {
      "severity": "error",
      "rule": "schema/unknown-field",
      "message": "'descriptoin' is not something an agent can have.",
      "fix": "Did you mean 'description'? …",
      "file": "agents/fraud-checker/agent.yaml",
      "line": 2,
      "column": 1,
      "related": [{ "message": "…", "file": "…", "line": 1, "column": 1 }],
      "agent": "fraud-checker"
    }
  ],
  "errors": 1,
  "warnings": 0,
  "notes": 1,
  "egress": null,
  "root": "/abs/path/to/the/workspace"
}
```

| Key | Means |
|---|---|
| `severity` | `error` (nothing will run), `warning` or `note` |
| `rule` | the stable rule id, the same one the text prints after `rule:` |
| `message`, `fix` | the same sentences the text prints |
| `file` | relative to `root` when inside it (`.` for `root` itself); otherwise as read — `the command line` for a mistake in the command |
| `line`, `column` | 1-based; both `null` when `file` is a folder, which has no lines |
| `related` | the other places the text prints as `note:` lines, each `{message, file, line, column}` |
| `agent` | the key under `agents:` of the agent the diagnostic is about — anything in `agents/<key>/` or `agents/<key>.yaml`, or inside an agent written inline — else `null`. A problem in a tool, a policy or a port is about no one agent |
| `errors`, `warnings`, `notes` | how many of each, as whole numbers |
| `egress` | the boundary `pact check` states in words, `{"boundary": "open" \| "closed" \| "listed", "allows": [...]}`, for a workspace with no errors; else `null` |
| `root` | the absolute folder `file` is relative to: the folder checked, or the workspace around an agent checked on its own |

`show`, `waits` and `discover` take `--json` too. Their stdout does not change at
all — the document, the waits, the inventory — and their diagnostics go to
stderr as one object of the same shape, every time, empty or not. `egress` is
`null` there: the document on stdout says it already. `discover` reads several
workspaces, so its object adds `skipped: [{root, because}]` for each one it
could not list, carries the diagnostics of a skipped workspace as well (the text
only counts them), and makes every `file` relative to the folder it was given.

The exit code is the same with `--json` as without: 0, 1 when the tree has
problems (or warnings, under `--deny-warnings`), 2 when the command was not
understood or read nothing. With `--json` even that last case is an object, with
one `cli/…` error in it.

`pact-import --json` (the Python adapters' importer) reports what did not come
across in the same shape on stdout: `import/left-out-with-no-note` (error),
`import/cannot-come-across` and `import/not-understood` (warnings) and
`import/still-to-write` (notes), with the source file and the line each key is
on, the agent it wrote as `agent`, and `written` (with `--out`) or `imported`
(without) beside them.

## What a host keeps

A host that imports PACT into its own records keeps some fields as written,
builds others out of its own parts, and has nothing for the rest. It knows which
is which. What it cannot know by itself is which fields one tree **wrote** — and
on the day PACT gains a field its table has never heard of, a tree that writes it
would lose it with nothing said. So the host hands over its table:

```console
$ pact check --target host-table.yaml --json examples/refund-desk
```

**The table** is the shape of `adapters/python/src/pact_adapters/pydantic_ai_registry.yaml`:

```yaml
host-table: "1"            # anything at the top beside `fields:` is the host's own
fields:
  agent.instructions: {outcome: mapped, how: the system prompt, holes as Jinja}
  agent.limits:       {outcome: loss, how: no ceilings, review: Can't convert}
  port.through:       {outcome: mapped, how: the provider}
  agent.x-myhost:     {outcome: carried, how: read back as written}
```

- One row per `<group>.<field>` of `spec/schema.yaml` (`<group>.x-<name>` for an
  extension key). The rows sit under a top-level `fields:`; with no `fields:`,
  the top level is the rows.
- `outcome:` is `carried` (kept as written), `mapped` (built from the host's own
  parts) or `loss` (the host has nothing for it). Anything else is refused
  (`target/not-an-outcome`, an error).
- `how:` is the host's words for what happens; `construct:` is read where `how:`
  is not written. Every other key of a row is the host's own and comes back, as
  written, under `row` on each entry the row decides.
- A row naming no field PACT has is said once (`target/a-row-for-nothing`, a
  note) and decides nothing.

**The walk** goes through the loaded document the way the schema does, from the
top, and lists every field written, in document order. It goes into a field's
value only when its row keeps it (`carried` or `mapped`): a lost field is lost
whole, and nothing written inside it is listed again. So `workspace.agents`,
`workspace.tools` and the other collections need rows of their own, and a host
that keeps an agent's `limits:` needs rows for the `limits.*` fields it keeps.

**The report** is `target` in the `--json` object (without `--json`, a summary in
words follows the check):

```json
"target": {
  "table": "host-table.yaml",
  "agents": {
    "refund-desk": {
      "carried": [{ "field": "agent.description", "path": "agents.refund-desk.description",
                    "file": "agents/refund-desk/agent.yaml", "line": 2, "column": 1,
                    "how": "the description", "row": {} }],
      "mapped": [ … ],
      "lost":   [{ "field": "agent.limits", "path": "agents.refund-desk.limits",
                   "file": "agents/refund-desk/limits.yaml", "line": 1, "column": 1,
                   "how": "no ceilings", "row": { "review": "Can't convert" } }]
    }
  },
  "workspace": { "carried": [ … ], "mapped": [ … ], "lost": [ … ] },
  "silent_losses": [{ "field": "port.through", "path": "ports.slack.through",
                      "file": "ports/slack.yaml", "line": 3, "column": 1,
                      "agents": ["refund-desk"] }]
}
```

- `path` is where the field is in `pact show`'s document: keys joined by `.`,
  list items as `[i]`. `file`, `line` and `column` are where it is written,
  relative to `root` as the diagnostics are.
- An entry is under every agent it is about: the agent it is written in, or
  every agent that reaches the entry it is written in — what the agent names
  through any `names:` line (`uses:`, `policy:`, `interceptors:`,
  `context-policy:`, …), followed on into what those name (a tool's `connect:`,
  a rule's `question:`), plus every entry that `applies-to: every-agent` and every
  port whose `answers:` is the agent. A teammate is never reached this way: its
  fields are under its own key. What no agent reaches — the workspace's own
  lines, `redaction.yaml`, `learning.yaml`, the eval suite — is under `workspace`.
- `silent_losses` lists each written field the table does not mention once,
  with `agents` (the agents it is about; empty for the workspace's). A host's
  contract test asserts it is empty, so a new PACT field fails the test instead
  of being dropped.

A silent loss is a finding about the host, not a problem in the tree: it is not a
diagnostic and does not change the exit code. A problem in the table is, and
does. Checked on its own (`pact check --target t.yaml agents/desk`), an agent is
reported with the whole workspace around it, since that is what a host imports.

## `pact write`

The workspace at `PATH`, as one file in the [PACT language](../guide/the-pact-language.md).
The text goes to stdout and nothing is written anywhere. Settings that are
files — a knowledge set's documents, a skill's scripts — are named on stderr
and left where they are.

## `pact build`

The folder of YAML and Markdown that a `.pact` file stands for, written into
`--to <folder>`, which must not exist yet or must be empty. What was written is
read back and compared with the file before the command says it is done.

---

## `pact about`

Says what this binary is, in three lines a script can read.

```console
$ pact about
version: 0.1.0
commit: 63a048bbbc5279feefcac453d38a8582090b29db
uncommitted: no
```

| Line | Means |
|---|---|
| `version:` | the release this `pact` says it is |
| `commit:` | the commit the binary was built from, or `unknown` when it was built with no repository around it (a source archive) |
| `uncommitted:` | `no`, `yes` or `unknown`: whether anything the binary is built from — the crates, the specification, the model catalogue, the manifests — differed from that commit when it was built |

Both are fixed when the binary is compiled. They describe the binary, not the
folder you run it in.

**What it is for.** A runtime that pins PACT by commit runs whatever `pact` it
finds on the machine. Checking the source beside it does not check the binary:
one built from an edited checkout, or left over from another commit, looks the
same from outside. A pin check compares `commit:` with its pin and refuses
anything but `uncommitted: no`.
