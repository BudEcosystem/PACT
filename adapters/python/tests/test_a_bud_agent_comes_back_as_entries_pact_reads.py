"""The Bud module (P22), the other way: a Bud agent team as PACT entries.

The bundle is what Bud's export gathers: the version's stored config plus the names its ids
refer to. The entries are checked two ways: field by field against what import made, and
by writing them as a tree the real loader reads clean.
"""

from __future__ import annotations

import json
import subprocess
from pathlib import Path

import yaml

from pact_adapters import bud_prompt_config as bud
from pact_adapters.loader import pact_binary

ORIGINAL = {
    "name": "desk",
    "workspace-id": "w-1",
    "agents": {
        "desk": {
            "name": "Desk",
            "description": "Answers tickets.",
            "instructions": "Help {{run-inputs.customer-id}}. Remember {{remembers.tone}}.",
            "run-inputs": {"customer-id": "text"},
            "accepts": {"message": "text"},
            "answers-with": {"decision": "one of approved, declined"},
        }
    },
}


def _bundle(**over):
    drafts = bud.drafts(ORIGINAL)["payload"]["agents"]["desk"]
    ins = drafts["instructions"]
    bundle = {
        "key": "desk",
        "bud_name": "desk-bud",
        "display_name": "Desk",
        "description": "Answers tickets.",
        "prompt_config": {
            "system_prompt": ins["system_prompt"],
            "messages": [
                {"role": "user", "content": "Hi"},
                {"role": "assistant", "content": "Hello {{ customer_id }}"},
            ],
            "input_schema": drafts["input_schema"]["schema"],
            "output_schema": drafts["output_schema"]["schema"],
            "model_settings": {
                "temperature": 0.4,
                "reasoning": {"enabled": False},
                "seed": 7,
            },
            "llm_retry_limit": 3,
            "context_management": {"compaction": "off"},
            "client_metadata": {"secret": "never"},
        },
        "deployment": {"name": "qwen-prod", "model_uri": "qwen2.5-7b-instruct"},
        "connections": [
            {
                "slug": "zendesk",
                "name": "Zendesk",
                "description": "Tickets",
                "tools": [{"name": "reply", "bud_tool_name": "zendesk__reply"}],
            }
        ],
        "native_tools": {"web_search": {"max_results": 3}},
        "skills": [
            {
                "name": "refunds",
                "files": {
                    "SKILL.md": b"---\nname: refunds\ndescription: How.\nversion: 2\n---\nBody\n"
                },
            }
        ],
        "bindings": [
            {
                "policy_name": "approvals",
                "policy_id": "p-1",
                "mode": "observe",
                "applies_to": ["end_user"],
                "applies_when": [
                    {"key": "bud.channel", "op": "eq", "value": "slack"},
                    {"key": "bud.project_id", "op": "eq", "value": "id"},
                ],
                "sticky_approval": True,
                "approver_emails": ["lead@example.com"],
                "min_approvals": 1,
                "escalation_target": {"include_invoker": True, "ttl_secs": 600},
                "config": {
                    "policy": {
                        "rules": [
                            {
                                "name": "ask",
                                "verdict": "require_approval",
                                "guard_types": ["pre_tool"],
                                "checks": [
                                    {"kind": "action", "patterns": ["zendesk__reply"]}
                                ],
                                "approval_policy": {"on_expiry": "deny"},
                            }
                        ]
                    }
                },
            }
        ],
        "channels": [{"provider": "slack", "reached_in": "#support"}],
    }
    bundle.update(over)
    return bundle


def _payload(bundles, original):
    env = bud.entries(
        bundles, original, workspace={"name": "desk", "workspace-id": "w-1"}
    )
    assert (
        env["kind"] == "entries" and env["bud_draft_version"] == bud.BUD_DRAFT_VERSION
    )
    return env["payload"]


def test_holes_come_back_through_the_original_inputs():
    p = _payload([_bundle()], {"document": ORIGINAL, "keys": {}})
    agent = p["files"]["agents/desk.yaml"]
    assert (
        agent["instructions"]
        == "Help {{run-inputs.customer-id}}. Remember {{remembers.tone}}."
    )
    assert agent["run-inputs"] == {"customer-id": "text"}
    assert agent["answers-with"] == {"decision": "one of approved, declined"}
    assert agent["checks-at-most"] == 4
    assert agent["name"] == "Desk" and agent["alias"] == "desk-bud"
    assert agent["turns"][1] == {
        "from": "agent",
        "says": "Hello {{run-inputs.customer-id}}",
    }


def test_settings_and_the_model_carry_their_aliases():
    agent = _payload([_bundle()], {"document": ORIGINAL, "keys": {}})["files"][
        "agents/desk.yaml"
    ]
    assert (
        agent["settings"]["thinking"] == "none"
        and agent["settings"]["temperature"] == 0.4
    )
    assert agent["model"] == [{"id": "qwen2.5-7b-instruct", "alias": "qwen-prod"}]
    assert "context-policy" not in agent


def test_policy_settings_leave_out_conditions_on_bud_ids():
    p = _payload([_bundle()], {"document": ORIGINAL, "keys": {}})
    agent = p["files"]["agents/desk.yaml"]
    assert agent["policy-settings"]["approvals"] == {
        "mode": "observe",
        "callers": ["end-users"],
        "when": [{"fact": "channel", "op": "eq", "value": "slack"}],
        "remember-approval": "yes",
    }
    assert any("project_id" in n for n in agent["x-bud"]["notes"])
    assert p["files"]["policies/approvals.yaml"]["ask-a-person"][0]["when"] == [
        {"tool": "zendesk/reply"}
    ]
    q = p["files"]["questions/approvals-approval.yaml"]
    assert (
        q["asked-of"] == ["lead@example.com", "the-requester"]
        and q["answer-within"] == "600s"
    )


def test_a_skill_keeps_its_bytes_but_two_frontmatter_edits():
    files = _payload([_bundle()], None)["files"]
    skill = files["skills/refunds/SKILL.md"].decode()
    front = yaml.safe_load(skill.split("---")[1])
    assert (
        front["metadata"] == {"version": "2"}
        and front["alias"] == "refunds"
        and "version" not in front
    )
    assert skill.endswith("Body\n")


def test_native_tools_become_host_tools_and_secrets_never_leave():
    p = _payload([_bundle()], None)
    files = p["files"]
    assert files["resources/desk-web-search.yaml"]["resource-kind"] == "host-tool"
    assert files["resources/desk-web-search.yaml"]["settings"] == {"max-results": 3}
    assert "desk-web-search" in files["agents/desk.yaml"]["uses"]
    assert "never" not in json.dumps(
        {k: v for k, v in files.items() if not isinstance(v, bytes)}
    )


def test_the_entries_write_a_tree_the_loader_reads_clean(tmp_path: Path):
    p = _payload([_bundle()], None)
    (tmp_path / "workspace.yaml").write_text(yaml.safe_dump(p["workspace"]))
    for path, data in bud.serialise(p).items():
        f = tmp_path / path
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_bytes(data)
    r = subprocess.run(
        [str(pact_binary()), "check", str(tmp_path)], capture_output=True, text=True
    )
    assert r.returncode == 0, r.stdout + r.stderr


def test_a_bud_agent_as_bud_keeps_it_still_writes_a_tree_the_loader_reads_clean(tmp_path: Path):
    """What real Bud agents carry: an empty system prompt, Code Interpreter with only a CPU count, a preset
    policy (no body) with settings, a skill whose files storage lost, and SKILL.md keys PACT has no field for."""
    preset = {**_bundle()["bindings"][0], "policy_name": "tool-escalation", "policy_id": "p-preset", "config": None}
    b = _bundle(
        prompt_config={**_bundle()["prompt_config"], "system_prompt": "  "},
        native_tools={"code_interpreter": {"cpu": 4, "ram_gb": None, "languages": ["python"]}},
        bindings=[preset],
        skills=[
            {"name": "gone", "files": {}},
            {
                "name": "extras",
                "files": {
                    "SKILL.md": b"---\nname: extras\ndescription: Has extra keys.\ncore: true\n"
                    b"requirements:\n  - pdfplumber\n---\nBody\n"
                },
            },
        ],
    )
    p = _payload([b], None)
    agent = p["files"]["agents/desk.yaml"]
    assert "instructions" not in agent
    assert "gone" not in agent.get("uses", []) and "extras" in agent["uses"]
    assert "tool-escalation" not in (agent.get("policy-settings") or {})
    assert any(g.get("policy") == "tool-escalation" and g.get("settings") for g in agent["x-bud"]["governance"])
    skill = p["files"]["skills/extras/SKILL.md"].decode()
    front = yaml.safe_load(skill.split("---")[1])
    assert "core" not in front and front["metadata"]["core"] == "true"
    assert front["metadata"]["requirements"] == '["pdfplumber"]'
    sandbox = next(v for k, v in p["files"].items() if k.startswith("resources/") and v.get("resource-kind") == "sandbox")
    assert sandbox["size"] == {"cpus": 4, "memory": "2GB"}
    assert _errors(tmp_path / "empty", p) == ["schema/missing-field: An agent must have 'instructions'."]
    b["prompt_config"] = {**b["prompt_config"], "system_prompt": "Answer the ticket."}
    assert _errors(tmp_path / "written", _payload([b], None)) == []


def _errors(root: Path, p) -> list:
    root.mkdir(parents=True)
    (root / "workspace.yaml").write_text(yaml.safe_dump(p["workspace"]))
    for path, data in bud.serialise(p).items():
        f = root / path
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_bytes(data)
    r = subprocess.run([str(pact_binary()), "check", "--json", str(root)], capture_output=True, text=True)
    report = json.loads(r.stdout or "{}")
    return [f"{d['rule']}: {d['message']}" for d in report.get("diagnostics", []) if d["severity"] == "error"]


def test_an_exported_catalogue_row_names_the_bud_model_on_the_way_back(tmp_path: Path):
    """Export writes a row for a model PACT's catalogue lacks; re-import must read its also-known-as."""
    b = _bundle(deployment={"name": "openai-gpt-4-1", "model_uri": "openai/gpt-4.1"})
    p = _payload([b], None)
    assert p["files"]["agents/desk.yaml"]["model"][0] == {"id": "gpt-4-1", "alias": "openai-gpt-4-1"}
    root = tmp_path / "w"
    root.mkdir()
    (root / "workspace.yaml").write_text(yaml.safe_dump(p["workspace"]))
    for path, data in bud.serialise(p).items():
        f = root / path
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_bytes(data)
    doc = json.loads(subprocess.run([str(pact_binary()), "show", str(root)], capture_output=True, text=True).stdout)
    match = bud.facts(doc)["payload"]["agents"]["desk"]["model_match"]["models"][0]
    assert match["alias"] == "openai-gpt-4-1" and "gpt-4.1" in match["names"], match


def test_an_interceptor_bud_cant_hold_is_named_in_review():
    """refund-desk's stop-runaway-refunds counts refunds and stops the run: Bud has no counter, so it's Can't convert."""
    doc = json.loads(
        subprocess.run([str(pact_binary()), "show", str(Path(__file__).resolve().parents[3] / "examples" / "refund-desk")],
                       capture_output=True, text=True).stdout
    )
    notes = bud.drafts(doc)["payload"]["agents"]["refund-desk"]["notes"]
    lost = [(n["group"], n["line"]) for n in notes if n.get("kind") == "cant_convert" and n.get("interceptor")]
    assert ("Governance", "Count-based stop") in lost


def test_a_skill_with_helper_folders_exports_clean(tmp_path: Path):
    """P23: an Agent Skills bundle with a `core/` package and a `requirements.txt` loads, so it exports."""
    b = _bundle(
        prompt_config={**_bundle()["prompt_config"], "system_prompt": "Answer the ticket."},
        skills=[{
            "name": "gif",
            "files": {
                "SKILL.md": b"---\nname: gif\ndescription: Makes small GIFs.\n---\nUse core.\n",
                "core/easing.py": b"x = 1\n",
                "requirements.txt": b"pillow\n",
                "scripts/make.py": b"print('gif')\n",
            },
        }],
    )
    assert _errors(tmp_path / "w", _payload([b], None)) == []
