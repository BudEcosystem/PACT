"""The ground the serving ports stand on: the tables as written, one set of cases, one
name for each decider in both ports, and one driver between them.

What each decider answers is held by the test of its own table. This file holds what
all of those take for granted, so that a case nobody replays, a decider one port calls
by another name, or a table read as something it does not say is caught here.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

import serving_kit as kit  # noqa: E402
from pact_adapters.serving import cadence_order, change, fit, hardware, quantity_order  # noqa: E402


def every_scalar(node: object) -> "list[object]":
    if isinstance(node, dict):
        return [s for k, v in node.items() for s in [k, *every_scalar(v)]]
    if isinstance(node, list):
        return [s for v in node for s in every_scalar(v)]
    return [node]


@pytest.mark.parametrize("table", sorted(kit.TABLES))
def test_a_table_is_read_as_the_text_it_is_written_in(table: str) -> None:
    """A port decides the line, not what YAML made of it.

    Mutation, measured: reading with `yaml.SafeLoader` fails this for the tables
    that write a figure or a `yes`, and the two below.
    """
    read = kit.TABLES[table]()
    assert read
    assert {type(s) for s in every_scalar(read)} == {str}


def test_the_words_yaml_would_change_are_the_words_written() -> None:
    """`on:` is a key of `units:` and not `True`; a share of 0.10 keeps its zero;
    a `yes` is the word."""
    assert [u["on"] for u in hardware()["units"] if "on" in u][:1] == ["device"]
    assert fit()["layouts"][0]["fits"] == "no"
    assert change()["fencing"]["generation"]["monotonic"] == "yes"


def test_the_orders_are_the_schemas_own() -> None:
    """Coarsest first, and the quantities as `spec/schema.yaml` lists them."""
    assert cadence_order() == (
        "session", "turn", "request", "phase", "chunk", "round", "step", "layer",
    )
    assert quantity_order()[:3] == ("text-tokens", "cached-text-tokens", "images")
    assert len(quantity_order()) == len(set(quantity_order())) == 16


@pytest.mark.parametrize("fixture", sorted(kit.FILES))
def test_a_fixture_says_what_it_holds_and_asks_only_what_is_decided(fixture: str) -> None:
    """Every case is under one name, is asked of a decider this file may hold, and says
    its whole answer; the file is laid out one way, so a change to it reads as one."""
    text = (kit.FIXTURES / f"{fixture}.json").read_text(encoding="utf-8")
    held = json.loads(text)
    assert list(held) == ["about", "cases"]
    assert "Replayed by" in held["about"]
    assert held["cases"]
    for case in held["cases"]:
        assert list(case) == ["name", "decider", "case", "expect"], case.get("name")
        assert case["decider"] in kit.FILES[fixture], case["name"]
    names = [c["name"] for c in held["cases"]]
    assert len(names) == len(set(names)), "two cases of one name"
    assert text == json.dumps(held, indent=1, ensure_ascii=False) + "\n"


def test_every_decider_has_one_home_among_the_fixtures() -> None:
    homes = [d for held in kit.FILES.values() for d in held]
    assert sorted(homes) == sorted(kit.DECIDERS)


def test_both_ports_call_a_decider_by_one_name() -> None:
    """Mutation, measured: renaming one entry of `index.ts` fails this."""
    index = (kit.PORT / "src" / "serving" / "index.ts").read_text(encoding="utf-8")
    table = index.split("export const DECIDERS", 1)[1].split("= {", 1)[1].split("\n};", 1)[0]
    there = re.findall(r'^  "?([a-z-]+)"?: decide[A-Z]\w*,$', table, re.M)
    assert sorted(there) == sorted(kit.DECIDERS)


def test_the_driver_asks_the_second_port_and_says_when_it_cannot() -> None:
    """No case is no answer; a name nothing has is a failure and not an empty list."""
    assert kit.typescript("quantity", []) == []
    with pytest.raises(AssertionError, match="nothing here decides 'constructor'"):
        kit.typescript("constructor", [])


def test_a_table_named_by_its_word_reaches_a_decider_whole(monkeypatch: pytest.MonkeyPatch) -> None:
    seen: list[dict] = []
    monkeypatch.setitem(kit.DECIDERS, "topology", lambda case: seen.append(case) or {"is": True})
    asked = {"path": "work", "table": "change"}
    assert kit.decide("topology", asked) == {"is": True}
    assert seen[0]["table"] is change()
    assert asked["table"] == "change", "the case itself is left as it was"


def test_a_tables_text_becomes_the_value_an_answer_holds() -> None:
    assert kit.answered({"fits": "yes", "bytes": "14000000000", "on": "device", "of": ["no", "unknown"]}) == {
        "fits": True, "bytes": 14000000000, "on": "device", "of": [False, None],
    }
