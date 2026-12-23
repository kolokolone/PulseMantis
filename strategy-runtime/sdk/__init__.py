"""PulseMantis SDK 1. Only the engine supplies prices, time and indicator values."""
from dataclasses import dataclass
from types import MappingProxyType
from random import Random
import json

STATE_VERSION = 1
STATE_MAX_BYTES = 8192


def _state_json(snapshot):
    return json.dumps(snapshot, allow_nan=False, separators=(",", ":")).encode("utf-8")


def encode_state(data, run_id):
    if not isinstance(data, dict):
        raise ValueError("state must be a dict")
    snapshot = {"version": STATE_VERSION, "run_id": run_id, "data": data}
    if len(_state_json(snapshot)) > STATE_MAX_BYTES:
        raise ValueError("state exceeds limit")
    return snapshot


def decode_state(snapshot, run_id):
    if not isinstance(snapshot, dict) or set(snapshot) != {"version", "run_id", "data"}:
        raise ValueError("invalid state envelope")
    if (
        snapshot["version"] != STATE_VERSION
        or snapshot["run_id"] != run_id
        or not isinstance(snapshot["data"], dict)
    ):
        raise ValueError("incompatible state")
    if len(_state_json(snapshot)) > STATE_MAX_BYTES:
        raise ValueError("state exceeds limit")
    return snapshot["data"]


@dataclass(frozen=True)
class Intent:
    instrument: str
    side: str
    kind: str
    reason: str
    quantity: str | None = None
    amount: str | None = None
    limit: str | None = None


@dataclass(frozen=True)
class Reading:
    value: float | None
    timestamp_ms: int
    status: str


@dataclass(frozen=True)
class Indicators:
    series: tuple

    def get(self, name, instrument, timeframe, *, period):
        for row in self.series:
            if (name, instrument, timeframe, period) == row[:4]:
                return row[4]
        raise KeyError("undeclared indicator")


def freeze(value):
    if isinstance(value, dict):
        return MappingProxyType({k: freeze(v) for k, v in value.items()})
    if isinstance(value, list):
        return tuple(map(freeze, value))
    return value


@dataclass(frozen=True)
class Context:
    run_id: str
    now_ms: int
    instruments: tuple
    parameters: MappingProxyType
    history: tuple
    indicators: Indicators
    positions: MappingProxyType
    budget: str
    random: Random
    synthetic: bool


class Strategy:
    def __init__(self):
        self.state = {}

    def on_start(self, ctx):
        pass

    def on_bar(self, ctx, bar):
        raise NotImplementedError

    def on_fill(self, ctx, fill):
        pass

    def on_stop(self, ctx):
        pass
