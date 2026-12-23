"""What a model needs of the machine that runs it, and whether this machine has it.

A catalogue row may say how many parameters a model has (`size:`) and what a
machine needs to run it where it is served on that machine (`requires:
{memory, accelerator}`). A runtime that knows its machine leaves out a model
served only here that the machine cannot hold, with a sentence saying why; a
runtime that does not know, or a row that records nothing, leaves nothing out.

`spec/hardware-fit.yaml` holds the readings and the decisions, and the
checker (`crates/pact-loader/src/hardware.rs`) refuses a figure this module
could not read, where it is written.
"""

from __future__ import annotations

import math
import os
import re
from dataclasses import dataclass
from fractions import Fraction

#: What may stand around a figure and between it and its unit: Unicode's own white
#: space, the no-break space of a pasted `24 GB` among it. Python's `\s` and `strip()`
#: also take U+001C to U+001F, which the checker does not.
SPACE = (
    "\t\n\v\f\r \x85\xa0\u1680\u2000\u2001\u2002\u2003\u2004\u2005\u2006\u2007\u2008\u2009\u200a"
    "\u2028\u2029\u202f\u205f\u3000"
)

#: A parameter count: a number and an optional `K`, `M`, `B` or `T`
#: (thousand, million, billion, trillion), either case — `7.6B`, `405b`, `500M`.
#: The digits are ASCII; `\d` would take any script's.
_COUNT = re.compile(rf"([0-9]+(?:\.[0-9]+)?)[{SPACE}]*([kKmMbBtT]?)")
_COUNT_SCALE = {"": 1, "k": 10**3, "m": 10**6, "b": 10**9, "t": 10**12}

#: An amount of memory: a number and a unit, with or without a space between —
#: decimal `KB`, `MB`, `GB`, `TB` or binary `KiB`, `MiB`, `GiB`, `TiB`. A bare
#: number is refused: bytes and gigabytes differ by a factor nobody should guess.
_BYTES = re.compile(rf"([0-9]+(?:\.[0-9]+)?)[{SPACE}]*([KMGT]i?B)")
_BYTES_SCALE = {
    "KB": 10**3, "MB": 10**6, "GB": 10**9, "TB": 10**12,
    "KiB": 2**10, "MiB": 2**20, "GiB": 2**30, "TiB": 2**40,
}


def count_of(written: object) -> "Fraction | None":
    """A `size:` figure's value as a number of parameters, or `None` when it does not read.

    Exactly as written: `56.5832K` is 56583.2, which no double holds, and a unit filled
    to its last byte is decided by the difference. `unknown` reads as `None` too; the
    checker tells the two apart.
    """
    if isinstance(written, bool) or not isinstance(written, str | int | float):
        return None
    match = _COUNT.fullmatch(str(written).strip(SPACE))
    if match is None:
        return None
    count = Fraction(match.group(1)) * _COUNT_SCALE[match.group(2).lower()]
    return count if count > 0 else None


def parameters_of(written: object) -> "float | None":
    """`count_of` as the number a catalogue row keeps."""
    count = count_of(written)
    return None if count is None else float(count)


def bytes_of(written: object) -> "int | None":
    """A `requires.memory:` figure's value in bytes, or `None` when it does not read."""
    if not isinstance(written, str):
        return None
    match = _BYTES.fullmatch(written.strip(SPACE))
    if match is None:
        return None
    # Taken exactly, and a half goes up; `round` sends one to the even number.
    amount = math.floor(Fraction(match.group(1)) * _BYTES_SCALE[match.group(2)] + Fraction(1, 2))
    return amount if amount > 0 else None


def shown(amount: int) -> str:
    """Bytes as a sentence prints them: gigabytes to one decimal, a half going up, `.0`
    dropped — `8 GB`, `15.6 GB`."""
    whole, tenth = divmod((amount + 5 * 10**7) // 10**8, 10)
    return f"{whole}.{tenth} GB" if tenth else f"{whole} GB"


@dataclass(frozen=True)
class Machine:
    """What a runtime knows about the machine it runs on.

    `None` means the runtime does not know, and nothing is judged on it.
    `accelerator_memory_bytes` of `0` means the machine has no accelerator.
    """

    memory_bytes: "int | None" = None
    accelerator_memory_bytes: "int | None" = None


def this_machine() -> Machine:
    """The memory this process's machine reports. Its accelerator is not known here."""
    try:
        pages, size = os.sysconf("SC_PHYS_PAGES"), os.sysconf("SC_PAGE_SIZE")
    except (AttributeError, ValueError, OSError):  # a platform with no sysconf names
        return Machine()
    return Machine(memory_bytes=pages * size if pages > 0 and size > 0 else None)


def fits(memory_written: str, memory_bytes: "int | None", accelerator: str, machine: Machine) -> tuple[bool, str]:
    """Whether `machine` can run a model that needs `memory_bytes` (written `memory_written`).

    `accelerator` is the row's `requires.accelerator:` (`gpu` or `none`). A
    figure the row does not record, or a machine figure the runtime does not
    know, is never a reason to leave the model out.
    """
    if accelerator == "gpu":
        have = machine.accelerator_memory_bytes
        if have == 0:
            return False, "runs only on an accelerator, and this machine has none"
        if have is not None and memory_bytes is not None and memory_bytes > have:
            return False, f"needs {memory_written} of accelerator memory, and this machine has {shown(have)}"
        return True, ""
    have = machine.memory_bytes
    if have is not None and memory_bytes is not None and memory_bytes > have:
        return False, f"needs {memory_written} of memory, and this machine has {shown(have)}"
    return True, ""
