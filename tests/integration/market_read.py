"""Local read benchmark with isolated SQLite data, no network beyond loopback."""
import json
from pathlib import Path
import secrets
import sqlite3
import statistics
import tempfile
import time
from urllib.parse import urlencode

from upgrade import previous_schema
from watch_restart import api, running


def measure():
    with tempfile.TemporaryDirectory() as directory:
        previous_schema(directory, secrets.token_hex(32), 7)
        with sqlite3.connect(Path(directory) / "db/market.sqlite3") as db:
            for i in range(1, 500):
                bar = dict(open_ms=i*60000, close_ms=(i+1)*60000-1, open="1.00000001",
                           close="1.00000001", high="1.00000001", low="1.00000001", volume="0")
                db.execute("INSERT INTO candles VALUES(1,'1m',?,?,'REST',?)",
                           (bar["open_ms"], json.dumps(bar), bar["close_ms"]+1))
        db.close()
        with running(directory):
            query = urlencode(dict(venue="binance", symbol="TESTEUR", timeframe="1m",
                                   from_ms=0, to_ms=500*60000))
            for route in ["market/candles", "data/coverage", "indicators"]:
                samples = []
                for i in range(55):
                    start = time.perf_counter_ns()
                    report = api(route + "?" + query)
                    elapsed = (time.perf_counter_ns() - start) / 1e6
                    assert report["coverage"]["received"] == 500
                    if i >= 5:
                        samples.append(elapsed)
                print(route, "median %.2f ms p95 %.2f ms" %
                      (statistics.median(samples), sorted(samples)[47]))


if __name__ == "__main__":
    measure()
