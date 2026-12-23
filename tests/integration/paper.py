"""Offline test image only. Import the helpers from backtest.py mounted read-only."""
import os
import sqlite3
import time
import subprocess
import sys
from decimal import Decimal
from uuid import uuid4
import backtest as bt
from backtest import api, publish, wait

assert os.getenv("PM_DISPOSABLE") == "1"
STEP=60000

def boot():
    global server
    server=subprocess.Popen(["/app/fixture","test_venue_server","--ignored","--nocapture"],
        env=dict(os.environ,AGENT_API_ENABLED="true"))
    for _ in range(100):
        if server.poll() is not None:
            raise RuntimeError("fixture exited")
        try:
            bt.csrf=api("settings")["csrf"]
            return
        except OSError:
            time.sleep(.1)
    raise RuntimeError("fixture not ready")

def restart():
    server.kill()
    server.wait()
    boot()

def setup():
    wallets=[]
    for venue in ("test-a","test-b"):
        for action in ("ENABLE","REFRESH"):
            api("exchanges/"+venue+"/commands",dict(action=action))
        time.sleep(.5)
        end=int(time.time()//60)*STEP
        window=dict(venue=venue,symbol="BTCEUR",timeframe="1m")
        api("data/imports",dict(window,from_ms=end-20*STEP,to_ms=end))
        api("data/watches",dict(window,enabled=True))
        wallets.append(api("paper/wallets",dict(venue=venue,currency="EUR",capital="500"))["id"])
    time.sleep(2)
    return wallets

def run():
    a,b=setup()
    agent=api("agents/paper/control/"+a,{})["token"]
    obs=api("agents/paper/observe/"+a,{})
    template=api("strategies/templates",token=agent)["items"][0]
    template["source"]="""from sdk import Strategy, Intent
class Plan(Strategy):
    def on_bar(self,ctx,bar):
        if not ctx.synthetic and not self.state.get('done'):
            self.state['done']=True
            return [Intent(bar['instrument'],'BUY','MARKET','first',quantity='1')]
"""
    strategy=api("strategies",dict(template,name="Paper reference"),agent)
    version=publish(agent,"strategies/"+strategy["id"],1)
    risk=dict(capital="200",maker_bps="10",taker_bps="10",spread_bps="0",slippage_bps="0",
        max_order="200",max_exposure="200",max_open=2,max_per_hour=10,max_loss="100",max_drawdown="0.5",participation="1")
    cfg=dict(mode="PAPER",venue="test-a",currency="EUR",risk=risk,strategy_id=strategy["id"],
        version_id=version["id"],parameters=template["parameters"],timeframe="1m",warmup=3,seed=42)
    body=dict(config=cfg,wallet=a,name="Alpha")
    print("watch",api("data/watches"))
    assert api("paper/preflight",body,agent)["ready"]
    api("paper/plans",body,obs["token"],error="SCOPE_DENIED")
    api("paper/plans",dict(body,wallet=b),agent,error="NOT_FOUND")
    for mode in ("DEMO","LIVE"):
        api("paper/plans",dict(body,config=dict(cfg,mode=mode)),agent,error="MODE_NOT_ALLOWED")
    plans=[api("paper/plans",dict(body,name="Alpha "+str(i)),agent) for i in range(3)]
    beta=api("paper/plans",dict(body,config=dict(cfg,venue="test-b"),name="Beta",wallet=b))
    if "--seed" in sys.argv:
        return
    time.sleep(1)
    end=int(time.time()//60)*STEP
    alt=dict(cfg,seed=10)
    test=dict(alt,mode="BACKTEST",from_ms=end-5*STEP,to_ms=end,benchmark=False)
    snap=api("backtests/preflight",test,agent)
    testplan=api("plans",dict(test,name="Proof",expected_snapshot_hash=snap["snapshot_hash"]),agent)
    proof=wait(bt.launch(testplan,agent),agent)
    pid=plans[0]["id"]
    proposal=api("paper/proposals",dict(plan_id=pid,expected_revision=1,reason="seed test",config=alt,backtest_ids=[proof["id"]]),agent)
    assert api("paper/plans/"+pid,token=agent)["body"]["config"]["seed"]==42
    plans[0]=api("paper/plans/"+pid,dict(body,expected_revision=1),agent,method="PATCH")
    api("paper/proposals/"+proposal["id"]+"/decision",dict(approve=True,expected_revision=1),error="STALE_REVISION")
    print("PASS scopes, proposals, no implicit promotion")
    time.sleep(1)
    def launch(p,token=None,error=None):
        path="paper/plans/"+p["id"]+"/start"
        key=str(uuid4())
        data=dict(expected_revision=p["revision"])
        r=api(path,data,token,key,error=error)
        if not error:
            assert r==api(path,data,token,key)
            return "paper/runs/"+r["id"]
    if time.time()%60>50:
        time.sleep(62-time.time()%60)
    path=launch(plans[0],agent)
    second=launch(plans[1],agent)
    launch(plans[2],agent,error="INSUFFICIENT_FUNDS")
    third=launch(beta)
    api(third,token=agent,error="NOT_FOUND")
    assert Decimal(api("paper/wallets",token=agent)["items"][0]["wallet"]["free"])==100
    def command(path,action):
        row=api(path)
        key=str(uuid4())
        data=dict(action=action,expected_revision=row["revision"])
        reply=api(path+"/commands",data,key=key)
        assert reply==api(path+"/commands",data,key=key)
    import paper_ws
    paper_ws.exercise(path.split('/')[-1],obs)
    command(second,"PAUSE")
    command(second,"RESUME")
    api("exchanges/test-a/commands",dict(action="DISABLE"),error="PAPER_ACTIVE")
    api("data/watches",dict(venue="test-a",symbol="BTCEUR",timeframe="1m",enabled=False),error="PAPER_ACTIVE")
    print("PASS three simultaneous plans, one shared wallet, two venues")
    def until(path,condition):
        for _ in range(150):
            row=api(path)["body"]
            if condition(row):
                return row
            if row["status"]=="ERROR":
                raise ValueError(row["alert"])
            time.sleep(.5)
        raise TimeoutError((row["status"],row["alert"],api("data/watches")))
    until(path,lambda r:r["account"]["open_orders"])
    until(second,lambda r:r["account"]["open_orders"])
    until(third,lambda r:r["account"]["open_orders"])
    restart()
    until(path,lambda r:r["status"]=="PAUSED")
    command(path,"RESUME")
    until(path,lambda r:r["account"]["positions"])
    until(second,lambda r:r["account"]["positions"])
    restart()
    until(path,lambda r:r["status"]=="PAUSED")
    for p in (path,second,third):
        assert len(api(p+"/fills")["items"])==1
        assert len(api(p+"/signals")["items"])==1
    trace = api(path+"/events?order_id=1",token=agent)["items"]
    assert [entry["type"] for entry in trace] == ["signals","risk","orders","orders","fills","ledger"]
    assert trace[4]["payload"]["fee_asset"] == "EUR"
    api(third+"/events?order_id=1",token=agent,error="NOT_FOUND")
    print("PASS kill before and after fill, no duplicates, linked order trace")
    run_id=path.split("/")[-1]
    result=api("paper/query",dict(dataset="fills",run_id=run_id),agent)
    assert result["items"]==api(path+"/fills",token=agent)["items"]
    api("paper/query",dict(dataset="fills",run_id=run_id,sql="SELECT 1"),agent,error="INVALID_REQUEST")
    command(path,"STOP")
    assert api(path)["body"]["status"]=="STOPPED"
    w=api("paper/wallets",token=agent)["items"][0]
    assert w["reconciled"] and Decimal(w["positions"]["BTC/EUR"])==2
    api("paper/wallets/"+a+"/halt",dict(halted=True,expected_revision=w["wallet"]["revision"]))
    until(second,lambda r:r["status"]=="STOPPED")
    def check():
        report=api("paper/checks",dict(run_id=run_id),agent)
        return api("paper/checks/"+report["id"],token=agent)["body"]
    report=check()
    assert report["status"]=="PASS",report
    with sqlite3.connect("/data/db/app.sqlite3") as db:
        db.execute("DELETE FROM paper_events WHERE run_id=? AND kind='ledger'",(run_id,))
    assert check()["status"]=="FAIL"
    print("PASS wallet, emergency, diagnostics and scoped query")

if __name__=="__main__":
    if "--seed" in sys.argv:
        bt.csrf=api("settings")["csrf"]
        run()
    else:
        boot()
        try:
            run()
        finally:
            server.terminate()
            server.wait(timeout=10)
