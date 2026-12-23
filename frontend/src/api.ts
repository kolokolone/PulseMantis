export type Health = {
  ready: boolean;
  app: boolean;
  market: boolean;
  timestamp_ms: number;
  uptime_s: number;
};
export class ApiError extends Error {
  status: number;
  code?: string;
  details?: unknown;
  constructor(path: string, status: number, code?: string) {
    super(path + " · HTTP " + status + (code ? " · " + code : ""));
    this.name = "ApiError";
    this.status = status;
    this.code = code;
  }
}
export async function api<T>(path: string, csrf?: string): Promise<T> {
  const r = await fetch("/api/v1/" + path, {
    signal: AbortSignal.timeout(5000),
    ...(csrf ? { method: "POST", headers: { "X-CSRF-Token": csrf } } : {}),
  });
  if (!r.ok) {
    let code: string | undefined;
    try {
      const body = await r.json();
      code = typeof body.code === "string" ? body.code : undefined;
    } catch {
      code = undefined;
    }
    throw new ApiError(path, r.status, code);
  }
  return r.json();
}
