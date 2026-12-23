"""Bounded local load and incident check. No exchange access, no credentials."""
import json
import os
import secrets
import sqlite3
import subprocess
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from urllib.error import HTTPError
from urllib.parse import urlencode
from urllib.request import Request, urlopen
from uuid import uuid4

from upgrade import ROOT, SERVER, previous_schema

UI = "127.0.0.1:18449"
AGENT = "127.0.0.1:18450"
ORIGIN = "http://" + UI
BASE = ORIGIN + "/api/v1/"
AGENT_BASE = "http://" + AGENT + "/api/v1/"


def request(url, method=None, headers=None):
    req = Request(url, method=method, headers=headers or {})
    try:
        with urlopen(req, timeout=5) as response:
            return response.status, json.load(response)
    except HTTPError as exc:
        return exc.code, json.load(exc)


def seed(directory, token):
    previous_schema(directory, token, 7)
    with sqlite3.connect(Path(directory) / "db/market.sqlite3") as db:
        for i in range(1, 500):
            bar = dict(open_ms=i * 60000, close_ms=(i + 1) * 60000 - 1,
                       open="1.00000001", close="1.00000001",
                       high="1.00000001", low="1.00000001", volume="0")
            db.execute("INSERT INTO candles VALUES(1,'1m',?,?,'REST',?)",
                       (bar["open_ms"], json.dumps(bar), bar["close_ms"] + 1))
    db.close()


def verify():
    token = secrets.token_hex(32)
    with tempfile.TemporaryDirectory() as directory:
        seed(directory, token)
        env = {**os.environ, "DATA_DIR": directory, "UI_BIND": UI, "UI_ORIGIN": ORIGIN,
               "AGENT_API_ENABLED": "true", "AGENT_API_BIND": AGENT, "MCP_ENABLED": "false"}
        server = subprocess.Popen([SERVER], cwd=ROOT, env=env)
        try:
            for _ in range(75):
                if server.poll() is not None:
                    raise RuntimeError("Server exited")
                try:
                    if request(BASE + "health")[1].get("ready"):
                        break
                except OSError:
                    time.sleep(0.1)
            else:
                raise TimeoutError("Health unavailable")

            def operator(path, method=None):
                req = Request(BASE + path, method=method,
                              headers={"Origin": ORIGIN,
                                       "X-CSRF-Token": request(BASE + "settings")[1]["csrf"]})
                if method == "POST":
                    req.add_header("Idempotency-Key", str(uuid4()))
                with urlopen(req, timeout=5) as response:
                    return response.status, json.load(response)

            query = urlencode(dict(venue="binance", symbol="TESTEUR", timeframe="1m",
                                   from_ms=0, to_ms=500 * 60000))
            status, body = request(BASE + "indicators?" + query)
            assert status == 200 and body["coverage"]["received"] == 500, body
            assert body["profile"]["sma_period"] == 20
            status, body = request(BASE + "market/candles?" + query)
            assert status == 200 and len(body["items"]) == 500

            def read(_):
                return request(BASE + "indicators?" + query)[0]

            start = time.perf_counter()
            with ThreadPoolExecutor(max_workers=4) as pool:
                statuses = list(pool.map(read, range(200)))
            elapsed = time.perf_counter() - start
            assert set(statuses) == {200}, statuses
            print(f"PASS: 200 lectures indicateurs concurrentes en {elapsed:.2f} s")

            status, created = operator("agents/indicators", method="POST")
            assert status == 200, created
            client, market_token = created["id"], created["token"]
            auth = {"Authorization": "Bearer " + market_token}
            accepted = 0
            denied = None
            deadline = time.monotonic() + 8
            while time.monotonic() < deadline:
                code, body = request(AGENT_BASE + "indicators/catalog", headers=auth)
                if code == 200:
                    accepted += 1
                elif code == 429:
                    denied = body
                    break
                else:
                    raise AssertionError((code, body))
            assert denied and denied["code"] == "QUOTA_EXCEEDED", denied
            print(f"PASS: quota agent borné ({accepted} lectures avant refus)")
            status, second = operator("agents/indicators", method="POST")
            assert status == 200
            code, _ = request(AGENT_BASE + "indicators/catalog",
                              headers={"Authorization": "Bearer " + second["token"]})
            assert code == 200
            status, _ = operator("agents/" + client + "/revoke", method="POST")
            assert status == 200
            code, body = request(AGENT_BASE + "indicators/catalog", headers=auth)
            assert code == 401 and body["code"] == "INVALID_TOKEN", body
            print("PASS: quota par identité, révocation et refus après incident")
        finally:
            server.terminate()
            try:
                server.wait(timeout=10)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait(timeout=10)


if __name__ == "__main__":
    verify()
