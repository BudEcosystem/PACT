"""The shipping sources with their comments gone, for a guard that wants evidence in CODE.

`test_every_field_has_a_reader._identifiers_only` removes comments AND strings.
Some evidence is a string (`"retries.after-first-word"`, `"shadow"`), so here
the strings stay and only what is certainly not code goes: comments, and a Rust
file's own `#[cfg(test)]` module, which is a test wherever the file lives.
"""

from __future__ import annotations

import re
from functools import lru_cache
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]

# One alternation, tried in order at each place, so a `//` inside a string is a
# string and a quote inside a comment is a comment.
_RUST = re.compile(
    r'(?P<no>//[^\n]*|/\*.*?\*/)|(?P<text>r#"(?P<raw>.*?)"#|"(?P<plain>(?:[^"\\]|\\.)*)")|\'(?:[^\'\\\n]|\\[^\n]{1,8}?)\'', re.S)
_PYTHON = re.compile(
    r'(?P<no>#[^\n]*)|(?P<text>"""(?P<raw>.*?)"""|"(?P<plain>(?:[^"\\\n]|\\.)*)"|\'(?P<other>(?:[^\'\\\n]|\\.)*)\')', re.S)
_SCRIPT = re.compile(
    r'(?P<no>//[^\n]*|/\*.*?\*/)|(?P<text>"(?P<plain>(?:[^"\\\n]|\\.)*)"|\'(?P<other>(?:[^\'\\\n]|\\.)*)\'|`(?P<raw>(?:[^`\\]|\\.)*)`)', re.S)
_TEST_MODULE = re.compile(r"#\[cfg\(test\)\]\s*(?:#\[[^\]]*\]\s*)*mod \w+ \{")


def _scan(text: str, suffix: str) -> tuple[str, list[str]]:
    literals: list[str] = []

    def keep(m: re.Match[str]) -> str:
        parts = m.groupdict()
        if parts["no"] is not None:
            return " "
        if parts["text"] is not None:
            literals.append(next((parts[k] for k in ("plain", "other", "raw") if parts.get(k) is not None), ""))
        return m.group(0)

    code = {".py": _PYTHON, ".rs": _RUST}.get(suffix, _SCRIPT).sub(keep, text)
    if suffix == ".rs" and (tests := _TEST_MODULE.search(code)):
        # Tests are written last. Anything after them is dropped too, which can
        # only cost evidence, never invent it.
        return _scan(code[: tests.start()], suffix)
    return code, literals


def code_of(text: str, suffix: str) -> str:
    """The text without comments or test modules, runs of white space made one space."""
    return re.sub(r"\s+", " ", _scan(text, suffix)[0])


def literals_of(text: str, suffix: str) -> list[str]:
    """Every string written in the code, comments and test modules not counted."""
    return _scan(text, suffix)[1]


@lru_cache(maxsize=None)
def code_in(path: str) -> str:
    """[`code_of`] one file of the repository, by its path from the root."""
    file = REPO / path
    assert file.is_file(), f"`{path}` is named as evidence and is not a file"
    assert "tests" not in file.relative_to(REPO).parts, f"`{path}` is a test, and a test is not a reader"
    return code_of(file.read_text(), file.suffix)


def holds(path: str, line: str) -> bool:
    """Whether `line` is in the CODE of `path`, however it is wrapped."""
    return re.sub(r"\s+", " ", line).strip() in code_in(path)
