"""P19: the name the host that wrote a tree gives each entity, read across the boundary.

`alias:` is written on an agent, a resource, a skill, a policy, an interceptor and a port,
and a `model:` entry may be `{id, alias}`. The IR reads every model a plain id or a long
entry pins, in order, so no runtime reading `AgentSpec.models` sees a long entry as no model
at all; and it carries the aliases, which nothing here binds by.
"""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from pact_adapters.ir import AgentSpec, model_aliases, model_ids, ports_of  # noqa: E402
from pact_adapters.pydantic_ai_skills import from_skills_directory  # noqa: E402
from trees import write  # noqa: E402

DOC = {
    "agents": {
        "desk": {
            "description": "Sorts.",
            "instructions": "Sort.",
            "alias": "refund-desk-prod",
            "model": [{"id": "qwen2.5-14b-instruct", "alias": "prod-14b"}, "qwen2.5-7b-instruct"],
            "uses": ["tickets", "triage"],
        }
    },
    "tools": {"tickets": {"description": "Tickets.", "connect": "tickets-server", "actions": {"reply": {"description": "Reply."}}}},
    "resources": {"tickets-server": {"resource-kind": "mcp-server", "endpoint": "host/zendesk", "alias": "zendesk"}},
    "skills": {"triage": {"description": "How to sort.", "content": "Sort it.", "alias": "triage-v2"}},
    "ports": {"new-ticket": {"description": "New.", "kind": "event", "through": "zendesk", "answers": "desk", "alias": "Zendesk prod"}},
}


def test_a_long_model_entry_pins_its_id_and_keeps_its_alias() -> None:
    written = DOC["agents"]["desk"]["model"]
    assert model_ids(written) == ("qwen2.5-14b-instruct", "qwen2.5-7b-instruct")
    assert model_aliases(written) == {"qwen2.5-14b-instruct": "prod-14b"}
    assert model_ids("qwen2.5-7b-instruct") == ("qwen2.5-7b-instruct",)
    assert model_aliases("qwen2.5-7b-instruct") == {}


def test_every_alias_reaches_the_spec_a_runtime_is_handed() -> None:
    spec = AgentSpec.from_document(DOC, "desk")
    assert spec.models == ("qwen2.5-14b-instruct", "qwen2.5-7b-instruct")
    assert spec.model_aliases == {"qwen2.5-14b-instruct": "prod-14b"}
    assert spec.alias == "refund-desk-prod"
    assert spec.tools[0].reaches.resource.alias == "zendesk"
    assert spec.skills[0].alias == "triage-v2"
    assert {p.name: p.alias for p in ports_of(DOC)} == {"new-ticket": "Zendesk prod"}


def test_a_skills_alias_crosses_as_a_directory(tmp_path: Path) -> None:
    at = write(tmp_path / "skills", {"triage/SKILL.md": "---\nname: triage\nalias: triage-v2\ndescription: Sort.\n---\nSort.\n"})
    imported = from_skills_directory(at)
    assert imported.report.mapped["triage.alias"] == "`alias:`"
    assert "alias: triage-v2" in str(imported.files["skills/triage/SKILL.md"])
