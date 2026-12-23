"""A length of time is one number of milliseconds in both ports, or it is not one.

`limits.seconds` and `limits.ts` `seconds` read what the checker reads: digits are the ten
of ASCII, one point is one point, and white space is Unicode's White_Space, which holds a
no-break space and the next-line mark and holds neither a byte order mark nor a control
character. Measured before: `1..5s` was one and a half seconds in one port and an error in
the other, `１s` was a second in Python alone, and `5s` after a byte order mark was five
seconds in TypeScript alone.

Mutation, measured: `\\d` or `\\s` in place of the two sets, in either port, fails this.
"""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

import serving_kit as kit  # noqa: E402
from pact_adapters.limits import seconds, whole_milliseconds  # noqa: E402

#: What is written, and the whole milliseconds it is, or `None` where it is no length.
WRITTEN: dict[str, "int | None"] = {
    "5s": 5000,
    "1.5s": 1500,
    "5\u00a0s": 5000,
    "5\u0085s": 5000,
    "\u00a05s ": 5000,
    "1..5s": None,
    "\uff11s": None,
    "\u0665s": None,
    "\ufeff5s": None,
    "5s\ufeff": None,
    "5\u001cs": None,
    "5s\u001f": None,
    "5 constructor": None,
    # Half of one goes up, and what is not half goes to the nearest.
    "699.9999ms": 700,
    "0.4ms": 0,
    "0.5ms": 1,
    "1.234567s": 1235,
}


def test_this_port_reads_each_as_written() -> None:
    said = {w: None if (s := seconds(w)) is None else whole_milliseconds(s) for w in WRITTEN}
    assert said == WRITTEN


def test_the_second_port_reads_each_the_same() -> None:
    if shutil.which("node") is None:
        pytest.skip("node is not on PATH, so the second port cannot be asked")
    module = json.dumps((kit.PORT / "src" / "limits.ts").as_uri())
    ran = subprocess.run(
        ["node", "--experimental-strip-types", "--no-warnings", "--input-type=module", "-e",
         f'import {{ readFileSync }} from "node:fs"; import {{ milliseconds, seconds }} from {module};'
         'const asked = JSON.parse(readFileSync(0, "utf8"));'
         "const read = (w) => { const s = seconds(w); return s === null ? null : milliseconds(s); };"
         "process.stdout.write(JSON.stringify(asked.map(read)));"],
        input=json.dumps(list(WRITTEN)), capture_output=True, text=True, timeout=60,
    )
    assert ran.returncode == 0, ran.stderr
    assert dict(zip(WRITTEN, json.loads(ran.stdout))) == WRITTEN
