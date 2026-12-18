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
    # P26: the binding's escalation is the question its settings name.
    assert agent["policy-settings"]["approvals"] == {
        "mode": "observe",
        "callers": ["end-users"],
        "when": [{"fact": "channel", "op": "eq", "value": "slack"}],
        "asks": "approvals-approvers",
    }
    assert p["files"]["questions/approvals-approvers.yaml"]["remember-approval"] == "yes"
    assert p["files"]["questions/approvals-approvers.yaml"]["asked-of"] == ["lead@example.com", "the-requester"]
    assert "x-bud" not in agent
    assert any(
        line["row"] == "bud-id-condition" and line["kind"] == "left_out" and "project_id" in line["what"]
        for line in p["not_carried"]
    )
    # P26: the rule names its calls with Bud's own patterns, as written.
    assert p["files"]["policies/approvals.yaml"]["ask-a-person"][0]["patterns"] == ["zendesk__reply"]
    # P26: the wait is not carried; silence is the runtime's, so the question writes neither.
    q = p["files"]["questions/approvals-approvers.yaml"]
    assert q["asked-of"] == ["lead@example.com", "the-requester"]
    assert "answer-within" not in q and "if-nobody-answers" not in q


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
    # P24: a preset is a policy the runtime keeps, by name, and its settings name it; P26: the
    # settings name its escalation as well.
    assert agent["policy-settings"]["tool-escalation"]["mode"] == "observe"
    assert agent["policy-settings"]["tool-escalation"]["asks"] == "tool-escalation-approvers"
    assert p["files"]["policies/tool-escalation.yaml"] == {
        "description": "tool-escalation, kept by the runtime.",
        "alias": "tool-escalation",
        "provided-by": "the-runtime",
    }
    assert "tool-escalation" in agent["policy"] and "x-bud" not in agent
    assert any(line["row"] == "skill-unreadable" and line["entity"] == "skills/gone" for line in p["not_carried"])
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


# ── D-52: export writes what Bud knows of the model as a full catalogue row; import reads it back (D-51) ──

CLOUD_DEP = {
    "name": "openai-gpt-4-1", "model_uri": "openai/gpt-4.1", "provider": "openai", "as_of": "2026-12-01",
    "model_name": "openai-gpt-4-1", "cloud": True, "source": "openai", "family": None,
    "modality": ["text_input", "image_input", "text_output"], "supported_endpoints": ["/v1/chat/completions"],
    "tool_calling": True, "reasoning": None, "context_length": 1047576, "model_size": None, "engine_type": None,
    "cost_in": 2.0, "cost_out": 8.0,
}
LOCAL_DEP = {
    "name": "qwen-prod", "model_uri": "Qwen/Qwen2.5-7B-Instruct", "provider": "local", "as_of": "2026-12-01",
    "model_name": "qwen-7b", "cloud": False, "source": "local", "family": "qwen2",
    "modality": ["text_input", "text_output"], "supported_endpoints": ["/v1/chat/completions", "/v1/documents"],
    "tool_calling": False, "reasoning": True, "context_length": 32768, "model_size": 7_600_000_000,
    "engine_type": "vllm", "cost_in": 0.12, "cost_out": 0.12,
}


def _write(root: Path, p) -> dict:
    root.mkdir(parents=True)
    (root / "workspace.yaml").write_text(yaml.safe_dump(p["workspace"]))
    for path, data in bud.serialise(p).items():
        f = root / path
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_bytes(data)
    return json.loads(subprocess.run([str(pact_binary()), "show", str(root)], capture_output=True, text=True).stdout)


def test_a_cloud_models_full_row_says_what_bud_knows(tmp_path: Path):
    p = _payload([_bundle(deployment=CLOUD_DEP)], None)
    assert p["files"]["agents/desk.yaml"]["model"][0] == {"id": "gpt-4-1", "alias": "openai-gpt-4-1"}
    row = p["files"]["models/catalog.yaml"]["models"]["gpt-4-1"]
    assert row["also-known-as"] == ["openai/gpt-4.1", "openai-gpt-4-1"]
    assert row["family"] == "gpt-4.1" and row["served-by"] == [{"runtime": "openai-api"}] and "tier" not in row
    caps = row["capabilities"]
    assert caps["tool-calling"] == "parallel" and caps["modality-in"] == ["text", "image"] and caps["modality-out"] == ["text"]
    assert caps["context-window"] == {"value": 1047576, "provenance": {"source": "Bud model registry (openai/gpt-4.1)", "as-of": "2026-12-01"}}
    assert "ignores" not in caps and "ignores-while-thinking" not in caps and "thinks-unless-told" not in caps
    assert row["reasoning"]["value"] == "unknown"
    assert row["cost"] == {"input-per-mtok": "2 USD", "output-per-mtok": "8 USD"}
    assert _errors(tmp_path / "checked", p) == []
    match = bud.facts(_write(tmp_path / "shown", p))["payload"]["agents"]["desk"]["model_match"]["models"][0]
    assert (match["alias"], match["family"], match["local"], match["runtimes"]) == ("openai-gpt-4-1", "gpt-4.1", False, ["openai-api"])
    assert (match["tool_calling"], match["images"], match["documents"], match["context_window"]) == ("parallel", True, False, 1047576)
    assert "gpt-4.1" in match["names"]


def test_a_local_models_full_row_says_where_it_runs_and_that_it_thinks(tmp_path: Path):
    p = _payload([_bundle(deployment=LOCAL_DEP)], None)
    mid = p["files"]["agents/desk.yaml"]["model"][0]["id"]
    row = p["files"]["models/catalog.yaml"]["models"][mid]
    assert row["served-by"] == [{"runtime": "vllm", "endpoint": "local"}] and row["family"] == "qwen2" and row["tier"] == "small"
    caps = row["capabilities"]
    assert caps["tool-calling"] == "none" and caps["modality-in"] == ["text", "document"] and caps["thinks-unless-told"] == "yes"
    assert row["cost"] == {"input-per-mtok": "0.12 USD", "output-per-mtok": "0.12 USD"}
    assert _errors(tmp_path / "checked", p) == []
    match = bud.facts(_write(tmp_path / "shown", p))["payload"]["agents"]["desk"]["model_match"]["models"][0]
    assert (match["local"], match["thinks"], match["documents"], match["tool_calling"]) == (True, True, True, "none")
    assert "qwen/qwen2.5-7b-instruct" not in match["also_known_as"] and "Qwen/Qwen2.5-7B-Instruct" in match["also_known_as"]


def test_a_full_row_is_written_over_a_shipped_id():
    dep = {**CLOUD_DEP, "name": "ds", "model_uri": "deepseek/deepseek-flash", "source": "deepseek", "model_name": "deepseek-flash"}
    p = _payload([_bundle(deployment=dep)], None)
    assert p["files"]["agents/desk.yaml"]["model"][0] == {"id": "deepseek-flash", "alias": "ds"}
    assert p["files"]["models/catalog.yaml"]["models"]["deepseek-flash"]["served-by"] == [{"runtime": "deepseek-api"}]


def test_gemini_is_served_by_google_api():
    p = _payload([_bundle(deployment={**CLOUD_DEP, "model_uri": "gemini/gem-x", "source": "gemini"})], None)
    assert p["files"]["models/catalog.yaml"]["models"]["gem-x"]["served-by"] == [{"runtime": "google-api"}]


def test_model_match_carries_the_rows_facts_and_an_agent_with_none_asks_for_the_default():
    doc = {
        "name": "w", "workspace-id": "w-1",
        "agents": {"pinned": {"description": "d", "model": "mine"}, "free": {"description": "d"}},
        "models": {"default": "mine", "models": {"mine": {
            "family": "gpt-4.1", "also-known-as": ["openai/gpt-4.1"], "served-by": [{"runtime": "openai-api"}],
            "capabilities": {"tool-calling": "single", "modality-in": ["text", "image"],
                             "context-window": {"value": 128000, "provenance": {"source": "t"}}},
            "reasoning": {"value": "careful", "provenance": {"source": "t"}},
        }}},
    }
    agents = bud.facts(doc)["payload"]["agents"]
    pinned = agents["pinned"]["model_match"]["models"][0]
    assert pinned["from_default"] is False and pinned["family"] == "gpt-4.1" and pinned["local"] is False
    assert (pinned["tool_calling"], pinned["images"], pinned["context_window"], pinned["reasoning"]) == ("single", True, 128000, "careful")
    assert pinned["thinks"] is None and pinned["also_known_as"] == ["openai/gpt-4.1"]
    free = agents["free"]["model_match"]["models"][0]
    assert free["id"] == "mine" and free["from_default"] is True


def test_an_unstated_fact_stays_unknown():
    doc = {"name": "w", "workspace-id": "w-1", "agents": {"a": {"description": "d", "model": "bare"}},
           "models": {"models": {"bare": {"description": "nothing else"}}}}
    m = bud.facts(doc)["payload"]["agents"]["a"]["model_match"]["models"][0]
    assert all(m[k] is None for k in ("family", "local", "tool_calling", "images", "documents", "context_window", "reasoning", "thinks"))



def _rest(name, url, method="GET", props=None, required=None, operation=None, title=None):
    return {
        "name": name,
        "bud_tool_name": name,
        "description": None,
        "pact_action": None,
        "url": url,
        "method": method.lower(),
        "input_schema": {"type": "object", "properties": props or {}, "required": required or []},
        "title": title,
        "operation": operation,
        "reads_only": method.upper() == "GET",
    }


def _api(*tools):
    return {"slug": "github-api", "name": "github-api", "description": "GitHub's REST API.", "kind": "http", "tools": list(tools)}


GET_REPO = _rest(
    "get_repo",
    "https://api.github.com/repos/{owner}/{repo}",
    props={"owner": {"type": "string"}, "repo": {"type": "string"}},
    required=["owner", "repo"],
    operation="get-repo",
    title="Read one public repository's details.",
)


def test_an_api_bud_generated_tools_from_exports_as_an_http_tool(tmp_path: Path):
    """Bud generates REST tools from an HTTP API's description; the export writes them back as the HTTP tool they
    call, from Bud's own record of each call, never as an MCP server."""
    p = _payload([_bundle(connections=[_api(GET_REPO)], bindings=[])], None)
    assert p["files"]["tools/github-api.yaml"] == {
        "description": "GitHub's REST API.",
        "url": "https://api.github.com/repos/{owner}/{repo}",
        "method": "get",
        "actions": {
            "get-repo": {
                "description": "Read one public repository's details.",
                "takes": {"owner": "text", "repo": "text"},
                "reads-only": True,
            }
        },
    }
    assert not any(k.startswith("resources/github-api") for k in p["files"])
    assert "github-api" in p["files"]["agents/desk.yaml"]["uses"]
    assert _errors(tmp_path / "written", p) == []


def test_calls_at_two_addresses_are_two_http_tools_and_an_argument_keeps_its_name(tmp_path: Path):
    docs = _rest(
        "get_docs",
        "https://api.example.com/libraries/{libraryId}/docs?topic={topic}",
        props={"libraryId": {"type": "string"}, "topic": {"type": "string"}},
        required=["libraryId"],
        operation="get-docs",
    )
    p = _payload([_bundle(connections=[_api(GET_REPO, docs)], bindings=[])], None)
    tools = {k: v for k, v in p["files"].items() if k.startswith("tools/github-api")}
    assert sorted(tools) == ["tools/github-api-get-docs.yaml", "tools/github-api-get-repo.yaml"]
    second = tools["tools/github-api-get-docs.yaml"]
    assert second["url"] == "https://api.example.com/libraries/{libraryId}/docs?topic={topic}"
    assert second["actions"]["get-docs"]["takes"] == {"libraryId": "text", "topic": "text, optional"}
    assert {"github-api-get-docs", "github-api-get-repo"} <= set(p["files"]["agents/desk.yaml"]["uses"])
    assert _errors(tmp_path / "written", p) == []


def test_a_code_interpreter_keeps_the_memory_bud_holds():
    for mb, written in ((8192, "8GB"), (1536, "1536MB")):
        b = _bundle(native_tools={"code_interpreter": {"cpu": 4, "memory_mb": mb, "languages": ["python"]}}, bindings=[])
        sandbox = next(v for k, v in _payload([b], None)["files"].items() if k.startswith("resources/") and v.get("resource-kind") == "sandbox")
        assert sandbox["size"] == {"cpus": 4, "memory": written}


def _mcp(slug, url, *tools, description=None):
    return {"slug": slug, "name": slug, "description": description, "url": url, "kind": "mcp", "tools": list(tools)}


def _mcp_tool(name, description, props=None, read_only=False):
    return {
        "name": name,
        "bud_tool_name": name,
        "description": description,
        "pact_action": None,
        "input_schema": {"type": "object", "properties": props or {}, "required": list(props or {})} if props else None,
        "reads_only": read_only,
    }


def test_an_mcp_server_exports_at_its_address_under_its_slug_with_no_auth(tmp_path: Path):
    docs = _mcp(
        "cloudflare-docs",
        "https://docs.mcp.cloudflare.com/mcp?token=secret",
        _mcp_tool("search_cloudflare_documentation", "Search the Cloudflare documentation.", {"query": {"type": "string"}}, True),
        description="Cloudflare Docs MCP server.",
    )
    wiki = _mcp("deepwiki", "https://mcp.deepwiki.com/mcp", _mcp_tool("Ask Wiki", "Ask about a repository."))
    p = _payload([_bundle(connections=[docs, wiki], bindings=[])], None)
    assert p["files"]["resources/cloudflare-docs.yaml"] == {
        "resource-kind": "mcp-server",
        "description": "Cloudflare Docs MCP server.",
        "alias": "cloudflare-docs",
        "endpoint": "https://docs.mcp.cloudflare.com/mcp",
    }
    assert p["files"]["tools/cloudflare-docs.yaml"] == {
        "description": "Cloudflare Docs MCP server.",
        "connect": "cloudflare-docs",
        "actions": {
            "search_cloudflare_documentation": {
                "description": "Search the Cloudflare documentation.",
                "takes": {"query": "text"},
                "reads-only": True,
            }
        },
    }
    # No description anywhere: the tool says whose tools they are, the server says nothing; an odd name is kebabbed.
    assert "description" not in p["files"]["resources/deepwiki.yaml"]
    tool = p["files"]["tools/deepwiki.yaml"]
    assert tool["description"] == "Tools from the deepwiki server." and tool["schemas-from"] == "the-server"
    assert tool["actions"] == {"ask-wiki": {"description": "Ask about a repository.", "calls": "Ask Wiki"}}
    assert not any("auth" in v for k, v in p["files"].items() if k.startswith("resources/"))
    assert not any(k.endswith("-server.yaml") for k in p["files"])
    assert _errors(tmp_path / "written", p) == []


def _trig(name, provider, events, **kw):
    return {"name": name, "provider": provider, "event_types": events, "grouping_label": None, **kw}


def test_ports_are_named_by_provider_with_their_category_and_the_events_name(tmp_path: Path):
    triggers = [
        _trig("Second desk", "zendesk", ["zen:event-type:ticket.created"]),
        _trig("Alerts", "alertmanager", ["firing"]),
        _trig("First desk", "zendesk", ["zen:event-type:ticket.created", "zen:event-type:comment.created"]),
        _trig("Slack events", "slack", ["message"]),
        _trig("Clash", "custom", ["a:x.created", "b:x.created"]),
    ]
    b = _bundle(triggers=triggers, channels=[{"provider": "slack", "reached_in": None}], bindings=[])
    files = _payload([b], None)["files"]
    ports = {k: v for k, v in files.items() if k.startswith("ports/")}
    assert sorted(ports) == [
        "ports/desk-alertmanager.yaml",
        "ports/desk-custom.yaml",
        "ports/desk-slack-2.yaml",
        "ports/desk-slack.yaml",
        "ports/desk-zendesk-2.yaml",
        "ports/desk-zendesk.yaml",
    ]
    first = ports["ports/desk-zendesk.yaml"]
    assert first["description"] == "First desk", "triggers are numbered in a stable order"
    assert (first["category"], first["arrives-as"]) == ("tickets", ["ticket.created", "comment.created"])
    assert ports["ports/desk-alertmanager.yaml"]["category"] == "monitoring"
    assert ports["ports/desk-slack.yaml"]["kind"] == "conversation" and ports["ports/desk-slack.yaml"]["category"] == "chat"
    assert ports["ports/desk-slack-2.yaml"]["kind"] == "event"
    clash = ports["ports/desk-custom.yaml"]
    assert clash["arrives-as"] == ["a:x.created", "b:x.created"] and "category" not in clash


def test_the_model_row_carries_the_models_description():
    b = _bundle(
        bindings=[],
        deployment={"name": "openai-gpt-4-1", "model_uri": "openai/gpt-4.1", "cloud": True, "model_description": "GPT-4.1 is a flagship model."},
    )
    rows = (_payload([b], None)["files"]["models/catalog.yaml"]["models"])
    (row,) = rows.values()
    assert row["description"] == "GPT-4.1 is a flagship model." and list(row)[0] == "description"
