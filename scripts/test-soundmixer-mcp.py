#!/usr/bin/env python3
"""Mocked protocol and command-mapping tests for soundmixer-mcp."""

from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


SCRIPTS_DIR = Path(__file__).resolve().parent
MCP_SOURCE = SCRIPTS_DIR / "soundmixer-mcp"
FAKE_CLI_SOURCE = r"""#!/usr/bin/env python3
import json
import os
import sys

args = sys.argv[1:]
with open(os.environ["SOUNDMIXER_FAKE_RECORD"], "a", encoding="utf-8") as stream:
    stream.write(json.dumps(args, ensure_ascii=False) + "\n")

prefix = os.environ.get("SOUNDMIXER_FAKE_FAIL_PREFIX", "")
if prefix and " ".join(args).startswith(prefix):
    print(json.dumps({"ok": False, "error": "simulated failure"}, ensure_ascii=False))
    print("simulated CLI stderr", file=sys.stderr)
    sys.exit(1)

print(json.dumps({"ok": True, "argv": args}, ensure_ascii=False))
"""


class MockedMcpProcess:
    def __init__(self, temp_dir: Path, fail_prefix: str = "") -> None:
        self.temp_dir = temp_dir
        self.record_path = temp_dir / "calls.jsonl"
        self.record_path.write_text("", encoding="utf-8")
        self.mcp_copy = temp_dir / "soundmixer-mcp"
        self.cli_copy = temp_dir / "soundmixer"
        shutil.copy2(MCP_SOURCE, self.mcp_copy)
        self.cli_copy.write_text(FAKE_CLI_SOURCE, encoding="utf-8")
        self.cli_copy.chmod(0o755)
        env = os.environ.copy()
        env["SOUNDMIXER_FAKE_RECORD"] = str(self.record_path)
        env["SOUNDMIXER_FAKE_FAIL_PREFIX"] = fail_prefix
        self.process = subprocess.Popen(
            [sys.executable, "-B", str(self.mcp_copy)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            env=env,
        )
        self._next_id = 1

    def __enter__(self) -> "MockedMcpProcess":
        return self

    def __exit__(self, *_: object) -> None:
        self.close()

    def send_raw(self, line: str) -> None:
        assert self.process.stdin is not None
        self.process.stdin.write(line + "\n")
        self.process.stdin.flush()

    def send(self, message: dict[str, object]) -> None:
        self.send_raw(json.dumps(message, ensure_ascii=False))

    def read(self) -> dict[str, object]:
        assert self.process.stdout is not None
        line = self.process.stdout.readline()
        if not line:
            stderr = self.process.stderr.read() if self.process.stderr else ""
            raise AssertionError(f"MCP process closed stdout unexpectedly: {stderr}")
        return json.loads(line)

    def request(
        self,
        method: str,
        params: object | None = None,
        request_id: int | None = None,
    ) -> dict[str, object]:
        if request_id is None:
            request_id = self._next_id
            self._next_id += 1
        message: dict[str, object] = {
            "jsonrpc": "2.0",
            "id": request_id,
            "method": method,
        }
        if params is not None:
            message["params"] = params
        self.send(message)
        return self.read()

    def call_tool(
        self,
        name: str,
        arguments: dict[str, object] | None = None,
    ) -> dict[str, object]:
        response = self.request(
            "tools/call",
            {"name": name, "arguments": arguments or {}},
        )
        if "error" in response:
            raise AssertionError(f"tool call returned RPC error: {response}")
        result = response["result"]
        assert isinstance(result, dict)
        return result

    def records(self) -> list[list[str]]:
        text = self.record_path.read_text(encoding="utf-8")
        return [json.loads(line) for line in text.splitlines() if line]

    def close(self) -> None:
        if self.process.poll() is None:
            assert self.process.stdin is not None
            self.process.stdin.close()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=5)
        for stream in (self.process.stdout, self.process.stderr):
            if stream is not None:
                stream.close()


class SoundMixerMcpTests(unittest.TestCase):
    def setUp(self) -> None:
        self._temp = tempfile.TemporaryDirectory(prefix="soundmixer-mcp-test-")
        self.temp_dir = Path(self._temp.name)

    def tearDown(self) -> None:
        self._temp.cleanup()

    def assert_tool_error(
        self,
        mcp: MockedMcpProcess,
        name: str,
        arguments: dict[str, object],
    ) -> None:
        before = len(mcp.records())
        response = mcp.request("tools/call", {"name": name, "arguments": arguments})
        self.assertEqual(response["error"]["code"], -32602)
        self.assertEqual(len(mcp.records()), before, "invalid input must not invoke CLI")

    def test_protocol_versions_notifications_ping_and_tool_schemas(self) -> None:
        with MockedMcpProcess(self.temp_dir) as mcp:
            for version in ("2024-11-05", "2025-06-18", "2025-11-25"):
                with self.subTest(version=version):
                    response = mcp.request(
                        "initialize",
                        {"protocolVersion": version, "capabilities": {}, "clientInfo": {
                            "name": "test", "version": "1"
                        }},
                    )
                    self.assertEqual(response["result"]["protocolVersion"], version)
                    self.assertFalse(
                        response["result"]["capabilities"]["tools"]["listChanged"]
                    )

            fallback = mcp.request(
                "initialize",
                {"protocolVersion": "2099-01-01", "capabilities": {}, "clientInfo": {
                    "name": "test", "version": "1"
                }},
            )
            self.assertEqual(fallback["result"]["protocolVersion"], "2025-06-18")

            mcp.send({"jsonrpc": "2.0", "method": "notifications/initialized"})
            mcp.send(
                {
                    "jsonrpc": "2.0",
                    "method": "notifications/cancelled",
                    "params": {"requestId": 99},
                }
            )
            ping = mcp.request("ping")
            self.assertEqual(ping["id"], mcp._next_id - 1)
            self.assertEqual(ping["result"], {})

            listed = mcp.request("tools/list")
            tools = listed["result"]["tools"]
            names = {tool["name"] for tool in tools}
            self.assertEqual(
                names,
                {
                    "status", "devices", "measure_status", "measure_latest",
                    "measure_finish", "measure_pair", "measure_prepare", "measure_start",
                    "measure_analyze", "upmix_status", "upmix_stop", "upmix_prepare",
                    "upmix_start", "tone_status", "tone_play",
                },
            )
            by_name = {tool["name"]: tool for tool in tools}
            analyze = by_name["measure_analyze"]
            self.assertEqual(set(analyze["inputSchema"]["properties"]), {"levels"})
            self.assertIn("--latest", analyze["description"])
            self.assertFalse(
                by_name["upmix_start"]["inputSchema"]["properties"]["confirm_low_volume"][
                    "type"
                ]
                != "boolean"
            )
            tone = by_name["tone_play"]["inputSchema"]
            self.assertIn("confirm_low_volume", tone["required"])
            self.assertEqual(tone["properties"]["channel"]["enum"], ["FL", "FR", "C", "SL", "SR"])
            self.assertEqual(tone["properties"]["duration"]["minimum"], 1)
            self.assertEqual(tone["properties"]["duration"]["maximum"], 10)
            self.assertEqual(tone["properties"]["frequency"]["minimum"], 200)
            self.assertEqual(tone["properties"]["frequency"]["maximum"], 2000)
            self.assertEqual(tone["properties"]["level"]["minimum"], -60)
            self.assertEqual(tone["properties"]["level"]["maximum"], -30)
            for tool in tools:
                self.assertFalse(tool["inputSchema"]["additionalProperties"])

            for message in (
                {"jsonrpc": "2.0", "method": "unknown/notification"},
                {"jsonrpc": "2.0", "id": 501, "method": "unknown/method"},
            ):
                if "id" in message:
                    response = mcp.request(
                        "unknown/method", request_id=501
                    )
                    self.assertEqual(response["error"]["code"], -32601)
                else:
                    mcp.send(message)
            pong = mcp.request("ping")
            self.assertEqual(pong, {"jsonrpc": "2.0", "id": mcp._next_id - 1, "result": {}})

            mcp.send_raw("{not valid json")
            parse_error = mcp.read()
            self.assertEqual(parse_error["error"]["code"], -32700)
            self.assertIsNone(parse_error["id"])
            self.assertEqual(mcp.request("ping")["result"], {})

    def test_all_cli_mappings_and_confirm_flag_semantics(self) -> None:
        with MockedMcpProcess(self.temp_dir) as mcp:
            cases: list[tuple[str, dict[str, object], list[str]]] = [
                ("status", {}, ["status"]),
                ("devices", {}, ["devices"]),
                ("measure_status", {}, ["measure", "status"]),
                ("measure_latest", {}, ["measure", "latest"]),
                ("measure_finish", {}, ["measure", "finish"]),
                (
                    "measure_pair",
                    {"device": "Mock Output"},
                    ["measure", "pair", "--device=Mock Output"],
                ),
                (
                    "measure_prepare",
                    {"position": "front"},
                    ["measure", "prepare", "--position=front"],
                ),
                (
                    "measure_start",
                    {"position": "center"},
                    ["measure", "start", "--position=center"],
                ),
                (
                    "measure_start",
                    {"position": "center", "confirm_low_volume": False},
                    ["measure", "start", "--position=center"],
                ),
                (
                    "measure_start",
                    {"position": "center", "confirm_low_volume": True},
                    ["measure", "start", "--position=center", "--confirm-low-volume"],
                ),
                ("measure_analyze", {}, ["measure", "analyze", "--latest"]),
                (
                    "measure_analyze",
                    {"levels": True},
                    ["measure", "analyze", "--latest", "--levels"],
                ),
                ("upmix_status", {}, ["upmix", "status"]),
                ("upmix_stop", {}, ["upmix", "stop"]),
                (
                    "upmix_prepare",
                    {
                        "device": "HDMI TV",
                        "preset": "movie",
                        "source": "VB Cable",
                        "cuts": {
                            "C": {"trim_db": -3},
                            "SR": {"peaks": [{"hz": 135, "db": -3, "q": 3}]},
                        },
                    },
                    [
                        "upmix", "prepare", "--device=HDMI TV", "--preset=movie",
                        "--source=VB Cable",
                        '--cuts={"C":{"trim_db":-3},"SR":{"peaks":[{"hz":135,"db":-3,"q":3}]}}',
                    ],
                ),
                (
                    "upmix_start",
                    {"device": "HDMI TV", "preset": "music"},
                    ["upmix", "start", "--device=HDMI TV", "--preset=music"],
                ),
                (
                    "upmix_start",
                    {
                        "device": "HDMI TV", "preset": "ambience", "source": "VB Cable",
                        "confirm_low_volume": False,
                    },
                    [
                        "upmix", "start", "--device=HDMI TV", "--preset=ambience",
                        "--source=VB Cable",
                    ],
                ),
                (
                    "upmix_start",
                    {"device": "HDMI TV", "preset": "movie", "confirm_low_volume": True},
                    [
                        "upmix", "start", "--device=HDMI TV", "--preset=movie",
                        "--confirm-low-volume",
                    ],
                ),
                ("tone_status", {}, ["tone", "status"]),
                (
                    "tone_play",
                    {
                        "device": "HDMI TV",
                        "channel": "SL",
                        "duration": 3,
                        "frequency": 1000,
                        "level": -40,
                        "confirm_low_volume": True,
                    },
                    [
                        "tone", "play", "--device=HDMI TV", "--channel=SL",
                        "--duration=3", "--frequency=1000", "--level=-40",
                        "--confirm-low-volume",
                    ],
                ),
            ]

            for name, arguments, expected in cases:
                with self.subTest(name=name, arguments=arguments):
                    result = mcp.call_tool(name, arguments)
                    self.assertFalse(result["isError"])
                    self.assertEqual(json.loads(result["content"][0]["text"])["ok"], True)
                    self.assertEqual(mcp.records()[-1], expected)

    def test_rejects_arbitrary_paths_unknown_fields_and_injected_values(self) -> None:
        with MockedMcpProcess(self.temp_dir) as mcp:
            invalid_calls = [
                ("measure_analyze", {"wav": "/tmp/arbitrary.wav"}),
                ("measure_analyze", {"levels": "true"}),
                ("status", {"unexpected": True}),
                ("measure_start", {"position": "center", "confirm_low_volume": "true"}),
                ("measure_start", {"position": "center", "confirm_low_volume": 1}),
                ("measure_start", {"position": "center; touch /tmp/pwned"}),
                ("upmix_start", {"device": "--preset=music", "preset": "movie"}),
                ("upmix_start", {"device": "TV\n--preset=music", "preset": "movie"}),
                ("upmix_prepare", {"device": "TV", "preset": "movie", "source": "-x"}),
                (
                    "upmix_prepare",
                    {"device": "TV", "preset": "movie", "cuts": {"LFE": {}}},
                ),
                (
                    "upmix_prepare",
                    {"device": "TV", "preset": "movie", "cuts": {"C": {"trim_db": 1}}},
                ),
                (
                    "upmix_prepare",
                    {
                        "device": "TV", "preset": "movie",
                        "cuts": {"C": {"peaks": [{"hz": 100, "db": -1, "q": 1, "x": 2}]}},
                    },
                ),
                (
                    "upmix_prepare",
                    {
                        "device": "TV", "preset": "movie",
                        "cuts": {"C": {"peaks": [{"hz": 100, "db": -1, "q": 0.2}]}},
                    },
                ),
                (
                    "tone_play",
                    {
                        "device": "TV", "channel": "C", "duration": 1, "frequency": 500,
                        "level": -40, "confirm_low_volume": False,
                    },
                ),
                (
                    "tone_play",
                    {
                        "device": "TV", "channel": "C", "duration": 1, "frequency": 500,
                        "level": -40,
                    },
                ),
                (
                    "tone_play",
                    {
                        "device": "TV", "channel": "C", "duration": True, "frequency": 500,
                        "level": -40, "confirm_low_volume": True,
                    },
                ),
                (
                    "tone_play",
                    {
                        "device": "TV", "channel": "C", "duration": 1, "frequency": 500,
                        "level": -40, "confirm_low_volume": "true",
                    },
                ),
                (
                    "tone_play",
                    {
                        "device": "TV", "channel": "C", "duration": 1, "frequency": 500,
                        "level": -40, "confirm_low_volume": True, "extra": 1,
                    },
                ),
            ]
            for name, arguments in invalid_calls:
                with self.subTest(name=name, arguments=arguments):
                    self.assert_tool_error(mcp, name, arguments)

            for duration, frequency, level, channel in (
                (0, 500, -40, "C"),
                (11, 500, -40, "C"),
                (1.5, 500, -40, "C"),
                (1, 199, -40, "C"),
                (1, 2001, -40, "C"),
                (1, 500, -61, "C"),
                (1, 500, -29, "C"),
                (1, 500, -40.5, "C"),
                (1, 500, -40, "LFE"),
            ):
                arguments = {
                    "device": "TV", "channel": channel, "duration": duration,
                    "frequency": frequency, "level": level, "confirm_low_volume": True,
                }
                self.assert_tool_error(mcp, "tone_play", arguments)

            self.assert_tool_error(mcp, "not_a_tool", {})

            # Shell metacharacters stay inside one literal --device= argument.
            malicious = "Living Room; $(touch /tmp/soundmixer-mcp-pwned) --preset evil"
            result = mcp.call_tool("measure_pair", {"device": malicious})
            self.assertFalse(result["isError"])
            self.assertEqual(
                mcp.records()[-1],
                ["measure", "pair", f"--device={malicious}"],
            )
            self.assertFalse(Path("/tmp/soundmixer-mcp-pwned").exists())

    def test_cli_failure_is_returned_as_tool_error(self) -> None:
        with MockedMcpProcess(self.temp_dir, fail_prefix="upmix stop") as mcp:
            result = mcp.call_tool("upmix_stop")
            self.assertTrue(result["isError"])
            text = result["content"][0]["text"]
            self.assertIn("simulated failure", text)
            self.assertIn("simulated CLI stderr", text)


if __name__ == "__main__":
    unittest.main(verbosity=2)
