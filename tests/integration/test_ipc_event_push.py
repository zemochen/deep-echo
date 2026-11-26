"""
Regression tests for server-pushed events on a long-lived IPC connection.

The Rust side keeps one connection open and reads pushed events; an idle
connection must still receive events promptly (previously they sat in the
queue until the 30s recv timeout fired).

Requirements: IPC push path (transcript-updated while idle).
"""

import json
import socket
import sys
import threading
import time
from pathlib import Path

import pytest

# Add repo root to path for imports
sys.path.insert(0, str(Path(__file__).parent.parent.parent))

from backend.ipc.event_emitter import get_event_emitter
from backend.ipc.ipc_server import IPCServer

MESSAGE_TIMEOUT = 2.0


class IPCClient:
    """Raw newline-delimited JSON client with a per-message deadline."""

    def __init__(self, host: str, port: int, timeout: float = MESSAGE_TIMEOUT):
        self._sock = socket.create_connection((host, port), timeout=MESSAGE_TIMEOUT)
        self._sock.settimeout(timeout)
        self._buffer = b""

    def read_message(self, timeout: float = MESSAGE_TIMEOUT) -> dict:
        """Read one JSON line; recv() boundaries are not message boundaries."""
        deadline = time.monotonic() + timeout
        while b"\n" not in self._buffer:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError(f"no IPC message within {timeout}s")
            self._sock.settimeout(remaining)
            chunk = self._sock.recv(4096)
            if not chunk:
                raise ConnectionError("connection closed by server")
            self._buffer += chunk
        line, self._buffer = self._buffer.split(b"\n", 1)
        return json.loads(line.decode("utf-8"))

    def send(self, payload: dict) -> None:
        self._sock.sendall((json.dumps(payload) + "\n").encode("utf-8"))

    def close(self) -> None:
        try:
            self._sock.close()
        except OSError:
            pass


@pytest.fixture(autouse=True)
def clean_event_queue():
    """The emitter is a process-wide singleton; isolate each test."""
    get_event_emitter().clear_events()
    yield
    get_event_emitter().clear_events()


@pytest.fixture
def ipc_server():
    """Run a real IPCServer on an ephemeral port (never 9876)."""
    server = IPCServer(host="127.0.0.1", port=0)
    thread = threading.Thread(
        target=server.start, name="IPCServerTestThread", daemon=True
    )
    thread.start()

    deadline = time.monotonic() + 5.0
    while not server.is_running():
        if time.monotonic() > deadline:
            raise RuntimeError("IPC server did not start within 5s")
        time.sleep(0.01)

    yield server

    server.stop()
    thread.join(timeout=5.0)
    assert not thread.is_alive(), "IPC server thread leaked"


@pytest.fixture
def client(ipc_server):
    """Connected client; closes before the server tears down."""
    ipc_client = IPCClient("127.0.0.1", ipc_server.server_socket.getsockname()[1])
    yield ipc_client
    ipc_client.close()


def test_welcome_and_request_response_correlation(client):
    """Welcome arrives first, then a ping response correlated by id."""
    welcome = client.read_message()
    assert welcome["type"] == "welcome"

    client.send({"id": "req-1", "command": "ping", "params": {}})

    response = client.read_message()
    assert response["id"] == "req-1"
    assert response["status"] == "success"
    assert response["data"]["message"] == "pong"


def test_transcript_event_pushed_while_idle(client):
    """The regression: an idle connection still gets events pushed."""
    welcome = client.read_message()
    assert welcome["type"] == "welcome"

    payload = {
        "source": "microphone",
        "text": "idle push regression check",
        "is_final": True,
        "marker": "push-while-idle-1234",
    }
    get_event_emitter().emit_transcript_updated(payload)

    # The client sends nothing after the welcome: pure server push.
    event = client.read_message(timeout=2.0)
    assert event["type"] == "transcript-updated"
    for field, value in payload.items():
        assert event["data"][field] == value


def test_pipelined_requests_are_correlated(client):
    """Three requests sent back-to-back get three distinct correlated responses."""
    client.read_message()  # welcome

    request_ids = ["pipe-1", "pipe-2", "pipe-3"]
    for request_id in request_ids:
        client.send({"id": request_id, "command": "ping", "params": {}})

    received_ids = [client.read_message()["id"] for _ in request_ids]
    assert len(received_ids) == 3
    assert set(received_ids) == set(request_ids)


def test_get_transcript_response_shape(client):
    """get_transcript returns the documented success payload."""
    client.read_message()  # welcome

    client.send({"id": "req-t", "command": "get_transcript", "params": {}})

    response = client.read_message()
    assert response["id"] == "req-t"
    assert response["status"] == "success"
    assert isinstance(response["data"], dict)
    assert isinstance(response["data"]["entries"], list)
    assert isinstance(response["data"]["transcript"], str)
