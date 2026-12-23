<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "./api";
  import { newKey } from "./id";
  import { utc } from "./history";
  type Watch = {
    venue: string;
    symbol: string;
    timeframe: string;
    next_ms: number;
    id: string;
  };
  type Feed = { status: string; event_ms: number | null };
  type Snapshot = {
    items: { watch: Watch; feed: Feed }[];
    limit: number;
    timestamp_ms: number;
  };
  let {
    venue,
    symbols,
    frames,
  }: { venue: string; symbols: string[]; frames: string[] } = $props();
  let snapshot = $state<Snapshot>(),
    symbol = $state(""),
    frame = $state(""),
    busy = $state(false),
    failure = $state(""),
    offline = $state(false);
  let generation = 0;
  async function load() {
    const version = ++generation;
    try {
      const result = await api<Snapshot>("data/watches");
      if (version === generation) {
        snapshot = result;
        offline = false;
      }
    } catch {
      if (version === generation) offline = true;
    }
  }
  onMount(() => {
    let closed = false;
    let timer: ReturnType<typeof setTimeout>;
    async function refresh() {
      await load();
      if (!closed) timer = setTimeout(refresh, 4000);
    }
    refresh();
    return () => {
      closed = true;
      clearTimeout(timer);
      generation++;
    };
  });
  async function change(
    request: Pick<Watch, "venue" | "symbol" | "timeframe">,
    enabled: boolean,
  ) {
    if (busy) return;
    busy = true;
    failure = "";
    try {
      const { csrf } = await api<{ csrf: string }>("settings");
      const response = await fetch("/api/v1/data/watches", {
        method: "POST",
        headers: {
          "X-CSRF-Token": csrf,
          "Idempotency-Key": newKey(),
          "Content-Type": "application/json",
        },
        body: JSON.stringify({ ...request, enabled }),
        signal: AbortSignal.timeout(6000),
      });
      if (!response.ok) throw Error((await response.json()).code);
    } catch (e) {
      failure = String(e);
    } finally {
      await load();
      busy = false;
    }
  }
  const choice = $derived(symbols.includes(symbol) ? symbol : symbols[0]);
  $effect(() => {
    if (!frames.includes(frame)) frame = frames[0] ?? "";
  });
</script>

<article>
  <h3>
    Suivi continu {#if snapshot}· {snapshot.items.length}/{snapshot.limit}{/if}
  </h3>
  <p>
    Les clôtures sont enregistrées même après fermeture de la page. Le suivi
    reprend au démarrage du serveur.
  </p>
  {#if offline}<p role="alert">État du suivi indisponible.</p>{/if}
  {#if failure}<p role="alert">{failure}</p>{/if}
  {#if snapshot && !offline}
    {#each snapshot.items as { watch, feed } (watch.id)}
      <div class="entry">
        <strong>{watch.venue} · {watch.symbol} · {watch.timeframe}</strong>
        <span>
          {feed.status}{#if feed.event_ms}{" · événement il y a "}{Math.max(
              0,
              Math.floor((snapshot.timestamp_ms - feed.event_ms) / 1000),
            )} s{/if}
        </span>
        <span>Reprise au {utc(watch.next_ms)} UTC</span>
        <button
          disabled={busy}
          onclick={() =>
            change(
              {
                venue: watch.venue,
                symbol: watch.symbol,
                timeframe: watch.timeframe,
              },
              false,
            )}
        >
          Retirer {watch.symbol}
          {watch.timeframe}
        </button>
      </div>
    {/each}
    {#if choice && frames.length}
      <div class="entry">
        <select
          aria-label="Instrument à suivre"
          value={choice}
          onchange={(e) => (symbol = e.currentTarget.value)}
        >
          {#each symbols as s}<option value={s}>{s}</option>{/each}
        </select>
        <select aria-label="Intervalle du suivi" bind:value={frame}>
          {#each frames as f}<option value={f}>{f}</option>{/each}
        </select>
        <button
          disabled={busy ||
            !frames.includes(frame) ||
            snapshot.items.length >= snapshot.limit ||
            snapshot.items.some(
              ({ watch: w }) =>
                w.venue === venue &&
                w.symbol === choice &&
                w.timeframe === frame,
            )}
          onclick={() =>
            change({ venue, symbol: choice, timeframe: frame }, true)}
        >
          Activer le suivi continu
        </button>
      </div>
    {/if}
  {/if}
</article>

<style>
  .entry {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
    padding: 8px 0;
  }
  select {
    background: var(--bg);
    color: var(--fg);
    padding: 10px;
    border: 1px solid var(--line);
    border-radius: 7px;
    max-width: 100%;
  }
</style>
