"""Disposable, offline Docker only. A deterministic market fixture, never real orders."""
import json
import os
import sqlite3
import subprocess
import sys
import time
from decimal import Decimal
from urllib.error import HTTPError
from urllib.request import Request, urlopen
from uuid import uuid4

ORIGIN = os.getenv("UI_ORIGIN", "http://127.0.0.1:8080")
BASE = 1735689600000
STEP = 60000
csrf = None


def api(path, body=None, token=None, key=None, method=None, error=None):
    origin = "http://127.0.0.1:8090" if token else "http://127.0.0.1:8080"
    headers = {"Authorization": "Bearer " + token} if token else {"Host": ORIGIN.split("//")[1]}
    if body is not None:
        if not token:
            headers.update({"Origin": ORIGIN, "X-CSRF-Token": csrf})
        headers["Idempotency-Key"] = key or str(uuid4())
        headers["Content-Type"] = "application/json"
        body = json.dumps(body).encode() if body else b""
    req = Request(origin + "/api/v1/" + path, data=body, method=method, headers=headers)
    try:
        with urlopen(req, timeout=10) as response:
            result = json.load(response)
            assert not error, (path, error)
            return result
    except HTTPError as exc:
        code = json.load(exc)["code"]
        assert code == error, (path, code, error)


def start():
    global csrf
    server = subprocess.Popen(["/app/pulsemantis"], env=dict(os.environ, DATA_DIR="/data", AGENT_API_ENABLED="true"))
    for _ in range(100):
        try:
            csrf = api("settings")["csrf"]
            return server
        except OSError:
            time.sleep(.05)
    raise RuntimeError("startup")


def seed():
    api("exchanges/binance/commands", {"action": "ENABLE"})
    filters = dict(order_types=["MARKET", "LIMIT"], rules=[
        dict(kind=k, min="0.001", max=None, increment="0.001") for k in ("price", "quantity")])
    with sqlite3.connect("/data/db/market.sqlite3") as db:
        db.execute("INSERT INTO catalog_snapshots VALUES('binance','public','spot',?,1)", (BASE,))
        db.execute("""INSERT INTO instruments(id,venue,environment,market_type,symbol,base,quote,status,filters,present)
                    VALUES(1,'binance','public','spot','BTCEUR','BTC','EUR','TRADING',?,1)""", (json.dumps(filters),))
        for i in range(-3, 1000):
            t = BASE + i * STEP
            bar = dict(open_ms=t, close_ms=t+STEP-1, open=str(100+i), close=str(101+i),
                       high=str(102+i), low=str(99+i), volume="100")
            db.execute("INSERT INTO candles VALUES(1,'1m',?,?,'REST',?)", (t, json.dumps(bar), BASE))


def wait(run, token):
    for _ in range(60):
        time.sleep(.12)
        row = api("runs/"+run, token=token)
        if row["status"] == "COMPLETED":
            return row
        assert row["status"] == "RUNNING", row["error"]
    raise TimeoutError(run)


def publish(agent, path, revision):
    proof = api(path+"/validate", dict(expected_revision=revision), agent)
    assert proof["valid"], proof
    return api(path+"/versions", dict(expected_revision=revision, validation_id=proof["validation_id"],
               hash=proof["hash"], comment="reference"), agent)


def launch(plan, agent):
    key = str(uuid4())
    path = "plans/"+plan["id"]+"/runs"
    body = dict(snapshot_hash=plan["snapshot_hash"])
    run = api(path, body, agent, key)
    assert run == api(path, body, agent, key)
    return run["id"]


def exercise():
    seed()
    agent = api("agents/research", {})["token"]
    other = api("agents/research", {})["token"]
    denied = api("agents/strategies/research", {})["token"]
    assert "backtests:write" in api("capabilities", token=agent)["scopes"]
    api("runs", token=denied, error="SCOPE_DENIED")
    template = api("strategies/templates", token=agent)["items"][0]
    template["source"] = """from sdk import Strategy, Intent
class Plan(Strategy):
    def on_bar(self, ctx, bar):
        if bar['close_ms'] >= ctx.now_ms and not ctx.synthetic:
            raise ValueError()
        if len(ctx.history) != 3:
            raise ValueError()
        avg = ctx.indicators.get('sma', bar['instrument'], '1m', period=3)
        if abs(avg.value - sum(float(b["close"]) for b in ctx.history)/3) > 1e-10:
            raise ValueError()
        n = self.state.get('count', 0)
        self.state['count'] = n + 1
        if n in (0, 2):
            return [Intent(bar['instrument'], 'BUY' if n == 0 else 'SELL', 'MARKET', 'signal', quantity='1')]
"""
    strategy = api("strategies", dict(template, name="Reference"), agent)
    path = "strategies/"+strategy["id"]
    first = publish(agent, path, 1)
    api(path, dict(expected_revision=1, name="Pinned", description="", favorite=False, active_version=first["id"]), method="PATCH")
    risk = dict(capital="1000", maker_bps="10", taker_bps="10", spread_bps="0", slippage_bps="0",
                max_order="1000", max_exposure="1000", max_open=10, max_per_hour=10,
                max_loss="500", max_drawdown="0.5", participation="1")
    body = dict(mode="BACKTEST", venue="binance", version_id=first["id"], strategy_id=strategy["id"],
                name="Reference plan",
                parameters=template["parameters"], timeframe="1m", currency="EUR", seed=42, benchmark=True,
                warmup=3, from_ms=BASE, to_ms=BASE+5*STEP, risk=risk)
    api("plans", dict(body, mode="LIVE"), agent, error="MODE_NOT_ALLOWED")
    api("plans", body, agent, error="INVALID_REQUEST")
    api("backtests/preflight", dict(body, warmup=1), agent, error="WARMUP_REQUIRED")
    api("backtests/preflight", dict(body, to_ms=BASE+1001*STEP), agent, error="DATA_GAP")
    check = api("backtests/preflight", body, agent)
    plan = api("plans", dict(body, expected_snapshot_hash=check["snapshot_hash"]), agent)
    assert plan["name"] == "Reference plan"
    run = launch(plan, agent)
    a = wait(run, agent)
    print("first", a["result_hash"], a["timing"])
    assert a["result_hash"] == "4610fdf99c19dfbdefa2c443214ec2fb02e3616796f8f109992591e1174826b2"
    assert Decimal(a["metrics"]["average_duration_ms"]) == 2*STEP
    assert Decimal(a["metrics"]["expectancy"]) == Decimal("1.796")
    assert a["metrics"]["exposure_ms"] == 2*STEP
    assert a["metrics"]["sharpe"] is None and a["metrics"]["sortino"] is None
    assert Decimal(a["metrics"]["realized"]) == Decimal("1.796"), a["metrics"]
    assert a["metrics"]["benchmark"] and a["metrics"]["trades"] == 1
    assert api("runs?status=COMPLETED&instrument=BTC/EUR&mode=BACKTEST&limit=1", token=agent)["items"][0]["id"] == run
    assert api("runs?status=RUNNING", token=agent)["items"] == []
    assert api("runs?unknown=1", token=agent, error="INVALID_REQUEST") is None
    assert api("plans?instrument=BTC/EUR&limit=1", token=agent)["items"][0]["id"] == plan["id"]
    api("runs/"+run, token=other, error="NOT_FOUND")
    api("runs/"+run+"/commands", dict(action="CANCEL"), other, error="NOT_FOUND")
    time.sleep(1)
    export = api("runs/"+run+"/export", token=agent)
    cursor = 0
    events = []
    while cursor is not None:
        page = api(f"runs/{run}/events?limit=4&after={cursor}", token=agent)
        events.extend(page["items"])
        cursor = page["next"]
    assert events == export["result"]["events"]
    assert export["snapshot"]["profiles"][0]["sma_period"] == 3
    assert export["units"]["money"] == "EUR"
    time.sleep(1)
    for kind in ("signals", "risk", "orders", "fills", "trades", "ledger", "equity"):
        assert api(f"runs/{run}/{kind}", token=agent)["items"] == [e for e in events if e["type"] == kind]
    fills = [e for e in events if e["type"] == "fills"]
    assert fills[0]["timestamp_ms"] == BASE+2*STEP and Decimal(fills[0]["payload"]["price"]) == 101
    assert export["result"]["metrics"] == api("runs/"+run+"/metrics", token=agent)
    # Change only the last close. No earlier decision may depend on it.
    def last_price(price):
        with sqlite3.connect("/data/db/market.sqlite3") as db:
            db.execute("UPDATE candles SET payload=json_set(payload,'$.close',?) WHERE open_ms=?",
                       (price, BASE+4*STEP))
    time.sleep(1)
    last_price("105.5")
    changed_check = api("backtests/preflight", body, agent)
    changed_plan = api("plans", dict(body, expected_snapshot_hash=changed_check["snapshot_hash"]), agent)
    changed = wait(launch(changed_plan, agent), agent)
    last_price("105")
    tail = api("runs/"+changed["id"]+"/export", token=agent)["result"]["events"]
    def prefix(rows):
        return [e for e in rows if e["timestamp_ms"] < BASE+5*STEP]
    assert prefix(events) == prefix(tail) and events != tail
    assert not api("backtests/compare", dict(run_ids=[run, changed["id"]]), agent)["comparable"]
    time.sleep(1)
    template["source"] = template["source"].replace("quantity='1'", "quantity='2'")
    api(path+"/draft", dict(template, expected_revision=1), agent, method="PATCH")
    second = publish(agent, path, 2)
    assert api(path)["active_version"] == first["id"]
    updated = api("plans/"+plan["id"], dict(body, expected_revision=1, version_id=second["id"]), agent, method="PATCH")
    assert updated["revision"] == 2
    b = wait(launch(updated, agent), agent)
    comparison = api("backtests/compare", dict(run_ids=[run, b["id"]]), agent)
    assert comparison["comparable"] and "source_hash" in comparison["differences"]
    assert Decimal(b["metrics"]["pnl"]) == Decimal("3.592")
    bad_template = dict(template, source="""from sdk import Strategy
class Plan(Strategy):
    def on_bar(self, ctx, bar):
        if not ctx.synthetic:
            raise ValueError("boom")
""")
    bad_strategy = api("strategies", dict(bad_template, name="Failure"), agent)
    bad_path = "strategies/" + bad_strategy["id"]
    bad_version = publish(agent, bad_path, 1)
    bad_body = dict(body, name="Failure", strategy_id=bad_strategy["id"], version_id=bad_version["id"])
    bad_check = api("backtests/preflight", bad_body, agent)
    bad_plan = api("plans", dict(bad_body, expected_snapshot_hash=bad_check["snapshot_hash"]), agent)
    bad_run = launch(bad_plan, agent)
    for _ in range(60):
        time.sleep(0.12)
        failed = api("runs/" + bad_run, token=agent)
        if failed["status"] == "ERROR":
            break
        assert failed["status"] == "RUNNING", failed
    assert failed["error"] == "STRATEGY_ERROR", failed
    assert failed["error_details"]["category"] == "EXCEPTION", failed["error_details"]
    assert failed["error_details"]["stage"] == "on_bar", failed["error_details"]
    assert failed["result_hash"] is None
    time.sleep(1)
    long_body = dict(body, to_ms=BASE+1000*STEP)
    long_check = api("backtests/preflight", long_body, agent)
    long_plan = api("plans", dict(long_body, expected_snapshot_hash=long_check["snapshot_hash"]), agent)
    running = launch(long_plan, agent)
    command = "runs/"+running+"/commands"
    api(command, dict(action="PAUSE"), agent)
    assert api("runs/"+running, token=agent)["status"] == "PAUSED"
    api("plans/"+long_plan["id"]+"/runs", dict(snapshot_hash=long_plan["snapshot_hash"]), agent, error="QUOTA_EXCEEDED")
    api(command, dict(action="RESUME"), agent)
    key = str(uuid4())
    for _ in range(2):
        assert api(command, dict(action="CANCEL"), agent, key)["status"] == "CANCELLED"
    api("runs/"+running+"/metrics", token=agent, error="NOT_COMPLETED")
    assert api("runs/"+running, token=agent)["result_hash"] is None
    # A pause survives only while the worker is alive. Simulate a restart in this state.
    time.sleep(1)
    pending = launch(long_plan, agent)
    api("runs/"+pending+"/commands", dict(action="PAUSE"), agent)
    return agent, a, pending


def replay(agent, a, pending):
    interrupted = api("runs/"+pending, token=agent)
    assert interrupted["status"] == "ERROR" and interrupted["error"] == "INTERRUPTED", interrupted
    assert interrupted["metrics"] is None and interrupted["result_hash"] is None
    with sqlite3.connect("/data/db/market.sqlite3") as db:
        db.execute("DELETE FROM candles")
    replayed = api("runs/"+a["id"]+"/replay", dict(snapshot_hash=a["snapshot_hash"]), agent)
    row = wait(replayed["id"], agent)
    assert row["result_hash"] == a["result_hash"]
    assert row["metrics"] == a["metrics"]
    print("PASS replay after restart, ledger, isolation, export, revision, cancellation, comparison")


if __name__ == "__main__":
    if "--seed" in sys.argv:
        assert os.getenv("PM_DISPOSABLE") == "1"
        csrf = api("settings")["csrf"]
        seed()
    else:
        server = start()
        try:
            agent, a, pending = exercise()
        finally:
            server.terminate()
            server.wait(timeout=10)
        server = start()
        try:
            replay(agent, a, pending)
        finally:
            server.terminate()
            server.wait(timeout=10)
