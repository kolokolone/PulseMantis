<script lang="ts">
  import { onMount } from "svelte";
  import {
    createChart,
    CandlestickSeries,
    LineSeries,
    ColorType,
    createSeriesMarkers,
    type IChartApi,
    type UTCTimestamp,
  } from "lightweight-charts";
  import { api } from "../api";
  import { type Snapshot, type Entry } from "./types";
  let { path }: { path: string } = $props();
  let pair = $state(""),
    error = $state(""),
    snapshot = $state.raw<Snapshot>(),
    equity = $state.raw<Entry[]>([]),
    fills = $state.raw<Entry[]>([]);
  let priceHost: HTMLDivElement, curveHost: HTMLDivElement;
  const time = (ms: number) => (ms / 1000) as UTCTimestamp;
  const opts = {
    autoSize: true,
    layout: {
      background: { type: ColorType.Solid, color: "#101924" },
      textColor: "#b9c9d8",
    },
    grid: { vertLines: { color: "#1e2b37" }, horzLines: { color: "#1e2b37" } },
    timeScale: { timeVisible: true, secondsVisible: false },
  };
  async function series(kind: string) {
    let after: number | null = 0;
    const values: Entry[] = [];
    while (after != null) {
      const page: { items: Entry[]; next: number | null } = await api(
        path + "/" + kind + "?limit=500&after=" + after,
      );
      values.push(...page.items);
      after = page.next;
    }
    return values;
  }
  onMount(() => {
    Promise.all([
      api<Snapshot>(path + "/snapshot"),
      series("equity"),
      series("fills"),
    ])
      .then(([s, e, f]) => {
        snapshot = s;
        pair = Object.keys(s.markets)[0];
        equity = e;
        fills = f;
      })
      .catch((e) => (error = String(e)));
  });
  $effect(() => {
    if (!snapshot || !pair || !equity.length) return;
    const chart = createChart(priceHost, opts);
    const curve = createChart(curveHost, opts);
    const bars = snapshot.markets[pair].bars.slice(
      snapshot.plan.warmup,
      snapshot.plan.warmup + equity.length,
    );
    const candles = chart.addSeries(CandlestickSeries, {
      upColor: "#56dfb4",
      downColor: "#ff7887",
      borderVisible: false,
    });
    candles.setData(
      bars.map((b) => ({
        time: time(b.close_ms + 1),
        open: +b.open,
        high: +b.high,
        low: +b.low,
        close: +b.close,
      })),
    );
    const deps = snapshot.dependencies;
    const offset =
      Object.keys(snapshot.markets).sort().indexOf(pair) * deps.length;
    const palette = ["#f1bc60", "#79a9ff", "#cb91fc", "#ef91c0"];
    deps.forEach(({ name, period }, i) => {
      if (name === "volume_sma") return;
      const line = chart.addSeries(LineSeries, {
        title: name + " " + period,
        color: palette[i % palette.length],
        lineWidth: 1,
        priceLineVisible: false,
      });
      line.setData(
        equity.map((e) => {
          const readings = e.payload.indicators as (string | null)[];
          const value = readings[offset + i];
          const t = time(e.timestamp_ms);
          return value == null
            ? { time: t }
            : { time: t, value: Number(value) };
        }),
      );
    });
    createSeriesMarkers(
      candles,
      fills
        .filter((f) => f.payload.instrument === pair)
        .map((f) => {
          const buy = f.payload.side === "BUY";
          return {
            time: time(f.timestamp_ms),
            position: buy ? "belowBar" : "aboveBar",
            shape: buy ? "arrowUp" : "arrowDown",
            color: buy ? "#56dfb4" : "#ff7887",
            text: f.payload.side + " " + f.payload.quantity,
          };
        }),
    );
    curve.addSeries(LineSeries, { color: "#56dfb4", title: "Capital" }).setData(
      equity.map((e) => ({
        time: time(e.timestamp_ms),
        value: Number(e.payload.equity),
      })),
    );
    curve
      .addSeries(LineSeries, {
        color: "#ff7887",
        title: "Drawdown",
        priceScaleId: "left",
        priceFormat: { type: "price", precision: 5, minMove: 0.00001 },
      })
      .setData(
        equity.map((e) => ({
          time: time(e.timestamp_ms),
          value: Number(e.payload.drawdown),
        })),
      );
    curve.priceScale("left").applyOptions({ visible: true });
    chart.timeScale().fitContent();
    curve.timeScale().fitContent();
    function follow(from: IChartApi, to: IChartApi) {
      from.timeScale().subscribeVisibleLogicalRangeChange((r) => {
        const current = to.timeScale().getVisibleLogicalRange();
        if (
          r &&
          (!current ||
            Math.abs(current.from - r.from) > 0.001 ||
            Math.abs(current.to - r.to) > 0.001)
        )
          to.timeScale().setVisibleLogicalRange(r);
      });
    }
    follow(chart, curve);
    follow(curve, chart);
    return () => {
      chart.remove();
      curve.remove();
    };
  });
</script>

{#if error}<p role="alert">{error}</p>{/if}
{#if snapshot}<label>
    Clôtures et exécutions · UTC<select bind:value={pair}>
      {#each Object.keys(snapshot.markets) as name}<option>
          {name}
        </option>{/each}
    </select>
  </label>{/if}
<div class="chart" bind:this={priceHost}></div>
<div class="chart equity" bind:this={curveHost}></div>
<small>
  Capital total et drawdown en fraction du pic · Graphiques <a
    href="https://www.tradingview.com/"
    target="_blank"
    rel="noreferrer"
  >
    TradingView Lightweight Charts™
  </a>
</small>
