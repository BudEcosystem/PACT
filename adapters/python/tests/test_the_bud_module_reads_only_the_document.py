"""The Bud module (P22) stays an adapter: it imports nothing of Bud's and reads no author file.

Its one file read is its own package data — PACT's shipped catalogue, through `resolve`.
"""

from __future__ import annotations

import ast
from pathlib import Path

import pact_adapters.bud_prompt_config as bud

PACKAGE = Path(bud.__file__).parent
READERS = {
    "open",
    "read_text",
    "read_bytes",
    "listdir",
    "scandir",
    "walk",
    "glob",
    "rglob",
    "iterdir",
}


def _modules():
    return sorted(PACKAGE.glob("*.py"))


def test_nothing_of_buds_is_imported():
    for path in _modules():
        tree = ast.parse(path.read_text())
        for node in ast.walk(tree):
            names = []
            if isinstance(node, ast.Import):
                names = [a.name for a in node.names]
            elif isinstance(node, ast.ImportFrom):
                names = [node.module or ""]
            for name in names:
                assert not name.split(".")[0].startswith("bud"), (
                    f"{path.name} imports {name}"
                )
                assert name.split(".")[0] not in (
                    "requests",
                    "httpx",
                    "socket",
                    "subprocess",
                ), f"{path.name}: {name}"


def test_the_only_file_read_is_the_shipped_catalogue():
    readers = {}
    for path in _modules():
        for node in ast.walk(ast.parse(path.read_text())):
            if isinstance(node, ast.Call):
                fn = node.func
                name = (
                    fn.attr
                    if isinstance(fn, ast.Attribute)
                    else fn.id
                    if isinstance(fn, ast.Name)
                    else ""
                )
                if name in READERS:
                    readers.setdefault(path.name, []).append(name)
    assert readers == {"models.py": ["read_text"]}
