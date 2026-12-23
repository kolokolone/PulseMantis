"""Check the first native schema upgrade with a non-production, ephemeral identity."""
import hashlib
import os
from pathlib import Path
import secrets
import sqlite3
import tempfile
import time
from urllib.error import HTTPError
from urllib.request import Request, urlopen
from uuid import uuid4
import subprocess
import sys
import json

ROOT = Path(__file__).resolve().parents[2]
SERVER = ROOT / "target/debug" / ("server.exe" if sys.platform == "win32" else "server")
UI = "127.0.0.1:18445"
AGENT = "127.0.0.1:18446"


def initialize(db, name, schema):
    db.execute("""CREATE TABLE _sqlx_migrations (
        version BIGINT PRIMARY KEY, description TEXT NOT NULL,
        installed_on TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
        success BOOLEAN NOT NULL, checksum BLOB NOT NULL,
        execution_time BIGINT NOT NULL)""")
    for path in sorted((ROOT / "migrations" / name).glob("*.sql")):
        version, label = path.stem.split("_", 1)
        if int(version) > schema:
            continue
        raw = path.read_bytes()
        db.executescript(raw.decode())
        db.execute(
            "INSERT INTO _sqlx_migrations(version,description,success,checksum,execution_time) VALUES(?,?,1,?,0)",
            (int(version), label, hashlib.sha384(raw).digest()),
        )


def previous_schema(directory, token, schema):
    folder = Path(directory) / "db"
    folder.mkdir()
    with sqlite3.connect(folder / "app.sqlite3") as db:
        initialize(db, "app", schema)
        db.execute("INSERT INTO agent_clients(id,scope,revoked) VALUES('before','system:read',0)")
        if schema == 7:
            now = int(time.time() * 1000)
            db.execute("INSERT INTO exchange_settings VALUES('binance','ENABLED','{}')")
            db.execute(
                """INSERT INTO imports(id,venue,request,created_ms,status,expected,error,retry_ms)
                   VALUES('previous','binance',?,?,'ERROR',1,'RATE_LIMITED',?)""",
                (json.dumps(dict(venue="binance", symbol="BTCEUR", timeframe="1m",
                                 from_ms=0, to_ms=60000)), now, now + 120000),
            )
        db.execute(
            "INSERT INTO agent_credentials VALUES('before',?,?,?)",
            (hashlib.sha256(token.encode()).digest(), token[:8], int(time.time()*1000)+60000),
        )
    db.close()
    if schema == 7:
        with sqlite3.connect(folder / "market.sqlite3") as market:
            initialize(market, "market", 4)
            market.execute("""INSERT INTO instruments VALUES
                (1,'binance','public','spot','TESTEUR','TEST','EUR','TRADING','{}',1)""")
            bar = dict(open_ms=0, close_ms=59999, open="1.00000001", high="1.00000001",
                       low="1.00000001", close="1.00000001", volume="0")
            market.execute("INSERT INTO candles VALUES(1,'1m',0,?,'REST',60000)", (json.dumps(bar),))
            point = dict(open_ms=0, status="WARMING_UP", samples=1, sma=None,
                         upper=None, lower=None, volume_sma=None)
            market.execute("INSERT INTO indicator_checkpoints VALUES(1,'1m',1,0,?)", (json.dumps(point),))
        market.close()


def verify_indicators():
    base = f"http://{UI}/api/v1/"
    query = "venue=binance&symbol=TESTEUR&timeframe=1m"
    for _ in range(50):
        with urlopen(base + "indicators/status?" + query, timeout=3) as response:
            state = json.load(response)
        if state["status"] != "REBUILDING":
            break
        time.sleep(.1)
    assert state["profile"] == dict(revision=1, sma_period=20, volume_period=20,
                                   bollinger_period=20, bollinger_deviations=2.0)
    assert state["profile_id"] == "standard" and state["warmup"] == 20
    assert state["status"] == "STALE"
    with urlopen(base + "indicators/profiles", timeout=3) as response:
        profiles = json.load(response)
    assert [p["id"] for p in profiles["items"]] == ["standard"]
    assert profiles["items"][0]["sma_period"] == 20
    with urlopen(base + "market/candles?" + query + "&from_ms=0&to_ms=60000", timeout=3) as response:
        restored = json.load(response)
    assert restored["items"][0]["close"] == "1.00000001"
    assert restored["indicators"] == [state["latest"]]
    assert state["latest"]["middle"] is None
    print("PASS: market schema 004, original candle and checkpoint match revision 1 replay")


def verify_cooldown():
    origin = f"http://{UI}"
    with urlopen(origin + "/api/v1/settings", timeout=3) as response:
        csrf = json.load(response)["csrf"]
    req = Request(
        origin + "/api/v1/exchanges/binance/commands",
        data=json.dumps({"action": "REFRESH"}).encode(),
        headers={"Origin": origin, "X-CSRF-Token": csrf,
                 "Content-Type": "application/json", "Idempotency-Key": str(uuid4())},
    )
    try:
        with urlopen(req, timeout=3):
            raise AssertionError("Previous import cooldown ignored")
    except HTTPError as exc:
        assert exc.code == 429
        assert 0 < int(exc.headers["Retry-After"]) <= 121
        assert json.load(exc)["code"] == "REFRESH_LIMIT"


def verify(schema):
    token = secrets.token_hex(32)
    with tempfile.TemporaryDirectory() as directory:
        previous_schema(directory, token, schema)
        env = {**os.environ, "DATA_DIR": directory, "UI_BIND": UI, "UI_ORIGIN": "http://" + UI,
               "AGENT_API_ENABLED": "true", "AGENT_API_BIND": AGENT, "MCP_ENABLED": "false"}
        server = subprocess.Popen([SERVER], cwd=ROOT, env=env)
        try:
            for _ in range(50):
                if server.poll() is not None:
                    raise RuntimeError("Server exited during migration")
                try:
                    with urlopen(f"http://{UI}/api/v1/health", timeout=1) as response:
                        assert json.load(response)["ready"]
                        break
                except OSError:
                    time.sleep(0.1)
            else:
                raise TimeoutError("No health response")
            def read(path):
                req = Request(f"http://{AGENT}/api/v1/{path}", headers={"Authorization": "Bearer " + token})
                with urlopen(req, timeout=3) as response:
                    return json.load(response)
            assert read("capabilities")["scopes"] == ["system:read"]
            for route in ["instruments?venue=binance", "exchanges", "indicators/catalog", "strategies", "runs", "plans"]:
                try:
                    read(route)
                except HTTPError as exc:
                    assert exc.code == 403
                else:
                    raise AssertionError("Unexpected additional permission")
            if schema == 7:
                verify_cooldown()
                verify_indicators()
                print("PASS: previous import delay enforced on catalog refresh")
            print(f"PASS: schema {schema:03} to current, original token preserved without market rights")
        finally:
            server.terminate()
            server.wait(timeout=10)


if __name__ == "__main__":
    verify(3)
    verify(7)
    verify(10)
    verify(12)
    verify(14)
