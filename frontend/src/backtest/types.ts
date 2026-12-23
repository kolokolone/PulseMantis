import type { Bar } from "../history";
export type Risk = Record<string, string | number>;
export type Config = {
  mode: string;
  name?: string;
  venue: string;
  strategy_id: string;
  version_id: string;
  timeframe: string;
  from_ms: number;
  to_ms: number;
  currency: string;
  warmup: number;
  seed: number;
  benchmark: boolean;
  parameters: Record<string, unknown>;
  risk: Risk;
};
export type Snapshot = {
  plan: Config;
  markets: Record<string, { symbol: string; bars: Bar[] }>;
  dependencies: { name: string; period: number }[];
  dataset_hash: string;
  source_hash: string;
  total: number;
};
export type Plan = {
  id: string;
  name: string;
  snapshot_hash: string;
  snapshot: Snapshot;
  revision: number;
};
export type Metrics = {
  equity: string;
  cash: string;
  profit_factor: string | null;
  exposure_fraction: string | null;
  turnover: string;
  expectancy: string | null;
  sharpe: number | null;
  sortino: number | null;
  cagr: number | null;
  calmar: number | null;
  recovery_factor: string | null;
  payoff_ratio: string | null;
  exposure_ms: number;
  max_drawdown_ms: number;
  max_recovery_ms: number | null;
  max_winning_streak: number;
  max_losing_streak: number;
  average_duration_ms: string | null;
  realized: string;
  unrealized: string;
  pnl: string;
  return: string;
  max_drawdown: string;
  fees: string;
  trades: number;
  win_rate: string | null;
  benchmark: Metrics | null;
  benchmark_reason: string | null;
  stop_reason: string | null;
  currency: string;
};
export type Run = {
  id: string;
  actor: string;
  plan_id: string;
  snapshot: Snapshot;
  snapshot_hash: string;
  created_ms: number;
  status: string;
  error: string | null;
  error_details?: Record<string, unknown> | null;
  result_hash: string | null;
  processed: number;
  total: number;
  metrics: Metrics | null;
  timing: Record<string, number>;
};
export type Entry = {
  seq: number;
  type: string;
  timestamp_ms: number;
  payload: Record<string, unknown>;
};
export function percent(n: string | number | null) {
  return n == null
    ? "—"
    : new Intl.NumberFormat("fr-FR", {
        style: "percent",
        maximumFractionDigits: 4,
      }).format(Number(n));
}
export const pairs = (s: Snapshot) => Object.keys(s.markets).join(", ");
export const running = (run: Run) => ["RUNNING", "PAUSED"].includes(run.status);
export const short = (id: string) => id.slice(0, 8);
