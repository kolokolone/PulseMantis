"""Opt-in public market test. No credentials, account access or orders."""
import json
import os
import subprocess
import tempfile
import time
from contextlib import contextmanager
from urllib.parse import urlencode
from urllib.request import Request, urlopen
from uuid import uuid4

from upgrade import ROOT, SERVER

BIND = "127.0.0.1:18448"
ORIGIN = "http://" + BIND
KEY = dict(venue="binance", symbol="BTCEUR", timeframe="1m")


def api(path, body=None, key=None, method=None):
    req = Request(ORIGIN + "/api/v1/" + path, method=method)
    if body is not None:
        req.add_header("Origin", ORIGIN)
        req.add_header("Content-Type", "application/json")
        req.add_header("X-CSRF-Token", api("settings")["csrf"])
        req.add_header("Idempotency-Key", key or str(uuid4()))
        req.data = json.dumps(body).encode()
    with urlopen(req, timeout=5) as response:
        return json.load(response)


def wait_for(check, seconds=35):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        result = check()
        if result:
            return result
        time.sleep(0.5)
    raise TimeoutError("Condition not reached: " + check.__name__)


@contextmanager
def running(directory):
    env = {**os.environ, "DATA_DIR": directory, "UI_BIND": BIND, "UI_ORIGIN": ORIGIN,
           "AGENT_API_ENABLED": "false", "MCP_ENABLED": "false"}
    server = subprocess.Popen([SERVER], cwd=ROOT, env=env)
    try:
        def ready():
            if server.poll() is not None:
                raise RuntimeError("Server exited")
            try:
                return api("health")["ready"]
            except OSError:
                return False
        wait_for(ready, 10)
        yield
    finally:
        server.kill()
        server.wait(timeout=10)


def live():
    items = api("data/watches")["items"]
    assert len(items) == 1
    if items[0]["feed"]["status"] == "READY":
        return items[0]["watch"]
    return None


def verify():
    with tempfile.TemporaryDirectory() as directory:
        with running(directory):
            commands = "exchanges/binance/commands"
            api(commands, {"action": "ENABLE"})
            job = api(commands, {"action": "REFRESH"})
            def synced():
                record = api("jobs/" + job["id"])
                assert record["status"] != "ERROR", record["error"]
                return record["status"] == "DONE"
            wait_for(synced, 50)
            key = str(uuid4())
            for _ in range(2):
                api("data/watches", dict(KEY, enabled=True), key)
            watch = wait_for(live, 75)
            path = "indicators/profiles/standard"
            profile = api(path)
            assert profile == dict(revision=1, sma_period=20, volume_period=20,
                                   bollinger_period=20, bollinger_deviations=2.0)
            updated = api(path, dict(profile, sma_period=5, volume_period=5,
                                     bollinger_period=5, bollinger_deviations=1.5),
                          method="PATCH")
            assert updated["revision"] == profile["revision"] + 1
            start = watch["next_ms"]
        # Keep the server stopped over an actual public candle close.
        time.sleep(max(0, start / 1000 + 65 - time.time()))
        with running(directory):
            def recovered():
                current = live()
                return current and current["id"] == key and current["next_ms"] > start
            wait_for(recovered, 75)
            query = urlencode(dict(KEY, from_ms=start, to_ms=start + 60000))
            bars = api("market/candles?" + query)
            assert len(bars["items"]) == 1 and bars["gap_count"] == 0
            assert bars["items"][0]["open_ms"] == start
            assert bars["profile"] == updated
            assert bars["indicators"][0]["revision"] == updated["revision"]
            state = api("indicators/status?" + urlencode(KEY))
            assert state["watched"] and state["profile"] == updated
            assert state["latest"]["revision"] == updated["revision"]
            api("data/watches", dict(KEY, enabled=False))
            assert not api("data/watches")["items"]
        with running(directory):
            assert not api("data/watches")["items"]
            assert api("market/candles?" + query)["items"] == bars["items"]
            assert api(path) == updated
        print("PASS: public watch recovered missed close, removal and candle survived restart")


if __name__ == "__main__":
    if os.environ.get("PUBLIC_CATALOG_TEST") != "1":
        raise SystemExit("Set PUBLIC_CATALOG_TEST=1 for public Binance access")
    verify()
