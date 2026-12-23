import type { Risk } from "./backtest/types";
export const defaults: Risk = {
  capital: "1000",
  max_order: "500",
  max_exposure: "1000",
  max_loss: "250",
  max_drawdown: "0.25",
  max_open: 10,
  max_per_hour: 60,
  participation: "0.1",
  maker_bps: "10",
  taker_bps: "10",
  spread_bps: "2",
  slippage_bps: "1",
};
export const labels: Record<string, string> = {
  capital: "Capital initial",
  max_order: "Montant maximal par ordre",
  max_exposure: "Exposition max. par paire",
  max_loss: "Perte maximale",
  max_drawdown: "Drawdown maximal (0–1)",
  max_open: "Ordres en attente max.",
  max_per_hour: "Ordres par heure max.",
  participation: "Part du volume (0–1)",
  maker_bps: "Maker (pb)",
  taker_bps: "Taker (pb)",
  spread_bps: "Spread (pb)",
  slippage_bps: "Slippage (pb)",
};
