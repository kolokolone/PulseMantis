export type Health = {
  ready: boolean;
  app: boolean;
  market: boolean;
  timestamp_ms: number;
  uptime_s: number;
};
export async function api<T>(path: string, csrf?: string): Promise<T> {
  const r = await fetch("/api/v1/" + path, {
    signal: AbortSignal.timeout(5000),
    ...(csrf ? { method: "POST", headers: { "X-CSRF-Token": csrf } } : {}),
  });
  if (!r.ok) throw Error(path + " · HTTP " + r.status);
  return r.json();
}
