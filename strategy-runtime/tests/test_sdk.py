import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import sdk
from worker import execute


def event(callback="on_start", data=None):
    return {
        "callback": callback,
        "now_ms": 0,
        "history": [],
        "data": data,
        "series": [],
        "positions": {},
        "budget": "1000",
    }


def request(source, state=None, events=None):
    payload = {
        "source": source,
        "run_id": "run-1",
        "seed": 42,
        "parameters": {},
        "instruments": ["BTC/EUR"],
        "events": events or [event()],
    }
    if state is not None:
        payload["state"] = state
    return payload


class SDKTests(unittest.TestCase):
    def test_context(self):
        params = sdk.freeze({"x": [{"a": 1}]})
        with self.assertRaises(TypeError):
            params["x"][0]["a"] = 2
        readings = sdk.Indicators((("sma", "BTC/EUR", "1m", 5,
                                    sdk.Reading(None, 59999, "WARMING_UP")),))
        self.assertIsNone(readings.get("sma", "BTC/EUR", "1m", period=5).value)
        with self.assertRaises(KeyError):
            readings.get("sma", "BTC/EUR", "1m", period=6)

    def test_state_envelope(self):
        snapshot = sdk.encode_state({"count": 1}, "run-1")
        self.assertEqual(snapshot["version"], 1)
        self.assertEqual(sdk.decode_state(snapshot, "run-1"), {"count": 1})
        with self.assertRaises(ValueError):
            sdk.decode_state({**snapshot, "version": 2}, "run-1")
        with self.assertRaises(ValueError):
            sdk.decode_state(snapshot, "other-run")
        with self.assertRaises(ValueError):
            sdk.encode_state({"value": "x" * 9000}, "run-1")

    def test_worker_restores_and_checks_state(self):
        source = (
            "from sdk import Strategy\n"
            "class Plan(Strategy):\n"
            "    def on_bar(self, ctx, bar):\n"
            "        return None\n"
            "    def on_start(self, ctx):\n"
            "        self.state['count'] = self.state.get('count', 0) + 1\n"
        )
        result = execute.validate(
            request(source, sdk.encode_state({"count": 4}, "run-1"))
        )
        self.assertEqual(result["state"]["version"], 1)
        self.assertEqual(result["state"]["run_id"], "run-1")
        self.assertEqual(result["state"]["data"], {"count": 5})

        for state in (
            {**sdk.encode_state({}, "run-1"), "version": 2},
            {**sdk.encode_state({}, "run-1"), "run_id": "other"},
            {"version": 1, "run_id": "run-1", "data": {"value": "x" * 9000}},
        ):
            report = execute.validate(request(source, state))
            self.assertEqual(report["category"], "STATE")

        broken = (
            "from sdk import Strategy\n"
            "class Plan(Strategy):\n"
            "    def on_bar(self, ctx, bar):\n"
            "        return None\n"
            "    def on_start(self, ctx):\n"
            "        self.state['bad'] = {1, 2}\n"
        )
        self.assertEqual(execute.validate(request(broken))["category"], "STATE")
        huge = (
            "from sdk import Strategy\n"
            "class Plan(Strategy):\n"
            "    def on_bar(self, ctx, bar):\n"
            "        return None\n"
            "    def on_start(self, ctx):\n"
            "        self.state['huge'] = 'x' * 9000\n"
        )
        self.assertEqual(execute.validate(request(huge))["category"], "STATE")
