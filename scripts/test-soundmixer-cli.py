#!/usr/bin/env python3
"""Protocol tests for the soundmixer CLI using temporary Unix sockets."""

from __future__ import annotations

import json
import shutil
import socket
import subprocess
import tempfile
import threading
import unittest
from pathlib import Path
from typing import Any, Callable


CLI_PATH = Path(__file__).resolve().with_name("soundmixer")
PROCESS_TIMEOUT_SECONDS = 5.0


class MockSoundMixerServer:
    """Serve one request on a temporary Unix domain socket."""

    def __init__(
        self,
        socket_path: Path,
        make_response: Callable[[dict[str, Any]], dict[str, Any]],
    ) -> None:
        self.socket_path = socket_path
        self.make_response = make_response
        self.request: dict[str, Any] | None = None
        self.raw_request: bytes | None = None
        self.error: BaseException | None = None
        self._listener = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self._listener.settimeout(PROCESS_TIMEOUT_SECONDS)
        self._thread = threading.Thread(target=self._serve_one, daemon=True)

    def __enter__(self) -> "MockSoundMixerServer":
        self._listener.bind(str(self.socket_path))
        self._listener.listen(1)
        self._thread.start()
        return self

    def __exit__(self, *_: object) -> None:
        self._listener.close()
        self.socket_path.unlink(missing_ok=True)
        self.wait()

    def wait(self) -> None:
        self._thread.join(timeout=PROCESS_TIMEOUT_SECONDS)
        if self._thread.is_alive():
            raise AssertionError("mock server did not receive a connection")
        if self.error is not None:
            raise self.error

    def _serve_one(self) -> None:
        try:
            connection, _ = self._listener.accept()
            with connection:
                connection.settimeout(PROCESS_TIMEOUT_SECONDS)
                with connection.makefile("rb") as reader:
                    raw = reader.readline()
                if not raw:
                    raise AssertionError("CLI closed the connection without a request")
                if not raw.endswith(b"\n"):
                    raise AssertionError("CLI request was not terminated by a newline")
                self.raw_request = raw
                request = json.loads(raw.decode("utf-8"))
                if not isinstance(request, dict):
                    raise AssertionError("CLI request must be a JSON object")
                self.request = request
                response = self.make_response(request)
                payload = (
                    json.dumps(response, ensure_ascii=True, separators=(",", ":"))
                    + "\n"
                ).encode("utf-8")
                connection.sendall(payload)
        except BaseException as exc:
            self.error = exc


class SoundMixerCliTests(unittest.TestCase):
    def setUp(self) -> None:
        self._temp_dir = tempfile.TemporaryDirectory(prefix="soundmixer-cli-")
        self.socket_path = Path(self._temp_dir.name) / "mock.sock"

    def tearDown(self) -> None:
        self._temp_dir.cleanup()

    def run_cli(self, *arguments: str) -> subprocess.CompletedProcess[str]:
        self.assertTrue(
            CLI_PATH.is_file(),
            f"CLI not found next to test file: {CLI_PATH}",
        )
        return subprocess.run(
            [str(CLI_PATH), "--socket", str(self.socket_path), *arguments],
            capture_output=True,
            text=True,
            timeout=PROCESS_TIMEOUT_SECONDS,
            check=False,
        )

    @staticmethod
    def ok_response(request: dict[str, Any], result: Any) -> dict[str, Any]:
        return {
            "v": 1,
            "id": request["id"],
            "ok": True,
            "result": result,
        }

    def test_success_commands_send_expected_protocol_requests(self) -> None:
        cases = [
            (
                ("status",),
                "status",
                {},
                {"test": "status-ok"},
            ),
            (
                ("devices",),
                "devices",
                {},
                {"test": "devices-ok"},
            ),
            (
                ("measure", "pair", "--device", "Mock Output"),
                "measure.pair",
                {"device": "Mock Output"},
                {"test": "pair-ok"},
            ),
            (
                ("measure", "start", "--position", "center"),
                "measure.start",
                {"position": "center"},
                {"test": "start-ok"},
            ),
            (
                (
                    "measure",
                    "start",
                    "--position",
                    "front",
                    "--confirm-low-volume",
                ),
                "measure.start",
                {"position": "front", "confirm_low_volume": True},
                {"test": "start-confirmed-ok"},
            ),
            (
                (
                    "upmix",
                    "prepare",
                    "--device",
                    "Mock Output",
                    "--preset",
                    "movie",
                    "--cuts",
                    "{}",
                ),
                "upmix.prepare",
                {"device": "Mock Output", "preset": "movie", "cuts": "{}"},
                {"test": "prepare-ok"},
            ),
            (
                (
                    "upmix",
                    "start",
                    "--device",
                    "Mock Output",
                    "--preset",
                    "music",
                ),
                "upmix.start",
                {"device": "Mock Output", "preset": "music"},
                {"test": "upmix-start-ok"},
            ),
            (
                (
                    "upmix",
                    "start",
                    "--device",
                    "Mock Output",
                    "--preset",
                    "ambience",
                    "--confirm-low-volume",
                ),
                "upmix.start",
                {
                    "device": "Mock Output",
                    "preset": "ambience",
                    "confirm_low_volume": True,
                },
                {"test": "upmix-start-confirmed-ok"},
            ),
            (
                ("tone", "status"),
                "tone.status",
                {},
                {"test": "tone-status-ok"},
            ),
            (
                (
                    "tone",
                    "play",
                    "--device",
                    "Mock Output",
                    "--channel",
                    "FL",
                    "--confirm-low-volume",
                ),
                "tone.play",
                {
                    "device": "Mock Output",
                    "channel": "FL",
                    "duration": 3,
                    "frequency": 600,
                    "level": -48,
                    "confirm_low_volume": True,
                },
                {"test": "tone-play-defaults-ok"},
            ),
            (
                (
                    "tone",
                    "play",
                    "--device",
                    "Mock Output",
                    "--channel",
                    "SR",
                    "--duration",
                    "10",
                    "--frequency",
                    "2000",
                    "--level",
                    "-30",
                    "--confirm-low-volume",
                ),
                "tone.play",
                {
                    "device": "Mock Output",
                    "channel": "SR",
                    "duration": 10,
                    "frequency": 2000,
                    "level": -30,
                    "confirm_low_volume": True,
                },
                {"test": "tone-play-custom-ok"},
            ),
        ]

        for arguments, method, params, result in cases:
            with self.subTest(method=method):
                socket_path = (
                    Path(self._temp_dir.name)
                    / f"mock-{method.replace('.', '-')}.sock"
                )
                self.socket_path = socket_path
                with MockSoundMixerServer(
                    socket_path,
                    lambda request, result=result: self.ok_response(request, result),
                ) as server:
                    completed = self.run_cli(*arguments)
                    server.wait()

                self.assertEqual(completed.returncode, 0, completed.stderr)
                self.assertIsNotNone(server.request)
                request = server.request
                assert request is not None
                self.assertEqual(set(request), {"v", "id", "method", "params"})
                self.assertEqual(request["v"], 1)
                self.assertIsInstance(request["id"], str)
                self.assertTrue(request["id"])
                self.assertEqual(request["method"], method)
                self.assertEqual(request["params"], params)
                if method == "tone.play":
                    for key in ("duration", "frequency", "level"):
                        self.assertIs(type(request["params"][key]), int)
                    self.assertIs(request["params"]["confirm_low_volume"], True)
                output = completed.stdout + completed.stderr
                self.assertIn(result["test"], output)

    def test_tone_play_validates_required_arguments_and_integer_ranges(self) -> None:
        base = ("tone", "play", "--device", "Mock Output", "--channel", "C")
        cases = [
            base,
            (*base, "--confirm-low-volume", "--channel", "LFE"),
            (*base, "--confirm-low-volume", "--duration", "0"),
            (*base, "--confirm-low-volume", "--duration", "11"),
            (*base, "--confirm-low-volume", "--duration", "3.0"),
            (*base, "--confirm-low-volume", "--frequency", "199"),
            (*base, "--confirm-low-volume", "--frequency", "2001"),
            (*base, "--confirm-low-volume", "--frequency", "600.0"),
            (*base, "--confirm-low-volume", "--level", "-61"),
            (*base, "--confirm-low-volume", "--level", "-29"),
            (*base, "--confirm-low-volume", "--level", "-48.0"),
        ]

        for arguments in cases:
            with self.subTest(arguments=arguments):
                completed = self.run_cli(*arguments)
                self.assertEqual(completed.returncode, 2)
                self.assertIn("usage:", completed.stderr)

    def test_mcp_execs_sibling_server_with_inherited_stdio(self) -> None:
        cli_copy = Path(self._temp_dir.name) / "soundmixer"
        shutil.copy2(CLI_PATH, cli_copy)
        server = cli_copy.with_name("soundmixer-mcp")
        server.write_text(
            "#!/usr/bin/env python3\n"
            "import json, sys\n"
            "print(json.dumps({'argv': sys.argv, 'stdin': sys.stdin.read()}))\n"
            "raise SystemExit(23)\n",
            encoding="utf-8",
        )
        server.chmod(0o755)
        request = '{"jsonrpc":"2.0","id":1,"method":"initialize"}\n'

        completed = subprocess.run(
            [str(cli_copy), "mcp"],
            input=request,
            capture_output=True,
            text=True,
            timeout=PROCESS_TIMEOUT_SECONDS,
            check=False,
        )

        self.assertEqual(completed.returncode, 23, completed.stderr)
        output = json.loads(completed.stdout)
        self.assertEqual(Path(output["argv"][0]).resolve(), server.resolve())
        self.assertEqual(output["argv"][1:], [])
        self.assertEqual(output["stdin"], request)

    def test_rejects_mismatched_response_id(self) -> None:
        def mismatched_id(request: dict[str, Any]) -> dict[str, Any]:
            return {
                "v": 1,
                "id": f"{request['id']}-wrong",
                "ok": True,
                "result": {"test": "must-not-be-accepted"},
            }

        with MockSoundMixerServer(self.socket_path, mismatched_id) as server:
            completed = self.run_cli("status")
            server.wait()

        self.assertNotEqual(completed.returncode, 0)
        output = completed.stdout + completed.stderr
        self.assertTrue(output.strip(), "CLI should explain the rejected response")

    def test_connection_failure_is_reported(self) -> None:
        self.assertFalse(self.socket_path.exists())

        completed = self.run_cli("status")

        self.assertNotEqual(completed.returncode, 0)
        output = completed.stdout + completed.stderr
        self.assertTrue(output.strip(), "CLI should report the connection failure")

    def test_ok_false_response_is_an_error(self) -> None:
        error_message = "simulated soundmixer failure"

        def error_response(request: dict[str, Any]) -> dict[str, Any]:
            return {
                "v": 1,
                "id": request["id"],
                "ok": False,
                "error": error_message,
            }

        with MockSoundMixerServer(self.socket_path, error_response) as server:
            completed = self.run_cli("devices")
            server.wait()

        self.assertNotEqual(completed.returncode, 0)
        output = completed.stdout + completed.stderr
        self.assertIn(error_message, output)


if __name__ == "__main__":
    unittest.main(verbosity=2)
