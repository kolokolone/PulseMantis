"""Opt-in public market smoke. Production image, temporary /data, no exchange credentials."""
import os
import time

import backtest as bt
from backtest import api

STEP = 60_000
SERIES = dict(venue="binance", symbol="BTCUSDT", timeframe="1m")


def job(command):
    for _ in range(120):
        current = api("jobs/" + command["id"])
        if current["status"] == "DONE":
            return
        assert current["status"] in ("PENDING", "RUNNING", "QUEUED"), current
        time.sleep(0.5)
    raise TimeoutError("public market job")


def exercise():
    bt.csrf = api("settings")["csrf"]
    api("exchanges/binance/commands", dict(action="ENABLE"))
    job(api("exchanges/binance/commands", dict(action="REFRESH")))
    print("PASS Binance public catalog")
    wallet = api("paper/wallets", dict(venue="binance", currency="USDT", capital="500"))["id"]
    agent = api("agents/paper/control/" + wallet, {})["token"]
    template = api("strategies/templates", token=agent)["items"][0]
    template["manifest"].update(instruments=["BTC/USDT"], indicators=[dict(name="ema", period=10)])
    template["source"] = """from sdk import Strategy, Intent
class Plan(Strategy):
    def on_bar(self, ctx, bar):
        if not ctx.synthetic and not self.state.get("once"):
            self.state["once"] = True
            return [Intent(bar["instrument"], "BUY", "MARKET", "paper", amount="50")]
"""
    strategy = api("strategies", dict(template, name="Public PAPER probe"), agent)
    version = bt.publish(agent, "strategies/" + strategy["id"], 1)
    risk = dict(capital="200", maker_bps="10", taker_bps="10", spread_bps="2", slippage_bps="1",
                max_order="100", max_exposure="200", max_open=2, max_per_hour=10,
                max_loss="100", max_drawdown="0.5", participation="0.1")
    cfg = dict(mode="PAPER", venue="binance", currency="USDT", risk=risk,
               strategy_id=strategy["id"], version_id=version["id"], parameters=template["parameters"],
               timeframe="1m", warmup=10, seed=42)
    if time.time() % 60 > 48:
        time.sleep(62 - time.time() % 60)
    end = int(time.time() // 60) * STEP
    job(api("data/imports", dict(SERIES, from_ms=end-20*STEP, to_ms=end)))
    api("data/watches", dict(SERIES, enabled=True))
    for _ in range(120):
        feed = api("data/watches")["items"][0]["feed"]
        if feed["status"] == "READY":
            break
        time.sleep(0.5)
    assert feed["status"] == "READY", feed
    plan = dict(wallet=wallet, name="Public probe", config=cfg)
    assert api("paper/preflight", plan, agent)["ready"]
    saved = api("paper/plans", plan, agent)
    result = api("paper/plans/" + saved["id"] + "/start", dict(expected_revision=saved["revision"]), agent)
    path = "paper/runs/" + result["id"]
    print("PASS live feed, EMA warmup, start")
    try:
        for _ in range(145):
            current = api(path, token=agent)
            body = current["body"]
            assert body["status"] == "RUNNING", (body["status"], body["alert"])
            if body["cursor_ms"] >= body["start_ms"] // STEP * STEP + 2 * STEP:
                break
            time.sleep(1)
        trace = api(path + "/events?order_id=1", token=agent)["items"]
        assert [e["type"] for e in trace[:4]] == ["signals", "risk", "orders", "orders"], trace
        if trace[3]["payload"]["status"] == "FILLED":
            assert [e["type"] for e in trace[4:]] == ["fills", "ledger"]
            assert trace[4]["payload"]["fee_asset"] == "USDT"
            print("PASS two public BTCUSDT closes and one simulated fill")
        else:
            assert len(trace) == 4 and trace[3]["payload"]["reason"] in ("LIQUIDITY", "GAP_BUDGET")
            print("PASS public closes, simulated order expired:", trace[3]["payload"]["reason"])
    finally:
        rev = api(path, token=agent)["revision"]
        api(path + "/commands", dict(action="STOP", expected_revision=rev), agent)
    assert api("paper/checks", dict(run_id=result["id"]), agent)["status"] == "PASS"
    assert api("paper/wallets", token=agent)["items"][0]["reconciled"]
    print("PASS stop, ledger and wallet")


if __name__ == "__main__":
    assert os.getenv("PM_DISPOSABLE") == "1" and os.getenv("PUBLIC_CATALOG_TEST") == "1"
    server = bt.start()
    try:
        exercise()
    finally:
        server.terminate()
        server.wait(timeout=10)
