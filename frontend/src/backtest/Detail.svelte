<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "../api";
  import { send } from "../strategies/api";
  import {
    type Run,
    type Entry,
    percent,
    running,
    pairs,
    short,
  } from "./types";
  import Charts from "./Charts.svelte";
  let { id }: { id: string } = $props();
  const path = $derived("runs/" + encodeURIComponent(id));
  let row = $state<Run>(),
    error = $state(""),
    busy = $state(false),
    loading = $state(false),
    kind = $state("events"),
    items = $state<Entry[]>([]),
    next = $state<number | null>(null),
    offsets = $state([0]);
  const metrics = $derived(row?.metrics);
  const columns = $derived(
    Array.from(new Set(items.flatMap((e) => Object.keys(e.payload)))),
  );
  const tabs: Record<string, string> = {
    events: "Journal",
    signals: "Intentions",
    risk: "Risque",
    orders: "Ordres",
    fills: "Exécutions",
    ledger: "Ledger",
    trades: "Trades FIFO",
    equity: "Capital",
  };
  async function page(key: string, history: number[]) {
    busy = true;
    error = "";
    try {
      const result = await api<{ items: Entry[]; next: number | null }>(
        path + "/" + key + "?limit=50&after=" + history.at(-1),
      );
      items = result.items;
      next = result.next;
      kind = key;
      offsets = history;
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
  async function load() {
    if (loading) return;
    loading = true;
    try {
      const updated = await api<Run>(path);
      const changed = row?.status !== updated.status;
      row = updated;
      if (changed && updated.status === "COMPLETED") await page("events", [0]);
    } catch (e) {
      error = String(e);
    } finally {
      loading = false;
    }
  }
  onMount(() => {
    load();
    const t = setInterval(() => {
      if (row && running(row) && !busy) load();
    }, 800);
    return () => clearInterval(t);
  });
  async function command(action: string) {
    if (
      action === "CANCEL" &&
      !confirm("Annuler ce backtest sans publier de résultat partiel ?")
    )
      return;
    busy = true;
    error = "";
    try {
      if (action === "REPLAY") {
        const replay = await send(path + "/replay", {
          snapshot_hash: row?.snapshot_hash,
        });
        location.assign("/backtest/" + replay.id);
      } else {
        await send(path + "/commands", { action });
        await load();
      }
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
  async function download() {
    try {
      const data = await api(path + "/export");
      const a = document.createElement("a");
      a.href = URL.createObjectURL(
        new Blob([JSON.stringify(data)], { type: "application/json" }),
      );
      a.download = "backtest-" + id + ".json";
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 2000);
    } catch (e) {
      error = String(e);
    }
  }
  function cell(v: unknown) {
    return v == null
      ? "—"
      : typeof v === "object"
        ? JSON.stringify(v)
        : String(v);
  }
</script>

<a href="/backtest">← Retour aux backtests</a>
{#if error}<p role="alert">{error}</p>{/if}
{#if row}
  <section>
    <div class="tools">
      <h2>{pairs(row.snapshot)} · {row.snapshot.plan.timeframe}</h2>
      <strong>{row.status}</strong>
    </div>
    <p>
      {row.snapshot.plan.venue} · {new Date(
        row.snapshot.plan.from_ms,
      ).toISOString()} → {new Date(row.snapshot.plan.to_ms).toISOString()} · {row.actor}
    </p>
    <a href={"/strategies/" + row.snapshot.plan.strategy_id}>
      Stratégie · version {short(row.snapshot.plan.version_id)}
    </a>
    <small>Run · {id}</small>
    <progress value={row.processed} max={row.total}></progress>
    <p>
      {row.processed} / {row.total} clôtures traitées {metrics?.stop_reason ??
        ""}
    </p>
    {#if row.error}<p role="alert">{row.error}</p>{/if}
    {#if row.error_details}<details>
        <summary>Détail de l'erreur</summary>
        <pre>{JSON.stringify(row.error_details, null, 2)}</pre>
      </details>{/if}
    {#if running(row)}
      <button
        disabled={busy}
        onclick={() => command(row?.status === "PAUSED" ? "RESUME" : "PAUSE")}
      >
        {row.status === "PAUSED" ? "Reprendre" : "Pause"}
      </button>
      <button disabled={busy} onclick={() => command("CANCEL")}>Annuler</button>
    {:else}
      <button disabled={busy} onclick={() => command("REPLAY")}>
        Rejouer le snapshot
      </button>
      {#if metrics}<button onclick={download}>Exporter en JSON</button>{/if}
    {/if}
    <details>
      <summary>Hypothèses figées et empreintes</summary><small>
        Snapshot · {row.snapshot_hash}
      </small><small>Résultat · {row.result_hash ?? "—"}</small>
      <pre>{JSON.stringify(
          { snapshot: row.snapshot, timing: row.timing },
          null,
          2,
        )}</pre>
    </details>
  </section>
  {#if metrics}
    <section>
      <h2>Résultats · {metrics.currency}</h2>
      <div class="fields">
        {#each [["Capital final", metrics.equity], ["Rendement", percent(metrics.return)], ["Drawdown maximal", percent(metrics.max_drawdown)], ["Liquidités", metrics.cash], ["PnL net", metrics.pnl], ["Réalisé FIFO", metrics.realized], ["Latent", metrics.unrealized], ["Frais", metrics.fees], ["Trades clôturés", metrics.trades], ["Taux de réussite", percent(metrics.win_rate)], ["Facteur de profit", metrics.profit_factor ?? "—"], ["Volume négocié", metrics.turnover], ["Temps exposé", percent(metrics.exposure_fraction)], ["Espérance par vente", metrics.expectancy ?? "—"], ["Durée moyenne (min)", metrics.average_duration_ms === null ? "—" : (Number(metrics.average_duration_ms) / 60000).toFixed(2)], ["Sharpe", metrics.sharpe ?? "—"], ["Sortino", metrics.sortino ?? "—"], ["CAGR", metrics.cagr ?? "—"], ["Calmar", metrics.calmar ?? "—"], ["Recovery factor", metrics.recovery_factor ?? "—"], ["Payoff ratio", metrics.payoff_ratio ?? "—"], ["Série gagnante max", metrics.max_winning_streak], ["Série perdante max", metrics.max_losing_streak], ["Drawdown max (ms)", metrics.max_drawdown_ms], ["Récupération max (ms)", metrics.max_recovery_ms ?? "—"], ["Temps exposé (ms)", metrics.exposure_ms], ["Achat-conservation", metrics.benchmark ? percent(metrics.benchmark.return) : metrics.benchmark_reason]] as stat}
          <div class="stat">
            <small>{stat[0]}</small><strong>{stat[1]}</strong>
          </div>
        {/each}
      </div>
      <p>
        Une vente compte pour un trade. Les résultats nuls ne sont pas des
        gains. Sharpe et Sortino annualisés sur 365 jours, taux nul, dès 30
        clôtures. Un tiret indique une mesure indisponible. La simulation ne
        modélise pas les exécutions partielles.
      </p>
      <Charts {path} />
    </section>
    <section>
      <div class="tools">
        {#each Object.entries(tabs) as [key, label]}<button
            disabled={busy}
            aria-pressed={kind === key}
            onclick={() => page(key, [0])}
          >
            {label}
          </button>{/each}
      </div>
      {#if items.length}
        <div class="scroll">
          <table>
            <thead>
              <tr>
                <th>N°</th><th>UTC</th><th>Type</th>{#if kind === "events"}<th>
                    Détail
                  </th>{:else}{#each columns as k}<th>{k}</th>{/each}{/if}
              </tr>
            </thead>
            <tbody>
              {#each items as item}
                <tr>
                  <td>{item.seq}</td><td>
                    {new Date(item.timestamp_ms).toISOString()}
                  </td><td>{item.type}</td>{#if kind === "events"}<td>
                      {cell(item.payload)}
                    </td>{:else}{#each columns as k}<td>
                        {cell(item.payload[k])}
                      </td>{/each}{/if}
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
        <button
          disabled={busy || offsets.length === 1}
          onclick={() => page(kind, offsets.slice(0, -1))}
        >
          Précédent
        </button>
        <button
          disabled={busy || next == null}
          onclick={() => {
            if (next != null) page(kind, [...offsets, next]);
          }}
        >
          Suivant
        </button>
      {:else}<p>Aucun événement de ce type.</p>{/if}
    </section>
  {/if}
{/if}

<style>
  button[aria-pressed="true"] {
    background: var(--accent);
    color: var(--bg);
  }
</style>
