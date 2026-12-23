<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { ImportJob, Range } from "../history";
  import { ApiError, api } from "../api";
  import { pages, send, type Strategy, type Version } from "../strategies/api";
  import {
    type Config,
    type Snapshot,
    type Risk,
    type Plan,
    short,
    pairs,
  } from "./types";
  import { utc } from "../history";
  let { plan, reset }: { plan?: Plan; reset: () => void } = $props();
  type Venue = {
    descriptor: { name: string; venue_id: string; modes: string[] };
    state: string;
  };
  type Published = Version & {
    manifest: { timeframe: string; instruments: string[]; history: number };
  };
  type Check = {
    snapshot: Snapshot;
    snapshot_hash: string;
    warnings: string[];
    volumes?: {
      markets: Record<
        string,
        { bars: number; volume_base: string; volume_quote: string }
      >;
    };
  };
  const initial = untrack(() => plan?.snapshot.plan);
  const midnight = Math.floor(Date.now() / 86400000) * 86400000;
  let venues = $state<Venue[]>([]),
    strategies = $state<Strategy[]>([]),
    versions = $state<Published[]>([]);
  let venue = $state(initial?.venue ?? ""),
    strategy = $state(initial?.strategy_id ?? ""),
    version = $state(initial?.version_id ?? "");
  let from = $state(utc(initial?.from_ms ?? midnight - 86400000)),
    to = $state(utc(initial?.to_ms ?? midnight)),
    seed = $state(initial?.seed ?? 42),
    benchmark = $state(initial?.benchmark ?? true),
    name = $state(untrack(() => plan?.name ?? ""));
  let warmup = $state(initial?.warmup ?? 3),
    parameters = $state(""),
    error = $state(""),
    busy = $state(false),
    verified = $state<Check>(),
    signature = $state("");
  let risk = $state<Risk>(
    initial
      ? { ...initial.risk }
      : {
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
        },
  );
  const labels: Record<string, string> = {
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
  const selected = $derived(versions.find((v) => v.id === version));
  const currency = $derived(
    selected?.manifest.instruments[0]?.split("/")[1] ?? "",
  );
  const fingerprint = $derived(
    JSON.stringify([
      venue,
      strategy,
      version,
      name,
      from,
      to,
      seed,
      warmup,
      benchmark,
      parameters,
      risk,
    ]),
  );
  const current = $derived(signature === fingerprint ? verified : undefined);
  function defaults() {
    if (!selected) return;
    parameters = JSON.stringify(selected.parameters, null, 2);
    warmup = Math.max(
      selected.manifest.history,
      ...selected.manifest.indicators.map((i) => i.period),
    );
  }
  async function choose(id: string, preferred?: string) {
    versions = [];
    version = "";
    if (!id) return;
    const loaded = await pages<Published>("strategies/" + id + "/versions");
    if (strategy !== id) return;
    versions = loaded;
    version =
      preferred ||
      strategies.find((s) => s.id === id)?.active_version ||
      loaded[0]?.id ||
      "";
    defaults();
    if (preferred && initial) {
      parameters = JSON.stringify(initial.parameters, null, 2);
      warmup = initial.warmup;
    }
  }
  type Gap = {
    expected: number;
    received: number;
    instrument: string;
    gaps: number;
    window: Range;
  };
  let gap = $state<Gap>(),
    job = $state<ImportJob>(),
    disposed = false;
  async function fillGap(window: Range) {
    await guard(async () => {
      let result: ImportJob = await send("data/imports", window);
      job = result;
      while (["RUNNING", "CANCELLING"].includes(result.status) && !disposed) {
        await new Promise((resolve) => setTimeout(resolve, 1000));
        result = await api<ImportJob>("jobs/" + result.id);
        job = result;
      }
    });
    if (!disposed && !error) preflight();
  }
  async function guard(fn: () => Promise<void>) {
    busy = true;
    error = "";
    gap = undefined;
    try {
      await fn();
    } catch (e) {
      error = String(e);
      if (e instanceof ApiError && e.code === "DATA_GAP") {
        gap = e.details as Gap;
        signature = fingerprint;
      }
    } finally {
      busy = false;
    }
  }
  onMount(() => {
    guard(async () => {
      venues = (await api<Venue[]>("exchanges")).filter(
        (v) => v.state === "ENABLED" && v.descriptor.modes.includes("BACKTEST"),
      );
      strategies = (await pages<Strategy>("strategies")).filter(
        (s) => !s.archived && s.versions,
      );
      venue ||= venues[0]?.descriptor.venue_id ?? "";
      strategy ||= strategies[0]?.id ?? "";
      await choose(strategy, initial?.version_id);
    });
    return () => {
      disposed = true;
    };
  });
  function config(): Config {
    if (!selected) throw Error("Sélectionnez une version publiée.");
    const normalized = {
      ...risk,
      max_open: Number(risk.max_open),
      max_per_hour: Number(risk.max_per_hour),
    };
    return {
      mode: "BACKTEST",
      name,
      venue,
      strategy_id: strategy,
      version_id: version,
      timeframe: selected.manifest.timeframe,
      from_ms: Date.parse(from + "Z"),
      to_ms: Date.parse(to + "Z"),
      seed,
      warmup,
      currency,
      parameters: JSON.parse(parameters),
      benchmark,
      risk: normalized,
    };
  }
  function preflight() {
    verified = undefined;
    guard(async () => {
      const before = fingerprint;
      const check = await send("backtests/preflight", config());
      verified = check;
      signature = before;
    });
  }
  function launch() {
    guard(async () => {
      if (!current) return;
      const body = {
        ...config(),
        expected_snapshot_hash: current.snapshot_hash,
      };
      const saved = plan
        ? await send(
            "plans/" + plan.id,
            { ...body, expected_revision: plan.revision },
            "PATCH",
          )
        : await send("plans", body);
      const run = await send("plans/" + saved.id + "/runs", {
        snapshot_hash: saved.snapshot_hash,
      });
      location.assign("/backtest/" + run.id);
    });
  }
</script>

<section>
  <div class="tools">
    <h2>
      {plan
        ? "Modifier " + short(plan.id) + " · r" + plan.revision
        : "Nouveau backtest"}
    </h2>
    {#if plan}<button onclick={reset}>Nouveau plan</button>{/if}
  </div>
  {#if !busy && !venues.length}<a href="/settings">
      Activer une plateforme de marché
    </a>{/if}
  {#if !busy && !strategies.length}<a href="/strategies">
      Publier une première stratégie
    </a>{/if}
  <fieldset disabled={busy}>
    <div class="fields">
      <label>
        Nom du plan<input aria-label="Nom du plan" bind:value={name} />
      </label>
      <label>
        Plateforme<select bind:value={venue}>
          {#each venues as v}<option value={v.descriptor.venue_id}>
              {v.descriptor.name}
            </option>{/each}
        </select>
      </label>
      <label>
        Stratégie<select
          bind:value={strategy}
          onchange={(e) => {
            const id = e.currentTarget.value;
            strategy = id;
            guard(() => choose(id));
          }}
        >
          {#each strategies as s}<option value={s.id}>{s.name}</option>{/each}
        </select>
      </label>
      <label>
        Version<select
          bind:value={version}
          onchange={(e) => {
            version = e.currentTarget.value;
            defaults();
          }}
        >
          {#each versions as v, i}<option value={v.id}>
              v{versions.length - i} · {short(v.id)}
              {v.comment}
            </option>{/each}
        </select>
      </label>
    </div>
    {#if selected}
      <small>
        {selected.manifest.instruments.join(", ")} · {selected.manifest
          .timeframe} · Capital partagé en {currency} · {short(
          selected.source_hash,
        )}
      </small>
      <div class="fields">
        <label>
          Début UTC<input type="datetime-local" bind:value={from} />
        </label>
        <label>
          Fin UTC exclue<input type="datetime-local" bind:value={to} />
        </label>
        <label>
          Préchauffage (bougies)<input
            type="number"
            min="1"
            max="200"
            bind:value={warmup}
          />
        </label>
        <label>Graine<input type="number" min="0" bind:value={seed} /></label>
      </div>
      <div class="fields">
        {#each ["capital", "max_order", "max_exposure", "max_loss"] as k}<label>
            {labels[k]} ({currency})<input bind:value={risk[k]} />
          </label>{/each}
      </div>
      <details>
        <summary>Risque, frais et paramètres Python</summary>
        <div class="fields">
          {#each Object.keys(labels).slice(4) as k}<label>
              {labels[k]}<input bind:value={risk[k]} />
            </label>{/each}
        </div>
        <label>
          Paramètres JSON<textarea rows="4" bind:value={parameters}></textarea>
        </label>
      </details>
      <div class="tools">
        <input id="benchmark" type="checkbox" bind:checked={benchmark} /><label
          for="benchmark"
        >
          Comparer à l’achat-conservation
        </label>
      </div>
      <p>
        5 000 clôtures au maximum, toutes paires confondues, hors préchauffage.
      </p>
      <div class="tools">
        <button disabled={!venue} onclick={preflight}>
          Vérifier le préflight
        </button>
        <button class="primary" disabled={!current} onclick={launch}>
          {plan ? "Mettre à jour et lancer" : "Lancer le backtest"}
        </button>
      </div>
    {/if}
  </fieldset>
  {#if busy}<p>Vérification en cours…</p>{/if}
  {#if error}<p role="alert">{error}</p>
    <a href="/data">
      Vérifier la couverture et importer les données dans Data
    </a>{/if}
  {#if gap && signature === fingerprint}
    <p>
      {gap.instrument} · {gap.received}/{gap.expected} bougies · {gap.gaps} plage(s)
      manquante(s), préchauffage compris.
    </p>
    <p>
      Premier trou UTC · {utc(gap.window.from_ms)} → {utc(gap.window.to_ms)}
    </p>
    <button
      disabled={busy}
      onclick={() => {
        if (gap) fillGap(gap.window);
      }}
    >
      Importer cette plage publique
    </button>
  {/if}
  {#if job}<p>
      Import {job.status} · {job.received}/{job.expected}
      {job.error ?? ""}
    </p>
    {#if job.status === "RUNNING"}<button
        onclick={() => {
          if (job)
            send("jobs/" + job.id + "/cancel", {}).catch(
              (e) => (error = String(e)),
            );
        }}
      >
        Annuler l’import
      </button>{/if}
  {/if}
  {#if current}<h3>
      Prêt · {current.snapshot.total} clôtures · {pairs(current.snapshot)}
    </h3>
    <small>Snapshot · {current.snapshot_hash}</small>
    {#if current.volumes}<p>
        Volume disponible · {Object.entries(current.volumes.markets)
          .map(
            ([pair, v]) => pair + " " + v.volume_base + " / " + v.volume_quote,
          )
          .join(" · ")}
      </p>{/if}
    {#each current.warnings as w}<p>{w}</p>{/each}
  {/if}
</section>

<style>
  fieldset {
    border: 0;
    padding: 0;
    margin: 0;
    min-width: 0;
  }
</style>
