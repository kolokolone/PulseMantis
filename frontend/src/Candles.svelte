<script lang="ts">
  import { onMount } from "svelte";
  import {
    createChart,
    CandlestickSeries,
    HistogramSeries,
    LineSeries,
    ColorType,
    type UTCTimestamp,
  } from "lightweight-charts";
  import { utc, type Bar, type Report } from "./history";
  const { report, live }: { report: Report; live?: Bar } = $props();
  let shown = $state(true);
  let toggle = $state<(visible: boolean) => void>();
  $effect(() => {
    toggle?.(shown);
  });
  let host: HTMLDivElement;
  let current = $state<Bar>();
  const point = $derived(current?.indicators);
  let append = $state<(bar: Bar) => void>();
  $effect(() => {
    if (live && append) append(live);
  });
  onMount(() => {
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
      timeScale: { timeVisible: true, secondsVisible: false },
    });
    const data = new Map<number, Bar>(
      report.items?.map((b, i) => [
        b.open_ms,
        { ...b, indicators: report.indicators?.[i] },
      ]),
    );
    const last = Array.from(data.values()).at(-1);
    current = last;
    const digits = Math.min(
      12,
      Math.max(
        2,
        live?.close.split(".")[1]?.replace(/0+$/, "").length ?? 0,
        ...Array.from(
          data.values(),
          (b) => b.close.split(".")[1]?.replace(/0+$/, "").length ?? 0,
        ),
      ),
    );
    const series = chart.addSeries(CandlestickSeries, {
      upColor: "#56dfb4",
      downColor: "#ff7887",
      borderVisible: false,
      wickUpColor: "#56dfb4",
      wickDownColor: "#ff7887",
      priceFormat: { type: "price", precision: digits, minMove: 10 ** -digits },
    });
    const volume = chart.addSeries(HistogramSeries, {
      priceFormat: { type: "volume" },
      priceScaleId: "vol",
      priceLineVisible: false,
      lastValueVisible: false,
    });
    volume
      .priceScale()
      .applyOptions({ scaleMargins: { top: 0.82, bottom: 0 } });
    series
      .priceScale()
      .applyOptions({ scaleMargins: { top: 0.08, bottom: 0.24 } });
    const slots = Array.from(
      { length: report.coverage.expected },
      (_, i) => report.window.from_ms + i * report.step_ms,
    );
    series.setData(
      slots.map((ms) => {
        const time = (ms / 1000) as UTCTimestamp,
          b = data.get(ms);
        return b
          ? { time, open: +b.open, high: +b.high, low: +b.low, close: +b.close }
          : { time };
      }),
    );
    volume.setData(
      slots.map((ms) => {
        const time = (ms / 1000) as UTCTimestamp,
          b = data.get(ms);
        return b
          ? {
              time,
              value: +b.volume,
              color: +b.close >= +b.open ? "#267e70" : "#a34959",
            }
          : { time };
      }),
    );
    const colors = {
      sma: "#ffc76c",
      middle: "#4f8fd6",
      upper: "#7db7ff",
      lower: "#7db7ff",
      volume_sma: "#e997ed",
    };
    const keys = ["sma", "middle", "upper", "lower", "volume_sma"] as const;
    const lines = keys.map((key) => {
      const line = chart.addSeries(LineSeries, {
        color: colors[key],
        lineWidth: 1,
        priceScaleId: key === "volume_sma" ? "vol" : "right",
        lastValueVisible: false,
        priceLineVisible: false,
        crosshairMarkerVisible: false,
      });
      line.setData(
        slots.map((ms, i) => {
          const time = (ms / 1000) as UTCTimestamp;
          const value = data.get(ms)?.indicators?.[key];
          if (value == null) return { time };
          const gap =
            i + 1 < slots.length &&
            data.get(slots[i + 1])?.indicators?.[key] == null;
          return { time, value, color: gap ? "transparent" : colors[key] };
        }),
      );
      return { key, line };
    });
    toggle = (visible) =>
      lines.forEach(({ line }) => line.applyOptions({ visible }));
    chart.timeScale().fitContent();
    chart.subscribeCrosshairMove((p) => {
      current =
        p.time === undefined ? (live ?? last) : data.get(Number(p.time) * 1000);
    });
    let latest = report.window.to_ms - 1;
    append = (b) => {
      if (
        b.open_ms < latest ||
        (b.indicators && b.indicators.revision !== report.profile.revision)
      )
        return;
      latest = b.open_ms;
      data.set(latest, b);
      const time = (latest / 1000) as UTCTimestamp;
      series.update({
        time,
        open: +b.open,
        high: +b.high,
        low: +b.low,
        close: +b.close,
      });
      volume.update({
        time,
        value: +b.volume,
        color: +b.close >= +b.open ? "#267e70" : "#a34959",
      });
      for (const { key, line } of lines) {
        const value = b.indicators?.[key];
        if (value != null) line.update({ time, value });
      }
      current = b;
    };
    return () => chart.remove();
  });
</script>

<p>
  {#if current}{utc(current.open_ms)} UTC · O {current.open} · H {current.high} ·
    L {current.low} · C {current.close} · V {current.volume}{:else}Bougie
    absente{/if}
</p>
<label>
  <input type="checkbox" bind:checked={shown} /> SMA {report.profile.sma_period} ·
  Bollinger
  {report.profile.bollinger_period} ±{report.profile.bollinger_deviations}σ ·
  Volume moyen sur {report.profile.volume_period} clôtures · profil r{report
    .profile.revision}
</label>
{#if shown && point}
  <p>
    {#if point.status === "READY"}SMA {point.sma?.toPrecision(8)} · Bandes {point.lower?.toPrecision(
        8,
      )} – {point.upper?.toPrecision(8)} · Volume moyen {point.volume_sma?.toPrecision(
        6,
      )}{:else}Préchauffage {point.samples}/{Math.max(
        report.profile.sma_period,
        report.profile.volume_period,
        report.profile.bollinger_period,
      )}{/if}
  </p>
{/if}
<div
  class="plot"
  bind:this={host}
  role="img"
  aria-label="Chandeliers et volumes"
></div>
<a href="https://www.tradingview.com/" target="_blank" rel="noreferrer">
  TradingView Lightweight Charts™ · Copyright (с) 2025 TradingView, Inc.
</a>

<style>
  .plot {
    height: 360px;
    min-width: 0;
  }
  p {
    font-variant-numeric: tabular-nums;
  }
  a {
    font-size: 11px;
    margin: 6px 0;
  }
</style>
