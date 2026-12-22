"""Every field the schema accepts is read by something, or is declared delegated.

Four mechanisms have shipped built, tested and unreachable — interceptors (a
chain built empty), context-policy (resolved, never consulted), the model pin
(parsed, never used) and the team budget (a parameter no caller supplied). Each
was found one at a time, after the fact, by an adversarial pass. A fifth,
`survives-shortening:`, was found by the audit this test comes from.

The pattern is always the same and it always passes review: the mechanism is
correct, its tests construct its object directly, and nothing on the authored
path ever builds one. A test that constructs the object proves the object works
and says nothing about whether the author's line reaches it.

This is the instrument instead of the vigilance. A field an author can write and
no runtime reads is either a defect or a delegation, and delegation has to be
said out loud.
"""

from __future__ import annotations

import re
import sys
from functools import lru_cache
from pathlib import Path

import pytest
import yaml

sys.path.insert(0, str(Path(__file__).resolve().parent))

from host_only_register import HOW_MANY, PASSED_ON, carriers, not_carried, what_is_wrong  # noqa: E402
from schema_groups import held, host_only_groups  # noqa: E402
from shipping_code import holds, literals_of  # noqa: E402

REPO = Path(__file__).resolve().parents[3]
SRC = REPO / "adapters/python/src/pact_adapters"
TS = REPO / "adapters/typescript/src"
CRATES = REPO / "crates"

SCHEMA = yaml.safe_load((REPO / "spec/schema.yaml").read_text())["groups"]


def _shipping_files() -> list[Path]:
    """Everything that could legitimately read an authored field.

    A file under a `tests/` directory is excluded, not only one whose *name*
    contains "test". The old rule kept 56 of 139 files — a fixture that writes a
    field is not a runtime that reads it, and counting fixtures is how a dead
    field looks alive.
    """
    out = []
    for root, glob in ((SRC, "*.py"), (TS, "*.ts"), (CRATES, "*.rs")):
        for p in root.rglob(glob):
            if "test" in p.name or ".venv" in p.parts or "tests" in p.parts:
                continue
            out.append(p)
    return out


def _identifiers_only(text: str, suffix: str) -> str:
    """The same file with every comment and every string literal removed.

    This is the half of the corpus where an identifier means an identifier. It
    exists because English is not evidence: `callable.rs` contains the sentence
    "so the first thing this agent tries to do fails before a word is written",
    and that sentence alone was enough to report the field `tries:` as read.
    """
    if suffix == ".py":
        text = re.sub(r"#.*", "", text)
        text = re.sub(r'"""(?:.|\n)*?"""', '""', text)
        text = re.sub(r"'''(?:.|\n)*?'''", "''", text)
        text = re.sub(r'"(?:[^"\\\n]|\\.)*"', '""', text)
        text = re.sub(r"'(?:[^'\\\n]|\\.)*'", "''", text)
        return text
    text = re.sub(r"//.*", "", text)
    text = re.sub(r"/\*(?:.|\n)*?\*/", "", text)
    if suffix == ".rs":
        text = re.sub(r'r#"(?:.|\n)*?"#', '""', text)
        # Rust string literals span lines, and the two names this rule was
        # written for were both matched in the TAIL of a multi-line one.
        return re.sub(r'"(?:[^"\\]|\\(?:.|\n))*"', '""', text)
    text = re.sub(r"`(?:[^`\\]|\\(?:.|\n))*`", "``", text)
    text = re.sub(r'"(?:[^"\\\n]|\\.)*"', '""', text)
    return re.sub(r"'(?:[^'\\\n]|\\.)*'", "''", text)


def sources() -> str:
    """Every shipping file, whole. Where a key lookup lives."""
    return "\n".join(p.read_text(errors="ignore") for p in _shipping_files())


def identifiers() -> str:
    """Every shipping file with prose removed. Where an identifier lives."""
    return "\n".join(
        _identifiers_only(p.read_text(errors="ignore"), p.suffix)
        for p in _shipping_files()
    )


#: Fields no runtime reads, on purpose, each with the reason.
#:
#: This list is the point of the test. Adding to it is cheap and must therefore
#: be deliberate: a line here is a claim that the field is somebody else's job,
#: and it is reviewable precisely because it is written down rather than being
#: the silent default.
DELEGATED: dict[str, str] = {
    # Read by the loader and the CLI in Rust, never by a Python runtime.
    "workspace.workspace-id": "identity, used by the host's registry",
    "workspace.owner": "governance metadata for a reviewer, not the run",
    # `workspace.profile` was here, delegated on the grounds that it "selects
    # defaults at check time". Nothing in the CLI reads it — `grep -rn profile
    # crates/` returns nothing. It is a KNOWN_GAP, not a delegation, and this
    # entry is the exact failure this file exists to prevent, one level up: a
    # claim that somebody else does it, believed because it was written down.
    # Documentation-shaped: they exist to be read by a person.
    "agent.description": "read by a person and by `pact card`",
    "tool.description": "shown to the model through the tool definition",
    "action.description": "shown to the model",
    "skill.description": "shown to the model",
    "skill.costs-about": "an estimate for a reviewer deciding whether to load it",
    # A carried program (P6). PACT DECLARES what the locked room needs to know
    # and the host RUNS it — the §4 split, and the same one `mcp-server` already
    # has: nothing in this distribution opens a body, so nothing in this
    # distribution reads the words that say how to run one.
    #
    # `program.engine` and `resource.engines` are NOT here, and the difference is
    # the point: the checker holds them against each other
    # (`crates/pact-loader/src/programs.rs`), because a program written for a
    # kind no locked room here hosts is an arrangement that can never work, and
    # that is knowable from the tree alone.
    "program.determinism": (
        "§4 row: whether an answer may be replayed rather than asked again is the "
        "executor's to honour — PACT records it so a resumed run does not re-charge "
        "work it could reuse, or reuse work it may not"
    ),
    "program.fuel": (
        "§4 row: the locked room meters the run. PACT declares the ceiling so a "
        "reviewer can read it and both ports report the same one"
    ),
    "program-fuel.instructions-at-most": (
        "§4 row: counted by the engine, which is the only thing that can count it — "
        "and the one ceiling that still bites when a program has no network and no clock"
    ),
    "program-fuel.memory-at-most": (
        "§4 row: the locked room holds it; a run that cannot be given the room it "
        "declared is refused there rather than trimmed here"
    ),
    # Named in `docs/50-NOT-COPIED.md` §4 — PACT declares, the host executes.
    "port.who-can-reach-it": "§4 row: 'Seven ways of verifying a caller' — the host does the checking",
    "port.same-conversation-when": "§4 ports row: what makes two messages one conversation is the connector's",
    "state.never-from": "§4 row: the store refuses a write from a source this names",
    "state.shaped-like": "§4 row: the store holds the shape; PACT records what it must be",
    "state.starts-as": "§4 row: the store supplies the first value",
    # Catalogue provenance: it exists so a person can audit where a figure came
    # from. Nothing at run time should behave differently because of it.
    "provenance.recorded-by": "who wrote the figure down, for a reviewer",
    "provenance.contamination": "a caveat on a benchmark figure, for a reviewer",
    # ---- Surfaced when this file stopped counting its own prose as a reader. ----
    #
    # None of the six below is new: each has been unread for as long as it has
    # existed, and each was reported as read because its name occurs in an
    # English sentence somewhere in the tree. They are written down here in the
    # same change that stops the mis-reporting, which is the rule this file
    # states for itself — closing a gap and updating the register are one edit.
    "figure.provenance": (
        "where a catalogue figure came from, for a reviewer. `resolve.py::_window` "
        "refuses a bare integer but reads only `value:` from the block, so the "
        "sub-fields below reach no run"
    ),
    "provenance.as-of": "when the figure was last confirmed, for a reviewer",
    # `port.same-conversation-when` above is delegated on exactly this ground.
    "port.through": (
        "§4 ports row: which connected system carries the traffic is the host's "
        "connector inventory, not something the portable folder can resolve"
    ),
    # `resource.auth` was here, delegated on the ground that "there is nothing
    # here for a run to read". Half of that is still true and the half that
    # mattered was wrong: the host resolves the reference, and something on this
    # side has to CARRY the reference to it. `ir._resource` reads
    # `auth.by-reference` into `ResourceSpec.auth_by_reference`, so a bridge can
    # hand the name back to the platform that published it. The credential
    # itself still never crosses — that is the §4 delegation, and it is a
    # statement about the VALUE, not about the field.
    # The three `state.*` rows above (`never-from`, `shaped-like`, `starts-as`)
    # are delegated to the store. These two are the same delegation: retention
    # is enforced where the data lives.
    "state.lasts": "§4 row: how long a value survives is the store's to enforce",
    "state.forget-after": (
        "§4 row: the store discards it on this schedule. A retention promise "
        "PACT records and something else keeps"
    ),
    # 96 §A7. Kept by what stores the documents: PACT builds no index, and the
    # host's document store sizes one from the embedder's own count.
    "model-can.dimensions": "the host's document store sizes its index from it",
    # Two facts a host records about its own machines and engines.
    "probed.probed-at": (
        "when the machines were last looked at, for a reviewer deciding whether to look "
        "again — the same thing `provenance.as-of` is for a figure"
    ),
    "work-kind-token.at-once-per-process": (
        "for the person who sizes a pool: how many calls the engine takes at once. PACT "
        "sizes from what was measured (`driven-at-concurrency`), not from this figure"
    ),
}

#: Fields that SHOULD be read and are not. Each is a defect, not a delegation.
#:
#: This list may only shrink. `test_known_gaps_only_shrink` fails when a field
#: here gains a reader, so closing a gap forces the register to be updated in
#: the same change — which is the failure mode `docs/70-PRODUCTION-GAP-REGISTER.md`
#: exists to prevent for itself.
KNOWN_GAPS: dict[str, str] = {
    # EMPTY. The last entry was `workspace.profile`, and it left for a reason
    # worth stating rather than by being fixed: `pact check` now reads it, to
    # warn `loader/profile-selects-nothing` — an author writing
    # `profile: production` is told it changes nothing. By this file's own rule
    # that is a reader, and the rule is right: the field is no longer silent.
    #
    # What remains is NOT "nothing reads it". It is that no profile mechanism
    # exists at all, which is AC-7.2 and lives in the register. A gap that has
    # changed shape belongs where its new shape is described, not here under an
    # old name.
}


def reader_exists(field: str, body: str, code: str | None = None) -> bool:
    """Is this field name read anywhere outside a test?

    Two ways, and each is checked in the half of the corpus where it can mean
    something:

    * **as a key** — the authored spelling in quotes, `"forget-after"`, which is
      how a loader looks a YAML key up. Searched in the WHOLE file, because a
      key lookup is a string literal by nature.
    * **as an identifier** — the snake_case form as a whole word, which is how a
      deserialised struct field is then used. Searched only in the corpus with
      comments and string literals removed.

    The rule this replaces had two more patterns, `` `field` `` and `" field"`,
    and both matched English. Measured against the shipping corpus, they lit
    `tries`, `knowledge`, `documents`, `claim` and `owner` — five names nothing
    reads — from sentences like `callable.rs`'s "the first thing this agent
    tries to do fails". A test that treats its own prose as evidence reports
    every field as read, which is the one answer it must never be able to give.

    **The limit, stated rather than discovered later.** A one-word field whose
    snake form is an ordinary identifier can still be lit by an unrelated use:
    `prompt` is matched by `lambda prompt:` in `optimising.py`. Hyphenated names
    are safe, because no code writes `forget_after` by accident. The residue is
    small and it is the direction that over-reports rather than under-reports.
    """
    if f'"{field}"' in body or f"'{field}'" in body:
        return True
    snake = field.replace("-", "_")
    return re.search(rf"\b{re.escape(snake)}\b", code if code is not None else body) is not None


#: A string that is nothing but a dotted path of field names, `"retries.after-first-word"`.
#: No spaces, no `{}`, so neither a sentence nor the address in a message is one.
_A_PATH = re.compile(r"[a-z0-9*][a-z0-9*-]*(?:\.[a-z0-9*][a-z0-9*-]*)+")
_A_FILE = re.compile(r"\.(?:ya?ml|json|md|py|rs|ts|mts|js|pact|toml|txt)$")


def paths_in(text: str, suffix: str) -> set[str]:
    """The dotted paths a file's code writes as strings. Comments and test modules are not code."""
    return {s for s in literals_of(text, suffix) if _A_PATH.fullmatch(s) and not _A_FILE.search(s)}


def read_in_a_path(kind: str, field: str, paths: set[str]) -> bool:
    """Is `kind.field` a step of one of these paths — THIS field, not one of the same name?

    `at(node, "retries.after-first-word")` reads `caller-retries.after-first-word`
    without the name ever standing alone in quotes. The step counts only when a
    neighbour says whose it is, by the schema: the step before is a field that
    holds `kind`, or the step after is a field of what this one holds.
    """
    holders = {f for body in SCHEMA.values() for f, s in (body.get("fields") or {}).items()
               if kind in held(s.get("type"))}
    below = {f for g in held(SCHEMA[kind]["fields"][field].get("type")) for f in SCHEMA[g].get("fields") or {}}
    for path in paths:
        steps = [s for s in path.split(".") if s != "*"]
        for i, step in enumerate(steps):
            if step == field and ((i and steps[i - 1] in holders) or (i + 1 < len(steps) and steps[i + 1] in below)):
                return True
    return False


#: The groups whose fields ARE the closed list `&quantities`, and the line that
#: takes each from the document. Their fields are walked by that list
#: (`serving::quantities`), so no source spells one out, and a source that does
#: (`"characters"` in the price code) says nothing about the other groups.
WALKED_BY_THE_LIST: dict[str, tuple[str, str]] = {
    "quantities": ("crates/pact-loader/src/serving/load.rs", "let vocabulary = quantities(cat.schema);"),
    "quantity-counts": ("crates/pact-loader/src/serving/load.rs", 'd.token.node.get("per-call-at-most")'),
    "quantity-rates": ("crates/pact-loader/src/serving/load.rs", 'node.get("promises").and_then(|p| p.get("rate-at-least"))'),
    "quantity-prices": ("crates/pact-control/src/figures/bill.rs", 'let per = cost.get("per");'),
}
THE_LIST = ("crates/pact-loader/src/serving/mod.rs", 'choices_of(schema, "work-kind-token", "sized-by")')


def walked_by_the_list(kind: str) -> bool:
    """Whether the group's fields are exactly the list, in its order, and the code walks it."""
    listed = [str(c) for c in SCHEMA["work-kind-token"]["fields"]["sized-by"]["choices"]]
    return list(SCHEMA[kind].get("fields") or {}) == listed and holds(*THE_LIST) and holds(*WALKED_BY_THE_LIST[kind])


@lru_cache(maxsize=1)
def paths() -> set[str]:
    return {p for f in _shipping_files() for p in paths_in(f.read_text(errors="ignore"), f.suffix)}


def is_read(kind: str, field: str) -> bool:
    """Is this field read, by the strongest evidence there is for the group it is in?"""
    if kind in WALKED_BY_THE_LIST:
        return walked_by_the_list(kind)
    return reader_exists(field, *corpus()) or read_in_a_path(kind, field, paths())


@lru_cache(maxsize=1)
def corpus() -> tuple[str, str]:
    """Both halves, built once. Eight tests ask for them."""
    return sources(), identifiers()


def fields_of(kind: str) -> list[str]:
    return sorted((SCHEMA.get(kind, {}).get("fields") or {}).keys())


ALL = [(k, f) for k in sorted(SCHEMA) for f in fields_of(k)]


def test_the_schema_has_fields_to_check() -> None:
    assert len(ALL) > 200, f"only {len(ALL)} fields found — the schema did not load"


def test_every_authored_field_is_read_by_something_or_declared_delegated() -> None:
    """The whole test.

    A field an author can write, that nothing reads and nobody declared
    delegated, is a promise the format cannot keep.
    """
    orphans = [
        f"{kind}.{field}"
        for kind, field in ALL
        if f"{kind}.{field}" not in DELEGATED
        and f"{kind}.{field}" not in KNOWN_GAPS
        and f"{kind}.{field}" not in PASSED_ON
        and not is_read(kind, field)
    ]
    assert not orphans, (
        f"{len(orphans)} field(s) an author can write are read by no runtime and "
        f"are neither declared delegated nor a known gap:\n  "
        + "\n  ".join(orphans)
        + "\n\nEither wire it, delete it, or add it to DELEGATED with the reason "
        "somebody else does it. A field with no reader is the defect this "
        "project has shipped five times."
    )


@pytest.mark.parametrize("kind", ["agent", "tool", "policy", "interceptor", "state"])
def test_the_kinds_that_carry_behaviour_are_fully_read(kind: str) -> None:
    """The kinds where an unread field is most costly, checked one by one so a
    failure names which kind rather than handing back a list of forty."""
    orphans = [
        f for f in fields_of(kind)
        if f"{kind}.{f}" not in DELEGATED
        and f"{kind}.{f}" not in KNOWN_GAPS
        and not is_read(kind, f)
    ]
    assert not orphans, f"`{kind}` has unread fields: {orphans}"


def test_delegated_is_not_a_dumping_ground() -> None:
    """Every delegation carries a reason, and the list stays small enough to
    read. A long list of 'somebody else does it' is how the check stops
    meaning anything."""
    assert len(DELEGATED) < 30, (
        f"{len(DELEGATED)} delegations — this list is becoming the exception "
        f"that swallows the rule"
    )
    for field, reason in DELEGATED.items():
        assert len(reason) > 15, f"`{field}` is delegated with no real reason: {reason!r}"
        assert "." in field, f"`{field}` should be spelled `kind.field`"


def test_a_field_named_only_in_a_sentence_the_checker_prints_is_not_a_field_anything_reads() -> None:
    """The instrument's own honesty, checked on a corpus this test controls.

    Every form below names `forget-after` and none of them reads it. Before the
    rule was repaired, the last four all counted, and the whole point of this
    file — that a field with no reader is found rather than assumed — held only
    for names that never appear in an English sentence.

    **The mutation:** put `f" {snake}"` back among the patterns in
    `reader_exists`. The `rust_diagnostic` and `python_docstring` cases go
    green-when-they-should-be-red and this test fails.
    """
    prose = {
        "rust_comment": "// The `forget-after` line is the store's to honour.\n",
        "rust_diagnostic": 'let m = "nothing says when to forget_after this run";\n',
        "python_docstring": '"""Whether a value has a forget_after schedule."""\n',
        "markdown_in_comment": "/// See `forget-after` in docs/50-NOT-COPIED.md\n",
        # The shape that actually caused this. `callable.rs:159` is the TAIL of
        # a Rust string literal opened two lines earlier, and a stripper that
        # stops at a newline leaves the tail behind as if it were code. This is
        # what reported `tries:` and `documents:` as read.
        "rust_multiline_string": (
            'let m = format!(\n'
            '    "{name} names a tool that is not here,\n'
            '     so nothing says when to forget_after this run finishes."\n'
            ');\n'
        ),
    }
    for name, text in prose.items():
        suffix = ".py" if name.startswith("python") else ".rs"
        # Both halves, exactly as `corpus()` supplies them: the prose reaches
        # `body` whole, and only the stripped half reaches `code`. Passing an
        # empty `body` here would make this test unable to fail, which is the
        # first thing the mutation caught.
        assert not reader_exists("forget-after", text, _identifiers_only(text, suffix)), (
            f"`{name}` mentions the field and does not read it, but the rule "
            f"counted it. Prose is not a reader."
        )

    reading = {
        "rust_key_lookup": ('doc.get("forget-after")', ".rs"),
        "python_attribute": ("if spec.forget_after is not None:", ".py"),
        "rust_binding": ("let forget_after = block.remove(&k);", ".rs"),
        "serde_rename": ('#[serde(rename = "forget-after")]', ".rs"),
    }
    for name, (text, suffix) in reading.items():
        assert reader_exists("forget-after", text, _identifiers_only(text, suffix)), (
            f"`{name}` genuinely reads the field and the rule missed it. "
            f"Tightening must not cost a real reader."
        )


def test_a_step_of_a_dotted_path_is_a_reader_and_a_sentence_about_it_is_not() -> None:
    """The second kind of evidence, on text this test controls.

    **Measured:** counting any quoted string that merely CONTAINS the path, or
    leaving comments in, turns the first loop red.
    """
    path = "retries.after-first-word"
    says_nothing = {
        "a comment": (f'// reads "{path}" from the class\n', ".rs"),
        "a doc comment": (f'/// `"{path}"`\nfn f() {{}}\n', ".rs"),
        "a python comment": (f'# "{path}"\n', ".py"),
        "a sentence": (f'let m = "Write `{path}` as yes or no.";', ".rs"),
        "a docstring": (f'"""The class says {path}."""', ".py"),
        "the address in a message": (f'format!("callers.{{name}}.{path}")', ".rs"),
        "a test module": (f'fn f() {{}}\n#[cfg(test)]\nmod tests {{ const P: &str = "{path}"; }}', ".rs"),
        "a file": ('open("retries.after-first-word.yaml")', ".py"),
        # A path of somebody else's field of the same name.
        "another group's": ('at(node, "elsewhere.after-first-word")', ".rs"),
    }
    for what, (text, suffix) in says_nothing.items():
        assert not read_in_a_path("caller-retries", "after-first-word", paths_in(text, suffix)), what

    for text, suffix in ((f'at(node, "{path}")', ".rs"), (f"at(node, '{path}')", ".py"), (f'at(node, "{path}")', ".ts"),
                         (f'let u = "https://x"; at(node, "callers.*.{path}")', ".rs")):
        assert read_in_a_path("caller-retries", "after-first-word", paths_in(text, suffix)), text
    # The step after can say whose it is as well as the step before.
    assert read_in_a_path("replica-bounds", "settles-for", {"settles-for.up"})
    assert not read_in_a_path("replica-bounds", "settles-for", {"settles-for.sideways"})


def test_the_quantity_groups_are_the_list_and_something_walks_it(monkeypatch: pytest.MonkeyPatch) -> None:
    """A seventeenth quantity in one group, and not in the list, is a field nothing reads."""
    for kind in WALKED_BY_THE_LIST:
        assert walked_by_the_list(kind), f"`{kind}` is not walked by `&quantities` any more"
        extra = {**SCHEMA[kind], "fields": {**SCHEMA[kind]["fields"], "invented": {"type": "text"}}}
        monkeypatch.setitem(SCHEMA, kind, extra)
        assert not walked_by_the_list(kind)


def test_the_host_only_register_is_true_and_only_shrinks() -> None:
    """Each line says who acts on the word and how it gets to them, and both are checked here."""
    assert len(PASSED_ON) == HOW_MANY, (
        f"{len(PASSED_ON)} lines and HOW_MANY says {HOW_MANY}. If one was wired, lower the number; "
        "if one was added, wire it instead"
    )
    assert not what_is_wrong(), "\n".join(what_is_wrong())
    both = sorted(set(PASSED_ON) & (set(DELEGATED) | set(KNOWN_GAPS)))
    assert not both, f"excused twice: {both}"
    # A line kept for its FIELD (no words) goes when the field gains a reader.
    read = [name for name, how in PASSED_ON.items() if not how.words and is_read(*name.split("."))]
    assert not read, f"something here reads these now, so take them out and lower HOW_MANY: {read}"


def test_the_host_only_register_needs_the_row_it_points_at() -> None:
    """Take the row away and the claim is false, so the register cannot outlive what it names."""
    rows = carriers()
    assert not not_carried("caller-rate.burst", "gateway", rows)
    without = [{**r, "carries": [p for p in r["carries"] if p != "callers.**"]} for r in rows]  # type: ignore[attr-defined]
    assert not_carried("caller-rate.burst", "gateway", without) == ["callers.*.rate.burst"]
    assert not_carried("caller-rate.burst", "observer", rows), "a row of another piece is not this piece's"
    # A row that carries only what is bound at some times does not carry the field.
    assert not_carried("caller-rate.burst", "gateway", [{**r, "bound-at": ["live"]} for r in rows])
    # The rows are what the compiler goes by, and a target's contract says who carries what.
    assert holds("crates/pact-render/src/harness.rs", 't.get("carriers").and_then(Node::as_list)')
    assert holds("crates/pact-render/src/contract.rs", '"by": c.by.word()')


def test_when_to_shed_is_carried_to_the_gateway_that_does_it() -> None:
    """`admission.sheds-when` is read here by a library law alone (`laws::admit_to`, for
    whoever holds the gate), and no `pact` command decides it. So it is not in the register,
    which holds words nothing here reads, and what makes it act is this row."""
    rows = carriers()
    assert is_read("admission", "sheds-when")
    assert not not_carried("admission.sheds-when", "gateway", rows)
    elsewhere = [r for r in rows if r["piece"] != "gateway"]
    assert not_carried("admission.sheds-when", "gateway", elsewhere) == ["route.admits.sheds-when"]


def test_an_agents_own_group_is_not_host_only() -> None:
    hosts = host_only_groups(SCHEMA)
    assert {"deployment", "pool", "engine", "caller-rate", "record"} <= hosts
    assert not hosts & {"workspace", "agent", "limits", "catalog", "model", "figure", "provenance", "model-cost"}


def test_a_fixture_that_writes_a_field_is_not_a_runtime_that_reads_it() -> None:
    """`tests/` is excluded from the corpus, and the exclusion is load-bearing.

    The old rule skipped a file only when its *name* contained "test", which
    kept 56 of 139 files — every fixture in `crates/*/tests/`. A workspace
    written to exercise a field is the strongest possible evidence that the
    field is authorable and no evidence at all that anything reads it.
    """
    kept = _shipping_files()
    assert kept, "the corpus is empty — the walk found nothing"
    under_tests = [p for p in kept if "tests" in p.parts]
    assert not under_tests, (
        f"{len(under_tests)} file(s) under a tests/ directory are being counted "
        f"as readers: {[str(p) for p in under_tests[:3]]}"
    )


def test_known_gaps_only_shrink() -> None:
    """A gap that has been closed must be struck off the list in the same change.

    Without this, `KNOWN_GAPS` becomes a place defects go to be forgotten: the
    suite stays green whether or not anybody fixed anything. Here, fixing one
    turns the suite red until the register agrees.
    """
    fixed = [f for f in KNOWN_GAPS if is_read(*f.split(".", 1))]
    assert not fixed, (
        f"these are no longer gaps — something now reads them: {fixed}. "
        f"Remove them from KNOWN_GAPS and from docs/70-PRODUCTION-GAP-REGISTER.md."
    )
