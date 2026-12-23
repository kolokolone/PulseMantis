import Ajv from "ajv";
import { test, expect } from "@playwright/test";
import SwaggerParser from "@apidevtools/swagger-parser";
const base = "http://127.0.0.1:18441/api/v1/";
const origin = "http://127.0.0.1:18440";
for (const width of [1440, 375]) {
  test("Navigation " + width, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    const calls = [];
    page.on("request", (r) => calls.push(r.method() + " " + r.url()));
    for (const path of [
      "",
      "live",
      "strategies",
      "backtest",
      "wallet",
      "data",
      "settings",
      "live/a",
      "wallet/b",
      "backtest/c",
      "strategies/d",
    ]) {
      const expectedReads =
        path === "backtest"
          ? ["/api/v1/runs", "/api/v1/plans"]
          : path === "backtest/c"
            ? ["/api/v1/runs/c"]
            : [];
      const waits = expectedReads.map((suffix) =>
        page.waitForResponse((response) => response.url().endsWith(suffix)),
      );
      await page.goto("/" + path);
      if (waits.length) await Promise.all(waits);
      await expect(page.locator("header")).toContainText("En ligne");
      await expect(page.locator("aside strong")).toContainText("PulseMantis");
      await expect(page.locator("aside strong .version")).toHaveText(
        /^v\d+\.\d+\.\d+$/,
      );
      await expect(page.locator("main > small")).toHaveCount(0);
      await expect(page.locator("nav [aria-current]")).toHaveAttribute(
        "href",
        "/" + path.split("/")[0],
      );
      expect(
        await page.evaluate(() => document.documentElement.scrollWidth),
      ).toBeLessThanOrEqual(width);
    }
    expect(calls.filter((c) => /^(POST|PUT|PATCH|DELETE) /.test(c))).toEqual([]);
    const reads = calls.filter((c) => /\/api\/v1\/(orders|runs|plans)([/?]|$)/.test(c));
    expect(reads.sort()).toEqual(["plans", "runs", "runs/c"].map((p) => "GET " + origin + "/api/v1/" + p));
    const themeBefore = await page.evaluate(() => localStorage.theme ?? null);
    await page.getByRole("button", { name: "Thème" }).click();
    const themeAfter = await page.evaluate(() => localStorage.theme);
    expect(themeAfter).not.toBe(themeBefore);
    await page.reload();
    expect(await page.evaluate(() => localStorage.theme)).toBe(themeAfter);
    expect(
      await page.locator("div.shell").evaluate((el) => el.classList.contains("light")),
    ).toBe(themeAfter === "light");
    await page.getByLabel("Settings").click();
    await expect(page.getByText("Accès agents")).toBeVisible();
  });
}
test("Accès opérateur et agent", async ({ request }) => {
  const settings = async () =>
    await (await request.get("/api/v1/settings")).json();
  const headers = { origin, "x-csrf-token": (await settings()).csrf };
  const post = (path) => request.post("/api/v1/agents" + path, { headers });
  const expectError = async (response, status, code) => {
    expect(response.status()).toBe(status);
    expect(response.headers()["content-type"]).toContain("application/json");
    const body = await response.json();
    expect(body.code).toBe(code);
    expect(typeof body.message).toBe("string");
    expect(body.details).toEqual({});
    expect(body.request_id).toMatch(/^[0-9a-f-]{36}$/);
    expect(typeof body.retryable).toBe("boolean");
  };
  await expectError(
    await request.get("/api/v1/nexiste-pas"),
    404,
    "NOT_FOUND",
  );
  await expectError(
    await request.get("/api/v1/capabilities"),
    404,
    "NOT_FOUND",
  );
  const writeHeaders = {
    ...headers,
    "idempotency-key": crypto.randomUUID(),
  };
  await expectError(
    await request.post("/api/v1/data/imports", {
      headers: writeHeaders,
      data: { inconnu: 1 },
    }),
    422,
    "UNPROCESSABLE_ENTITY",
  );
  await expectError(
    await request.post("/api/v1/data/imports", {
      headers: writeHeaders,
      data: { x: "a".repeat(2000) },
    }),
    413,
    "PAYLOAD_TOO_LARGE",
  );
  expect((await request.post("/api/v1/agents")).status()).toBe(403);
  expect(
    (
      await request.post("/api/v1/agents", {
        headers: { ...headers, origin: "https://invalid.example" },
      })
    ).status(),
  ).toBe(403);
  expect(
    (
      await request.post("/api/v1/agents", {
        headers,
        data: { scope: "admin" },
      })
    ).status(),
  ).toBe(400);
  expect(
    (await request.post("/api/v1/agents", { headers: { origin } })).status(),
  ).toBe(403);
  expect(
    (
      await request.get("/api/v1/settings", {
        headers: { host: "invalid.example" },
      })
    ).status(),
  ).toBe(403);
  const { id, token } = await (await post("")).json();
  expect(token).toHaveLength(64);
  const auth = { authorization: "Bearer " + token };
  const read = (path) => request.get(base + path, { headers: auth });
  expect(
    (await request.get("/api/v1/settings", { headers: auth })).status(),
  ).toBe(403);
  expect(
    (
      await request.get(base + "version", { headers: { ...auth, origin } })
    ).status(),
  ).toBe(403);
  const spec = await (await read("openapi.json")).json();
  await SwaggerParser.validate(spec);
  expect(spec.paths["/api/v1/instruments"]).toBeUndefined();
  expect((await read("instruments?venue=test")).status()).toBe(403);
  expect((await read("exchanges")).status()).toBe(403);
  const ajv = new Ajv({ strictRequired: false });
  const validError = ajv.compile(spec.components.schemas.Error);
  for (const [path, route] of Object.entries(spec.paths)) {
    const key = path.slice(8);
    const denied = await request.get(base + key);
    expect(denied.status()).toBe(401);
    const reason = await denied.json();
    expect(validError(reason)).toBe(true);
    expect(reason.request_id).toBe(denied.headers()["x-request-id"]);
    const response = await read(key);
    expect(response.status()).toBe(200);
    const valid = ajv.compile(
      route.get.responses["200"].content["application/json"].schema,
    );
    expect(valid(await response.json())).toBe(true);
    expect((await read(key + "?force=true")).status()).toBe(400);
    expect((await request.post(base + key, { headers: auth })).status()).toBe(
      403,
    );
  }
  expect(
    (
      await request.get(base + "version", {
        headers: { ...auth, host: "invalid.example" },
      })
    ).status(),
  ).toBe(403);
  expect(
    (
      await request.get(base + "version", {
        headers: { authorization: "Bearer invalid" },
      })
    ).status(),
  ).toBe(401);
  expect((await read("settings")).status()).toBe(403);
  expect(
    (await request.post(base + "agents", { headers: auth })).status(),
  ).toBe(403);
  const rotated = await (await post("/" + id + "/rotate")).json();
  expect((await read("version")).status()).toBe(401);
  auth.authorization = "Bearer " + rotated.token;
  expect((await read("version")).status()).toBe(200);
  expect((await post("/" + id + "/revoke")).ok()).toBeTruthy();
  expect((await read("health")).status()).toBe(401);
  for (const path of Object.keys(spec.paths))
    expect((await read(path.slice(8))).status()).toBe(401);
  const log = await settings();
  expect(JSON.stringify(log)).not.toContain(token);
  expect(
    log.events.some((e) => e.reason === "SCOPE_DENIED" && e.actor === id),
  ).toBe(true);
});
test("Latence locale de santé", async ({ request }) => {
  const times = [];
  for (let i = 0; i < 100; i++) {
    const start = performance.now();
    expect((await (await request.get("/api/v1/health")).json()).ready).toBe(
      true,
    );
    times.push(performance.now() - start);
  }
  console.log("health p95 ms", times.sort((a, b) => a - b)[94]);
});
test("Gestion d’un jeton depuis Settings", async ({ page }) => {
  page.on("dialog", (dialog) => dialog.accept());
  await page.goto("/settings");
  await page.getByText("Créer un jeton").click();
  await expect(page.locator("code")).toHaveText(/^[0-9a-f]{64}$/);
  await page.getByText("Masquer").click();
  await expect(page.locator("code")).toHaveCount(0);
  await page.getByText("Révoquer", { exact: true }).click();
  await expect(page.getByText("Révoquer", { exact: true })).toHaveCount(0);
});
