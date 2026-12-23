#!/usr/bin/env python3
"""Write the reference of every field of PACT from `spec/schema.yaml`.

    python3 scripts/field-reference.py           # write the two pages
    python3 scripts/field-reference.py --check   # say whether they are current

The words are the schema's own `help:`, so nothing here is maintained by hand.
Which kind goes under which heading is read from `site-docs/reference/kinds.md`.
The example values are read from the trees under `examples/`, through
`pact show`, so build the CLI first: `cargo build -p pact-cli`.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from collections import deque
from pathlib import Path

import yaml

REPO = Path(__file__).resolve().parents[1]
REFERENCE = REPO / "site-docs/reference"
SERVING = "Serving (a host's catalogue)"
#: Trees the example values come from. The first that writes a field gives it.
EXAMPLES = ["examples/serving", "examples/refund-desk", "examples/plugin-desk", "examples/mcp-desk",
            "examples/answers-from-documents", "examples/language/help-centre", "examples/language/staff-desk"]
#: Which files a host's catalogue is written in, by the kind each holds.
FILES = {
    "catalog": "`catalog.yaml`: the models, and what each can do and costs",
    "deployment": "`deployments/<name>/deployment.yaml`: how one model is served",
    "engine": "`engines/<name>.yaml`: what one engine can do, and how it is launched",
    "cluster": "`clusters/<name>/cluster.yaml`: the machines, and how they are wired",
    "probed": "`clusters/<name>/probed.yaml`: what a probe found on them",
    "package": "`packages/<name>/<version>/package.yaml`: a reusable shape of a deployment",
    "records": "`records/<family>/<name>.yaml`: scorers, transports, stores, render targets",
    "rewrite": "`rewrites/<name>.yaml`: a change of shape a planner may propose",
    "measurement": "`measurements/<deployment>.yaml`: what was measured while it served",
    "binding": "`bindings/<name>.yaml`: which agents are bound to which model",
    "verdict": "`verdicts/<name>.yaml`: what a run of the eval gate found",
}
GROUP = re.compile(r"((?:(?:map|list) of )*)group:([\w-]+)")


def listed(words: list) -> str:
    return ", ".join(f"`{w}`" for w in words)


def cell(text: str) -> str:
    """Prose for a table cell: one line, and nothing in it read as markup."""
    parts = re.split(r"(`[^`]*`)", " ".join(str(text).split()))
    out = [p if p.startswith("`") else p.replace("<", "&lt;").replace("*", "\\*") for p in parts]
    return "".join(out).replace("|", "\\|")


def sections() -> dict[str, list[str]]:
    """Heading → kinds, as `kinds.md` lists them (a test holds that it lists all)."""
    out: dict[str, list[str]] = {}
    here = ""
    for line in (REFERENCE / "kinds.md").read_text(encoding="utf-8").splitlines():
        if line.startswith("## "):
            here = line[3:].strip()
        elif m := re.match(r"\| `([\w-]+)` \| \d+ \|", line):
            out.setdefault(here, []).append(m[1])
    return out


def paths(groups: dict) -> dict[str, str]:
    """Where each kind is written: the shortest way to it from the top."""
    found = {"workspace": "", "catalog": ""}
    queue = deque(["catalog", "workspace"])
    while queue:
        kind = queue.popleft()
        for field, spec in groups[kind]["fields"].items():
            for around, inner in GROUP.findall(str(spec["type"])):
                if inner in found:
                    continue
                step = field
                for word in re.findall(r"map|list", around):
                    step += ".<name>" if word == "map" else "[]"
                found[inner] = f"{found[kind]}.{step}".lstrip(".")
                queue.append(inner)
    return found


def examples(groups: dict) -> dict[tuple[str, str], str]:
    """(kind, field) → a short value a shipped example writes there."""
    out: dict[tuple[str, str], str] = {}

    def flow(value: object) -> str:
        if isinstance(value, dict):
            return "{" + ", ".join(f"{k}: {flow(v)}" for k, v in value.items()) + "}"
        if isinstance(value, list):
            return "[" + ", ".join(map(flow, value)) + "]"
        if isinstance(value, bool):
            return "yes" if value else "no"
        return str(value)

    def short(value: object) -> str | None:
        if value in (None, "", [], {}):
            return None
        text = flow(value)
        return None if len(text) > 60 or re.search(r"[\n`]|sha256:|^/|\bNone\b", text) else text

    def read(value: object, kind: str, around: list[str]) -> None:
        if around:
            inner = value.values() if isinstance(value, dict) else value if isinstance(value, list) else []
            for v in inner:
                read(v, kind, around[1:])
            return
        if not isinstance(value, dict):
            return
        for field, spec in groups[kind]["fields"].items():
            if field not in value:
                continue
            if (said := short(value[field])) is not None:
                out.setdefault((kind, field), said)
            for wrapped, inner in GROUP.findall(str(spec["type"])):
                read(value[field], inner, re.findall(r"map|list", wrapped))

    for tree in EXAMPLES:
        ran = subprocess.run([str(REPO / "target/debug/pact"), "show", tree],
                             cwd=REPO, capture_output=True, text=True, check=True)
        document = json.loads(ran.stdout)
        read(document, "catalog" if (REPO / tree / "catalog.yaml").exists() else "workspace", [])
    return out


def takes(spec: dict, link) -> str:
    """What may be written there."""
    kind = str(spec["type"])
    said = GROUP.sub(lambda m: f"{m[1]}{link(m[2])}", kind)
    if "choices" in spec:
        said = said.replace("one-of", "one of ") + listed(spec["choices"])
    if "shapes" in spec:
        said += ": " + listed(list(spec["shapes"]))
    if "names" in spec:
        names = spec["names"] if isinstance(spec["names"], list) else [spec["names"]]
        said += ", naming an entry of " + " or ".join(f"`{n.lstrip('^')}`" for n in names)
    if "key-names" in spec:
        said += f", keyed by an entry of `{spec['key-names']}`"
    if "or-one-of" in spec:
        said += ", or " + listed(spec["or-one-of"])
    if "at-least" in spec:
        said += f", at least {spec['at-least']}"
    return said


def rules(spec: dict) -> str:
    """What the schema holds the field to besides its type."""
    out = []
    if "needs-also" in spec:
        out.append(f"Needs {listed(spec['needs-also'])} beside it.")
    if "needs-any-of" in spec:
        out.append(f"Needs at least one of {listed(spec['needs-any-of'])} beside it.")
    if "needs-one-of" in spec:
        out.append(f"Exactly one of {listed(spec['needs-one-of'])} is written.")
    for field, value in spec.get("needed-when", {}).items():
        values = value if isinstance(value, list) else [value]
        out.append(f"`{field}:` is needed when this is {' or '.join(f'`{v}`' for v in values)}.")
    if "absent-means" in spec and not re.search(r"\b[Ll]ea?[vf][et] it out\b|\bLeft out\b", spec["help"]):
        out.append(f"Left out, it means: {str(spec['absent-means']).rstrip('.')}.")
    return " ".join(out)


def kind_table(kind: str, group: dict, where: str, link, example: dict) -> list[str]:
    out = [f"### `{kind}`", ""]
    if kind in FILES:
        out += [f"Written in {FILES[kind]}.", ""]
    elif where:
        out += [f"Written at `{where}`.", ""]
    out += ["| Field | Takes | What it is | Example |", "|---|---|---|---|"]
    for field, spec in group["fields"].items():
        name = f"`{field}`" + ("<br>**required**" if spec.get("required") else "")
        if spec.get("tier") == "core":
            name += "<br>core"
        said, more = cell(spec["help"]), cell(rules(spec))
        if more:
            said = f"{said if said.endswith(('.', '?', '!')) else said + '.'} {more}"
        shown = example.get((kind, field))
        shown = f"`{shown}`".replace("|", "\\|") if shown is not None else ""
        out.append(f"| {name} | {takes(spec, link).replace('|', chr(92) + '|')} | {said} | {shown} |")
    return out + [""]


HOW = """\
**required** means the checker refuses the kind without it. **core** marks the
fields most authors need. A linked name under *Takes* is another kind, with a
table of its own. The example values come from the trees under `examples/`; a
blank one means that no example writes a short value there.
"""


def pages() -> dict[Path, str]:
    groups = yaml.safe_load((REPO / "spec/schema.yaml").read_text(encoding="utf-8"))["groups"]
    parts, where, example = sections(), paths(groups), examples(groups)
    # The catalogue's own top and its models are listed under other headings.
    host = [k for k in groups if where.get(k) is not None and k in parts[SERVING]]
    page_of = {k: "fields-serving.md" if k in host else "fields.md" for k in groups}
    fields = sum(len(g["fields"]) for g in groups.values())

    def linker(page: str):
        return lambda kind: f"[{kind}]({'' if page_of[kind] == page else page_of[kind]}#{kind})"

    def tables(kinds: list[str], page: str) -> list[str]:
        out: list[str] = []
        for k in kinds:
            out += kind_table(k, groups[k], where.get(k, ""), linker(page), example)
        return out

    made = "<!-- Generated from spec/schema.yaml by scripts/field-reference.py. Do not edit. -->"
    agents = [made, "# Every field: agents and models", "",
              f"PACT has {len(groups)} kinds and {fields:,} fields. This page lists the "
              f"{sum(len(groups[k]['fields']) for k in groups if page_of[k] == 'fields.md')} "
              "written in a workspace, and those of the models a catalogue lists. How a model is "
              "served is on [the serving page](fields-serving.md).", "", HOW]
    for heading, kinds in parts.items():
        kinds = [k for k in kinds if page_of[k] == "fields.md"]
        if kinds:
            agents += [f"## {heading}", "", *tables(kinds, "fields.md")]

    # Serving kinds go under the file they are written in: the nearest of
    # `FILES` on the way to them.
    tops = {k: where[k] for k in FILES if k in where and k != "catalog"}
    under: dict[str, list[str]] = {}
    for k in host:
        own = [t for t, p in tops.items() if where[k] == p or where[k].startswith((p + ".", p + "["))]
        under.setdefault(max(own, key=lambda t: len(tops[t]), default="catalog"), []).append(k)
    serving = [made, "# Every field: serving", "",
               f"The {sum(len(groups[k]['fields']) for k in host)} fields that say how a model is served. "
               "They are written in a host's catalogue, never in an agent's workspace. A complete "
               "catalogue to read beside this page is in "
               "[`examples/serving`](https://github.com/BudEcosystem/PACT/tree/master/examples/serving).", "",
               "## The files of a catalogue", ""]
    linked = linker("fields-serving.md")
    serving += [f"- {linked(k)}: {said}" for k, said in FILES.items()] + ["", HOW]
    for top in FILES:
        if top in under:
            kinds = sorted(under[top], key=lambda k: (k != top, where[k].count("."), list(groups).index(k)))
            serving += [f"## {FILES[top].split(':')[0]}", "", *tables(kinds, "fields-serving.md")]
    return {REFERENCE / "fields.md": "\n".join(agents).rstrip() + "\n",
            REFERENCE / "fields-serving.md": "\n".join(serving).rstrip() + "\n"}


def main() -> int:
    stale = [p for p, text in pages().items() if not p.exists() or p.read_text(encoding="utf-8") != text]
    if "--check" in sys.argv[1:]:
        for p in stale:
            print(f"{p.relative_to(REPO)} is not what the schema says; run `python3 scripts/field-reference.py`")
        return 1 if stale else 0
    for p, text in pages().items():
        p.write_text(text, encoding="utf-8")
    print(f"wrote {len(stale)} page(s)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
