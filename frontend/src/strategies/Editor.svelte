<script lang="ts">
  import { onMount } from "svelte";
  import { diffLines } from "diff";
  import { api } from "../api";
  import {
    pages,
    send,
    type Diagnostic,
    type Strategy,
    type Version,
  } from "./api";
  import Source from "./Source.svelte";
  let { id }: { id: string } = $props();
  const path = $derived("strategies/" + encodeURIComponent(id));
  let row = $state<Strategy>(),
    versions = $state<Version[]>([]),
    selected = $state<Version>(),
    previous = $state<Version>();
  let source = $state(""),
    manifest = $state(""),
    parameters = $state(""),
    comment = $state(""),
    error = $state(""),
    busy = $state(false),
    remote = $state(false),
    editor = $state<Source>(),
    manifestInput = $state<HTMLTextAreaElement>(),
    parametersInput = $state<HTMLTextAreaElement>();
  const s = $derived(row),
    validation = $derived(row?.validation),
    v = $derived(selected);
  const pretty = (v: unknown) => JSON.stringify(v, null, 2);
  let schema = $derived.by((): Record<string, string> | null => {
    try {
      const parsed = JSON.parse(manifest);
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed))
        return null;
      const value = parsed.schema;
      if (!value || typeof value !== "object" || Array.isArray(value))
        return null;
      return Object.keys(value).length ? value : null;
    } catch {
      return null;
    }
  });
  let parsedParameters = $derived.by((): Record<string, unknown> | null => {
    try {
      const parsed = JSON.parse(parameters);
      return parsed && typeof parsed === "object" && !Array.isArray(parsed)
        ? parsed
        : null;
    } catch {
      return null;
    }
  });
  function parameterValue(name: string) {
    const value = parsedParameters?.[name];
    if (value === undefined || value === null) return "";
    return typeof value === "string" || typeof value === "number"
      ? String(value)
      : JSON.stringify(value);
  }
  function updateParameter(name: string, value: unknown) {
    parameters = pretty({ ...(parsedParameters ?? {}), [name]: value });
  }
  function setNumericParameter(name: string, raw: string, integer: boolean) {
    if (raw.trim() === "") {
      updateParameter(name, raw);
      return;
    }
    const value = Number(raw);
    updateParameter(
      name,
      Number.isFinite(value) ? (integer ? Math.trunc(value) : value) : raw,
    );
  }
  function focusField(
    textarea: HTMLTextAreaElement | undefined,
    field: string,
  ) {
    if (!textarea) return;
    const key = field.includes(".")
      ? field.slice(field.lastIndexOf(".") + 1)
      : field;
    textarea.focus();
    const at = textarea.value.indexOf('"' + key + '"');
    if (at >= 0) textarea.setSelectionRange(at, at + key.length + 2);
  }
  function showDiagnostic(d: Diagnostic) {
    if (d.stage === "manifest") {
      const field = d.field ?? "";
      if (field.startsWith("parameters.")) {
        const name = field.slice("parameters.".length);
        const input = [
          ...document.querySelectorAll<HTMLElement>("[data-param]"),
        ].find((el) => el.dataset.param === name);
        if (input) {
          input.focus();
          return;
        }
        focusField(parametersInput, field);
        return;
      }
      if (field === "parameters") {
        parametersInput?.focus();
        return;
      }
      focusField(manifestInput, field);
      return;
    }
    editor?.jump(d.line, d.column);
  }
  let dirty = $derived(
    !!row &&
      (row.draft.source !== source ||
        pretty(row.draft.manifest) !== manifest ||
        pretty(row.draft.parameters) !== parameters),
  );
  const disabled = $derived(busy || dirty || remote);
  let indicators = $derived.by(() => {
    try {
      return (
        JSON.parse(manifest)
          .indicators?.map(
            (i: { name: string; period: number }) =>
              i.name + " (" + i.period + ")",
          )
          .join(", ") || "Aucun"
      );
    } catch {
      return "Manifeste incorrect";
    }
  });
  async function task(fn: () => Promise<void>) {
    if (busy) return;
    busy = true;
    error = "";
    try {
      await fn();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
  async function load() {
    const next = await api<Strategy>(path);
    const history = await pages<Version>(path + "/versions");
    row = next;
    versions = history;
    source = next.draft.source;
    manifest = pretty(next.draft.manifest);
    parameters = pretty(next.draft.parameters);
    remote = false;
    selected = previous = undefined;
  }
  onMount(() => {
    task(load);
    const timer = setInterval(async () => {
      if (!row || busy || remote) return;
      const before = row;
      try {
        const latest = await api<Strategy>(path);
        if (!busy && before === row && latest.updated_ms !== row.updated_ms) {
          if (dirty) remote = true;
          else task(load);
        }
      } catch (e) {
        error = String(e);
      }
    }, 5000);
    return () => clearInterval(timer);
  });
  function mutate(suffix: string, body: object, method = "POST") {
    task(async () => {
      const result = await send(
        path + suffix,
        { expected_revision: row!.revision, ...body },
        method,
      );
      if (suffix === "/duplicate") {
        location.assign("/strategies/" + result.id);
        return;
      }
      await load();
      comment = "";
    });
  }
  function metadata(s: Strategy, changes: object) {
    mutate(
      "",
      {
        name: s.name,
        description: s.description,
        favorite: !!s.favorite,
        active_version: s.active_version,
        ...changes,
      },
      "PATCH",
    );
  }
  function rename(s: Strategy) {
    const name = prompt("Nom", s.name);
    if (!name) return;
    const description = prompt("Description", s.description);
    if (description !== null) metadata(s, { name, description });
  }
  function save() {
    try {
      mutate(
        "/draft",
        {
          source,
          manifest: JSON.parse(manifest),
          parameters: JSON.parse(parameters),
        },
        "PATCH",
      );
    } catch {
      error = "Corrigez la syntaxe JSON du manifeste ou des paramètres.";
    }
  }
  function select(index: number) {
    task(async () => {
      const get = (i: number) =>
        api<Version>(path + "/versions/" + versions[i].id);
      const v = await get(index);
      previous = versions[index + 1] ? await get(index + 1) : undefined;
      selected = v;
    });
  }
  function duplicate(v?: Version) {
    const name = prompt("Nom de la copie", row?.name + " · copie");
    if (name)
      mutate("/duplicate", {
        name,
        description: row?.description,
        version_id: v?.id,
      });
  }
  const snapshot = (v: Version) =>
    v.source + "\n" + pretty(v.manifest) + "\n" + pretty(v.parameters);
</script>

<a href="/strategies">← Bibliothèque</a>
{#if error}<p role="alert">{error}</p>{/if}
{#if s}
  {#if remote}<p role="alert">
      Une autre édition a été enregistrée. Votre texte est conservé.
    </p>
    <button
      onclick={() => {
        if (confirm("Abandonner les changements locaux ?")) task(load);
      }}
    >
      Recharger
    </button>{/if}
  <section>
    <h2>{s.name} {s.archived ? "· Archivée" : ""}</h2>
    {s.description}
    <p>Création · {s.author} — Brouillon r{s.revision} · {s.draft_author}</p>
    <small>SHA-256 · {s.hash}</small>
    {#if !s.archived}
      <button {disabled} onclick={() => rename(s)}>Renommer</button>
      <button {disabled} onclick={() => metadata(s, { favorite: !s.favorite })}>
        {s.favorite ? "Retirer des favoris" : "Ajouter aux favoris"}
      </button>
      <button
        {disabled}
        onclick={() => {
          if (
            confirm(
              "Archiver cette stratégie et conserver ses versions en lecture seule ?",
            )
          )
            mutate("", {}, "DELETE");
        }}
      >
        Archiver
      </button>
    {/if}
  </section>
  <section>
    <h2>Python · SDK 1 {dirty ? "· Modifié" : ""}</h2>
    {#key s.revision + ":" + s.archived + ":" + busy}
      <Source
        bind:this={editor}
        value={source}
        locked={!!s.archived || busy}
        change={(v) => (source = v)}
      />
    {/key}
    <div class="fields">
      <label>
        Manifeste et types<textarea
          bind:this={manifestInput}
          disabled={busy || !!s.archived}
          bind:value={manifest}
          rows="12"></textarea>
      </label>
      {#if schema}
        <fieldset class="parameters">
          <legend>Paramètres typés</legend>
          {#each Object.entries(schema) as [name, kind]}
            <label>
              <span>{name} <small>{kind}</small></span>
              {#if kind === "boolean"}
                <input
                  type="checkbox"
                  data-param={name}
                  disabled={busy || !!s.archived}
                  checked={parsedParameters?.[name] === true}
                  onchange={(e) =>
                    updateParameter(name, e.currentTarget.checked)}
                />
              {:else if kind === "integer" || kind === "number"}
                <input
                  type="number"
                  step={kind === "integer" ? "1" : "any"}
                  data-param={name}
                  disabled={busy || !!s.archived}
                  value={parameterValue(name)}
                  oninput={(e) =>
                    setNumericParameter(
                      name,
                      e.currentTarget.value,
                      kind === "integer",
                    )}
                />
              {:else}
                <input
                  type="text"
                  data-param={name}
                  disabled={busy || !!s.archived}
                  inputmode={kind === "decimal" ? "decimal" : undefined}
                  maxlength={kind === "string" ? 256 : 30}
                  value={parameterValue(name)}
                  oninput={(e) => updateParameter(name, e.currentTarget.value)}
                />
              {/if}
            </label>
          {/each}
          {#if !parsedParameters}<p>Paramètres JSON invalides.</p>{/if}
        </fieldset>
      {:else}
        <label>
          Paramètres JSON<textarea
            bind:this={parametersInput}
            disabled={busy || !!s.archived}
            bind:value={parameters}
            rows="6"></textarea>
        </label>
      {/if}
    </div>
    <p>Indicateurs · {indicators}</p>
    <div class="actions">
      {#if !s.archived}
        <button class="save" disabled={!dirty || busy || remote} onclick={save}>
          Enregistrer le brouillon
        </button>
        <button
          class="validate"
          {disabled}
          onclick={() => mutate("/validate", {})}
        >
          Valider sur données synthétiques
        </button>
      {/if}
      <button class="duplicate" {disabled} onclick={() => duplicate()}>
        Dupliquer le brouillon
      </button>
    </div>
    <h3>Diagnostics · révision {s.revision}</h3>
    {#if dirty}<p>Modifications locales à enregistrer et valider.</p>
    {:else if validation}
      <p>
        {validation.valid ? "Validation réussie" : "Validation échouée"} · {validation.author}
        · {validation.duration_ms} ms · {new Date(
          validation.created_ms,
        ).toLocaleString()} · {validation.runtime ?? "Manifeste"}
      </p>
      {#each validation.diagnostics as d}
        <button class="diagnostic" onclick={() => showDiagnostic(d)}>
          {d.stage} · {d.category} · {d.field
            ? d.field
            : "L" + d.line + " C" + d.column} · {d.message}
        </button>
      {/each}
    {:else}<p>Aucun test pour cette révision.</p>{/if}
    {#if !s.archived}
      <input
        maxlength="500"
        placeholder="Commentaire de version"
        aria-label="Commentaire de version"
        bind:value={comment}
      />
      <div class="actions">
        <button
          class="publish"
          disabled={disabled ||
            !validation?.valid ||
            versions.some(
              (v) => v.validation.validation_id === validation?.validation_id,
            )}
          onclick={() =>
            mutate("/versions", {
              hash: s.hash,
              validation_id: validation?.validation_id,
              comment,
            })}
        >
          Publier une version
        </button>
      </div>
    {/if}
  </section>
  <section>
    <h2>Versions immuables · {versions.length}</h2>
    <p>Référence opérateur · {s.active_version ?? "Non sélectionnée"}</p>
    {#each versions as v, i}
      <article>
        <button disabled={busy} onclick={() => select(i)}>
          v{versions.length - i} · {v.author} · {new Date(
            v.created_ms,
          ).toLocaleString()}
        </button>
        {v.comment}
      </article>
    {/each}
    {#if v}
      <h3>{v.id}</h3>
      <p>Source SHA-256 · {v.source_hash}</p>
      <p>Test synthétique · {v.validation.validation_id}</p>
      <button class="duplicate" {disabled} onclick={() => duplicate(v)}>
        Dupliquer cette version
      </button>
      {#if !s.archived}<button
          disabled={disabled || v.id === s.active_version}
          onclick={() => {
            if (confirm("Choisir cette référence sans modifier les runs ?"))
              metadata(s, { active_version: v.id });
          }}
        >
          Définir comme référence
        </button>{/if}
      <pre>{snapshot(v)}</pre>
      {#if previous}<h3>Différence avec la précédente</h3>
        <pre>{#each diffLines( snapshot(previous), snapshot(v), { timeout: 250 } ) ?? [{ value: "Comparaison trop volumineuse", added: false, removed: false }] as part}<span
              class={{ add: part.added, remove: part.removed }}
              >{part.added ? "+ " : part.removed ? "− " : ""}{part.value}</span
            >{/each}</pre>{/if}
    {/if}
  </section>
{/if}

<style>
  input,
  textarea,
  pre {
    background: var(--bg);
    color: inherit;
    padding: 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    max-width: 100%;
  }
  pre {
    overflow: auto;
  }
  textarea {
    display: block;
    width: 100%;
    margin: 8px 0;
    font: 13px monospace;
  }
  .fields {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 260px), 1fr));
    gap: 16px;
  }
  .parameters {
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 10px;
    display: grid;
    gap: 8px;
    align-content: start;
  }
  .parameters label {
    display: grid;
    gap: 4px;
  }
  .parameters input[type="text"],
  .parameters input[type="number"] {
    background: var(--bg);
    color: inherit;
    padding: 8px;
    border: 1px solid var(--line);
    border-radius: 6px;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin: 12px 0;
  }
  .actions button {
    margin: 0;
    padding: 10px 14px;
    border-radius: 8px;
  }
  button.save {
    color: var(--muted);
    border-color: var(--line);
  }
  button.validate {
    border-color: var(--accent);
    color: var(--accent);
  }
  button.publish {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--bg);
    font-weight: 600;
  }
  button.publish:disabled {
    opacity: 0.45;
  }
  button.duplicate {
    border-style: dashed;
    color: var(--muted);
  }
  button.diagnostic {
    display: flex;
    width: 100%;
    margin: 4px 0;
    color: inherit;
    text-align: left;
  }
  small {
    display: block;
    margin-bottom: 12px;
  }
  .add {
    color: var(--accent);
  }
  .remove,
  [role="alert"] {
    color: #e56761;
  }
</style>
