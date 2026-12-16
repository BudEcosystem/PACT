"""The Bud module (P22): facts and drafts are made from the loaded document alone.

Every test here builds its document by hand, as every adapter's tests do (P-1): no tree,
no loader. What is checked is what Bud's import reads: the Instructions, the Settings, the
native tools, the trigger and channel drafts, the governance drafts and their notes.
"""

from __future__ import annotations

from pact_adapters import bud_prompt_config as bud

RESERVED = ("bud", "ctx", "headers", "meta")


def _doc(**agent):
    return {
        "name": "desk",
        "workspace-id": "w-1",
        "agents": {
            "desk": {"description": "Helps {{run-inputs.customer-id}}.", **agent}
        },
    }


def _draft(doc, key="desk"):
    env = bud.drafts(doc, reserved=RESERVED)
    assert env["bud_draft_version"] == bud.BUD_DRAFT_VERSION and env["kind"] == "drafts"
    return env["payload"]["agents"][key]


def _rows(draft):
    return {n["row"] for n in draft["notes"]}


def test_every_result_is_an_envelope_with_the_draft_version():
    doc = _doc(instructions="Hi")
    for env in (bud.facts(doc), bud.drafts(doc)):
        assert set(env) == {"bud_draft_version", "kind", "payload"}
        assert env["bud_draft_version"] == 2


def test_holes_become_jinja_and_a_reserved_name_takes_the_suffix():
    doc = _doc(
        instructions="For {{run-inputs.customer-id}} and {{run-inputs.bud}}. Keep {{remembers.tone}}. "
        "Show \\{{run-inputs.raw}} as typed.",
        **{"run-inputs": {"customer-id": "text", "bud": "text", "spare": "text"}},
    )
    d = _draft(doc)
    system = d["instructions"]["system_prompt"]
    assert "{{ customer_id }}" in system and "{{ bud_input }}" in system
    assert "{{ '{{' }}remembers.tone}}" in system
    assert "{{ '{{' }}run-inputs.raw}}" in system
    names = [v["name"] for v in d["instructions"]["input"]["variables"]]
    assert names == ["customer_id", "bud_input"]
    assert {"inputs-renamed", "run-inputs"} <= _rows(d)
    said = {n["row"]: n["line"] for n in d["notes"]}
    assert said["unused-run-inputs"] == (
        "run-inputs spare: your system sends it in PACT, and nothing in the agent's words reads it, "
        "so Bud doesn't ask for it."
    )
    assert (
        said["escaped-braces"]
        == "{{run-inputs.raw}} is sent to the model as written, braces included."
    )
    assert d["a2a_card"]["description"] == "Helps {{ customer_id }}."


def test_a_jinja_workspace_keeps_its_template_and_renames_run_inputs():
    doc = {
        **_doc(
            instructions="{% if run_inputs.order_id %}Order {{ run_inputs.order_id }}{% endif %}",
            **{"run-inputs": {"order-id": "text"}},
        ),
        "template-language": "jinja",
    }
    d = _draft(doc)
    assert (
        d["instructions"]["system_prompt"]
        == "{% if order_id %}Order {{ order_id }}{% endif %}"
    )
    assert [v["name"] for v in d["instructions"]["input"]["variables"]] == ["order_id"]


def test_shapes_are_written_in_buds_own_form():
    doc = {
        **_doc(
            **{
                "accepts": {
                    "message": "text",
                    "photos": "list of images",
                    "deadline": "date, optional",
                },
                "answers-with": {
                    "decision": "one of approved, declined",
                    "lines": "list of invoice-line",
                    "count": "whole number",
                    "total": "money",
                    "who": "agent",
                },
            }
        ),
        "shapes": {
            "invoice-line": {"sku": "text", "quantity": "whole number, optional"}
        },
    }
    d = _draft(doc)
    ins = d["instructions"]
    assert ins["media_inputs"] == {"image": {"required": True}}
    assert [v["name"] for v in ins["input"]["variables"]] == ["deadline"]
    assert ins["input"]["variables"][0]["required"] is False
    assert ins["input"]["variables"][0]["schema"] == {
        "type": "string",
        "format": "date",
    }
    out = d["output_schema"]["schema"]
    body = out["$defs"]["Output"]
    assert out["properties"] == {"content": {"$ref": "#/$defs/Output"}}
    assert body["properties"]["decision"]["pattern"] == "^(approved|declined)$"
    assert body["properties"]["lines"] == {
        "type": "array",
        "items": {"$ref": "#/$defs/InvoiceLine"},
        "title": "lines",
    }
    assert out["$defs"]["InvoiceLine"]["required"] == ["sku"]
    assert body["properties"]["count"]["type"] == "integer"
    assert {"money-fields", "agent-fields", "optional-fields"} <= _rows(d)


def test_audio_is_left_out_of_the_input_with_a_note():
    d = _draft(_doc(accepts={"clip": "audio"}))
    assert d["instructions"]["input"]["variables"] == []
    assert "audio-video-inputs" in _rows(d)


def test_each_turn_is_its_own_message():
    d = _draft(
        _doc(
            instructions="Base.",
            turns=[
                {"from": "system", "says": "Be brief."},
                {"from": "developer", "says": "Replies take a day."},
                {"from": "user", "says": "Hi"},
                {"from": "user", "says": "Again"},
                {"from": "agent", "says": "Hello"},
                {"from": "tool", "says": "{}"},
            ],
        )
    )
    assert d["instructions"]["messages"] == [
        {"role": "user", "content": "Replies take a day."},
        {"role": "user", "content": "Hi"},
        {"role": "user", "content": "Again"},
        {"role": "assistant", "content": "Hello"},
    ]
    assert d["instructions"]["system_prompt"] == "Base.\n\nBe brief."
    assert {"system-turns", "developer-turns", "few-shot-turns"} <= _rows(d)
    assert "joined-turns" not in _rows(d)
    said = {n["row"]: n["line"] for n in d["notes"]}
    assert said["developer-turns"] == (
        "1 developer turn is sent as a user message. The builder's messages are user and assistant."
    )
    assert said["system-turns"].startswith(
        "1 system turn is added to the end of the system prompt."
    )
    assert said["few-shot-turns"] == "1 tool turn doesn't come across."


def test_an_attached_run_input_is_a_url_the_caller_sends():
    d = _draft(
        _doc(
            instructions="Base.",
            **{"run-inputs": {"shot": "images, optional"}},
            turns=[
                {"from": "user", "says": "See this.", "attaches": ["run-inputs.shot"]},
                {"from": "agent", "says": "Seen."},
            ],
        )
    )
    ins = d["instructions"]
    assert ins["messages"][0] == {
        "role": "user",
        "content": [
            {"type": "text", "text": "See this."},
            {"type": "image_url", "image_url": {"url": "{{ shot }}", "detail": "auto"}},
        ],
    }
    assert [
        (v["name"], v["required"], v["schema"]) for v in ins["input"]["variables"]
    ] == [("shot", False, {"type": "string"})]
    assert ins["media_inputs"] is None
    said = {n["row"]: n["line"] for n in d["notes"]}
    assert said["attached-run-inputs"] == (
        "shot is an image your system sends in PACT; in Bud the caller sends its URL as shot, and message 1 shows it."
    )
    assert "unused-run-inputs" not in said and "few-shot-turns" not in said


def test_files_written_into_a_turn_become_parts_of_its_message():
    d = _draft(
        _doc(
            instructions="Base.",
            **{"run-inputs": {"clip": "audio, optional"}},
            turns=[
                {
                    "from": "user",
                    "says": "Look.",
                    "attaches": [
                        {"image": "https://e.com/a.png"},
                        {"image": "data:image/png;base64,aGk="},
                        {"document": "https://e.com/i.pdf"},
                        {"document": "data:application/pdf;base64,aGk="},
                        "run-inputs.clip",
                    ],
                },
                {"from": "agent", "says": "Seen."},
            ],
        )
    )
    assert d["instructions"]["messages"][0]["content"] == [
        {"type": "text", "text": "Look."},
        {
            "type": "image_url",
            "image_url": {"url": "https://e.com/a.png", "detail": "auto"},
        },
        {
            "type": "image_url",
            "image_url": {"url": "data:image/png;base64,aGk=", "detail": "auto"},
        },
        {"type": "input_file", "file_url": "https://e.com/i.pdf"},
    ]
    cant = [n["line"] for n in d["notes"] if n["row"] == "attachments"]
    assert cant == [
        "Message 1's document is base64; Bud saves documents by URL only.",
        "Message 1 attaches clip, which is audio; Bud's messages carry images and documents only.",
    ]
    assert "unused-run-inputs" not in _rows(d)


def test_only_a_judged_rule_about_a_line_is_its_validation():
    doc = {
        **_doc(
            **{
                "accepts": {
                    "message": "text",
                    "deadline": "date, optional",
                    "at": "time",
                    "opened": "date and time",
                    "tags": "list of text",
                    "note": "text",
                },
                "answers-with": {
                    "decision": "one of approved, declined",
                    "lines": "list of invoice-line",
                    "count": "whole number",
                    "total": "money",
                    "who": "agent",
                },
                "checks-what-it-is-sent": [
                    {"about": "deadline", "judged": "Not in the past."}
                ],
            }
        ),
        "shapes": {
            "invoice-line": {"sku": "text", "quantity": "whole number, optional"}
        },
    }
    d = _draft(doc)
    rule = {v["name"]: v["validation"] for v in d["instructions"]["input"]["variables"]}
    assert rule == {
        "deadline": "Not in the past.",
        "at": None,
        "opened": None,
        "tags": None,
        "note": None,
    }
    assert d["output_schema"]["validations"] is None
    assert "type-validations" not in _rows(d)
    assert "checks-not-kept" not in _rows(d)


def test_settings_come_out_under_the_builders_names():
    doc = {
        **_doc(
            **{
                "settings": {
                    "thinking": "high",
                    "temperature": 0.2,
                    "seed": 0,
                    "tool-choice": "auto",
                },
                "checks-at-most": 4,
                "context-policy": "long",
            }
        ),
        "context-policies": {"long": {"when-full": "85%"}},
    }
    d = _draft(doc)
    s = d["settings"]
    assert s["reasoning"] is True and s["reasoning_effort"] == "high"
    assert s["llm_retry_limit"] == 3 and s["temperature"] == 0.2
    assert s["compaction"] is True and s["compact_at"] == {
        "unit": "percent",
        "value": 85.0,
    }
    assert {"seed-zero", "tool-choice"} <= _rows(d)
    facts = bud.facts(doc)["payload"]["agents"]["desk"]
    assert facts["tool_choice"] == "auto"
    assert facts["settings_from_workspace"][0] == "retries"


def test_parallel_tool_calls_is_read_as_a_tick_not_passed_on_as_the_word():
    for written, expected in (
        ("no", False),
        ("No", False),
        (False, False),
        ("yes", True),
        ("enabled", True),
        (True, True),
    ):
        s = _draft(_doc(settings={"parallel-tool-calls": written}))["settings"]
        assert s["parallel_tool_calls"] is expected, written
    assert "parallel_tool_calls" not in _draft(_doc(settings={"seed": 1}))["settings"]


def test_no_context_policy_writes_compaction_off_and_careful_needs_turn_reasoning_on():
    d = _draft(_doc(needs={"reasoning": "careful"}))
    assert d["settings"]["compaction"] is False
    assert (
        d["settings"]["reasoning"] is True
        and d["settings"]["reasoning_effort"] == "auto"
    )
    assert "reasoning-from-needs" in _rows(d)


def test_host_tools_and_the_sandbox_become_native_tools():
    doc = {
        **_doc(uses=["search", "plan", "run"]),
        "tools": {
            "search": {"connect": "web"},
            "plan": {"connect": "planner"},
            "run": {"connect": "box"},
        },
        "resources": {
            "web": {
                "resource-kind": "host-tool",
                "capability": "web-search",
                "settings": {"max-results": 5, "safe-mode": True},
            },
            "planner": {"resource-kind": "host-tool", "capability": "planner"},
            "box": {
                "resource-kind": "sandbox",
                "engines": ["python", "wasm"],
                "size": {"cpus": 4, "memory": "8GB"},
                "idle-timeout": "never",
                "network": {"mode": "filtered", "allow": ["pypi.org"]},
            },
        },
    }
    d = _draft(doc)
    nt = d["native_tools"]
    assert nt["web_search"] == {"max_results": 5}
    assert nt["task_planner"] == {}
    ci = nt["code_interpreter"]
    assert ci["languages"] == ["python"] and (ci["cpu"], ci["ram_gb"]) == (4, 8)
    assert ci["container_expiry_seconds"] is None
    assert ci["network_policy"] == {
        "type": "filtered",
        "allow_out": ["pypi.org"],
        "deny_out": [],
    }
    assert {"host-tool-setting", "sandbox-wasm"} <= _rows(d)
    facts = bud.facts(doc)["payload"]
    assert facts["tools"] == [] and facts["agents"]["desk"]["tool_needs"] == []


def test_a_planner_alone_brings_the_default_code_interpreter():
    doc = {
        **_doc(uses=["plan"]),
        "tools": {"plan": {"connect": "p"}},
        "resources": {"p": {"resource-kind": "host-tool", "capability": "planner"}},
    }
    assert _draft(doc)["native_tools"]["code_interpreter"]["cpu"] == 2


def test_tool_facts_normalise_urls_and_wire_names():
    doc = {
        **_doc(uses=["crm"]),
        "tools": {
            "crm": {
                "connect": "crm-server",
                "actions": {
                    "find-contact": {"calls": "findContact"},
                    "update": {"needs-a-person": "yes"},
                },
            }
        },
        "resources": {
            "crm-server": {
                "resource-kind": "mcp-server",
                "endpoint": "HTTPS://User@CRM.example.com:443/mcp/?x=1",
                "alias": "crm-prod",
            }
        },
    }
    f = bud.facts(doc)["payload"]
    assert f["tool_servers"] == [
        {
            "key": "crm-server",
            "kind": "mcp-server",
            "endpoint_name": None,
            "endpoint_url": "https://crm.example.com/mcp",
            "alias": "crm-prod",
        }
    ]
    need = f["agents"]["desk"]["tool_needs"][0]
    assert need["case_id"] == "connections:crm-server" and need["wanted"] == [
        "findcontact",
        "update",
    ]
    rules = _draft(doc)["governance"][0]["config"]["policy"]["rules"]
    assert rules[0]["checks"] == [{"kind": "action", "patterns": ["crm/update"]}]


def test_an_http_tool_becomes_an_openapi_document():
    doc = {
        **_doc(uses=["billing"]),
        "tools": {
            "billing": {
                "url": "host/billing/invoices/{invoice-id}",
                "method": "post",
                "actions": {
                    "pay": {
                        "takes": {"invoice-id": "text", "amount": "money"},
                        "same-request-key": "invoice-id",
                    }
                },
            }
        },
    }
    d = _draft(doc)
    api = d["openapi"]["billing"]
    op = api["paths"]["/invoices/{invoice_id}"]["post"]
    assert op["operationId"] == "pay"
    assert {p["name"] for p in op["parameters"]} == {"invoice_id", "Idempotency-Key"}
    assert op["requestBody"]["content"]["application/json"]["schema"]["properties"] == {
        "amount": {"type": "string"}
    }
    assert "http-repeat-key" in _rows(d)
    assert "servers" not in api


def test_an_http_tool_at_an_address_keeps_its_path_and_names_its_server():
    doc = {
        **_doc(uses=["github"]),
        "tools": {
            "github": {
                "url": "https://api.github.com/repos/{owner}/{repo}",
                "method": "get",
                "actions": {"get-repo": {"takes": {"owner": "text", "repo": "text"}}},
            }
        },
    }
    api = _draft(doc)["openapi"]["github"]
    assert api["servers"] == [{"url": "https://api.github.com"}]
    assert list(api["paths"]) == ["/repos/{owner}/{repo}"]
    op = api["paths"]["/repos/{owner}/{repo}"]["get"]
    assert {p["name"]: p["in"] for p in op["parameters"]} == {
        "owner": "path",
        "repo": "path",
    }


def test_governance_sources_and_policy_settings():
    doc = {
        **_doc(
            uses=["pay"],
            policy="approvals",
            interceptors=["hide"],
            **{
                "policy-settings": {
                    "approvals": {
                        "mode": "observe",
                        "callers": ["end-users", "events"],
                        "when": [{"fact": "channel", "op": "eq", "value": "slack"}],
                    }
                }
            },
        ),
        "tools": {"pay": {"connect": "pay-server", "actions": {"refund": {}}}},
        "resources": {"pay-server": {"resource-kind": "mcp-server"}},
        "policies": {
            "approvals": {
                "ask-a-person": [
                    {
                        "when": [
                            {
                                "tool": "pay/refund",
                                "arg": "amount",
                                "more-than": "10 USD",
                            }
                        ],
                        "question": "ok",
                    }
                ]
            }
        },
        "questions": {
            "ok": {
                "asked-of": ["the-requester", "lead@example.com", "#ops"],
                "answer-within": "2h",
                "if-nobody-answers": "stop-and-say-so",
                "answered-by": "enough-of-them",
                "enough-is": 2,
                "remember-approval": "yes",
            }
        },
        "interceptors": {
            "hide": {
                "when": ["step.message.before", "step.delegate.before"],
                "may": ["hide-values"],
                "rules": ["replace anything that looks like a card number"],
            }
        },
    }
    d = _draft(doc)
    by_key = {g["key"]: g for g in d["governance"]}
    approval = by_key["approvals"]
    rule = approval["config"]["policy"]["rules"][0]
    assert rule["verdict"] == "require_approval" and rule["guard_types"] == ["pre_tool"]
    # P26: the rule is created as Bud's editor creates one — one approval, no expiry, priority 50.
    assert "approval_policy" not in rule and "min_approvals" not in rule and rule["priority"] == 50
    assert approval["binding"] == {
        "mode": "observe",
        "applies_to": ["end_user", "trigger"],
        "applies_when": [{"key": "bud.channel", "op": "eq", "value": "slack"}],
        "sticky_approval": True,
    }
    hide = by_key["hide"]["config"]["policy"]["rules"][0]
    assert (
        hide["guard_types"] == ["pre_request"]
        and hide["checks"][0]["pii_entity"] == "card_number"
    )
    # P26: the wait and what silence does are the loss table's Can't convert, not a note.
    assert "stop-and-say-so" not in _rows(d)
    facts = bud.facts(doc)["payload"]["agents"]["desk"]["governance"]
    recipients = next(g for g in facts if g["key"] == "approvals")["recipients"]
    assert recipients == {
        "invoker": True,
        "caller_by_voice": False,
        "names": ["lead@example.com"],
        "teams": [],
        "channels": ["#ops"],
        "bindings": [],
    }


def test_ports_become_trigger_and_channel_drafts():
    doc = {
        **_doc(),
        "ports": {
            "tickets": {
                "kind": "event",
                "through": "zendesk",
                "answers": "desk",
                "category": "tickets",
                "arrives-as": ["ticket.created"],
                "x-bud": {"join": {"require_all": True}, "ttl_seconds": 60},
            },
            "chat": {
                "kind": "conversation",
                "through": "slack",
                "answers": "desk",
                "reached-in": "#support",
            },
            "weekly": {"kind": "schedule", "every": "Friday", "answers": "desk"},
        },
    }
    d = _draft(doc)
    assert d["triggers"]["tickets"]["arrives_as"] == ["ticket.created"]
    assert (
        d["triggers"]["tickets"]["join"] == {"require_all": True}
        and d["triggers"]["tickets"]["ttl_seconds"] == 60
    )
    assert d["channels"] == {
        "chat": {
            "port": "chat",
            "through": "slack",
            "category": None,
            "reached_in": "#support",
            "alias": None,
        }
    }
    assert "weekly" not in d["triggers"]


def test_model_facts_carry_aliases_and_needs():
    doc = _doc(
        model=[{"id": "qwen2.5-7b-instruct", "alias": "qwen-prod"}, "gpt-x"],
        needs={"tool-calling": "parallel", "context-at-least": "32k"},
        accepts={"f": "documents"},
    )
    mm = bud.facts(doc)["payload"]["agents"]["desk"]["model_match"]
    assert (
        mm["models"][0]["alias"] == "qwen-prod"
        and "qwen2.5:7b-instruct" in mm["models"][0]["names"]
    )
    assert mm["needs"] == {
        "tool_calling": "parallel",
        "images": False,
        "files": True,
        "context_at_least": 32000,
    }


def test_the_knowledge_tool_takes_the_largest_passages():
    doc = {
        **_doc(uses=["a", "b"]),
        "knowledge": {"a": {"passages-at-most": 3}, "b": {"passages-at-most": 7}},
    }
    assert _draft(doc)["knowledge_tool"] == {
        "exposed_tools": ["search_knowledge", "ask_knowledge"],
        "max_passages": 7,
    }


def test_the_target_table_ships_with_the_module():
    assert bud.target_table_path().is_file()
