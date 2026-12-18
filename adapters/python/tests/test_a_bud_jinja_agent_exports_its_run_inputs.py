"""A Jinja agent's run inputs come back as run inputs: a template reads them as `run_inputs.<name>` in
`{{ }}` and `{% %}` alike, `-` written `_` (spec 035, export)."""

from __future__ import annotations

import subprocess
from pathlib import Path

import yaml

from pact_adapters import bud_prompt_config as bud
from pact_adapters.loader import pact_binary

TEMPLATE = (
    "## Shop\n\nYou answer support mail for {{ run_inputs.shop_name }}.\n"
    '{% if run_inputs.tier == "gold" %}This customer is a gold member: offer the free returns label.{% endif %}\n\n'
    '## Sign-off\n\nSign every reply as {{ run_inputs.brand_voice | default("the support team") }}.\n'
)

SOURCE = {
    "name": "instructions-jinja",
    "workspace-id": "instructions-jinja-0001",
    "template-language": "jinja",
    "agents": {
        "instructions-jinja": {
            "name": "instructions-jinja",
            "description": "Answers support mail for whichever shop it is working for.",
            "instructions": TEMPLATE,
            "run-inputs": {
                "shop-name": "text",
                "tier": "one of gold, silver",
                "brand-voice": "text, optional",
            },
            "accepts": {"message": "text"},
        }
    },
}


def _bundle():
    d = bud.drafts(SOURCE)["payload"]["agents"]["instructions-jinja"]
    return {
        "key": "instructions-jinja",
        "bud_name": "instructions-jinja",
        "display_name": "instructions-jinja",
        "description": SOURCE["agents"]["instructions-jinja"]["description"],
        "prompt_config": {
            "system_prompt": d["instructions"]["system_prompt"],
            "messages": [],
            "input_schema": (d.get("input_schema") or {}).get("schema"),
        },
        "deployment": {"name": "sonnet", "model_uri": "claude-sonnet-5-5"},
    }


def _payload():
    workspace = {"name": "instructions-jinja", "workspace-id": "instructions-jinja"}
    return bud.entries([_bundle()], None, workspace=workspace)["payload"]


def test_the_template_is_imported_with_bud_names():
    system = bud.drafts(SOURCE)["payload"]["agents"]["instructions-jinja"][
        "instructions"
    ]["system_prompt"]
    assert '{% if tier == "gold" %}' in system and "{{ shop_name }}" in system
    assert '{{ brand_voice | default("the support team") }}' in system


def test_every_variable_the_template_reads_is_a_run_input_again():
    p = _payload()
    agent = p["files"]["agents/instructions-jinja.yaml"]
    assert agent["run-inputs"] == {
        "shop-name": "text",
        "tier": "one of gold, silver",
        "brand-voice": "text, optional",
    }
    assert agent["accepts"] == {"message": "text"}
    assert agent["instructions"].strip() == TEMPLATE.strip()
    assert p["workspace"].get("template-language") == "jinja"


def test_the_exported_tree_reads_clean(tmp_path: Path):
    p = _payload()
    (tmp_path / "workspace.yaml").write_text(
        yaml.safe_dump({**p["workspace"], "allow-egress": ["llm"]})
    )
    for path, data in bud.serialise(p).items():
        f = tmp_path / path
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_bytes(data)
    r = subprocess.run(
        [str(pact_binary()), "check", str(tmp_path)], capture_output=True, text=True
    )
    assert r.returncode == 0, r.stdout + r.stderr


def test_a_round_trip_keeps_the_template_and_its_inputs():
    p = _payload()
    again = {
        **p["workspace"],
        "agents": {"instructions-jinja": p["files"]["agents/instructions-jinja.yaml"]},
    }
    first = bud.drafts(SOURCE)["payload"]["agents"]["instructions-jinja"][
        "instructions"
    ]
    second = bud.drafts(again)["payload"]["agents"]["instructions-jinja"][
        "instructions"
    ]
    assert second["system_prompt"] == first["system_prompt"]
    assert [(v["name"], v["required"]) for v in second["input"]["variables"]] == [
        (v["name"], v["required"]) for v in first["input"]["variables"]
    ]
