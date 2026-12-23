<script lang="ts">
  import { onMount, untrack } from "svelte";
  import {
    createChart,
    CandlestickSeries,
    LineSeries,
    ColorType,
    createSeriesMarkers,
    type UTCTimestamp,
    type SeriesMarker,
  } from "lightweight-charts";
  import { api } from "../api";
  import { type Row, when } from "./types";
  let { row, refresh }: { row: Row; refresh: () => Promise<void> } = $props();
  type Reading = {
    name: string;
    instrument: string;
    period: number;
    value: number | null;
  };
  type Bar = { open: string; close: string; high: string; low: string };
  type Entry = {
    seq: number;
    type: string;
    timestamp_ms: number;
    payload: {
      bars: Record<string, Bar>;
      readings: Reading[];
      instrument: string;
      side: string;
      price: string;
      equity: string;
      order_id?: number;
      id?: number;
      intent?: { instrument: string; side: string; reason: string };
      fee: string;
      fee_asset: string;
      quantity: string;
      cash_delta: string;
      net_pnl: string;
      status: string;
      accepted: boolean;
      reason?: string;
      to: string;
      decision: boolean;
    };
  };
  type Page = { items: Entry[]; next: number | null; run?: Row };
  const id = untrack(() => row.id);
  const base = "paper/runs/" + id + "/";
  const pairs = untrack(() => Object.keys(row.body.model.markets));
  let pair = $state(pairs[0]),
    connection = $state("Connexion…"),
    error = $state(""),
    host: HTMLDivElement;
  let entries = $state.raw<Entry[]>([]),
    kind = $state("events"),
    cursors = $state([0]),
    next = $state<number | null>(null),
    loading = false;
  let visible = $state(true);
  let selected = $state<number>(),
    trace = $state.raw<Entry[]>([]);
  const orderId = (e: Entry) => e.payload.order_id ?? e.payload.id ?? 0;
  function describe(e: Entry) {
    const p = e.payload;
    switch (e.type) {
      case "signals":
        return [p.intent?.instrument, p.intent?.side, p.intent?.reason].join(
          " ",
        );
      case "risk":
        return p.accepted ? "Accepté" : "Refusé · " + p.reason;
      case "orders":
        return [p.instrument, p.status, p.reason].filter(Boolean).join(" · ");
      case "fills":
        return (
          p.instrument +
          " · " +
          p.side +
          " " +
          p.quantity +
          " × " +
          p.price +
          " · Frais " +
          p.fee +
          " " +
          p.fee_asset
        );
      case "ledger":
        return (
          p.instrument +
          " · Variation " +
          p.cash_delta +
          " " +
          row.body.config.currency
        );
      case "trades":
        return (
          p.instrument +
          " · PnL net " +
          p.net_pnl +
          " " +
          row.body.config.currency
        );
      case "equity":
        return p.equity + " " + row.body.config.currency;
      case "bars":
        return p.decision ? "Clôture traitée" : "Clôture sans décision";
      default:
        return [p.to, p.reason].filter(Boolean).join(" · ");
    }
  }
  async function inspect(order: number) {
    selected = order;
    trace = [];
    try {
      const result = await api<Page>(base + "events?order_id=" + order);
      if (selected === order) trace = result.items;
    } catch (e) {
      error = String(e);
    }
  }
  async function list(k: string, stack: number[]) {
    if (loading) return;
    loading = true;
    try {
      const result = await api<Page>(
        base + k + "?after=" + stack[stack.length - 1] + "&limit=50",
      );
      kind = k;
      entries = result.items;
      cursors = stack;
      next = result.next;
    } catch (e) {
      error = String(e);
    } finally {
      loading = false;
    }
  }
  async function download() {
    try {
      const first = await api<Page>(base + "export?limit=500");
      let cursor = first.next;
      while (cursor !== null) {
        if (first.items.length >= 50000)
          throw Error(
            "Export supérieur à 50 000 événements. Utiliser les pages REST.",
          );
        const page = await api<Page>(base + "export?limit=500&after=" + cursor);
        if (first.run?.revision !== page.run?.revision)
          throw Error("Nouvelle clôture reçue. Relancer l’export.");
        first.items.push(...page.items);
        cursor = page.next;
      }
      first.next = null;
      const link = document.createElement("a");
      link.href = URL.createObjectURL(
        new Blob([JSON.stringify(first)], { type: "application/json" }),
      );
      link.download = "paper-" + id + ".json";
      link.click();
      setTimeout(() => URL.revokeObjectURL(link.href), 2000);
    } catch (e) {
      error = String(e);
    }
  }
  onMount(() => {
    void list("events", [0]);
  });
  $effect(() => {
    const symbol = pair;
    const show = visible;
    const chart = createChart(host, {
      autoSize: true,
      layout: {
        background: { type: ColorType.Solid, color: "#101924" },
        textColor: "#b9c9d8",
      },
      grid: {
        vertLines: { color: "#1e2b37" },
        horzLines: { color: "#1e2b37" },
      },
      timeScale: { timeVisible: true },
    });
    const price = chart.addSeries(CandlestickSeries, {
      upColor: "#56dfb4",
      downColor: "#ff7887",
      borderVisible: false,
    });
    const equity = chart.addSeries(
      LineSeries,
      { title: "Capital", color: "#79a9ff", priceScaleId: "left" },
      1,
    );
    const marks = createSeriesMarkers(price, []);
    const fills: SeriesMarker<UTCTimestamp>[] = [];
    let colorIndex = 0;
    const lines = new Map<string, ReturnType<typeof addLine>>();
    function addLine(label: string, overlay: boolean) {
      return chart.addSeries(
        LineSeries,
        {
          title: label,
          color: ["#f2bf61", "#be98ff", "#38d1bb", "#ff7887"][colorIndex++ % 4],
          lineWidth: 1,
          priceLineVisible: false,
        },
        overlay ? 0 : 2,
      );
    }
    let last = 0,
      stopped = false,
      socket: WebSocket,
      timer: number,
      update: number;
    function connect() {
      socket = new WebSocket(
        (location.protocol === "https:" ? "wss://" : "ws://") +
          location.host +
          "/api/v1/ws",
      );
      socket.onopen = () => {
        connection = "Connecté";
        socket.send(
          JSON.stringify({ stream: "paper", run_id: id, after: last }),
        );
      };
      socket.onclose = () => {
        if (!stopped) {
          connection = "Reconnexion…";
          timer = window.setTimeout(connect, 2000);
        }
      };
      socket.onmessage = ({ data }) => {
        if (stopped) return;
        const msg = JSON.parse(data);
        if (msg.type !== "paper" || msg.seq <= last) return;
        const e: Entry = msg.payload;
        const p = e.payload;
        const time = (e.timestamp_ms / 1000) as UTCTimestamp;
        if (e.type === "bars") {
          const b = p.bars[symbol];
          price.update({
            time,
            open: +b.open,
            high: +b.high,
            low: +b.low,
            close: +b.close,
          });
          if (show)
            for (const d of p.readings) {
              if (d.instrument !== symbol || d.value == null) continue;
              const key = d.name + " " + d.period;
              if (!lines.has(key))
                lines.set(
                  key,
                  addLine(
                    key,
                    [
                      "sma",
                      "ema",
                      "wma",
                      "vwma",
                      "vwap",
                      "lower",
                      "middle",
                      "upper",
                      "donchian_high",
                      "donchian_low",
                    ].includes(d.name),
                  ),
                );
              lines.get(key)?.update({ time, value: d.value });
            }
        } else if (e.type === "equity")
          equity.update({ time, value: +p.equity });
        else if (e.type === "fills" && p.instrument === symbol) {
          const buy = p.side === "BUY";
          fills.push({
            time,
            position: buy ? "belowBar" : "aboveBar",
            shape: buy ? "arrowUp" : "arrowDown",
            color: buy ? "#56dfb4" : "#ff7887",
            text: p.side + " " + p.price,
          });
          marks.setMarkers(fills);
        }
        last = msg.seq;
        clearTimeout(update);
        update = window.setTimeout(() => {
          void refresh();
          void list(kind, cursors);
          if (selected) void inspect(selected);
        }, 250);
      };
    }
    connect();
    return () => {
      stopped = true;
      clearTimeout(timer);
      clearTimeout(update);
      socket.close();
      chart.remove();
    };
  });
</script>

<div class="tools">
  <small>Journal WS · {connection}</small>
  <label>
    Instrument<select bind:value={pair}>
      {#each pairs as p}<option>{p}</option>{/each}
    </select>
  </label>
  <label><input type="checkbox" bind:checked={visible} />Indicateurs</label>
  <button onclick={download}>Exporter en JSON</button>
</div>
{#if error}<p role="alert">{error}</p>{/if}
<div class="chart" style="height:420px" bind:this={host}></div>
<small>
  Première bougie à la prochaine clôture après démarrage · <a
    href="https://www.tradingview.com/"
    target="_blank"
    rel="noreferrer"
  >
    TradingView Lightweight Charts™
  </a>
</small>
<div class="tools">
  {#each [["events", "Journal"], ["signals", "Signaux"], ["risk", "Risque"], ["orders", "Ordres"], ["fills", "Exécutions"], ["ledger", "Écritures"], ["trades", "Trades"], ["equity", "Capital"]] as [key, label]}<button
      aria-pressed={kind === key}
      onclick={() => list(key, [0])}
    >
      {label}
    </button>{/each}
</div>
{#if selected}
  <aside aria-label="Parcours du signal">
    <div class="tools">
      <strong>Signal #{selected}</strong>
      <button onclick={() => (selected = undefined)}>Fermer le parcours</button>
    </div>
    <ol>
      {#each trace as event}
        <li>
          <small>{when(event.timestamp_ms)} · {event.type}</small>
          {describe(event)}
        </li>
      {/each}
    </ol>
  </aside>
{/if}
<div class="scroll">
  <table>
    <thead>
      <tr><th>N°</th><th>Instant</th><th>Type</th><th>Détail</th></tr>
    </thead><tbody>
      {#each entries as e}
        <tr>
          <td>{e.seq}</td><td>{when(e.timestamp_ms)}</td><td>{e.type}</td><td
            style="white-space:normal;min-width:320px"
          >
            {#if orderId(e)}<button onclick={() => inspect(orderId(e))}>
                Signal #{orderId(e)}
              </button>{/if}
            {describe(e)}
            <details>
              <summary>Données</summary>
              <pre>{JSON.stringify(e.payload, null, 2)}</pre>
            </details>
          </td>
        </tr>{/each}
    </tbody>
  </table>
</div>
<button
  disabled={cursors.length < 2}
  onclick={() => list(kind, cursors.slice(0, -1))}
>
  Précédent
</button><button
  disabled={next === null}
  onclick={() => next && list(kind, [...cursors, next])}
>
  Suivant
</button>
