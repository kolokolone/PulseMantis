<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { pages, send, type Strategy, type Version } from "../strategies/api";
  import { defaults, labels } from "../risk";
  import type { Balance, Row } from "./types";
  import { short, when } from "./types";
  let {
    balances,
    plan,
    copy,
    close,
  }: { balances: Balance[]; plan?: Row; copy: boolean; close: () => void } =
    $props();
  type Published = Version & {
    manifest: { instruments: string[]; history: number; timeframe: string };
  };
  const initial = untrack(() => plan?.body.config);
  let name = $state(
    untrack(() => (plan ? plan.body.name + (copy ? " · copie" : "") : "")),
  );
  let wallet = $state(
    untrack(() => plan?.wallet || balances[0]?.wallet.id || ""),
  );
  let strategies = $state<Strategy[]>([]),
    versions = $state<Published[]>([]);
  let strategy = $state(initial?.strategy_id ?? ""),
    version = $state(initial?.version_id ?? "");
  let params = $state(""),
    warmup = $state(3),
    seed = $state(initial?.seed ?? 42),
    risk = $state({ ...defaults, ...initial?.risk });
  let busy = $state(false),
    error = $state(""),
    proof = $state(""),
    feed = $state(0);
  const w = $derived(balances.find((b) => b.wallet.id === wallet)?.wallet);
  const selected = $derived(versions.find((v) => v.id === version));
  const signature = $derived(
    JSON.stringify([
      name,
      wallet,
      strategy,
      version,
      params,
      warmup,
      seed,
      risk,
    ]),
  );
  function select() {
    if (!selected) return;
    params = JSON.stringify(selected.parameters, null, 2);
    warmup = Math.max(
      selected.manifest.history,
      ...selected.manifest.indicators.map((i) => i.period),
    );
  }
  async function load(first = false) {
    error = "";
    busy = true;
    try {
      if (first) {
        strategies = (await pages<Strategy>("strategies")).filter(
          (s) => !s.archived && s.versions,
        );
        strategy ||= strategies[0]?.id ?? "";
      }
      versions = strategy
        ? await pages<Published>("strategies/" + strategy + "/versions")
        : [];
      version =
        (first && initial?.version_id) ||
        strategies.find((s) => s.id === strategy)?.active_version ||
        versions[0]?.id ||
        "";
      select();
      if (first && initial) {
        params = JSON.stringify(initial.parameters, null, 2);
        warmup = initial.warmup;
      }
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
  onMount(() => {
    void load(true);
  });
  async function submit(save: boolean) {
    if (!selected || !w || busy) return;
    busy = true;
    error = "";
    try {
      const before = signature;
      const config = {
        mode: "PAPER",
        strategy_id: strategy,
        version_id: version,
        timeframe: selected.manifest.timeframe,
        venue: w.venue,
        currency: w.currency,
        parameters: JSON.parse(params),
        warmup,
        seed,
        risk: {
          ...risk,
          max_open: Number(risk.max_open),
          max_per_hour: Number(risk.max_per_hour),
        },
      };
      const body = { name, wallet, config };
      if (!save) {
        proof = "";
        const check = await send("paper/preflight", body);
        feed = check.feed_ms;
        proof = before;
      } else if (before === proof) {
        if (plan && !copy)
          await send(
            "paper/plans/" + plan.id,
            { ...body, expected_revision: plan.revision },
            "PATCH",
          );
        else await send("paper/plans", body);
        close();
      }
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<section>
  <div class="tools">
    <h2>{plan && !copy ? "Modifier le plan" : "Nouveau plan PAPER"}</h2>
    <button onclick={close}>Fermer</button>
  </div>
  <p>
    Activer le suivi continu de chaque paire dans <a href="/data">Data</a> et
    importer au moins {warmup + 1} bougies clôturées. Les paires et l’intervalle sont
    fixés par la version publiée.
  </p>
  {#if !balances.length}<a href="/wallet">
      Créer un portefeuille PAPER
    </a>{:else if !strategies.length && !busy}<a href="/strategies">
      Publier une stratégie
    </a>{:else}
    <div class="fields">
      <label>Nom du plan<input bind:value={name} maxlength="96" /></label>
      <label>
        Portefeuille<select bind:value={wallet} disabled={!!plan && !copy}>
          {#each balances as b}<option value={b.wallet.id}>
              {b.wallet.venue} · {b.wallet.free}
              {b.wallet.currency} libres
            </option>{/each}
        </select>
      </label>
      <label>
        Stratégie<select
          bind:value={strategy}
          disabled={busy}
          onchange={() => void load()}
        >
          {#each strategies as s}<option value={s.id}>{s.name}</option>{/each}
        </select>
      </label>
      <label>
        Version publiée<select bind:value={version} onchange={select}>
          {#each versions as v}<option value={v.id}>
              {short(v.id)} · {v.comment}
            </option>{/each}
        </select>
      </label>
      <label>
        Préchauffage<input
          type="number"
          min="1"
          max="200"
          bind:value={warmup}
        />
      </label>
      <label>Graine<input type="number" min="0" bind:value={seed} /></label>
    </div>
    {#if selected}<p>
        {selected.manifest.instruments.join(", ")} · {selected.manifest
          .timeframe} · {w?.currency} · enveloppe commune
      </p>{/if}
    <label>
      Paramètres JSON<textarea rows="3" bind:value={params}></textarea>
    </label>
    <div class="fields">
      {#each Object.keys(labels) as k}<label>
          {labels[k]}<input bind:value={risk[k]} />
        </label>{/each}
    </div>
    <p>
      Marché à l’ouverture suivante. Une limite expire après une bougie. Pas de
      remplissage partiel. Arrêt des décisions aux seuils de perte et de
      drawdown.
    </p>
    <button
      disabled={busy || !selected || !name.trim()}
      onclick={() => submit(false)}
    >
      Vérifier le plan
    </button>
    {#if proof === signature}<p>Prêt · flux public reçu le {when(feed)}</p>
      <button class="primary" disabled={busy} onclick={() => submit(true)}>
        Enregistrer le plan
      </button>{/if}
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
</section>
