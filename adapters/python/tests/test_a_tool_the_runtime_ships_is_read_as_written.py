"""P20: a `host-tool` and a sized, networked `sandbox`, as an adapter is handed them.

`resource-kind: host-tool` names one of the runtime's own tools by `capability:` and sets it
up with `settings:`, the runtime's own words, carried as written. A `sandbox` says `size:`,
`idle-timeout:` and `network:`, short (`off`) or long (`{mode: filtered, allow, block}`).
"""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from pact_adapters.ir import HOST_TOOL_CAPABILITIES, NETWORK_MODES, ResourceSpec  # noqa: E402

DOC = {
    "resources": {
        "search": {"resource-kind": "host-tool", "capability": "web-search", "settings": {"max-results": 5}},
        "room": {
            "resource-kind": "sandbox",
            "engines": ["python"],
            "size": {"cpus": 2, "memory": "2GB"},
            "idle-timeout": "20m",
            "network": {"mode": "filtered", "allow": ["api.example.com"], "block": ["ads.example.com"]},
        },
        "shut": {"resource-kind": "sandbox", "network": "off", "idle-timeout": "never"},
    }
}


def test_a_host_tool_carries_its_capability_and_the_runtimes_own_settings() -> None:
    search = ResourceSpec.from_document(DOC, "search")
    assert (search.kind, search.capability) == ("host-tool", "web-search")
    assert search.settings == {"max-results": 5}
    assert set(HOST_TOOL_CAPABILITIES) == {"web-search", "web-fetch", "planner", "await"}


def test_a_sandbox_carries_its_size_its_timeout_and_its_network_short_or_long() -> None:
    room = ResourceSpec.from_document(DOC, "room")
    assert room.size == {"cpus": 2, "memory": "2GB"} and room.idle_timeout == "20m"
    assert (room.network, room.network_allow, room.network_block) == (
        "filtered", ("api.example.com",), ("ads.example.com",))
    shut = ResourceSpec.from_document(DOC, "shut")
    assert (shut.network, shut.network_allow, shut.idle_timeout) == ("off", (), "never")
    assert NETWORK_MODES == ("off", "open", "filtered")
