export type Profile = { revision: number; period: number; deviations: number };
export type Point = {
  revision: number;
  open_ms: number;
  status: "READY" | "WARMING_UP";
  samples: number;
  sma: number | null;
  volume_sma: number | null;
  upper: number | null;
  lower: number | null;
};
export type Bar = {
  indicators?: Point;
  open_ms: number;
  close_ms: number;
  open: string;
  close: string;
  high: string;
  low: string;
  volume: string;
  trades: number | null;
  quote_volume: string | null;
  taker_base: string | null;
  taker_quote: string | null;
};
export type Range = {
  venue: string;
  symbol: string;
  timeframe: string;
  from_ms: number;
  to_ms: number;
};
export type Report = {
  freshness: "FRESH" | "STALE" | "UNAVAILABLE";
  profile: Profile;
  indicators?: Point[];
  window: Range;
  coverage: {
    expected: number;
    received: number;
    latest_close_ms: number | null;
    gaps: { from_ms: number; to_ms: number }[];
  };
  gap_count: number;
  step_ms: number;
  items: Bar[] | null;
};
export type ImportJob = {
  id: string;
  request: Range;
  expected: number;
  received: number;
  status: string;
  error: string | null;
};
export function params(r: Range) {
  return new URLSearchParams(
    Object.entries(r).map(([k, v]) => [k, String(v)]),
  ).toString();
}
export function utc(t: number) {
  return new Date(t).toISOString().slice(0, 16);
}

export function exportPage(page: Report) {
  if (!page.items?.length) return;
  const fields: (keyof Bar)[] = [
    "open_ms",
    "close_ms",
    "open",
    "high",
    "low",
    "close",
    "volume",
    "quote_volume",
    "trades",
    "taker_base",
    "taker_quote",
  ];
  const { venue, symbol, timeframe, from_ms, to_ms } = page.window;
  const rows = [
    fields.join(","),
    ...page.items.map((bar) => fields.map((k) => bar[k] ?? "").join(",")),
  ];
  const link = document.createElement("a");
  link.href = URL.createObjectURL(
    new Blob([rows.join("\r\n") + "\r\n"], { type: "text/csv;charset=utf-8" }),
  );
  link.download =
    [venue, "public", "spot", symbol, timeframe, from_ms, to_ms].join("-") +
    ".csv";
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 1000);
}
