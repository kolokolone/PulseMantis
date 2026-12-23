<script lang="ts">
  import { onMount } from "svelte";
  import { pages, send, type Strategy, type Draft } from "./api";
  const id = location.pathname.split("/")[2];
  let rows = $state<Strategy[]>([]),
    name = $state(""),
    search = $state(""),
    sort = $state("name"),
    error = $state(""),
    busy = $state(false);
  let list = $derived(
    rows
      .filter((s) =>
        (s.name + " " + s.description + " " + s.author)
          .toLowerCase()
          .includes(search.toLowerCase()),
      )
      .sort(
        (a, b) =>
          a.archived - b.archived ||
          b.favorite - a.favorite ||
          (sort === "name"
            ? a.name.localeCompare(b.name)
            : b.updated_ms - a.updated_ms),
      ),
  );
  onMount(() => {
    if (!id)
      pages<Strategy>("strategies")
        .then((v) => (rows = v))
        .catch((e) => (error = String(e)));
  });
  async function create() {
    busy = true;
    try {
      const [template] = await pages<Draft>("strategies/templates");
      const created = await send("strategies", { name, ...template });
      location.assign("/strategies/" + created.id);
    } catch (e) {
      error = String(e);
      busy = false;
    }
  }
</script>

{#if id}
  {#await import("./Editor.svelte")}Chargement…{:then module}<module.default
      {id}
    />{:catch e}<p role="alert">{String(e)}</p>{/await}
{:else}
  <section>
    <h2>Nouvelle stratégie Python</h2>
    <p>
      Modèle de moyenne mobile • SDK 1 • Test synthétique sans ordre externe
    </p>
    <input
      aria-label="Nom de la stratégie"
      placeholder="Nom de la stratégie"
      maxlength="100"
      bind:value={name}
    />
    <button disabled={!name.trim() || busy} onclick={create}>
      Créer depuis le modèle
    </button>
  </section>
  <section>
    <h2>Bibliothèque · {rows.length}</h2>
    <input
      aria-label="Rechercher"
      placeholder="Nom, description, auteur"
      bind:value={search}
    />
    <select aria-label="Tri" bind:value={sort}>
      <option value="name">Nom</option><option value="date">
        Modification récente
      </option>
    </select>
    {#each list as s}
      <article>
        <a href={"/strategies/" + s.id}>
          {s.favorite ? "★ " : ""}{s.name}
          {s.archived ? "· Archivée" : ""}
        </a>
        {s.description}
        <p>
          Python · {s.versions} version(s) · {s.validation?.valid
            ? "Validé"
            : s.validation
              ? "Invalide"
              : "À valider"} · {new Date(s.updated_ms).toLocaleString()} · {s.author}
        </p>
        <p>
          {s.active_version
            ? "Référence " + s.active_version
            : "Sans référence"} · Aucun run
        </p>
      </article>
    {/each}
  </section>
{/if}
{#if error}<p role="alert">{error}</p>{/if}

<style>
  input,
  select {
    background: var(--bg);
    color: inherit;
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 10px;
    max-width: 100%;
    margin: 8px 4px 8px 0;
  }
</style>
