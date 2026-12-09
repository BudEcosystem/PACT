"""Importing framework-native artifacts, with zero silent drops (AC-2.4, AC-6.4).

> Framework-native fixtures import with an `ImportReport`; every unmapped
> construct appears in the report — measured coverage: **zero silent drops**
> across the fixture set.

The whole value is in the second half. An importer that maps what it recognises
and quietly discards the rest produces a PACT tree that looks complete and is
not — which is the same defect as a field that loads and reaches nothing, arriving
from outside instead of from within.

So every importer here returns `(document, ImportReport)` and the report accounts
for **every key in the source**, one of three ways:

* **mapped** — it became something in the PACT document, named on both sides;
* **unmapped** — this importer does not know it, said with what it was;
* **not-portable** — it is a fact about one runtime that PACT deliberately has no
  home for, said with why.

`ImportReport.silent_drops` is what a test asserts on, and it is computed from the
source rather than from a list somebody maintains: a key in none of the three
buckets is a silent drop by definition.

**Translate or nothing.** No importer here wraps a framework artifact in an opaque
carrier and calls it imported. A construct that cannot be translated is reported,
and the author is told what to write by hand — which is a worse experience and an
honest one.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from pathlib import Path
from typing import TYPE_CHECKING, Any, Mapping

if TYPE_CHECKING:
    from .openapi import Imported


@dataclass
class ImportReport:
    """What an import made of a framework's own artifact.

    Three buckets and a computed fourth. The fourth is the one with teeth: it is
    derived from the source, so a key nobody thought about lands in it without
    anybody having to remember.
    """

    #: What this import was of, in the source's own words.
    kind: str
    #: Every key in the source artifact, before anything was decided about it.
    seen: tuple[str, ...] = ()
    #: `{source key: what it became}`.
    mapped: dict[str, str] = field(default_factory=dict)
    #: `{source key: what it was}` — recognised as present, not understood.
    unmapped: dict[str, str] = field(default_factory=dict)
    #: `{source key: why PACT has no home for it}`.
    not_portable: dict[str, str] = field(default_factory=dict)
    #: What PACT needs and the source could not supply, so the author must.
    still_to_write: tuple[str, ...] = ()

    @property
    def silent_drops(self) -> tuple[str, ...]:
        """Keys in the source that nothing accounted for.

        Computed, never maintained. A list of known drops is a list somebody has
        to remember to extend, and the whole criterion is about the one nobody
        remembered.
        """
        said = set(self.mapped) | set(self.unmapped) | set(self.not_portable)
        return tuple(sorted(k for k in self.seen if k not in said))

    def in_plain_words(self) -> str:
        """The report a person reads in a product, in its plain words (02P §1 rule 7).

        Counts only, in the words of the product's own vocabulary: what came
        across, what cannot, what was not understood and what is left to write.
        No technical name is in it — not PACT's, not the source's — because the
        person reading it may never open the technical details. `in_words()` is
        the technical view and names every key.
        """

        def things(n: int) -> str:
            return f"{n} thing" if n == 1 else f"{n} things"

        lines = [f"{things(len(self.mapped))} came across."]
        if self.not_portable:
            lines.append(
                f"{things(len(self.not_portable))} can't come across, and each one says "
                "what to write instead."
            )
        if self.unmapped:
            lines.append(
                f"{things(len(self.unmapped))} {'was' if len(self.unmapped) == 1 else 'were'} "
                "not understood, so nothing was done with "
                f"{'it' if len(self.unmapped) == 1 else 'them'}."
            )
        if self.still_to_write:
            lines.append(f"You still have to write {things(len(self.still_to_write))} before it can run.")
        if self.silent_drops:
            lines.append(
                f"{things(len(self.silent_drops))} {'was' if len(self.silent_drops) == 1 else 'were'} "
                "left out with no note. That is a fault in this import: please report it."
            )
        lines.append("Turn on technical details to see each one.")
        return " ".join(lines)

    def in_words(self) -> str:
        """The report a person reads after importing something."""
        lines = [f"Imported {self.kind}.", ""]
        if self.mapped:
            lines.append(f"Carried over ({len(self.mapped)}):")
            lines += [f"  {k} → {v}" for k, v in sorted(self.mapped.items())]
            lines.append("")
        if self.unmapped:
            lines.append(f"NOT UNDERSTOOD ({len(self.unmapped)}) — nothing was done with these:")
            lines += [f"  {k}: {v}" for k, v in sorted(self.unmapped.items())]
            lines.append("")
        if self.not_portable:
            lines.append(f"NOT PORTABLE ({len(self.not_portable)}) — PACT has no home for these:")
            lines += [f"  {k}: {v}" for k, v in sorted(self.not_portable.items())]
            lines.append("")
        if self.still_to_write:
            lines.append("YOU STILL HAVE TO WRITE:")
            lines += [f"  {s}" for s in self.still_to_write]
            lines.append("")
        if self.silent_drops:
            lines.append(
                "BUG IN THIS IMPORTER — these were in the source and nothing "
                f"above accounts for them: {', '.join(self.silent_drops)}"
            )
        return "\n".join(lines)

    def diagnostics(self, file: str = "", text: str = "", agent: "str | None" = None) -> dict[str, Any]:
        """What did not come across, as the one object `pact check --json` prints
        (`site-docs/reference/cli.md`, "Diagnostics as data"): `{diagnostics, errors,
        warnings, notes, egress}`.

        A key left out with no note is an error, because it is the fault this
        report exists to rule out; one PACT has no home for, or one this import
        did not understand, is a warning; what the author still has to write is a
        note. What came across is not a problem and is not listed. `file` is the
        source as it was named, `text` its contents, so each key's line can be
        found; `agent` is the agent the import wrote, when it wrote one.
        """
        found: list[dict[str, Any]] = []

        def one(severity: str, rule: str, key: str, message: str, fix: str) -> None:
            line, column = where_in(text, key) if key else (None, None)
            found.append({
                "severity": severity, "rule": rule, "message": message, "fix": fix,
                "file": file, "line": line, "column": column, "related": [], "agent": agent,
            })

        for key in self.silent_drops:
            one("error", "import/left-out-with-no-note", key,
                f"`{key}` was in the source and nothing accounts for it.",
                "This is a fault in the import, not in your file: please report it.")
        for key, why in sorted(self.not_portable.items()):
            one("warning", "import/cannot-come-across", key, f"`{key}` can't come across: {why}",
                "Write what it did in PACT's own terms, or leave it out.")
        for key, what in sorted(self.unmapped.items()):
            one("warning", "import/not-understood", key,
                f"`{key}` was not understood, so nothing was done with it: {what}",
                "Write it in PACT by hand, or leave it out.")
        for owed in self.still_to_write:
            one("note", "import/still-to-write", "", f"Still to write before it can run: {owed}",
                "Write it in the agent's files.")
        count = {sev: sum(1 for d in found if d["severity"] == sev) for sev in ("error", "warning", "note")}
        return {"diagnostics": found, "errors": count["error"], "warnings": count["warning"],
                "notes": count["note"], "egress": None}


def where_in(text: str, key: str) -> "tuple[int | None, int | None]":
    """The 1-based line and column of a report key (`model_settings.temperature`)
    in a YAML or JSON source, or `(None, None)` where it cannot be found."""
    if not text:
        return None, None
    import yaml

    try:
        node = yaml.compose(text)
    except yaml.YAMLError:
        return None, None
    at = None
    for part in key.split("."):
        if isinstance(node, yaml.MappingNode):
            hit = next(((k, v) for k, v in node.value if getattr(k, "value", None) == part), None)
            if hit is None:
                break
            at, node = hit[0], hit[1]
        elif isinstance(node, yaml.SequenceNode):
            hit = next((item for item in node.value if getattr(item, "value", None) == part), None)
            if hit is None:
                break
            at = node = hit
        else:
            break
    if at is None:
        return None, None
    return at.start_mark.line + 1, at.start_mark.column + 1


# ───────────────────────────────────────────────────── an A2A Agent Card


#: What a card key becomes, and what PACT calls it.
_CARD_MAPS: dict[str, str] = {
    "name": "agent `name:`",
    "description": "agent `description:`",
    "skills": "`uses:` for tools, and `team:` for entries tagged `handoff`",
}

#: Card keys that describe a deployment rather than an agent.
_CARD_NOT_PORTABLE: dict[str, str] = {
    "url": (
        "where one deployment answers. A PACT tree is not deployed anywhere — a "
        "runtime decides that, which is what makes the same tree runnable in two "
        "places"
    ),
    "protocolVersion": (
        "which version of A2A the card speaks. PACT's own version is "
        "`pact-version:`, and copying one across would claim the tree was written "
        "for a protocol it has never heard of"
    ),
    "provider": "who hosts it — a deployment fact, like `url`",
    "version": "the deployment's version, not the document's",
    "documentationUrl": "where the humans read about it; not something a run uses",
}


def from_a2a_card(card: Mapping[str, Any]) -> tuple[dict[str, Any], ImportReport]:
    """One A2A Agent Card as a PACT agent, and everything it could not say.

    **A card is a facade, and the report is where that becomes visible.** PACT
    exports one (`pact card`) and it carries a name, a description, a URL and a
    list of skills — so importing one back gives a stub with no instructions, no
    ceilings, no loop and no policy. That is not a failure of this function; it
    is what a card is. What would be a failure is producing that stub and letting
    somebody believe they had imported an agent.
    """
    report = ImportReport(kind="an A2A Agent Card", seen=tuple(sorted(card)))
    agent: dict[str, Any] = {}

    if name := str(card.get("name") or "").strip():
        agent["name"] = name
        report.mapped["name"] = _CARD_MAPS["name"]
    if described := str(card.get("description") or "").strip():
        agent["description"] = described
        report.mapped["description"] = _CARD_MAPS["description"]

    uses: list[str] = []
    team: dict[str, str] = {}
    for skill in card.get("skills") or ():
        if not isinstance(skill, Mapping):
            continue
        tags = [str(t) for t in (skill.get("tags") or ())]
        who = str(skill.get("name") or "").strip()
        if not who:
            continue
        if "handoff" in tags:
            team[who] = str(skill.get("description") or "").strip() or f"helps with {who}"
        else:
            uses.append(who)
    if uses:
        agent["uses"] = uses
    if team:
        agent["team"] = team
    if uses or team:
        report.mapped["skills"] = _CARD_MAPS["skills"]

    for key, why in _CARD_NOT_PORTABLE.items():
        if key in card:
            report.not_portable[key] = why

    for key in card:
        if key not in report.mapped and key not in report.not_portable:
            report.unmapped[key] = f"a {type(card[key]).__name__} this importer does not read"

    # What a card cannot carry and a PACT agent needs. Said as a list of things
    # to write rather than as an error, because the import DID work — it just did
    # not produce a complete agent, and cannot.
    owed = ["`instructions:` — a card carries no instructions at all"]
    if not uses:
        owed.append("`uses:` — the card named no tools")
    owed += [
        "`limits:` — a card says nothing about when a run should stop",
        "`loop:` — a card says nothing about the shape of the thinking",
        "`policy:` — a card says nothing about what needs a person",
    ]
    report.still_to_write = tuple(owed)
    return agent, report


# ────────────────────────────────────── an Anthropic Messages API request


_REQUEST_MAPS: dict[str, str] = {
    "system": "agent `instructions:`",
    "tools": "`uses:`, and one `tools/<name>.yaml` per entry",
    "max_tokens": "`settings.max-tokens:`",
    "temperature": "`settings.temperature:`",
    "top_p": "`settings.top-p:`",
    "top_k": "`settings.top-k:`",
    "stop_sequences": "`settings.stop-sequences:`",
    "model": "agent `model:`",
    "tool_choice": "`settings.tool-choice:`",
}

_REQUEST_NOT_PORTABLE: dict[str, str] = {
    "messages": (
        "one conversation. A PACT agent is the thing that HAS conversations, not "
        "a transcript of one — importing these would freeze a single exchange "
        "into the specification"
    ),
    "stream": (
        "how this one call is delivered. A property of the call, decided by the "
        "runtime, not of the agent"
    ),
    "metadata": "whatever the caller attached to this request; not a fact about the agent",
    "service_tier": "a billing choice about one call",
}


def from_anthropic_request(
    request: Mapping[str, Any],
) -> tuple[dict[str, Any], ImportReport]:
    """One Messages API request body as a PACT agent, and what it could not say.

    A request is the most framework-native artifact there is that is also
    declarative — every other target in this repository defines its agents in
    code, and importing code means either executing it (which D17/D23 forbid) or
    parsing it (which is a different project). A request body is what a framework
    ends up sending, so it is the one place a framework's intent is written down
    rather than computed.
    """
    report = ImportReport(
        kind="an Anthropic Messages request", seen=tuple(sorted(request))
    )
    agent: dict[str, Any] = {}
    settings: dict[str, Any] = {}

    if system := request.get("system"):
        agent["instructions"] = (
            system if isinstance(system, str)
            else "\n\n".join(
                str(b.get("text", "")) for b in system if isinstance(b, Mapping)
            )
        )
        report.mapped["system"] = _REQUEST_MAPS["system"]
    if model := str(request.get("model") or "").strip():
        agent["model"] = model
        report.mapped["model"] = _REQUEST_MAPS["model"]

    tools: list[str] = []
    for tool in request.get("tools") or ():
        if isinstance(tool, Mapping) and (n := str(tool.get("name") or "").strip()):
            tools.append(n)
    if tools:
        agent["uses"] = tools
        report.mapped["tools"] = _REQUEST_MAPS["tools"]

    for wire, authored in (
        ("max_tokens", "max-tokens"), ("temperature", "temperature"),
        ("top_p", "top-p"), ("top_k", "top-k"),
        ("stop_sequences", "stop-sequences"),
    ):
        if wire in request:
            settings[authored] = request[wire]
            report.mapped[wire] = _REQUEST_MAPS[wire]
    if "tool_choice" in request:
        choice = request["tool_choice"]
        kind = str(choice.get("type") or "") if isinstance(choice, Mapping) else ""
        settings["tool-choice"] = {
            "auto": "auto", "any": "required", "none": "none",
        }.get(kind, str(choice.get("name", "")) if isinstance(choice, Mapping) else "")
        report.mapped["tool_choice"] = _REQUEST_MAPS["tool_choice"]
    if settings:
        agent["settings"] = settings

    for key, why in _REQUEST_NOT_PORTABLE.items():
        if key in request:
            report.not_portable[key] = why

    for key in request:
        if key not in report.mapped and key not in report.not_portable:
            report.unmapped[key] = (
                f"a {type(request[key]).__name__} this importer does not read"
            )

    owed = []
    if "system" not in request:
        owed.append("`instructions:` — the request carried no system prompt")
    owed += [
        "`description:` — a request has no place to say what the agent is for",
        "`limits:` — a request bounds one call, not a run",
        "`evals:` — nothing in a request says how you would know it works",
    ]
    report.still_to_write = tuple(owed)
    return agent, report


USAGE = """\
pact-import — turn a framework's own artifact into a PACT agent

USAGE:
    pact-import FILE [--as a2a-card|anthropic-request|pydantic-ai-spec] [--json]
    pact-import FILE --as pydantic-ai-spec --out DIR [--json]
    pact-import FILE --as openapi [--out DIR] [--json]
    pact-import FILE --as mcp-json|pydantic-evals|agent-folder|skills [--out DIR] [--json]

With `--json`, the report is one JSON object on stdout in the shape `pact check
--json` prints — `{diagnostics, errors, warnings, notes, egress}` — with each key
that did not come across as a diagnostic: `error` for one left out with no note,
`warning` for one PACT has no home for or that was not understood, `note` for
what is still to write. With `--out` it also carries `written`, the files
written; without it, `imported`, the agent itself. The exit code is unchanged.

Prints the agent as YAML, then the ImportReport: in plain words first, then
key by key. Nothing is written: what comes back is a STUB, because these
formats carry less than a PACT agent does, and the report says exactly what
you still have to write.

`openapi` reads an OpenAPI 3 description into one tool file per operation
(`pact_adapters.openapi`). With `--out DIR`, a PACT tree, it writes them into
`DIR/tools/` and their named shapes into `DIR/workspace.yaml`; without it, it
prints each file. An operation whose description does not declare its effect
(`x-pact-reads-only: true` or `false`) is marked *Needs a look*, and is a write
that cannot be undone until a person decides.

`pydantic-ai-spec` reads a Pydantic AI agent spec — the YAML or JSON that
`Agent.from_file()` loads. It is the one source here that is a real agent
SPECIFICATION rather than a facade or a single request, so what comes back is a
working agent short of its ceilings, policy and tools. With `--out DIR`, a
PACT tree, it writes the agent into `DIR/agents/<name>.yaml` instead
(`pact_adapters.pydantic_ai_trees`); a file already there with other words is
refused and nothing is written. A Pydantic AI agent defined in Python instead
has no file to read: hand the live object to
`pact_adapters.pydantic_ai_trees.imported_agent()` from your own process, which
reads the object through Pydantic AI's public API and runs no tool of yours.

The other files of Pydantic AI's own are read as data, into a tree with `--out
DIR` or printed file by file: `mcp-json` an `mcp.json` (one `resources/` file
per server; nothing a server is launched with or sent is copied),
`pydantic-evals` a pydantic-evals dataset (`evals/suite.yaml` and
`evals/cases/`), `agent-folder` a folder of pydantic-ai-harness agent
definitions (`agents/`) and `skills` a harness Skills directory (`skills/`). A
built pydantic-graph `Graph` is a live object too: hand it to
`pact_adapters.pydantic_graph_reading.workflow_of()`.
"""


def _from_pydantic_ai_spec(
    artifact: Mapping[str, Any],
) -> tuple[dict[str, Any], "ImportReport"]:
    """`pydantic_ai_interop.from_pydantic_ai_spec`, imported where it is used.

    Deferred rather than imported at module top for one reason: this module is
    what `pact-import` runs, and two of its three readers need nothing installed.
    A top-level `from .pydantic_ai_interop import ...` would make reading an A2A
    card fail on a machine with no Pydantic AI, which is the dependency creep
    that turns an offline tool into an online one (constraint 2).
    """
    from .pydantic_ai_interop import from_pydantic_ai_spec

    return from_pydantic_ai_spec(artifact)


def _said(report: ImportReport, how: "Said", agent: "str | None" = None, **more: Any) -> int:
    """The report: in words after what was written, or, with `--json`, as the one
    object `pact check --json` prints, with what was written beside it."""
    import json
    import sys

    if how.json:
        sys.stdout.write(json.dumps({**report.diagnostics(how.file, how.text, agent), **more}, indent=2, ensure_ascii=False) + "\n")
    else:
        sys.stdout.write("\n" + report.in_plain_words() + "\n\n" + report.in_words() + "\n")
    return 1 if report.silent_drops else 0


def _refused(trouble: Exception, how: "Said") -> int:
    """An import that wrote nothing: one `error:` line, or the object with one error."""
    import json
    import sys

    if how.json:
        sys.stdout.write(json.dumps({
            "diagnostics": [{
                "severity": "error", "rule": "import/nothing-imported", "message": str(trouble),
                "fix": "Do what the message says, then run it again.", "file": how.file,
                "line": None, "column": None, "related": [], "agent": None,
            }],
            "errors": 1, "warnings": 0, "notes": 0, "egress": None,
        }, indent=2, ensure_ascii=False) + "\n")
    else:
        sys.stderr.write(f"error: {trouble}\n")
    return 1


@dataclass(frozen=True)
class Said:
    """How `pact-import` was asked to say what happened: `--json` or words, and the
    source it read, so a JSON report can name where each key sits in it."""

    json: bool = False
    file: str = ""
    text: str = ""


def _openapi(document: Mapping[str, Any], out: "str | None", how: Said = Said()) -> int:
    """`--as openapi`: the tool files written into `out`, or printed; then the report."""
    import sys

    from .openapi import NotImported, from_openapi, write_into

    written: list[str] = []
    try:
        imported = from_openapi(document)
        if out:
            written = list(write_into(Path(out), imported))
            if not how.json:
                sys.stdout.write(f"Wrote {len(written)} file(s) into {out}: {', '.join(written) or 'none new'}.\n")
        elif not how.json:
            for name, text in imported.files.items():
                sys.stdout.write(f"--- # {name}\n{text}")
            if imported.shapes:
                import yaml

                shapes = yaml.safe_dump({"shapes": imported.shapes}, sort_keys=False, allow_unicode=True)
                sys.stdout.write(f"--- # beside them in workspace.yaml\n{shapes}")
    except NotImported as trouble:
        return _refused(trouble, how)
    return _said(imported.report, how, **({"written": written} if out else {}))


def _into(spec: Mapping[str, Any], out: str, how: Said = Said()) -> int:
    """`--as pydantic-ai-spec --out DIR`: the agent written into the tree, then the report."""
    import sys

    from .openapi import NotImported, write_into
    from .pydantic_ai_trees import imported_agent

    imported = imported_agent(spec)
    try:
        written = list(write_into(Path(out), imported))
    except NotImported as trouble:
        return _refused(trouble, how)
    if not how.json:
        sys.stdout.write(f"Wrote {len(written)} file(s) into {out}: {', '.join(written) or 'none new'}.\n")
    agents = [Path(w).stem for w in imported.files if w.startswith("agents/")]
    return _said(imported.report, how, agents[0] if agents else None, written=written)


def not_the_folders_own(path: Path, folder: Path) -> str:
    """Why an entry found under `folder` is not read, or "" when it is the folder's own: a
    hidden name (where secrets are kept: `.env`), or a link, which may lead anywhere (`~/.ssh`)
    and is never followed, so a folder read through a confined door stays inside it."""
    if any(part.startswith(".") for part in path.relative_to(folder).parts):
        return "a hidden file or folder (its name starts with '.'), where secrets are kept: never read"
    if path.is_symlink() or not path.resolve().is_relative_to(folder.resolve()):
        return "a link, which may lead out of the folder: never followed. Put the file itself here"
    return ""


def read_text(path: Path, shown_as: str) -> str:
    """A file's UTF-8 text, or `NotImported` naming it (`shown_as`) and the fix."""
    from .openapi import NotImported

    try:
        return path.read_text(encoding="utf-8")
    except UnicodeDecodeError:
        raise NotImported(f"{shown_as} is not UTF-8 text. Fix: save it as UTF-8.") from None
    except OSError as trouble:
        raise NotImported(f"{shown_as} could not be read ({trouble.strerror or type(trouble).__name__}). "
                          "Fix: make it a readable file.") from None


def read_mapping(source: Path, kind: str) -> Mapping[str, Any]:
    """A YAML or JSON file's top-level mapping (JSON is YAML), or `NotImported`. The refusal
    names the problem and where it is, never the text there: the file may be an `mcp.json`
    whose headers hold a token, and a parser's message quotes the line it stopped at."""
    import yaml

    from .openapi import NotImported

    text = read_text(source, f"{source.name} (the {kind} file)")
    try:
        said = yaml.safe_load(text)
    except yaml.YAMLError as trouble:
        mark = getattr(trouble, "problem_mark", None)
        where = f" at line {mark.line + 1}, column {mark.column + 1}" if mark is not None else ""
        raise NotImported(
            f"{source.name} is not YAML or JSON ({getattr(trouble, 'problem', None) or 'it does not parse'}{where}). "
            f"Fix: give the {kind} file, written in YAML or JSON."
        ) from None
    if not isinstance(said, Mapping):
        raise NotImported(f"{source.name} holds no keys at the top. Fix: give the {kind} file itself.")
    return said


def read_files(kind: str, source: Path) -> "Imported":
    """What `source` holds, read as one of Pydantic AI's other files (`TREE_FILES`), as a tree's
    files and the report: the one place each kind meets its reader, for `pact-import` and a
    host alike. An `mcp.json` or a dataset is a YAML or JSON file (`read_mapping`); a folder of
    harness agents or a Skills directory is a folder, which its reader checks."""
    from .pydantic_ai_files import from_agent_folder, from_mcp_json
    from .pydantic_ai_skills import from_skills_directory
    from .pydantic_evals_datasets import from_pydantic_evals

    folders = {"agent-folder": from_agent_folder, "skills": from_skills_directory}
    files = {"mcp-json": from_mcp_json, "pydantic-evals": from_pydantic_evals}
    if kind in folders:
        return folders[kind](source)
    return files[kind](read_mapping(source, kind))


def _tree_files(kind: str, source: Path, out: "str | None", how: Said = Said()) -> int:
    """`--as mcp-json|pydantic-evals|agent-folder|skills`: the files written into `out`, or
    printed; then the report."""
    import sys

    from .openapi import NotImported, write_into

    written: list[str] = []
    try:
        imported = read_files(kind, source)
        if out:
            written = list(write_into(Path(out), imported))
            if not how.json:
                sys.stdout.write(f"Wrote {len(written)} file(s) into {out}: {', '.join(written) or 'none new'}.\n")
        elif not how.json:
            for name, body in imported.files.items():
                sys.stdout.write(f"--- # {name}\n" + (body if isinstance(body, str) else f"({len(body)} bytes)\n"))
    except NotImported as trouble:
        return _refused(trouble, how)
    return _said(imported.report, how, **({"written": written} if out else {}))


#: What each `--as` reads, so the refusal can name them.
READERS = {
    "a2a-card": from_a2a_card,
    "anthropic-request": from_anthropic_request,
    "pydantic-ai-spec": _from_pydantic_ai_spec,
}
#: Pydantic AI's other files, each read into a tree's files (`_tree_files`).
TREE_FILES = ("mcp-json", "pydantic-evals", "agent-folder", "skills")
#: Everything `--as` reads: the agents above, an OpenAPI description's tool files, and the rest.
KINDS = (*READERS, "openapi", *TREE_FILES)


def main(argv: "list[str] | None" = None) -> int:
    import sys

    args = list(sys.argv[1:] if argv is None else argv)
    if not args or args[0] in ("-h", "--help"):
        sys.stdout.write(USAGE)
        return 0

    json_wanted = "--json" in args
    args = [a for a in args if a != "--json"]
    kind = "a2a-card"
    if "--as" in args:
        at = args.index("--as")
        kind = args[at + 1] if at + 1 < len(args) else ""
        del args[at : at + 2]
    if kind not in KINDS:
        sys.stderr.write(
            f"error: `{kind}` is not something this can read.\n"
            f"  fix: use one of: {', '.join(sorted(KINDS))}\n"
        )
        return 1
    out = None
    if "--out" in args:
        at = args.index("--out")
        out = args[at + 1] if at + 1 < len(args) else ""
        del args[at : at + 2]
        if kind not in ("openapi", "pydantic-ai-spec", *TREE_FILES) or not out:
            sys.stderr.write(
                "error: `--out DIR` goes with `--as openapi`, `--as pydantic-ai-spec` or one of "
                f"{', '.join(f'`--as {k}`' for k in TREE_FILES)}\n"
                "  fix: name the tree to write into\n"
            )
            return 1
    if not args:
        sys.stderr.write("error: no file was given\n  fix: name one\n")
        return 1

    source = Path(args[0])
    how = Said(json=json_wanted, file=args[0], text=_text_of(source) if json_wanted else "")
    if kind in TREE_FILES:
        return _tree_files(kind, source, out, how)

    import yaml

    from .openapi import NotImported

    try:
        # YAML and not `json.loads`, because JSON is a subset of YAML and one of
        # the three sources is written in YAML far more often than in JSON:
        # `Agent.from_file()` infers the format from the extension and every
        # example in `agent-spec.md` is a `.yaml`. Reading only JSON here would
        # refuse the commonest spelling of the one artifact this reader exists
        # for, with a parse error that named the wrong problem.
        artifact = read_mapping(source, kind)
    except NotImported as trouble:
        return _refused(trouble, how)

    if kind == "openapi":
        return _openapi(artifact, out, how)
    if out:
        return _into(artifact, out, how)
    agent, report = READERS[kind](artifact)

    if how.json:
        return _said(report, how, str(agent.get("name") or "") or None, imported=agent)
    sys.stdout.write(yaml.safe_dump(agent, sort_keys=False, allow_unicode=True))
    return _said(report, how)


def _text_of(source: Path) -> str:
    """A source file's text for finding lines in, or "" for a folder or an unreadable file
    (whose refusal comes from the reader that opens it)."""
    try:
        return source.read_text(encoding="utf-8") if source.is_file() else ""
    except (OSError, UnicodeDecodeError):
        return ""


if __name__ == "__main__":  # pragma: no cover
    raise SystemExit(main())
