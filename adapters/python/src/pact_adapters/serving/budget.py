"""What a unit's weights and engine come to, and whether its devices hold them.

`spec/hardware-fit.yaml` `budget:`, `weights:`, `units:` and `fits:`. Amounts of
memory are whole bytes.

A decider takes one case and answers one JSON object. A number in a case may
arrive as a number or as its text, and both mean the same; an answer's numbers
are numbers, a yes or no is a boolean, and something unknown is `None`.
"""

from __future__ import annotations

import math
import re
from collections.abc import Mapping
from fractions import Fraction
from typing import Any

from .. import machine
from ..machine import shown as _shown
from .amounts import nearest, number_of, plain, proportion_of, text_of


class _Refused(Exception):
    """A figure that does not read, and why. `unknown` reads: nobody knows it."""


def _split(text: str) -> tuple[str, str]:
    """The figure in front, and the unit after it."""
    figure, unit = re.fullmatch(r"([^A-Za-z]*)(.*)", text, re.S).groups()
    return text_of(figure), unit


def _why_not_a_size(text: str) -> str:
    figure, unit = _split(text)
    decimal = re.fullmatch(r"-?[0-9]+(?:\.[0-9]+)?", figure)
    if re.fullmatch(r"[KMGT]i?B", unit, re.I):
        return "a size counts parameters, not bytes"
    if decimal and (word := re.fullmatch(r"(thousand|million|billion|trillion)s?", unit, re.I)):
        letter = "K" if word[1].lower() == "thousand" else unit[0].upper()
        return f"the unit is one letter: `{figure}{letter}`"
    if not decimal or not re.fullmatch(r"[KMBT]?", unit, re.I):
        return "not a count"
    return "a count is not negative" if figure.startswith("-") else "a model has at least one parameter"


def _why_not_memory(text: str) -> str:
    figure, unit = _split(text)
    if not re.fullmatch(r"[0-9]+(?:\.[0-9]+)?", figure):
        return "not an amount of memory"
    if not unit:
        return "a bare number could be bytes or gigabytes"
    if re.fullmatch(r"[KMGT]i?B", unit):
        return "running a model takes some memory"
    if unit in ("B", "b"):
        return "a memory figure is an amount of memory, not a parameter count"
    if re.fullmatch(r"[KMGT]i?", unit, re.I):
        return "the unit is `GB` or `GiB`"
    if re.fullmatch(r"[KMGT]i?B", unit, re.I):
        return "units are written `GB`, `GiB`, as a datasheet writes them"
    return "not an amount of memory"


def _amount(written: Any) -> "int | None":
    """An amount of memory; `None` for one that is `unknown`. Raises on one that does not read."""
    text = text_of(written)
    amount = machine.bytes_of(text)
    if amount is None and text != "unknown":
        raise _Refused(_why_not_memory(text))
    return amount


def _bytes(written: Any) -> "int | None":
    """What a class or a machine holds; `None` where nothing that reads says so."""
    return None if written is None else machine.bytes_of(text_of(written))


def decide_weights(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{parameters, bits}` → `{bytes}`, to the nearest whole byte; `None` for a size that
    is `unknown`."""
    size = text_of(case["parameters"])
    parameters, bits = machine.count_of(size), number_of(case["bits"])
    if parameters is None and size != "unknown":
        return {"refused": _why_not_a_size(size)}
    if parameters is None or bits is None:
        return {"bytes": None}
    return {"bytes": nearest(parameters * Fraction(bits) / 8)}


def _on_devices(unit: Mapping[str, Any], memory: "int | None") -> "tuple[int, str] | None":
    """What the devices of a unit hold, down to a whole byte, and how that is worked out."""
    if memory is None:
        return None
    devices = int(text_of(unit["devices"]))
    fraction, share = (number_of(unit.get(key, 1)) for key in ("device-fraction", "share"))
    how = f"{devices} device{'' if devices == 1 else 's'} × {_shown(memory)}"
    how += f" × {plain(fraction)} of each" if fraction < 1 else ""
    how += f" × a share of {plain(share)}" if share < 1 else ""
    return math.floor(devices * memory * proportion_of(fraction) * proportion_of(share)), how


def _on_machines(unit: Mapping[str, Any], memory: "int | None") -> "tuple[int, str] | None":
    """What its machines hold. A CPU class that writes no `host-memory` holds devices ×
    memory; any other class that writes none does not say."""
    host = _bytes(unit.get("host-memory"))
    if host is not None:
        pods = int(text_of(unit.get("pods", 1)))
        return pods * host, f"{pods} machine{'' if pods == 1 else 's'} × {_shown(host)}"
    if memory is None or unit.get("kind") != "cpu":
        return None
    devices = int(text_of(unit["devices"]))
    return devices * memory, f"{devices} × {_shown(memory)}"


def decide_unit(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{unit, terms}` → `{fits, on, says}`. `fits` is true, false, `None` where a term is
    `unknown`, or `"undecided"` where the class does not say what it holds; `on` is
    `device` or `host` when it does not fit, the devices asked first, and `says` why. A
    case names no pool or class, so its sentence calls them `p` and `c`, as the table's
    rows do."""
    unit, cpu = case["unit"], case["unit"].get("kind") == "cpu"
    memory = _bytes(unit.get("memory"))
    # A CPU class has no device memory of its own: its machine holds every term.
    sides: dict[str, list[tuple[str, int | None]]] = {"device": [], "host": []}
    try:
        for term in case["terms"]:
            on_host = cpu or term.get("lives-on") == "host"
            sides["host" if on_host else "device"].append((term["what"], _amount(term["amount"])))
    except _Refused as why:
        return {"refused": str(why)}
    fits: "bool | str | None" = "undecided"
    for on, terms, holds, place in (
        ("device", sides["device"], _on_devices(unit, memory), "device memory"),
        ("host", sides["host"], _on_machines(unit, memory), "the machine's memory"),
    ):
        if not terms or holds is None:
            continue
        have, how = holds
        need = sum(amount or 0 for _, amount in terms)
        if need > have:
            each = " + ".join(f"{what} {'unknown' if n is None else _shown(n)}" for what, n in terms)
            return {"fits": False, "on": on, "says": (
                f"Pool 'p' needs {_shown(need)} of {place} on 'c' — {each} — and one member has "
                f"{_shown(have)}: {how}."
            )}
        if any(amount is None for _, amount in terms):
            fits = None
        elif fits == "undecided":
            fits = True
    return {"fits": fits, "on": None, "says": None}


def decide_hardware(case: Mapping[str, Any]) -> dict[str, Any]:
    """`{memory, accelerator, machine, served-elsewhere}` → `{fits, says}`: whether a
    machine can run a model where it is served."""
    if text_of(case.get("served-elsewhere", "no")) == "yes":
        return {"fits": True, "says": None}
    knows, needs = case.get("machine") or {}, text_of(case.get("memory", "unknown"))
    on = text_of(case.get("accelerator", "none"))
    # Only the memory the model would run in is asked about.
    has = knows.get("accelerator-memory" if on == "gpu" else "memory", "unknown")
    try:
        need = _amount(needs)
        have = 0 if on == "gpu" and has == "none" else _amount(has)
    except _Refused as why:
        return {"refused": str(why)}
    here = machine.Machine(**{"accelerator_memory_bytes" if on == "gpu" else "memory_bytes": have})
    fits, says = machine.fits(needs, need, on, here)
    return {"fits": fits, "says": says or None}
