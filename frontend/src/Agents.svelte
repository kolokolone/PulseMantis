<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "./api";
  type Settings = {
    agent: string | null;
    csrf: string;
    clients: {
      id: string;
      prefix: string;
      scope: string;
      strategy_rights: number;
      backtest_rights: number;
      paper_wallet: string | null;
      paper_rights: number;
      market_read: boolean;
      indicators_read: boolean;
      expires_ms: number;
      revoked: boolean;
      last_seen_ms: number | null;
    }[];
    events: {
      timestamp_ms: number;
      operation: string;
      status: number;
      actor: string | null;
      reason: string | null;
    }[];
  };
  let settings = $state<Settings>(),
    token = $state(""),
    error = $state(""),
    busy = $state(false);
  let wallets = $state<import("./paper/types").Balance[]>([]);
  async function load() {
    wallets = (
      await api<{ items: import("./paper/types").Balance[] }>("paper/wallets")
    ).items;
    settings = await api<Settings>("settings");
  }
  onMount(() => {
    load().catch((e) => (error = String(e)));
  });
  async function change(path: string, message: string) {
    if (!settings || busy || !confirm(message)) return;
    busy = true;
    token = "";
    try {
      token = (await api<{ token?: string }>(path, settings.csrf)).token ?? "";
      await load();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
</script>

{#if error}<p role="alert">{error}</p>{/if}
{#if settings}
  <section>
    <h2>Accès agents</h2>
    <p>REST v1 · {settings.agent ?? "Désactivé"} · MCP désactivé</p>
    <p>
      Lecture système, catalogue public en option · 20 requêtes/s · validité de
      30 jours · autorisations par profil
    </p>
    <button
      disabled={busy}
      onclick={() =>
        change("agents", "Créer un accès system:read pour 30 jours ?")}
    >
      Créer un jeton
    </button>
    <button
      disabled={busy}
      onclick={() =>
        change(
          "agents/market",
          "Autoriser system:read et market:read sur toutes les plateformes activées pendant 30 jours ?",
        )}
    >
      Créer un accès aux données de marché
    </button>
    <button
      disabled={busy}
      onclick={() =>
        change(
          "agents/indicators",
          "Autoriser system:read, market:read et indicators:read sur toutes les plateformes activées pendant 30 jours ?",
        )}
    >
      Créer un accès au marché et aux indicateurs
    </button>
    <h3>Recherche BACKTEST</h3>
    <p>
      Marché et indicateurs en lecture, accès complet aux brouillons et
      validations, création et consultation de ses propres tests virtuels.
    </p>
    <button
      disabled={busy}
      onclick={() =>
        change(
          "agents/research",
          "Autoriser la recherche BACKTEST et la lecture, l’écriture et la validation de toutes les stratégies pour 30 jours ?",
        )}
    >
      Créer un accès Recherche
    </button>
    <h3>Délégation PAPER</h3>
    <p>
      Un portefeuille par jeton. L’observation inclut les sources des
      stratégies, les flux publics et le diagnostic. La proposition et le
      pilotage ajoutent les droits Recherche, dont l’écriture des stratégies.
      Seul le pilotage permet de lancer et arrêter des plans.
    </p>
    {#each wallets as b}<article>
        <strong>{b.wallet.venue} · {b.wallet.currency}</strong>
        {#each [["observe", "Observation"], ["propose", "Recherche et propositions"], ["control", "Recherche et pilotage PAPER"]] as [level, label]}
          <button
            disabled={busy}
            onclick={() =>
              change(
                "agents/paper/" + level + "/" + b.wallet.id,
                "Accorder " +
                  label +
                  " sur " +
                  b.wallet.venue +
                  " · " +
                  b.wallet.currency +
                  " pendant 30 jours ?",
              )}
          >
            {label}
          </button>
        {/each}
      </article>{/each}
    <h3>Accès aux stratégies</h3>
    <p>
      Ces droits couvrent toutes les stratégies, y compris les sources Python.
      Aucun droit de trading ni d’archivage.
    </p>
    {#each [["read", "Lecture"], ["edit", "Lecture et écriture"], ["validate", "Lecture et validation"], ["research", "Lecture, écriture et validation"]] as [level, label]}
      <button
        disabled={busy}
        onclick={() =>
          change(
            "agents/strategies/" + level,
            label + " de toutes les stratégies pendant 30 jours ?",
          )}
      >
        {label}
      </button>
    {/each}
    {#if token}<p>Copiez ce jeton maintenant. Il ne sera plus affiché.</p>
      <code>{token}</code><button onclick={() => (token = "")}>
        Masquer
      </button>{/if}
    {#each settings.clients as c}
      <article>
        {#if c.paper_wallet}<p>
            PAPER · {c.paper_wallet} · {c.paper_rights === 7
              ? "Pilotage"
              : c.paper_rights === 3
                ? "Propositions"
                : "Observation"}
          </p>{/if}
        {c.prefix}… · {c.scope}{c.market_read
          ? " + market:read"
          : ""}{c.indicators_read ? " + indicators:read" : ""}{c.backtest_rights
          ? " + backtests:write + runs:read"
          : ""}{c.strategy_rights & 1
          ? " + strategies:read"
          : ""}{c.strategy_rights & 2
          ? " + strategies:write"
          : ""}{c.strategy_rights & 4 ? " + strategies:validate" : ""} · {c.revoked
          ? "Révoqué"
          : new Date(c.expires_ms).toLocaleString()}
        <p>
          {c.id} · Dernier accès {c.last_seen_ms
            ? new Date(c.last_seen_ms).toLocaleString()
            : "—"}
        </p>
        {#if !c.revoked}<button
            disabled={busy}
            onclick={() =>
              change(
                "agents/" + c.id + "/rotate",
                "Invalider le jeton et le renouveler pour 30 jours ?",
              )}
          >
            Renouveler
          </button>
          <button
            disabled={busy}
            onclick={() =>
              change(
                "agents/" + c.id + "/revoke",
                "Révoquer définitivement cet accès ?",
              )}
          >
            Révoquer
          </button>{/if}
      </article>
    {/each}
  </section>
  <section>
    <h2>Journal des accès</h2>
    <button onclick={() => load().catch((e) => (error = String(e)))}>
      Actualiser
    </button>
    {#each settings.events as e}<article>
        {new Date(e.timestamp_ms).toISOString()} · {e.operation} · {e.status}
        {e.reason ?? ""}
        <p>{e.actor ?? "Non identifié"}</p>
      </article>{/each}
  </section>
{/if}
