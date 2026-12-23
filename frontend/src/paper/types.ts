import type { Config, Risk } from "../backtest/types";
export type Options = Omit<Config, "from_ms" | "to_ms" | "benchmark"> & {
  risk: Risk;
};
export type Wallet = {
  id: string;
  venue: string;
  currency: string;
  capital: string;
  free: string;
  revision: number;
  halted: boolean;
};
export type Balance = {
  wallet: Wallet;
  cash: string;
  equity: string;
  available: string;
  order_reserved: string;
  fees: string;
  pnl: string;
  realized: string;
  unrealized: string;
  allocated: string;
  positions: Record<string, string>;
  reconciled: boolean;
  active: number;
  oldest_mark_ms: number | null;
};
export type Row = {
  id: string;
  wallet: string;
  revision: number;
  integrity: boolean;
  feeds?: { pair: string; status: string; event_ms: number | null }[];
  updated_ms: number;
  body: {
    name: string;
    status: string;
    config: Options;
    actor: string;
    alert: string | null;
    author: string;
    plan_id: string;
    plan_revision: number;
    feed_ms: number;
    cursor_ms: number;
    model: { markets: Record<string, unknown> };
    account: {
      cash: string;
      available: string;
      reserved: string;
      equity: string;
      fees: string;
      pnl: string;
      realized: string;
      unrealized: string;
      max_drawdown: string;
      trades: number;
      win_rate: string | null;
      positions: Record<string, string>;
      lots: Record<string, { opened_ms: number; qty: string; cost: string }[]>;
      open_orders: unknown[];
    };
  };
};
export const when = (t: number) =>
  t ? new Date(t).toISOString().slice(0, 19).replace("T", " ") + " UTC" : "—";
export const short = (id: string) => id.slice(0, 8);
