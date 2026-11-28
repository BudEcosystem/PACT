"""P21: an agent's `policy-settings:`, as an adapter is handed them.

How each policy or interceptor covering an agent is applied to it — `mode`, `callers`, `when`
and `remember-approval` — read off the worked example through the real loader. The facts and
comparisons under `when` are the runtime's own words and are carried as written.
"""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from pact_adapters.ir import POLICY_CALLERS, AgentSpec, PolicySetting  # noqa: E402

REPO = Path(__file__).resolve().parents[3]
PACT_BIN = REPO / "target" / "debug" / "pact"


@pytest.fixture(scope="module")
def document() -> dict:
    if not PACT_BIN.exists():
        pytest.skip("build the CLI first: cargo build -p pact-cli")
    shown = subprocess.run([str(PACT_BIN), "show", str(REPO / "examples" / "refund-desk")],
                           capture_output=True, text=True, check=True)
    return json.loads(shown.stdout)


def test_each_agent_carries_how_each_rule_applies_to_it(document: dict) -> None:
    desk = AgentSpec.from_document(document, "refund-desk").policy_settings
    assert set(desk) == {"approvals", "redact-card-numbers", "stop-runaway-refunds"}
    assert desk["approvals"] == PolicySetting(mode="enforce", callers=("end-users", "events"))
    assert desk["stop-runaway-refunds"].when == ({"fact": "channel", "op": "eq", "value": "slack"},)
    checker = AgentSpec.from_document(document, "policy-checker").policy_settings
    assert checker["approvals"].mode == "observe" and checker["approvals"].callers == ("agents",)


def test_what_is_left_out_reads_as_the_defaults() -> None:
    said = PolicySetting.read({})
    assert (said.mode, said.callers, said.when, said.remember_approval) == ("enforce", POLICY_CALLERS, (), False)
    assert PolicySetting.read({"remember-approval": "yes", "mode": "off"}).remember_approval
