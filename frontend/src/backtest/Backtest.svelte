<script lang="ts">
  import { onMount } from "svelte";
  import { pages, send } from "../strategies/api";
  import { type Run, type Plan, short, pairs, percent } from "./types";
  import Setup from "./Setup.svelte";
  import Detail from "./Detail.svelte";
  import "./style.css";
  const id = location.pathname.split("/")[2];
  let rows = $state<Run[]>([]),
    plans = $state<Plan[]>([]),
    chosen = $state<string[]>([]),
    error = $state(""),
    busy = $state(false),
    edit = $state<Plan>();
  let comparison = $state<{
    comparable: boolean;
    differences: string[];
    runs: Run[];
  }>();
  async function load() {
    if (busy) return;
    busy = true;
    error = "";
    try {
      [rows, plans] = await Promise.all([
        pages<Run>("runs"),
        pages<Plan>("plans"),
      ]);
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
  onMount(() => {
    if (!id) load();
  });
  async function compare() {
    try {
      comparison = await send("backtests/compare", { run_ids: chosen });
    } catch (e) {
      error = String(e);
    }
  }
  function configure(p?: Plan) {
    edit = p;
    window.scrollTo(0, 0);
  }
</script>

<div class="bt">
  <small>
    BACKTEST · Capital virtuel · Historique public figé · Aucun ordre externe
  </small>
  {#if id}<Detail {id} />{:else}
    {#key edit?.id}<Setup plan={edit} reset={() => configure()} />{/key}
    {#if error}<p role="alert">{error}</p>{/if}
    <section>
      <div class="tools">
        <h2>Exécutions · {rows.length}</h2>
        <button disabled={busy} onclick={load}>Actualiser</button>
        <button
          disabled={chosen.length < 2 || chosen.length > 8}
          onclick={compare}
        >
          Comparer ({chosen.length})
        </button>
      </div>
      {#if comparison}
        <h3>
          {comparison.comparable
            ? "Hypothèses communes"
            : "Hypothèses différentes · ne pas classer ensemble"}
        </h3>
        <p>Écarts · {comparison.differences.join(", ") || "Aucun"}</p>
        <div class="scroll">
          <table>
            <thead>
              <tr>
                <th>Run</th><th>Version</th><th>Capital final</th><th>
                  Rendement
                </th><th>Drawdown</th><th>Frais</th>
              </tr>
            </thead><tbody>
              {#each comparison.runs as r}{#if r.metrics}<tr>
                    <td><a href={"/backtest/" + r.id}>{short(r.id)}</a></td><td>
                      {short(r.snapshot.plan.version_id)}
                    </td><td>{r.metrics.equity} {r.metrics.currency}</td><td>
                      {percent(r.metrics.return)}
                    </td><td>{percent(r.metrics.max_drawdown)}</td><td>
                      {r.metrics.fees}
                    </td>
                  </tr>{/if}{/each}
            </tbody>
          </table>
        </div>
      {/if}
      {#if rows.length === 0}<p>Aucune exécution enregistrée.</p>{/if}
      {#each rows as row}
        <article>
          <div class="tools">
            <input
              aria-label={"Comparer " + row.id}
              type="checkbox"
              disabled={row.status !== "COMPLETED"}
              value={row.id}
              bind:group={chosen}
              onchange={() => (comparison = undefined)}
            />
            <a href={"/backtest/" + row.id}>
              {short(row.id)} · {pairs(row.snapshot)} · {row.snapshot.plan
                .timeframe}
            </a>
            <span>{row.status} · {row.processed}/{row.total}</span>
            {#if row.metrics}<strong>{percent(row.metrics.return)}</strong>{/if}
          </div>
          <small>
            {new Date(row.created_ms).toLocaleString()} · {row.snapshot.plan
              .venue} · {row.actor} · Version {short(
              row.snapshot.plan.version_id,
            )}
          </small>
        </article>
      {/each}
    </section>
    <section>
      <h2>Plans · {plans.length}</h2>
      {#each plans as plan}
        <article class="tools">
          {short(plan.id)} · r{plan.revision} · {pairs(plan.snapshot)} · {plan
            .snapshot.plan.venue}
          <button onclick={() => configure(plan)}>Modifier le plan</button>
        </article>
      {:else}<p>Le lancement crée un plan réutilisable.</p>{/each}
    </section>
  {/if}
</div>
