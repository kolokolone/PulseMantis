"""Run against a fresh Compose project only. No external API or credentials."""
import json
import os
from pathlib import Path
import subprocess
from urllib.error import HTTPError
from urllib.request import Request, urlopen
from uuid import uuid4

ROOT = Path(__file__).resolve().parents[2]
PROJECT = "pm-smoke-" + uuid4().hex[:12]
PORT = str(int(os.environ.get("PM_TEST_PORT", "18443")))
ORIGIN = "http://127.0.0.1:" + PORT


def docker(*args):
    return subprocess.check_output(
        ["docker", *args],
        cwd=ROOT,
        text=True,
        env={**os.environ, "UI_PORT": PORT, "UI_HOST_BIND": "127.0.0.1",
             "UI_ORIGIN": ORIGIN, "AGENT_API_ENABLED": "false"},
        timeout=120,
    ).strip()


def compose(*args):
    return docker("compose", "-p", PROJECT, *args)


def api(path, action=None):
    req = Request(ORIGIN + "/api/v1/" + path)
    if action:
        req.add_header("Origin", ORIGIN)
        req.add_header("X-CSRF-Token", api("settings")["csrf"])
        req.add_header("Idempotency-Key", str(uuid4()))
        req.add_header("Content-Type", "application/json")
        req.data = json.dumps({"action": action}).encode()
    with urlopen(req, timeout=5) as response:
        return json.load(response)


def verify():
    compose("config", "--quiet")
    compose("up", "-d", "--no-build", "--wait")
    container = compose("ps", "-q", "server")
    assert compose("port", "server", "8080") == "127.0.0.1:" + PORT
    assert compose("exec", "-T", "server", "id", "-u") != "0"
    assert docker("inspect", "-f", "{{.HostConfig.ReadonlyRootfs}}", container) == "true"
    assert api("settings")["agent"] is None
    assert api("health")["ready"]
    try:
        api("capabilities")
        raise AssertionError("agent capabilities must not be mounted")
    except HTTPError as exc:
        assert exc.code == 404
        assert json.load(exc)["code"] == "NOT_FOUND"
    with urlopen(ORIGIN + "/settings", timeout=5) as response:
        assert b'id="app"' in response.read()
    venue = api("exchanges")[0]
    assert venue["state"] == "DISABLED"
    path = "exchanges/" + venue["descriptor"]["venue_id"] + "/commands"
    command = api(path, "ENABLE")
    assert command["status"] == "DONE"
    compose("stop", "-t", "20", "server")
    assert docker("inspect", "-f", "{{.State.ExitCode}}", container) == "0"
    compose("up", "-d", "--no-build", "--force-recreate", "--wait")
    assert container != compose("ps", "-q", "server")
    assert api("health")["ready"]
    assert api("exchanges")[0]["state"] == "ENABLED"
    assert api("jobs/" + command["id"]) == command
    print("PASS: loopback, non-root, read-only, SPA, health, SIGTERM, volume, job")


if __name__ == "__main__":
    try:
        verify()
    finally:
        compose("down", "--volumes")

