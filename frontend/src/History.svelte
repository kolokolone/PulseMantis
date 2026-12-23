<script lang="ts">
  import { onMount, untrack } from "svelte";
  import IndicatorStatus from "./IndicatorStatus.svelte";
  import { api } from "./api";
  import { newKey } from "./id";
  import {
    exportPage,
    params,
    utc,
    type NamedProfile,
    type Range,
    type Report,
    type ImportJob,
  } from "./history";
  const {
    venue,
    symbol,
    enabled,
    frames,
  }: { venue: string; symbol: string; enabled: boolean; frames: string[] } =
    $props();
  const midnight = Math.floor(Date.now() / 86400000) * 86400000;
  const initialFrame = untrack(() =>
    frames.includes("1h") ? "1h" : (frames[0] ?? ""),
  );
  let timeframe = $state(initialFrame),
    from = $state(utc(midnight - 7 * 86400000)),
    to = $state(utc(midnight));
  let report = $state<Report>(),
    slice = $state<Report>(),
    job = $state<ImportJob>(),
    profiles = $state<NamedProfile[]>([]),
    profile = $state("standard"),
    busy = $state(false),
    failure = $state("");
  let closed = false;
  const key = $derived("pm-import-" + JSON.stringify([venue, symbol]));
  const running = $derived(
    job?.status === "RUNNING" || job?.status === "CANCELLING",
  );
  type Inventory = {
    timeframe: string;
    first_ms: number;
    to_ms: number;
    imported_ms: number;
    revision: number;
    payload_bytes: number;
    rows_count: number;
    missing: number;
  };
  let inventory = $state<Inventory[]>([]);
  function reset() {
    report = undefined;
    slice = undefined;
    job = undefined;
    failure = "";
  }
  function range(): Range {
    return {
      venue,
      symbol,
      timeframe,
      from_ms: Date.parse(from + "Z"),
      to_ms: Date.parse(to + "Z"),
    };
  }
  async function loadProfiles() {
    try {
      profiles = (await api<{ items: NamedProfile[] }>("indicators/profiles"))
        .items;
    } catch {
      profiles = [];
    }
  }
  async function view(r: Range) {
    slice = await api<Report>("market/candles?" + params(r, profile));
  }
  function changeProfile() {
    if (report) void guarded(() => check(range()));
  }
  async function check(r: Range) {
    inventory = (
      await api<{ items: Inventory[] }>(
        "data/catalog?" + new URLSearchParams({ venue, symbol }),
      )
    ).items;
    report = await api<Report>("data/coverage?" + params(r));
    await view({
      ...r,
      from_ms: Math.max(r.from_ms, r.to_ms - 500 * report.step_ms),
    });
  }
  async function guarded(fn: () => Promise<void>) {
    busy = true;
    failure = "";
    try {
      await fn();
    } catch (err) {
      failure = String(err);
    } finally {
      busy = false;
    }
  }
  async function follow(id: string) {
    while (!closed) {
      const data = await api<ImportJob>("jobs/" + id);
      if (closed) return;
      job = data;
      from = utc(data.request.from_ms);
      to = utc(data.request.to_ms);
      timeframe = data.request.timeframe;
      if (!["RUNNING", "CANCELLING"].includes(data.status)) {
        localStorage.removeItem(key);
        await check(data.request);
        break;
      }
      await new Promise((r) => setTimeout(r, 750));
    }
  }
  async function start() {
    if (!report) return;
    const { csrf } = await api<{ csrf: string }>("settings");
    const response = await fetch("/api/v1/data/imports", {
      method: "POST",
      headers: {
        "X-CSRF-Token": csrf,
        "Content-Type": "application/json",
        "Idempotency-Key": newKey(),
      },
      body: JSON.stringify(report.window),
      signal: AbortSignal.timeout(6000),
    });
    const data = await response.json();
    if (!response.ok) throw Error(data.code);
    localStorage.setItem(key, data.id);
    await follow(data.id);
  }
  async function cancel() {
    if (!job) return;
    try {
      const { csrf } = await api<{ csrf: string }>("settings");
      await api("jobs/" + job.id + "/cancel", csrf);
    } catch (err) {
      failure = String(err);
    }
  }
  function move(direction: number) {
    if (!slice || !report) return;
    const span = 500 * report.step_ms;
    const first =
      direction < 0
        ? Math.max(report.window.from_ms, slice.window.from_ms - span)
        : slice.window.to_ms;
    const end =
      direction < 0
        ? slice.window.from_ms
        : report.window.to_ms -
          Math.floor((report.window.to_ms - first - 1) / span) * span;
    guarded(() => view({ ...range(), from_ms: first, to_ms: end }));
  }
  onMount(() => {
    void loadProfiles();
    const pending = localStorage.getItem(key);
    if (pending) guarded(() => follow(pending));
    else guarded(() => check(range()));
    return () => {
      closed = true;
    };
  });
</script>

<h2>{symbol} · Historique Spot</h2>
{#if inventory.length}
  <h3>Séries locales</h3>
  {#each inventory as item}
    <p>
      {item.timeframe} · {item.rows_count} lignes · {item.missing} intervalles manquants
      · {utc(item.first_ms)} → {utc(item.to_ms)} UTC · {(
        item.payload_bytes / 1024
      ).toFixed(1)} Kio de données JSON · r{item.revision} · mise à jour {utc(
        item.imported_ms,
      )} UTC
    </p>
  {/each}
{/if}
<IndicatorStatus {venue} {symbol} {timeframe} {profile} />
<p>
  {venue} · UTC · Début inclus, fin exclue. Aligner les deux dates sur la période
  choisie. Maximum 50 000 bougies clôturées.
</p>
<form
  onsubmit={(e) => {
    e.preventDefault();
    reset();
    guarded(() => check(range()));
  }}
>
  <label>
    Période<select bind:value={timeframe} onchange={reset} disabled={busy}>
      {#each frames as f}<option>{f}</option>{/each}
    </select>
  </label>
  {#if profiles.length > 1}
    <label>
      Profil<select
        bind:value={profile}
        onchange={changeProfile}
        disabled={busy}
      >
        {#each profiles as p}<option value={p.id}>{p.id}</option>{/each}
      </select>
    </label>
  {/if}
  <label>
    Début UTC<input
      type="datetime-local"
      bind:value={from}
      required
      disabled={busy}
      oninput={reset}
    />
  </label>
  <label>
    Fin UTC<input
      type="datetime-local"
      bind:value={to}
      required
      disabled={busy}
      oninput={reset}
    />
  </label>
  <button disabled={busy}>Vérifier la couverture</button>
</form>
{#if failure}<p role="alert">{failure}</p>{/if}
{#if job}<p role="status">
    {job.status} · {job.received} / {job.expected} bougies présentes · {job.error ??
      ""}
  </p>
  {#if running}<progress max={job.expected} value={job.received}
    ></progress><button onclick={cancel}>Annuler</button>{/if}{/if}
{#if report}
  <p>
    {report.coverage.received} / {report.coverage.expected} bougies locales · {report.gap_count}
    plage(s) manquante(s) · {report.freshness}
  </p>
  {#each report.coverage.gaps.slice(0, 4) as gap}<p>
      {utc(gap.from_ms)} → {utc(gap.to_ms)} UTC
    </p>{/each}
  {#if enabled && report.gap_count > 0}<button
      disabled={busy}
      onclick={() => guarded(start)}
    >
      {report.coverage.received ? "Réparer les trous" : "Importer les bougies"}
    </button>{/if}
  {#if slice && report.coverage.received > 0}
    <p>
      {utc(slice.window.from_ms)} → {utc(slice.window.to_ms)} UTC · {slice.gap_count}
      plage(s) manquante(s) dans cette vue
    </p>
    <button
      disabled={busy || slice.window.from_ms <= report.window.from_ms}
      onclick={() => move(-1)}
    >
      Plus ancien
    </button>
    <button
      disabled={busy || slice.window.to_ms >= report.window.to_ms}
      onclick={() => move(1)}
    >
      Plus récent
    </button>
    {#if slice.items?.length}<button
        disabled={busy}
        onclick={() => slice && exportPage(slice)}
      >
        Exporter la vue CSV
      </button>{/if}
    {#key slice}
      {#if slice.items?.length}
        {#await import("./Candles.svelte") then chart}<chart.default
            report={slice}
          />{/await}
      {:else}<p>Aucune bougie dans cette vue.</p>{/if}
    {/key}
  {/if}
{/if}

<style>
  form {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    align-items: end;
  }
  label {
    display: grid;
    gap: 6px;
    color: var(--muted);
  }
  select,
  input {
    font: inherit;
    background: var(--bg);
    color: var(--fg);
    padding: 10px;
    border: 1px solid var(--line);
    border-radius: 7px;
    max-width: 100%;
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
