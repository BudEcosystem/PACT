"""A turn's images and documents, written into the PACT or named as a run input, come into a Bud message
and go back out unchanged (spec 035, files in prompt messages)."""

from __future__ import annotations

import subprocess
from pathlib import Path

import yaml

from pact_adapters import bud_prompt_config as bud
from pact_adapters.loader import pact_binary

IMAGE_URL = "https://example.com/samples/kettle.png"
IMAGE_DATA = "data:image/png;base64,iVBORw0KGgo="
DOC_URL = "https://example.com/samples/invoice.pdf"

ORIGINAL = {
    "name": "desk",
    "workspace-id": "w-1",
    "agents": {
        "desk": {
            "name": "Desk",
            "description": "Answers delivery questions.",
            "instructions": "Use the photos and documents you are given.",
            "accepts": {"message": "text", "photos": "images"},
            "run-inputs": {"screenshot": "images, optional"},
            "turns": [
                {
                    "from": "user",
                    "says": "Here is the kettle and the invoice.",
                    "attaches": [
                        {"image": IMAGE_URL},
                        {"image": IMAGE_DATA},
                        {"document": DOC_URL},
                    ],
                },
                {"from": "agent", "says": "Thank you."},
                {
                    "from": "user",
                    "says": "This is what I see today.",
                    "attaches": ["run-inputs.screenshot"],
                },
                {"from": "agent", "says": "I'll compare them."},
            ],
        }
    },
}


def _bundle(cfg_overrides=None):
    d = bud.drafts(ORIGINAL)["payload"]["agents"]["desk"]
    ins = d["instructions"]
    cfg = {
        "system_prompt": ins["system_prompt"],
        "messages": ins["messages"],
        "input_schema": (d.get("input_schema") or {}).get("schema"),
        "media_inputs": ins["media_inputs"],
        **(cfg_overrides or {}),
    }
    return {
        "key": "desk",
        "bud_name": "desk-bud",
        "display_name": "Desk",
        "description": "Answers delivery questions.",
        "prompt_config": cfg,
        "deployment": {"name": "gpt-prod", "model_uri": "gpt-4.1"},
    }


def _payload(bundle):
    return bud.entries(
        [bundle], None, workspace={"name": "desk", "workspace-id": "w-1"}
    )["payload"]


def test_the_import_puts_each_file_on_its_message():
    messages = bud.drafts(ORIGINAL)["payload"]["agents"]["desk"]["instructions"][
        "messages"
    ]
    assert messages[0]["content"][1:] == [
        {"type": "image_url", "image_url": {"url": IMAGE_URL, "detail": "auto"}},
        {"type": "image_url", "image_url": {"url": IMAGE_DATA, "detail": "auto"}},
        {"type": "input_file", "file_url": DOC_URL},
    ]
    assert messages[2]["content"][1] == {
        "type": "image_url",
        "image_url": {"url": "{{ screenshot }}", "detail": "auto"},
    }


def test_the_export_writes_the_same_attachments_back():
    agent = _payload(_bundle())["files"]["agents/desk.yaml"]
    assert agent["turns"][0]["attaches"] == [
        {"image": IMAGE_URL},
        {"image": IMAGE_DATA},
        {"document": DOC_URL},
    ]
    assert agent["turns"][2]["attaches"] == ["run-inputs.screenshot"]
    assert agent["run-inputs"] == {"screenshot": "images, optional"}
    assert (
        "screenshot" not in agent["accepts"] and agent["accepts"]["message"] == "text"
    )


def test_a_template_url_read_as_text_too_is_not_carried():
    bundle = _bundle()
    cfg = bundle["prompt_config"]
    cfg["system_prompt"] = "Compare with {{ screenshot }}."
    p = _payload(bundle)
    agent = p["files"]["agents/desk.yaml"]
    assert agent["turns"][2].get("attaches") is None
    assert "message-files" in {n["row"] for n in p["not_carried"]}


def test_any_other_template_url_is_not_carried():
    bundle = _bundle()
    msgs = bundle["prompt_config"]["messages"]
    msgs[0]["content"][1] = {
        "type": "image_url",
        "image_url": {"url": "https://e.com/{{ path }}.png"},
    }
    p = _payload(bundle)
    assert p["files"]["agents/desk.yaml"]["turns"][0]["attaches"][0] == {
        "image": IMAGE_DATA
    }
    assert any(
        "template" in n.get("why", "")
        for n in p["not_carried"]
        if n["row"] == "message-files"
    )


def test_the_exported_tree_reads_clean(tmp_path: Path):
    p = _payload(_bundle())
    (tmp_path / "workspace.yaml").write_text(yaml.safe_dump(p["workspace"]))
    for path, data in bud.serialise(p).items():
        f = tmp_path / path
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_bytes(data)
    r = subprocess.run(
        [str(pact_binary()), "check", str(tmp_path)], capture_output=True, text=True
    )
    assert r.returncode == 0, r.stdout + r.stderr


def test_a_round_trip_keeps_every_attachment():
    exported = _payload(_bundle())["files"]["agents/desk.yaml"]
    again = {"name": "desk", "workspace-id": "w-1", "agents": {"desk": exported}}
    messages = bud.drafts(again)["payload"]["agents"]["desk"]["instructions"][
        "messages"
    ]
    original = bud.drafts(ORIGINAL)["payload"]["agents"]["desk"]["instructions"][
        "messages"
    ]
    assert messages == original
