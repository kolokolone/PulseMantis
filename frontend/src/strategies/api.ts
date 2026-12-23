import { api, ApiError } from "../api";
import { newKey } from "../id";
export type Draft = {
  source: string;
  manifest: {
    indicators: { name: string; period: number }[];
    schema: Record<string, string>;
  };
  parameters: Record<string, unknown>;
};
export type Diagnostic = {
  line: number;
  column: number;
  message: string;
  stage: string;
  category: string;
  field?: string | null;
};
export type Report = {
  valid: boolean;
  validation_id: string;
  author: string;
  created_ms: number;
  duration_ms: number;
  runtime: string | null;
  diagnostics: Diagnostic[];
};
export type Strategy = {
  id: string;
  name: string;
  author: string;
  description: string;
  draft_author: string;
  updated_ms: number;
  revision: number;
  hash: string;
  archived: number;
  favorite: number;
  active_version: string | null;
  versions: number;
  validation: Report | null;
  draft: Draft;
};
export type Version = Draft & {
  id: string;
  author: string;
  created_ms: number;
  comment: string;
  source_hash: string;
  validation: Report;
};
export async function pages<T>(path: string) {
  const rows: T[] = [];
  let after: string | null = null;
  do {
    const sep = path.includes("?") ? "&" : "?";
    const page: { items: T[]; next: string | null } = await api(
      path + (after ? sep + "after=" + encodeURIComponent(after) : ""),
    );
    rows.push(...page.items);
    after = page.next;
  } while (after);
  return rows;
}
export async function send(path: string, body: object, method = "POST") {
  const { csrf } = await api<{ csrf: string }>("settings");
  const r = await fetch("/api/v1/" + path, {
    method,
    headers: {
      "X-CSRF-Token": csrf,
      "Content-Type": "application/json",
      "Idempotency-Key": newKey(),
    },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(8000),
  });
  const data = await r.json();
  if (!r.ok) {
    const error = new ApiError(path, r.status, data.code);
    error.details = data.details;
    throw error;
  }
  return data;
}
