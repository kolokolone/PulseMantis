<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "./api";
  import { newKey } from "./id";
  import type { NamedProfile, Profile } from "./history";
  const base = "indicators/profiles";
  let profiles = $state<NamedProfile[]>([]);
  let selected = $state("standard");
  let saved = $state<Profile>();
  let name = $state("");
  let sma = $state(20),
    volume = $state(20),
    bollinger = $state(20),
    deviations = $state(2);
  let busy = $state(false),
    failure = $state(""),
    message = $state("");
  function display(profile: Profile) {
    saved = profile;
    sma = profile.sma_period;
    volume = profile.volume_period;
    bollinger = profile.bollinger_period;
    deviations = profile.bollinger_deviations;
  }
  async function loadProfiles() {
    const result = await api<{ items: NamedProfile[] }>(base);
    profiles = result.items;
    if (!profiles.some((p) => p.id === selected))
      selected = profiles[0]?.id ?? "standard";
  }
  async function load() {
    busy = true;
    failure = "";
    message = "";
    try {
      await loadProfiles();
      display(
        await api<NamedProfile>(base + "/" + encodeURIComponent(selected)),
      );
    } catch {
      failure = "Impossible de charger le profil.";
    } finally {
      busy = false;
    }
  }
  function select(id: string) {
    selected = id;
    message = "";
    failure = "";
    void load();
  }
  onMount(() => {
    void load();
  });
  async function save(
    values: Omit<Profile, "revision">,
    revision: number,
    id = selected,
    success = "Profil enregistré. Les dernières valeurs sont recalculées en arrière-plan.",
  ) {
    const { csrf } = await api<{ csrf: string }>("settings");
    const response = await fetch(
      "/api/v1/" + base + "/" + encodeURIComponent(id),
      {
        method: "PATCH",
        headers: {
          "X-CSRF-Token": csrf,
          "Idempotency-Key": newKey(),
          "Content-Type": "application/json",
        },
        body: JSON.stringify({ revision, ...values }),
        signal: AbortSignal.timeout(6000),
      },
    );
    if (!response.ok) {
      failure =
        response.status === 409
          ? "Profil modifié ailleurs. Rechargez avant de modifier."
          : "Échec de la modification du profil.";
      return false;
    }
    display(await response.json());
    message = success;
    return true;
  }
  async function apply() {
    if (!saved || busy) return;
    busy = true;
    failure = "";
    message = "";
    try {
      if (
        await save(
          {
            sma_period: sma,
            volume_period: volume,
            bollinger_period: bollinger,
            bollinger_deviations: deviations,
          },
          saved.revision,
        )
      )
        await loadProfiles();
    } catch {
      failure = "Réponse indisponible. Rechargez pour vérifier la révision.";
    } finally {
      busy = false;
    }
  }
  async function create() {
    const id = name.trim();
    if (!id || busy) return;
    busy = true;
    failure = "";
    message = "";
    try {
      if (
        await save(
          {
            sma_period: sma,
            volume_period: volume,
            bollinger_period: bollinger,
            bollinger_deviations: deviations,
          },
          0,
          id,
          "Profil créé.",
        )
      ) {
        selected = id;
        name = "";
        await loadProfiles();
      }
    } catch {
      failure = "Réponse indisponible. Rechargez pour vérifier le profil.";
    } finally {
      busy = false;
    }
  }
</script>

<section>
  <h2>Indicateurs · profils</h2>
  <p>
    La période SMA règle aussi les 22 sorties supplémentaires du profil. La
    moyenne des volumes et les bandes de Bollinger ont leurs propres périodes.
    Le calcul continue quand les courbes sont masquées.
  </p>
  {#if profiles.length}
    <label>
      Profil
      <select
        disabled={busy}
        value={selected}
        onchange={(e) => select(e.currentTarget.value)}
      >
        {#each profiles as p}<option value={p.id}>{p.id}</option>{/each}
      </select>
    </label>
  {/if}
  {#if saved}
    <p>
      {selected} · révision {saved.revision} · SMA {saved.sma_period} · volume
      {saved.volume_period} · Bollinger
      {saved.bollinger_period} (±{saved.bollinger_deviations}σ)
    </p>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        void apply();
      }}
    >
      <label>
        Période SMA<input
          type="number"
          min="2"
          max="200"
          step="1"
          required
          bind:value={sma}
          disabled={busy}
        />
      </label>
      <label>
        Période volume moyen<input
          type="number"
          min="2"
          max="200"
          step="1"
          required
          bind:value={volume}
          disabled={busy}
        />
      </label>
      <label>
        Période Bollinger<input
          type="number"
          min="2"
          max="200"
          step="1"
          required
          bind:value={bollinger}
          disabled={busy}
        />
      </label>
      <label>
        Écarts types<input
          type="number"
          min="0.1"
          max="5"
          step="any"
          required
          bind:value={deviations}
          disabled={busy}
        />
      </label>
      <button
        disabled={busy ||
          (sma === saved.sma_period &&
            volume === saved.volume_period &&
            bollinger === saved.bollinger_period &&
            deviations === saved.bollinger_deviations)}
      >
        Appliquer le profil
      </button>
    </form>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        void create();
      }}
    >
      <label>
        Nouveau profil<input
          type="text"
          maxlength="64"
          pattern="[A-Za-z0-9_-]+"
          placeholder="nom-du-profil"
          bind:value={name}
          disabled={busy}
        />
      </label>
      <button disabled={busy || !name.trim()}>Créer le profil</button>
    </form>
  {/if}
  {#if failure}<p role="alert">{failure}</p>
    <button disabled={busy} onclick={load}>Recharger le profil</button>{/if}
  {#if message}<p role="status">{message}</p>{/if}
</section>

<style>
  form {
    display: flex;
    align-items: end;
    gap: 12px;
    flex-wrap: wrap;
  }
  label {
    display: grid;
    gap: 6px;
  }
  input,
  select {
    max-width: 10rem;
    padding: 10px;
    border: 1px solid var(--line);
    border-radius: 7px;
    background: var(--bg);
    color: var(--fg);
  }
</style>
