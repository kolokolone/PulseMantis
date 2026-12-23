<script lang="ts">
  import Stream from "./Stream.svelte";
  import Watches from "./Watches.svelte";
  import History from "./History.svelte";
  import { onMount } from "svelte";
  import { ApiError, api } from "./api";
  import { newKey } from "./id";
  type Job = {
    id: string;
    status: string;
    error: string | null;
    retry_ms: number | null;
  };
  type Venue = {
    descriptor: {
      venue_id: string;
      name: string;
      version: string;
      data: string[];
      limits: { timeframes?: string[] };
    };
    state: string;
    stream_interval: string | null;
    diagnostic: string;
    clock: {
      offset_ms: number;
      roundtrip_ms: number;
      measured_ms: number;
    } | null;
    retry_ms: number | null;
    last: Job | null;
    snapshot: { synced_ms: number; count: number } | null;
  };
  type Page = {
    venue: string;
    state: string;
    snapshot: { synced_ms: number };
    next: string | null;
    items: {
      symbol: string;
      base: string;
      quote: string;
      status: string;
      filters: {
        rules: {
          kind: string;
          average_minutes?: number;
          market_min?: boolean;
          market_max?: boolean;
          min: string | null;
          max: string | null;
          increment: string | null;
        }[];
      };
    }[];
  };
  let streaming = $state("");
  let instrument = $state("");
  let { settings = false }: { settings?: boolean } = $props();
  let venues = $state<Venue[]>([]),
    busy = $state(false),
    failure = $state(""),
    selected = $state(""),
    page = $state<Page>(),
    search = $state(""),
    filter = $state(""),
    loading = $state(true);
  const date = (t: number) => new Date(t).toLocaleString("fr-FR");
  const active = $derived(
    venues.find((v) => v.descriptor.venue_id === selected),
  );
  const intervals = $derived(active?.descriptor.limits.timeframes ?? []);
  const streamFrames = $derived(
    active?.descriptor.data.includes("kline_stream") &&
      active.descriptor.data.includes("candles")
      ? intervals
      : [],
  );
  function preferred(v: Venue) {
    const frames = v.descriptor.limits.timeframes ?? [];
    return v.stream_interval && frames.includes(v.stream_interval)
      ? v.stream_interval
      : frames[0];
  }
  async function configure(v: Venue, interval: string) {
    if (busy) return;
    busy = true;
    failure = "";
    try {
      const { csrf } = await api<{ csrf: string }>("settings");
      const r = await fetch(
        "/api/v1/exchanges/" +
          encodeURIComponent(v.descriptor.venue_id) +
          "/preferences",
        {
          method: "PATCH",
          headers: {
            "X-CSRF-Token": csrf,
            "Idempotency-Key": newKey(),
            "Content-Type": "application/json",
          },
          body: JSON.stringify({ stream_interval: interval }),
          signal: AbortSignal.timeout(6000),
        },
      );
      if (!r.ok) throw Error((await r.json()).code);
      await load();
    } catch (e) {
      failure = String(e);
    } finally {
      busy = false;
    }
  }
  async function load() {
    venues = await api<Venue[]>("exchanges");
    if (!selected) {
      const requested = new URLSearchParams(location.search).get("venue");
      selected =
        (
          venues.find(
            (v) => v.snapshot && v.descriptor.venue_id === requested,
          ) ?? venues.find((v) => v.snapshot)
        )?.descriptor.venue_id ?? "";
    }
  }
  async function read(next = false, retried = false) {
    if (!selected || busy) return;
    busy = true;
    failure = "";
    try {
      const params = new URLSearchParams({
        venue: selected,
        search: next ? filter : search.trim(),
        limit: "25",
      });
      if (next && page?.next) {
        params.set("after", page.next);
        params.set("revision", String(page.snapshot.synced_ms));
      }
      streaming = "";
      instrument = "";
      if (!next) {
        filter = search.trim();
        page = undefined;
      }
      page = await api<Page>("instruments?" + params);
    } catch (e) {
      if (e instanceof ApiError && e.status === 409 && !retried) {
        if (next) search = filter;
        busy = false;
        await read(false, true);
        return;
      }
      failure = String(e);
    } finally {
      busy = false;
    }
  }
  onMount(() => {
    let timer: ReturnType<typeof setTimeout>;
    let closed = false;
    async function watch() {
      try {
        await load();
        if (loading && !settings && selected) await read();
        if (!closed && venues.some((v) => v.last?.status === "RUNNING"))
          timer = setTimeout(watch, 1500);
      } catch (e) {
        failure = String(e);
      } finally {
        loading = false;
      }
    }
    watch();
    return () => {
      closed = true;
      clearTimeout(timer);
    };
  });
  async function run(v: Venue, action: string) {
    if (busy) return;
    if (
      action === "DISABLE" &&
      !confirm(
        "Désactiver la plateforme et retirer ses suivis continus ? Les bougies et le catalogue seront conservés. Une réactivation ne relancera pas les suivis.",
      )
    )
      return;
    busy = true;
    failure = "";
    try {
      const { csrf } = await api<{ csrf: string }>("settings");
      const response = await fetch(
        "/api/v1/exchanges/" +
          encodeURIComponent(v.descriptor.venue_id) +
          "/commands",
        {
          method: "POST",
          headers: {
            "X-CSRF-Token": csrf,
            "Content-Type": "application/json",
            "Idempotency-Key": newKey(),
          },
          body: JSON.stringify({ action }),
          signal: AbortSignal.timeout(6000),
        },
      );
      if (!response.ok) {
        const retry = response.headers.get("retry-after");
        throw Error(
          (await response.json()).code +
            (retry ? " · Réessayer dans " + retry + " s" : ""),
        );
      }
      let job: Job = await response.json();
      await load();
      for (let n = 0; job.status === "RUNNING" && n < 45; n++) {
        await new Promise((r) => setTimeout(r, 1000));
        job = await api<Job>("jobs/" + job.id);
      }
      await load();
    } catch (e) {
      failure = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<section>
  <h2>{settings ? "Plateformes" : "Catalogue des instruments"}</h2>
  {#if failure}<p role="alert">{failure}</p>{/if}
  {#if loading}<p>Chargement…</p>
  {:else if settings}
    {#each venues as v}
      <article>
        <strong>
          {v.descriptor.name} · v{v.descriptor.version} · {v.descriptor
            .venue_id}
        </strong>
        <p>
          {v.state === "ENABLED" ? "Activé" : "Désactivé"} · Marché Spot public ·
          {v.descriptor.data.includes("instruments")
            ? "Catalogue"
            : "Catalogue indisponible"} ·
          {v.descriptor.data.includes("candles")
            ? "Historique"
            : "Historique indisponible"} ·
          {v.descriptor.data.includes("kline_stream")
            ? "Flux direct"
            : "Flux direct indisponible"} · Aucun droit de trading
        </p>
        <p>
          Dernier diagnostic · {v.diagnostic}
          {#if v.retry_ms}
            · reprise après {date(v.retry_ms)}{/if}
        </p>
        {#if v.clock}<p>
            Horloge distante · écart estimé {v.clock.offset_ms} ms · aller-retour
            {v.clock.roundtrip_ms} ms · mesuré le {date(v.clock.measured_ms)}
          </p>{/if}
        {#if v.state === "ENABLED" && v.descriptor.data.includes("kline_stream") && v.descriptor.limits.timeframes?.length}
          <label>
            Intervalle du graphique direct
            <select
              disabled={busy}
              value={preferred(v)}
              onchange={(e) => configure(v, e.currentTarget.value)}
            >
              {#each v.descriptor.limits.timeframes as interval}<option
                  value={interval}
                >
                  {interval}
                </option>{/each}
            </select>
          </label>
        {/if}
        {#if v.snapshot}<p>
            {v.snapshot.count} instruments · Synchronisé le {date(
              v.snapshot.synced_ms,
            )}
          </p>{/if}
        {#if v.last?.status === "RUNNING"}<p>Synchronisation en cours…</p>
        {:else if v.last?.error}<p role="alert">Échec · {v.last.error}</p>{/if}
        <button
          disabled={busy || v.last?.status === "RUNNING"}
          onclick={() => run(v, v.state === "ENABLED" ? "DISABLE" : "ENABLE")}
        >
          {v.state === "ENABLED" ? "Désactiver" : "Activer"}
        </button>
        {#if v.state === "ENABLED"}<button
            disabled={busy || v.last?.status === "RUNNING"}
            onclick={() => run(v, "REFRESH")}
          >
            Synchroniser le catalogue
          </button>{/if}
        {#if v.snapshot}<a
            href={"/data?venue=" + encodeURIComponent(v.descriptor.venue_id)}
          >
            Consulter les instruments
          </a>{/if}
      </article>
    {/each}
  {:else if !selected}
    <p>Aucun catalogue téléchargé.</p>
    <a href="/settings">Configurer une plateforme</a>
  {:else}
    <form
      onsubmit={(e) => {
        e.preventDefault();
        read();
      }}
    >
      <select
        aria-label="Plateforme"
        bind:value={selected}
        disabled={busy}
        onchange={() => {
          streaming = "";
          instrument = "";
          page = undefined;
          search = "";
        }}
      >
        {#each venues.filter((v) => v.snapshot) as v}<option
            value={v.descriptor.venue_id}
          >
            {v.descriptor.name}
          </option>{/each}
      </select>
      <input
        aria-label="Symbole"
        placeholder="Symbole"
        maxlength="40"
        bind:value={search}
      />
      <button disabled={busy}>Rechercher</button>
    </form>
    <Watches
      venue={selected}
      symbols={page?.venue === selected && page.state === "ENABLED"
        ? page.items.map((i) => i.symbol)
        : []}
      frames={streamFrames}
    />
    {#if page}
      <p>
        Spot public · {date(page.snapshot.synced_ms)} · {page.state ===
        "ENABLED"
          ? "Capture locale"
          : "Plateforme désactivée, données potentiellement périmées"}
      </p>
      {#each page.items as item}
        <details
          ontoggle={(e) => {
            if (!e.currentTarget.open && streaming === item.symbol)
              streaming = "";
          }}
        >
          <summary>
            {item.base} / {item.quote} · {item.symbol} · {item.status}
          </summary>
          {#if active?.descriptor.data.includes("candles") && intervals.length}
            <button
              onclick={() =>
                (instrument = instrument === item.symbol ? "" : item.symbol)}
            >
              {instrument === item.symbol ? "Fermer" : "Historique OHLCV"}
            </button>
            {#if instrument === item.symbol}<History
                venue={selected}
                symbol={instrument}
                enabled={page.state === "ENABLED"}
                frames={intervals}
              />{/if}
          {/if}
          {#if page.state === "ENABLED" && active && streamFrames.length}
            <button
              onclick={() =>
                (streaming = streaming === item.symbol ? "" : item.symbol)}
            >
              {streaming === item.symbol
                ? "Arrêter le suivi"
                : "Suivre en direct"}
            </button>
            {#if streaming === item.symbol}<Stream
                venue={selected}
                timeframe={preferred(active)}
                symbol={item.symbol}
              />{/if}
          {/if}
          {#each item.filters.rules as rule}<p>
              {rule.kind} · Min {rule.min ?? "—"} · Max {rule.max ?? "—"} · Pas {rule.increment ??
                "—"}
              {#if rule.average_minutes !== undefined}
                · Référence {rule.average_minutes === 0
                  ? "dernier prix"
                  : rule.average_minutes + " min"}{/if}
              {#if rule.market_min !== undefined}
                · Minimum au marché {rule.market_min ? "oui" : "non"}{/if}
              {#if rule.market_max !== undefined}
                · Maximum au marché {rule.market_max ? "oui" : "non"}{/if}
            </p>{/each}
        </details>
      {:else}<p>Aucun résultat</p>{/each}
      {#if page.next}<button disabled={busy} onclick={() => read(true)}>
          Page suivante
        </button>{/if}
    {/if}
  {/if}
</section>

<style>
  details {
    padding: 10px 0;
    border-top: 1px solid var(--line);
    font-variant-numeric: tabular-nums;
  }
  summary {
    cursor: pointer;
  }
  input,
  select {
    background: var(--bg);
    color: var(--fg);
    padding: 11px;
    border: 1px solid var(--line);
    border-radius: 7px;
    max-width: 100%;
  }
</style>
