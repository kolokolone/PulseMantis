<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "../api";
  import { pages, send } from "../strategies/api";
  import { type Balance, type Row, short, when } from "./types";
  import Editor from "./Editor.svelte";
  import Terminal from "./Terminal.svelte";
  import "../backtest/style.css";
  let { page }: { page: string } = $props();
  const id = location.pathname.split("/")[2];
  let rows = $state.raw<Row[]>([]),
    plans = $state.raw<Row[]>([]),
    reports = $state.raw<Row[]>([]),
    balances = $state.raw<Balance[]>([]),
    venues = $state<string[]>([]);
  let venue = $state(""),
    capital = $state("10000"),
    currency = $state("EUR"),
    error = $state(""),
    busy = $state(false),
    loading = false;
  let editing = $state(false),
    edit = $state<Row>(),
    copy = $state(false);
  async function load() {
    if (loading) return;
    loading = true;
    try {
      if (page === "settings" || page === "data") {
        reports = await pages<Row>(
          "paper/" + (page === "settings" ? "proposals" : "checks"),
        );
        return;
      }
      if (id) {
        rows = [await api<Row>("paper/runs/" + id)];
        return;
      }
      balances = await pages<Balance>("paper/wallets");
      rows = await pages<Row>("paper/runs");
      if (page === "live") plans = await pages<Row>("paper/plans");
      if (page === "wallet") {
        const list = await api<
          {
            state: string;
            descriptor: { venue_id: string; modes: string[] };
          }[]
        >("exchanges");
        venues = list
          .filter(
            (x) =>
              x.state === "ENABLED" && x.descriptor.modes.includes("PAPER"),
          )
          .map((x) => x.descriptor.venue_id);
        venue ||= venues[0] ?? "";
      }
    } catch (e) {
      error = String(e);
    } finally {
      loading = false;
    }
  }
  onMount(() => {
    void load();
    const timer = setInterval(() => {
      if (!busy && !document.hidden) void load();
    }, 5000);
    return () => clearInterval(timer);
  });
  async function submit(
    path: string,
    body: object,
    confirmText = "",
    method = "POST",
  ) {
    if (busy || (confirmText && !confirm(confirmText))) return;
    busy = true;
    error = "";
    try {
      const response = await send("paper/" + path, body, method);
      if (path.endsWith("/start")) location.assign("/live/" + response.id);
      else if (path === "checks") location.assign("/data");
      else await load();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
  function configure(row?: Row, duplicate = false) {
    editing = true;
    edit = row;
    copy = duplicate;
    window.scrollTo(0, 0);
  }
  function control(r: Row, action: string, msg = "") {
    void submit(
      "runs/" + r.id + "/commands",
      { action, expected_revision: r.revision },
      msg,
    );
  }
</script>

<div class="bt paper">
  {#if error}<p role="alert">{error}</p>{/if}
  {#if page === "settings" || page === "data"}
    <section>
      <h2>
        {page === "settings"
          ? "Propositions PAPER"
          : "Contrôles d’intégrité PAPER"}
      </h2>
      {#if reports.length === 0}<p>
          Aucun rapport. {page === "data"
            ? "Ouvrir un run PAPER pour vérifier le journal et les soldes."
            : ""}
        </p>{/if}
      {#each reports as r}
        <details>
          <summary>
            {when(r.updated_ms)} · {r.body.status} · {r.body.actor}
          </summary>
          <pre>{JSON.stringify(r.body, null, 2)}</pre>
          {#if page === "settings" && r.body.status === "PENDING_REVIEW"}
            {#each [true, false] as approve}<button
                disabled={busy}
                onclick={() =>
                  submit(
                    "proposals/" + r.id + "/decision",
                    { approve, expected_revision: r.revision },
                    approve
                      ? "Appliquer la modification au modèle uniquement ? Les runs actifs resteront inchangés."
                      : "Refuser cette proposition ?",
                  )}
              >
                {approve ? "Approuver" : "Refuser"}
              </button>{/each}
          {/if}
        </details>
      {/each}
    </section>
  {:else}
    <div class="tools">
      <strong class="badge">PAPER · Simulation locale</strong><small>
        Marché spot public · Aucun ordre externe
      </small><a href="/live">Plans</a><a href="/wallet">Portefeuilles</a><a
        href="/backtest"
      >
        Backtests
      </a>
    </div>
    {#if page === "live" && !id}
      {#if editing}{#key (edit?.id ?? "new") + copy}<Editor
            {balances}
            plan={edit}
            {copy}
            close={() => {
              editing = false;
              void load();
            }}
          />{/key}{/if}
      <section>
        <div class="tools">
          <h2>Plans</h2>
          <button class="primary" onclick={() => configure()}>
            Nouveau plan
          </button>
        </div>
        {#if !balances.length}<p>
            Commencer par <a href="/wallet">créer un portefeuille virtuel</a>.
          </p>{/if}
        {#each plans as p}
          <article>
            <div class="tools">
              <strong>{p.body.name}</strong><small>
                {p.body.config.venue} · {Object.keys(p.body.model.markets).join(
                  ", ",
                )} · {p.body.config.timeframe} · r{p.revision} · {p.body.status}
              </small>
            </div>
            <p>
              {p.body.config.risk.capital}
              {p.body.config.currency} · version {short(
                p.body.config.version_id,
              )} · {p.body.author}
            </p>
            {#if p.body.status === "READY"}
              <button
                class="primary"
                disabled={busy ||
                  rows.some(
                    (r) =>
                      r.body.plan_id === p.id && r.body.status !== "STOPPED",
                  )}
                onclick={() =>
                  submit(
                    "plans/" + p.id + "/start",
                    { expected_revision: p.revision },
                    "Réserver " +
                      p.body.config.risk.capital +
                      " " +
                      p.body.config.currency +
                      " virtuels et démarrer " +
                      p.body.name +
                      " ?",
                  )}
              >
                Démarrer
              </button>
              <button onclick={() => configure(p)}>Modifier</button>
              <button
                disabled={busy}
                onclick={() =>
                  submit(
                    "plans/" + p.id,
                    { archive: true, expected_revision: p.revision },
                    "Archiver le modèle sans arrêter ses runs ?",
                    "PATCH",
                  )}
              >
                Archiver
              </button>
            {/if}
            <button onclick={() => configure(p, true)}>Dupliquer</button>
          </article>{/each}
      </section>
    {/if}
    {#if page === "wallet" && !id}<section>
        <h2>Créer un portefeuille PAPER</h2>
        {#if venues.length}
          <div class="fields">
            <label>
              Plateforme<select bind:value={venue}>
                {#each venues as v}<option>{v}</option>{/each}
              </select>
            </label>
            <label>
              Devise de cotation<input bind:value={currency} maxlength="16" />
            </label><label>Capital virtuel<input bind:value={capital} /></label>
          </div>
          <button
            class="primary"
            disabled={busy}
            onclick={() =>
              submit(
                "wallets",
                { venue, currency, capital },
                "Créer une enveloppe unique de " +
                  capital +
                  " " +
                  currency +
                  " virtuels sur " +
                  venue +
                  " ?",
              )}
          >
            Créer le portefeuille
          </button>
        {:else}<a href="/settings">Activer une plateforme publique</a>{/if}
      </section>{/if}
    {#if !id && page !== "live"}
      {#each balances.map((b) => ({ b, w: b.wallet })) as { b, w }}
        <section>
          <div class="tools">
            <h2>{w.venue} · {w.currency}</h2>
            <strong>
              {w.halted
                ? "ARRÊT D’URGENCE"
                : b.reconciled
                  ? "Soldes réconciliés"
                  : "Écart comptable"}
            </strong>
          </div>
          <div class="fields">
            {#each [["Valorisation", b.equity], ["Non attribué", w.free], ["Capital alloué", b.allocated], ["Réservé aux ordres", b.order_reserved], ["Liquidités disponibles", b.available], ["PnL net", b.pnl], ["Réalisé", b.realized], ["Latent", b.unrealized], ["Frais", b.fees]] as stat}
              <div class="stat">
                <small>{stat[0]}</small><strong>{stat[1]}</strong>
              </div>{/each}
          </div>
          {#each Object.entries(b.positions) as [pair, qty]}<p>
              {pair} · {qty}
            </p>{/each}
          <small>
            FIFO · Dernière clôture par run. Les actifs conservés après arrêt
            restent valorisés au dernier cours du run. Marque la plus ancienne · {when(
              b.oldest_mark_ms ?? 0,
            )}
          </small>
          <button
            class="danger"
            disabled={busy}
            onclick={() =>
              submit(
                "wallets/" + w.id + "/halt",
                { expected_revision: w.revision, halted: !w.halted },
                w.halted
                  ? "Autoriser de nouveaux départs sans redémarrage automatique ?"
                  : "Bloquer ce portefeuille et arrêter tous ses runs PAPER ? Annulation des ordres en attente, actifs conservés.",
              )}
          >
            {w.halted ? "Lever le blocage" : "Arrêt d’urgence"}
          </button>
        </section>
      {/each}{/if}
    {#if !id}<h2>Exécutions PAPER · {rows.length}</h2>{/if}
    {#each rows.map( (r) => ({ r, b: r.body, m: r.body.account }) ) as { r, b, m } (r.id)}
      <section>
        <div class="tools">
          <h2>
            <a href={(page === "wallet" ? "/wallet/" : "/live/") + r.id}>
              {b.name}
            </a>
          </h2>
          <strong class="badge">{b.status}</strong><small>
            {b.config.venue} · {b.config.timeframe} · {Object.keys(
              b.model.markets,
            ).join(", ")}
          </small>
        </div>
        <small>
          {short(r.id)} · modèle r{b.plan_revision} ·
          <a href={"/strategies/" + b.config.strategy_id}>
            Version {short(b.config.version_id)}
          </a>
          · {b.actor}
        </small>
        {#if !r.integrity || b.alert}<p role="alert">
            {!r.integrity ? "CHECKPOINT_INTEGRITY" : b.alert}
          </p>{/if}
        <p>
          Clôture · {when(b.cursor_ms)} · Flux à la décision · {when(b.feed_ms)}
          {#each r.feeds ?? [] as feed}
            <br />Flux public {feed.pair} · <strong>{feed.status}</strong> · {when(
              feed.event_ms ?? 0,
            )}
          {/each}
        </p>
        <div class="fields">
          {#each [["Valorisation " + b.config.currency, m.equity], ["PnL net", m.pnl], ["Frais", m.fees], ["Réservé", m.reserved], ["Ordres ouverts", m.open_orders.length], ["Ventes", m.trades]] as stat}<div
              class="stat"
            >
              <small>{stat[0]}</small><strong>{stat[1]}</strong>
            </div>{/each}
        </div>
        {#if b.status !== "STOPPED"}
          <small>
            En pause, les ordres déjà ouverts restent suivis. La reprise ignore
            les signaux manqués.
          </small>
          {#if b.status === "RUNNING"}<button
              disabled={busy}
              onclick={() => control(r, "PAUSE")}
            >
              Pause
            </button>{:else}<button
              disabled={busy}
              onclick={() =>
                control(
                  r,
                  "RESUME",
                  "Revérifier les données et reprendre les décisions PAPER ?",
                )}
            >
              Reprendre
            </button>{/if}
          <button
            disabled={busy || !m.open_orders.length}
            onclick={() =>
              control(r, "CANCEL_ORDERS", "Annuler les ordres en attente ?")}
          >
            Annuler les ordres
          </button>
          <button
            class="danger"
            disabled={busy}
            onclick={() =>
              control(
                r,
                "STOP",
                "Arrêter le run, annuler les ordres et libérer les liquidités sans vendre les actifs ?",
              )}
          >
            Arrêter
          </button>
        {/if}
        {#if id}
          <button
            disabled={busy}
            onclick={() => submit("checks", { run_id: r.id })}
          >
            Vérifier l’intégrité
          </button>
          <details>
            <summary>Allocation, lots FIFO et ordres ouverts</summary>
            <p>
              Disponible {m.available} · Réservé {m.reserved} · PnL réalisé {m.realized}
              · Latent {m.unrealized}
              {b.config.currency}
            </p>
            {#if Object.values(m.lots).some((lots) => lots.length)}
              <div class="scroll">
                <table>
                  <thead>
                    <tr>
                      <th>Instrument</th><th>Ouverture</th><th>Quantité</th><th>
                        Coût en {b.config.currency}
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {#each Object.entries(m.lots) as [pair, lots]}
                      {#each lots as lot}
                        <tr>
                          <td>{pair}</td><td>{when(lot.opened_ms)}</td><td>
                            {lot.qty}
                          </td><td>{lot.cost}</td>
                        </tr>
                      {/each}
                    {/each}
                  </tbody>
                </table>
              </div>
            {:else}<p>Aucun lot détenu.</p>{/if}
            {#if m.open_orders.length}<pre>{JSON.stringify(
                  m.open_orders,
                  null,
                  2,
                )}</pre>{/if}
          </details>
          <details>
            <summary>Hypothèses figées et provenance</summary>
            <pre>{JSON.stringify(b.model, null, 2)}</pre>
          </details>
          <Terminal row={r} refresh={load} />
        {/if}
      </section>{/each}
  {/if}
</div>

<style>
  .paper {
    overflow-wrap: anywhere;
  }
  .badge {
    color: var(--accent);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 5px 9px;
    font-size: 13px;
  }
  .danger {
    color: #e2716f;
  }
  article {
    border-top: 1px solid var(--line);
    padding: 14px 0;
  }
</style>
