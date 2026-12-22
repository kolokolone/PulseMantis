<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "./api";
  import type { Profile } from "./history";
  const path = "indicators/profiles/standard";
  let saved = $state<Profile>(),
    period = $state(20),
    deviations = $state(2);
  let busy = $state(false),
    failure = $state(""),
    message = $state("");
  function display(profile: Profile) {
    saved = profile;
    period = profile.period;
    deviations = profile.deviations;
  }
  async function load() {
    busy = true;
    failure = "";
    message = "";
    try {
      display(await api<Profile>(path));
    } catch {
      failure = "Impossible de charger le profil.";
    } finally {
      busy = false;
    }
  }
  onMount(() => {
    void load();
  });
  async function save() {
    if (!saved || busy) return;
    busy = true;
    failure = "";
    message = "";
    try {
      const { csrf } = await api<{ csrf: string }>("settings");
      const response = await fetch("/api/v1/" + path, {
        method: "PATCH",
        headers: {
          "X-CSRF-Token": csrf,
          "Idempotency-Key": crypto.randomUUID(),
          "Content-Type": "application/json",
        },
        body: JSON.stringify({ revision: saved.revision, period, deviations }),
        signal: AbortSignal.timeout(6000),
      });
      if (!response.ok) {
        failure =
          response.status === 409
            ? "Profil modifié ailleurs. Rechargez avant de modifier."
            : "Échec de la modification du profil.";
        return;
      }
      display(await response.json());
      message =
        "Profil enregistré. Les dernières valeurs sont recalculées en arrière-plan.";
    } catch {
      failure = "Réponse indisponible. Rechargez pour vérifier la révision.";
    } finally {
      busy = false;
    }
  }
</script>

<section>
  <h2>Indicateurs · profil standard</h2>
  <p>
    La SMA, les bandes de Bollinger et le volume moyen utilisent les mêmes
    clôtures consécutives. Le calcul continue quand les courbes sont masquées.
  </p>
  {#if saved}
    <p>
      Révision {saved.revision} · {saved.period} clôtures · bandes ±{saved.deviations}σ
    </p>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <label>
        Période commune<input
          type="number"
          min="2"
          max="200"
          step="1"
          required
          bind:value={period}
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
          (period === saved.period && deviations === saved.deviations)}
      >
        Appliquer le profil
      </button>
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
  input {
    max-width: 10rem;
    padding: 10px;
    border: 1px solid var(--line);
    border-radius: 7px;
    background: var(--bg);
    color: var(--fg);
  }
</style>
