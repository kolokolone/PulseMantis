<script lang="ts">
  import { onMount } from "svelte";
  import {
    Activity,
    LayoutDashboard,
    Radio,
    CodeXml,
    History,
    Wallet,
    Database,
    Settings,
    PanelLeft,
    Sun,
    Moon,
    ShieldOff,
    Server,
    ArrowUpRight,
  } from "@lucide/svelte";
  import { api, type Health } from "./api";
  import Market from "./Market.svelte";
  import IndicatorProfile from "./IndicatorProfile.svelte";
  import Strategies from "./strategies/Strategies.svelte";
  import Agents from "./Agents.svelte";
  const pages = [
    ["", "Dashboard", LayoutDashboard, ""],
    ["live", "Live", Radio, "Le suivi des plans nécessite le moteur PAPER."],
    ["strategies", "Strategies", CodeXml, ""],
    ["backtest", "Backtest", History, ""],
    [
      "wallet",
      "Wallet",
      Wallet,
      "La comptabilité des portefeuilles est indisponible.",
    ],
    ["data", "Data", Database, ""],
    ["settings", "Settings", Settings, ""],
  ] as const;
  const current = pages.find((p) => p[0] === location.pathname.split("/")[1])!;
  let light = $state(localStorage.theme === "light"),
    compact = $state(localStorage.compact === "true");
  let health = $state<Health>(),
    ms = $state(0),
    version = $state(""),
    failure = $state("");
  async function refresh() {
    const start = performance.now();
    try {
      health = await api<Health>("health");
      ms = Math.round(performance.now() - start);
      if (!version)
        version = (await api<{ version: string }>("version")).version;
    } catch (e) {
      health = undefined;
      failure = String(e);
    }
  }
  onMount(() => {
    refresh();
    const timer = setInterval(refresh, 6000);
    return () => clearInterval(timer);
  });
</script>

<div class={["shell", { light, compact }]}>
  <aside>
    <strong>
      <Activity size={28} /><span>PulseMantis</span>{#if version}<span
          class="version"
        >
          v{version}
        </span>{/if}
    </strong>
    <nav>
      {#each pages as [path, name, Icon]}<a
          href={"/" + path}
          aria-label={name}
          aria-current={current[0] === path ? "page" : undefined}
        >
          <Icon size={18} /><span>{name}</span>
        </a>{/each}
    </nav>
    <button
      aria-label="Réduire le menu"
      onclick={() => {
        compact = !compact;
        localStorage.compact = String(compact);
      }}
    >
      <PanelLeft size={18} /><span>Réduire</span>
    </button>
  </aside>
  <div class="content">
    <header>
      <Server size={16} />
      {health?.ready ? "En ligne" : health ? "Dégradé" : "Connexion…"}
      {health ? ms + " ms" : ""}<b>
        <ShieldOff size={16} /> LIVE désactivé
      </b><button
        aria-label="Thème"
        onclick={() => {
          light = !light;
          localStorage.theme = light ? "light" : "dark";
        }}
      >
        {#if light}<Moon size={18} />{:else}<Sun size={18} />{/if}
      </button>
    </header>
    <main>
      <h1>{current[1]}</h1>
      {#if failure}<p role="alert">{failure}</p>{/if}
      {#if current[3]}<section>
          <h2>Fonction indisponible</h2>
          <p>{current[3]}</p>
        </section>{/if}
      {#if ["", "settings", "data"].includes(current[0])}
        <div class="grid">
          {#each [["Serveur", health ? health.uptime_s + " s" : "—", Server], ["Base applicative", health ? (health.app ? "Disponible" : "Erreur") : "—", Database], ["Base de marché", health ? (health.market ? "Disponible" : "Erreur") : "—", Database]] as const as [label, value, Icon]}
            <section>
              <small><Icon size={16} />{label}</small>
              <h2>{value}</h2>
            </section>
          {/each}
        </div>
        {#if health}<p>
            Dernier contrôle · {new Date(health.timestamp_ms).toISOString()}
          </p>{/if}
      {/if}
      {#if current[0] === "settings"}<Market settings /><IndicatorProfile
        /><Agents />
      {:else if current[0] === "strategies"}<Strategies />
      {:else if current[0] === "backtest"}
        {#await import("./backtest/Backtest.svelte")}Chargement…{:then module}<module.default
          />{:catch e}<p role="alert">{String(e)}</p>{/await}
      {:else if current[0] === "data"}<Market />
      {:else if !current[0]}
        <section>
          <h2>État du trading</h2>
          <p>
            Aucun compte connecté. L’exécution de trading est indisponible. Les
            données de marché publiques sont accessibles depuis Data.
          </p>
          <a href="/settings">
            Configurer les plateformes et les agents <ArrowUpRight size={16} />
          </a>
        </section>
      {/if}
    </main>
  </div>
</div>
