"""`pact-eval FOLDER --traces-to FILE`, and `pact demand FOLDER --traces FILE` after it.

The whole way: a small workspace, scored through the command over the transport it
ships with, against a stand-in server on this machine whose token figures are written
below; then the real `pact demand` on the file that came out. What the demand says is
held to those figures, so a count dropped, doubled or made up on the way shows here.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any, Iterator

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from pact_adapters import scoring  # noqa: E402

REPO = Path(__file__).resolve().parents[3]
PACT_BIN = REPO / "target" / "debug" / "pact"

#: The row the workspace pins, and what the runtime calls it.
ROW, TAG = "qwen2.5-7b-instruct", "qwen2.5:7b-instruct"

#: What the server says each call carried, by the order asked about: tokens in, out,
#: and served from its cache. Five examples of one agent, the fewest a bar of 50% is
#: decided over.
SAID: dict[str, list[tuple[int, int, int]]] = {
    "A1": [(410, 31, 0), (520, 22, 384), (640, 58, 512)],
    "B2": [(405, 29, 384), (515, 61, 384)],
    "C3": [(398, 44, 384)],
    "D4": [(407, 30, 384), (530, 19, 0)],
    "E5": [(401, 47, 128)],
}

FILES = {
    "workspace.yaml": """\
name: small-desk
description: Questions about orders.
owner: support
allow-egress: []
""",
    "agents/clerk/agent.yaml": f"""\
name: The Clerk
description: Answers a question about an order.
instructions: Look the order up, then answer.
model: {ROW}
uses: [orders]
evals: /evals/suite.yaml
""",
    "tools/orders.yaml": """\
description: Reads an order.
url: host/orders
method: post
actions:
  look-up:
    description: Find an order by its number.
    takes: { order: text }
    reads-only: yes
""",
    "evals/suite.yaml": """\
description: The clerk says where an order is.
population: authored-enumeration
must-pass: 50%
cases:
  arrived: { when: "Where is order A1?", expect: { answer: delivered } }
  lost: { when: "Where is order B2?", expect: { answer: delivered } }
  short: { when: "Where is order C3?", expect: { answer: delivered } }
  sent: { when: "Where is order D4?", expect: { answer: delivered } }
  swift: { when: "Where is order E5?", expect: { answer: delivered } }
""",
}


class Server:
    """An OpenAI-compatible server that looks an order up until its last call."""

    def __init__(self) -> None:
        #: The calls answered with no `usage`, as (order, step).
        self.silent: set[tuple[str, int]] = set()
        #: The calls answered with an error.
        self.broken: set[tuple[str, int]] = set()
        #: Whether it says what its cache served.
        self.reports_a_cache = True
        self.asked: list[tuple[str, int]] = []
        this = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_: object) -> None: ...

            def _send(self, status: int, body: Any) -> None:
                sent = json.dumps(body).encode()
                self.send_response(status)
                self.send_header("Content-Length", str(len(sent)))
                self.end_headers()
                self.wfile.write(sent)

            def do_GET(self) -> None:
                self._send(200, {"models": [{"name": TAG}]})

            def do_POST(self) -> None:
                asked = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                self._send(*this.answers(asked["messages"]))

        self._http = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=self._http.serve_forever, daemon=True).start()
        self.url = f"http://127.0.0.1:{self._http.server_address[1]}/v1"

    def close(self) -> None:
        self._http.shutdown()
        self._http.server_close()

    def answers(self, messages: list[dict[str, Any]]) -> tuple[int, dict[str, Any]]:
        order = next(o for o in SAID if any(o in str(m.get("content")) for m in messages))
        step = 1 + sum(m["role"] == "assistant" for m in messages)
        self.asked.append((order, step))
        if (order, step) in self.broken:
            return 500, {"error": "gone"}
        message: dict[str, Any] = {"content": "delivered"}
        if step < len(SAID[order]):
            message = {"content": "Looking.", "tool_calls": [{"type": "function", "function": {
                "name": "orders", "arguments": json.dumps({"action": "look-up", "order": order}),
            }}]}
        body: dict[str, Any] = {"choices": [{"message": message}]}
        went_in, came_out, cached = SAID[order][step - 1]
        if (order, step) not in self.silent:
            body["usage"] = {"prompt_tokens": went_in, "completion_tokens": came_out}
            if self.reports_a_cache:
                body["usage"]["prompt_tokens_details"] = {"cached_tokens": cached}
        return 200, body


@pytest.fixture
def server() -> Iterator[Server]:
    served = Server()
    yield served
    served.close()


@pytest.fixture
def tree(tmp_path: Path) -> Path:
    if not PACT_BIN.exists():
        pytest.skip("build the CLI first: cargo build -p pact-cli")
    root = tmp_path / "small-desk"
    for name, text in FILES.items():
        (root / name).parent.mkdir(parents=True, exist_ok=True)
        (root / name).write_text(text, encoding="utf-8")
    return root


def demand(tree: Path, trace: Path) -> dict[str, Any]:
    ran = subprocess.run(
        [str(PACT_BIN), "demand", str(tree), "--traces", str(trace), "--json"], capture_output=True, text=True,
    )
    assert ran.returncode == 0, ran.stderr
    [said] = json.loads(ran.stdout)["demands"]
    return said


def spread(of: "list[int]") -> dict[str, float]:
    """The figures `pact demand` prints for these: each one a value that was measured."""
    ranked = sorted(of)
    at = lambda share: float(ranked[-(-len(ranked) * share // 100) - 1])  # noqa: E731
    return {
        "at-least": float(ranked[0]), "typical": at(50), "p95": at(95), "at-most": float(ranked[-1]),
        "samples": len(ranked),
    }


def test_the_demand_is_the_figures_the_server_said(tree: Path, server: Server, tmp_path: Path,
                                                   capsys: pytest.CaptureFixture[str]) -> None:
    """Mutation, measured: leaving `prefix-tokens` out of the step loses `reuse`, and
    writing the cache's share out of the prompt changes `in`."""
    out = tmp_path / "trace.json"
    without = scoring.main([str(tree), "--serving-at", server.url])
    report = capsys.readouterr()
    code = scoring.main([str(tree), "--serving-at", server.url, "--traces-to", str(out)])
    assert (code, capsys.readouterr()) == (without, report), "the score and its report are the same either way"
    assert code == 0, report.out
    assert sorted(os.listdir(tmp_path)) == ["small-desk", "trace.json"], "nothing is left beside it"

    trace = json.loads(out.read_text(encoding="utf-8"))
    assert trace["workspace"] == "small-desk"
    assert [(r["case"], r["agent"], len(r["steps"])) for r in trace["runs"]] == [
        ("arrived", "clerk", 3), ("lost", "clerk", 2), ("short", "clerk", 1), ("sent", "clerk", 2),
        ("swift", "clerk", 1),
    ], "in the order the suite writes them"
    every = [call for calls in SAID.values() for call in calls]
    said = demand(tree, out)
    [shape] = said["requests"]
    assert shape["in"] == spread([c[0] for c in every])
    assert shape["out"] == spread([c[1] for c in every])
    assert (shape["images"], shape["audio-seconds"]) == (None, None), "this transport counts neither"
    assert said["reuse"] == spread([c[2] for c in every])
    assert said["turns"]["per-session"] == spread([3, 2, 2, 1, 1])
    assert said["turns"]["gap-seconds"]["samples"] == 4
    assert said["totals"] == {
        "input-without-reuse": sum(c[0] for c in every),
        "input-with-reuse": sum(c[0] - c[2] for c in every),
    }


def test_a_server_that_says_nothing_of_a_cache_leaves_reuse_unknown(
    tree: Path, server: Server, tmp_path: Path
) -> None:
    server.reports_a_cache = False
    out = tmp_path / "trace.json"
    assert scoring.main([str(tree), "--serving-at", server.url, "--traces-to", str(out)]) == 0
    assert "prefix-tokens" not in out.read_text(encoding="utf-8")
    said = demand(tree, out)
    assert said["reuse"] is None
    assert "9 of 9 steps do not say `prefix-tokens`" in said["unknown"]["reuse"]


def test_an_example_with_a_step_nobody_counted_is_left_out_and_named(
    tree: Path, server: Server, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Mutation, measured: writing 0 for the uncounted step puts `arrived` in the file
    with a prompt of nothing, and fails this."""
    server.silent = {("A1", 2)}
    out = tmp_path / "trace.json"
    assert scoring.main([str(tree), "--serving-at", server.url, "--traces-to", str(out)]) == 0
    said = capsys.readouterr().err
    assert "`arrived`: nothing counted the tokens of step 2 of 3" in said
    assert "rule: scoring/left-out-of-the-trace" in said and "fix:" in said
    assert [r["case"] for r in json.loads(out.read_text())["runs"]] == ["lost", "short", "sent", "swift"]
    assert demand(tree, out)["requests"][0]["in"]["at-least"] == 398.0


def test_no_file_is_written_when_nothing_was_counted(
    tree: Path, server: Server, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The report still stands, and what the file held before is left alone."""
    server.silent = {(order, n) for order, calls in SAID.items() for n in range(1, len(calls) + 1)}
    out = tmp_path / "trace.json"
    out.write_text("yesterday's")
    assert scoring.main([str(tree), "--serving-at", server.url, "--traces-to", str(out)]) == 3
    said = capsys.readouterr()
    assert "VERDICT: PASS" in said.out
    assert "rule: scoring/no-trace-to-write" in said.err
    assert out.read_text() == "yesterday's"


def test_an_example_that_raised_half_way_is_left_out_with_those_never_run(
    tree: Path, server: Server, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The run that finished is a whole run; half of another is not a shorter one."""
    server.broken = {("B2", 2)}
    out = tmp_path / "trace.json"
    assert scoring.main([str(tree), "--serving-at", server.url, "--traces-to", str(out)]) == 2
    said = capsys.readouterr()
    assert "UNDECIDED" in said.out
    assert "`lost`: the model stopped answering part way through it" in said.err
    assert all(f"`{key}`: it was not run" in said.err for key in ("sent", "short", "swift"))
    assert [r["case"] for r in json.loads(out.read_text())["runs"]] == ["arrived"]


def test_a_model_nobody_serves_leaves_no_trace(tree: Path, tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    out = tmp_path / "trace.json"
    assert scoring.main([str(tree), "--serving-at", "http://127.0.0.1:9/v1", "--traces-to", str(out)]) == 3
    said = capsys.readouterr()
    assert "UNDECIDED" in said.out and "no example was run whole and counted" in said.err
    assert not out.exists()


@pytest.mark.parametrize("other", [("--propose", "agent.instructions=x.md"), ("--from-trace", "run.json")])
def test_it_is_not_asked_for_with_another_job(
    other: tuple[str, str], tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    out = tmp_path / "trace.json"
    assert scoring.main(["nowhere", "--traces-to", str(out), *other]) == 3
    said = capsys.readouterr().err
    assert "rule: scoring/traces-to-with-another-job" in said and f"`{other[0]}`" in said
    assert "  --> the command line:1:1\n  fix: " in said
    assert not out.exists()


def test_a_file_that_cannot_be_written_is_said_before_anything_runs(
    tree: Path, server: Server, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    for to in (tmp_path, tmp_path / "not-there" / "trace.json"):
        assert scoring.main([str(tree), "--serving-at", server.url, "--traces-to", str(to)]) == 3
        assert "rule: scoring/traces-to-nowhere" in capsys.readouterr().err
    assert server.asked == []


def test_a_write_that_fails_leaves_nothing_half_written(
    tree: Path, server: Server, tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    """Mutation, measured: writing straight to the file leaves the new text in it."""
    out = tmp_path / "trace.json"
    out.write_text("yesterday's")

    def full(*_: object) -> None:
        raise OSError(28, "No space left on device")

    monkeypatch.setattr(scoring.os, "replace", full)
    assert scoring.main([str(tree), "--serving-at", server.url, "--traces-to", str(out)]) == 3
    assert "No space left on device" in capsys.readouterr().err
    assert out.read_text() == "yesterday's"
    assert sorted(os.listdir(tmp_path)) == ["small-desk", "trace.json"]


def test_the_launcher_takes_it_and_its_help_says_so(tree: Path, server: Server, tmp_path: Path) -> None:
    launcher = str(REPO / "scripts" / "pact-eval")
    told = subprocess.run([launcher, "--help"], capture_output=True, text=True)
    assert "--traces-to FILE" in told.stdout and "pact demand PATH --traces FILE" in told.stdout
    out = tmp_path / "trace.json"
    ran = subprocess.run(
        [launcher, str(tree), "--serving-at", server.url, "--traces-to", str(out)], capture_output=True, text=True,
    )
    assert ran.returncode == 0, ran.stdout + ran.stderr
    assert demand(tree, out)["runs"] == 5
