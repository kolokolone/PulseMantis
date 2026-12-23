<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "./api";
  import { params, type Bar, type Report } from "./history";
  const {
    venue,
    symbol,
    timeframe,
  }: { venue: string; symbol: string; timeframe: string } = $props();
  let status = $state("CONNECTING"),
    bar = $state<Bar>(),
    closed = $state(false),
    snapshot = $state<Report>(),
    age = $state(0),
    last = $state(0);
  let failed = $state(false);
  onMount(() => {
    let socket: WebSocket,
      timer: ReturnType<typeof setTimeout>,
      disposed = false,
      delay = 1000,
      seen = performance.now();
    let generation = 0;
    async function restore(end: number, step: number) {
      const version = ++generation;
      try {
        const range = {
          venue,
          symbol,
          timeframe,
          from_ms: end - 120 * step,
          to_ms: end,
        };
        const data = await api<Report>("market/candles?" + params(range));
        if (version === generation && !disposed) {
          snapshot = data;
          failed = false;
        }
      } catch {
        failed = true;
      }
    }
    function connect() {
      const url = new URL("/api/v1/ws", location.href);
      url.protocol = location.protocol === "https:" ? "wss:" : "ws:";
      socket = new WebSocket(url);
      let sequence = 0,
        terminal = false,
        resync = true;
      socket.onopen = () =>
        socket.send(
          JSON.stringify({ stream: "market", venue, symbol, timeframe }),
        );
      socket.onmessage = (event) => {
        const frame = JSON.parse(event.data);
        if (
          frame.seq !== ++sequence ||
          frame.stream_id !== venue + ":public:spot:" + symbol + ":" + timeframe
        ) {
          socket.close();
          return;
        }
        if (frame.type === "heartbeat") return;
        const p = frame.payload;
        status = p.status;
        if (status !== "READY") {
          terminal = !["STALE", "DISCONNECTED", "RECOVERING"].includes(status);
          resync = true;
          return;
        }
        delay = 1000;
        seen = performance.now();
        last = p.event_ms;
        age = Math.max(0, frame.timestamp_ms - p.event_ms);
        bar = { ...p.bar, indicators: p.indicators };
        closed = p.closed;
        const step = p.bar.close_ms + 1 - p.bar.open_ms;
        if (
          snapshot &&
          p.indicators &&
          p.indicators.revision !== snapshot.profile.revision
        ) {
          snapshot = undefined;
          resync = true;
        }
        if (
          resync ||
          (!snapshot && (sequence === 1 || failed)) ||
          (snapshot && p.bar.open_ms - snapshot.window.to_ms >= 360 * step)
        ) {
          restore(p.bar.open_ms, step);
          resync = false;
        }
      };
      socket.onclose = () => {
        if (disposed || terminal) return;
        status = "DISCONNECTED";
        timer = setTimeout(connect, delay);
        delay = Math.min(delay * 2, 30000);
      };
    }
    connect();
    const clock = setInterval(() => {
      const t = performance.now();
      age += t - seen;
      seen = t;
      const step = bar ? bar.close_ms + 1 - bar.open_ms : 60000;
      if (status === "READY" && age > step + 15000) status = "STALE";
    }, 500);
    return () => {
      disposed = true;
      clearTimeout(timer);
      clearInterval(clock);
      socket.close();
    };
  });
</script>

<h2>{venue} · {symbol} · Spot public · {timeframe}</h2>
<p role="status">
  {status}
  {#if status === "READY"}· {closed ? "Clôturée" : "Provisoire"} · {Math.round(
      age,
    )} ms · {new Date(last).toISOString()}{/if}
</p>
{#if status !== "READY"}<p>
    Flux indisponible ou en reprise. Les dernières valeurs reçues peuvent être
    périmées.
  </p>{/if}
{#if failed}<p role="alert">Lecture de l’historique local impossible.</p>{/if}
{#if bar && snapshot}
  <p>
    Au chargement, {snapshot.coverage.received} / 120 bougies précédentes disponibles
    localement.
  </p>
  {#key snapshot}
    {#await import("./Candles.svelte") then chart}<chart.default
        report={snapshot}
        live={bar}
      />{/await}
  {/key}
{/if}
