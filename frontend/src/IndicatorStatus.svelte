<script lang="ts">
  import { api } from "./api";
  import { utc, type Profile, type Point } from "./history";
  type State = {
    profile_id: string;
    profile: Profile;
    warmup: number;
    status: string;
    algorithm_version: number;
    watched: boolean;
    latest: Point | null;
    latest_close_ms: number | null;
  };
  const {
    venue,
    symbol,
    timeframe,
    profile,
  }: {
    venue: string;
    symbol: string;
    timeframe: string;
    profile?: string;
  } = $props();
  let snapshot = $state<State>(),
    failed = $state(false);
  $effect(() => {
    const query = new URLSearchParams({ venue, symbol, timeframe });
    if (profile) query.set("profile", profile);
    let closed = false,
      timer: ReturnType<typeof setTimeout>;
    snapshot = undefined;
    async function load() {
      try {
        const result = await api<State>("indicators/status?" + query);
        if (!closed) {
          snapshot = result;
          failed = false;
        }
      } catch {
        if (!closed) failed = true;
      }
      if (!closed) timer = setTimeout(load, 5000);
    }
    void load();
    return () => {
      closed = true;
      clearTimeout(timer);
    };
  });
</script>

{#if failed}<p>État des indicateurs indisponible.</p>
{:else if snapshot}
  <p>
    Indicateurs · {snapshot.status} · algorithme v{snapshot.algorithm_version} · profil
    {snapshot.profile_id} r{snapshot.profile.revision} · {snapshot.watched
      ? "suivi continu"
      : "sans suivi continu"}
    {#if snapshot.latest && snapshot.latest_close_ms}
      · {snapshot.latest.samples}/{snapshot.warmup} clôtures · dernière clôture
      {utc(snapshot.latest_close_ms + 1)} UTC{/if}
  </p>
{/if}
