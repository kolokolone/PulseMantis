import Ajv from "ajv";
import SwaggerParser from "@apidevtools/swagger-parser";
const privateAPI = "http://127.0.0.1:18441/api/v1/";
async function catalogClient(request, profile = "market") {
  const { csrf } = await (await request.get("/api/v1/settings")).json();
  const headers = { origin, "x-csrf-token": csrf };
  const { id, token } = await (
    await request.post("/api/v1/agents/" + profile, { headers })
  ).json();
  const auth = { authorization: "Bearer " + token };
  const get = (path) => request.get(privateAPI + path, { headers: auth });
  const revoke = async () =>
    expect(
      (
        await request.post("/api/v1/agents/" + id + "/revoke", { headers })
      ).status(),
    ).toBe(200);
  return { get, revoke, auth };
}
import { test, expect } from "@playwright/test";
const origin = "http://127.0.0.1:18440";
test("Commandes du catalogue opérateur", async ({ request }) => {
  const venues = await (await request.get("/api/v1/exchanges")).json();
  const venue = venues[0].descriptor.venue_id;
  const { csrf } = await (await request.get("/api/v1/settings")).json();
  const key = crypto.randomUUID();
  const send = (action, id = key) =>
    request.post("/api/v1/exchanges/" + venue + "/commands", {
      headers: { origin, "x-csrf-token": csrf, "idempotency-key": id },
      data: { action },
    });
  expect((await send("LIVE")).status()).toBe(400);
  expect((await send("ENABLE")).status()).toBe(200);
  expect((await (await send("ENABLE")).json()).id).toBe(key);
  expect((await send("DISABLE")).status()).toBe(409);
  const { get, revoke, auth } = await catalogClient(request);
  const spec = await (await get("openapi.json")).json();
  await SwaggerParser.validate(spec);
  expect(spec.paths["/api/v1/instruments"]).toBeDefined();
  const capabilities = await (await get("capabilities")).json();
  expect(capabilities.scopes).toEqual(["system:read", "market:read"]);
  expect((await (await get("exchanges")).json())[0].descriptor.venue_id).toBe(
    venue,
  );
  expect(
    (
      await request.post(privateAPI + "exchanges/" + venue + "/commands", {
        headers: auth,
        data: { action: "DISABLE" },
      })
    ).status(),
  ).toBe(403);
  expect(
    (await get("instruments?venue=" + venue + "&force=true")).status(),
  ).toBe(400);
  expect((await send("DISABLE", crypto.randomUUID())).status()).toBe(200);
  expect((await get("instruments?venue=" + venue)).status()).toBe(403);
  expect(await (await get("exchanges")).json()).toEqual([]);
  await revoke();
  expect((await get("exchanges")).status()).toBe(401);
  expect((await send("REFRESH", crypto.randomUUID())).status()).toBe(409);
  expect(
    (
      await request.get("/api/v1/instruments?venue=" + venue + "&limit=501")
    ).status(),
  ).toBe(400);
});
test("Contrats OpenAPI et délégations PAPER par portefeuille", async ({
  request,
}) => {
  const venues = await (await request.get("/api/v1/exchanges")).json();
  const venue = venues[0].descriptor.venue_id;
  const { csrf } = await (await request.get("/api/v1/settings")).json();
  const post = (path, data) =>
    request.post("/api/v1/" + path, {
      headers: {
        origin,
        "x-csrf-token": csrf,
        "idempotency-key": crypto.randomUUID(),
      },
      data,
    });
  const commands = "exchanges/" + venue + "/commands";
  expect((await post(commands, { action: "ENABLE" })).status()).toBe(200);
  try {
    const wallet = await (
      await post("paper/wallets", { venue, currency: "EUR", capital: "500" })
    ).json();
    expect(wallet.id).toBeTruthy();
    for (const role of ["observe", "propose", "control"]) {
      const { get, revoke } = await catalogClient(
        request,
        "paper/" + role + "/" + wallet.id,
      );
      try {
        const spec = await (await get("openapi.json")).json();
        await SwaggerParser.validate(spec);
        const caps = await (await get("capabilities")).json();
        expect(caps.modes).toContain("PAPER");
        expect(caps.scopes.includes("runs:control:paper")).toBe(
          role === "control",
        );
        const paths = spec.paths;
        expect(!!paths["/api/v1/paper/plans"].post).toBe(role === "control");
        expect(!!paths["/api/v1/paper/proposals"].post).toBe(
          role !== "observe",
        );
        expect(paths["/api/v1/paper/wallets"].post).toBeUndefined();
        expect(paths["/api/v1/paper/proposals/{id}/decision"]).toBeUndefined();
        expect(
          (await (await get("paper/wallets")).json()).items[0].wallet.id,
        ).toBe(wallet.id);
      } finally {
        await revoke();
      }
    }
  } finally {
    await post(commands, { action: "DISABLE" });
  }
});
test("Synchronisation publique et lecture paginée", async ({
  page,
  request,
}) => {
  test.skip(process.env.PUBLIC_CATALOG_TEST !== "1", "Accès réseau explicite");
  test.setTimeout(180000);
  await page.goto("/settings");
  await page.getByRole("button", { name: "Activer", exact: true }).click();
  await page.getByText("Synchroniser le catalogue").click();
  await expect(page.getByText("Consulter les instruments")).toBeVisible({
    timeout: 45000,
  });
  await page.getByText("Consulter les instruments").click();
  await expect(page.locator("details")).toHaveCount(25);
  const first = await page.locator("summary").first().innerText();
  await page.getByText("Page suivante").click();
  await expect(page.locator("summary").first()).not.toHaveText(first);
  await page.getByLabel("Symbole").fill("BTCEUR");
  await page.getByText("Rechercher").click();
  await expect(page.locator("summary").first()).toContainText("BTCEUR");
  await page.locator("summary").first().click();
  await expect(page.locator("details[open]")).toContainText("price");
  const venue = (await (await request.get("/api/v1/exchanges")).json())[0]
    .descriptor.venue_id;
  const body = await (
    await request.get("/api/v1/instruments?venue=" + venue + "&search=BTCEUR")
  ).json();
  const { get, revoke } = await catalogClient(request);
  const spec = await (await get("openapi.json")).json();
  const query = "instruments?venue=" + venue;
  const data = await (await get(query + "&search=BTCEUR")).json();
  const validate = new Ajv().compile(
    spec.paths["/api/v1/instruments"].get.responses["200"].content[
      "application/json"
    ].schema,
  );
  expect(validate(data)).toBe(true);
  expect(data.items).toEqual(body.items);
  expect((await get(query + "&after=AAA&revision=1")).status()).toBe(409);
  await page.getByText("Historique OHLCV").first().click();
  await page.getByLabel("Début UTC").fill("2025-01-01T00:00");
  await page.getByLabel("Fin UTC").fill("2025-02-12T00:00");
  await page.getByText("Vérifier la couverture").click();
  await expect(
    page.getByText("0 / 1008 bougies locales", { exact: false }),
  ).toBeVisible();
  await page.getByText("Importer les bougies").click();
  await expect(page.getByRole("status")).toContainText("DONE", {
    timeout: 35000,
  });
  const chart = page.getByRole("img", { name: "Chandeliers et volumes" });
  await expect(chart.locator("canvas").first()).toBeVisible();
  const plotToggle = page.getByRole("checkbox", { name: /SMA 20/ });
  await expect(plotToggle).toBeChecked();
  await plotToggle.uncheck();
  await plotToggle.check();
  const download = page.waitForEvent("download");
  await page.getByText("Exporter la vue CSV").click();
  const csv = await download;
  expect(csv.suggestedFilename()).toContain("BTCEUR-1h");
  const text = await (
    await import("node:fs/promises")
  ).readFile(await csv.path(), "utf8");
  expect(text.trim().split("\n")).toHaveLength(501);
  expect(text).not.toContain("Bearer");
  await page.getByText("Plus ancien").click();
  await expect(
    page.getByText("2025-01-01T08:00 →", { exact: false }),
  ).toBeVisible();
  const range = new URLSearchParams({
    venue,
    symbol: "BTCEUR",
    timeframe: "1h",
    from_ms: String(Date.UTC(2025, 0, 1)),
    to_ms: String(Date.UTC(2025, 1, 12)),
  });
  const coverage = await (await get("data/coverage?" + range)).json();
  expect(coverage.coverage.received).toBe(1008);
  expect(coverage.gap_count).toBe(0);
  expect((await get("market/candles?" + range)).status()).toBe(400);
  range.set("to_ms", String(Date.UTC(2025, 0, 2)));
  const bars = await (await get("market/candles?" + range)).json();
  expect(
    new Ajv().validate(
      spec.paths["/api/v1/market/candles"].get.responses["200"].content[
        "application/json"
      ].schema,
      bars,
    ),
  ).toBe(true);
  expect(bars.indicators).toBeUndefined();
  expect((await get("indicators?" + range)).status()).toBe(403);
  expect(spec.paths["/api/v1/indicators"]).toBeUndefined();
  const reader = await catalogClient(request, "indicators");
  const contract = await (await reader.get("openapi.json")).json();
  await SwaggerParser.validate(contract);
  expect((await (await reader.get("indicators/catalog")).json()).warmup).toBe(
    20,
  );
  const result = await (await reader.get("indicators?" + range)).json();
  expect(
    new Ajv().validate(
      contract.paths["/api/v1/indicators"].get.responses["200"].content[
        "application/json"
      ].schema,
      result,
    ),
  ).toBe(true);
  expect(result.items[18].sma).toBeNull();
  const statusPath =
    "indicators/status?" +
    new URLSearchParams({ venue, symbol: "BTCEUR", timeframe: "1h" });
  expect((await get(statusPath)).status()).toBe(403);
  const status = await (await reader.get(statusPath)).json();
  expect(status.status).toBe("STALE");
  expect(status.latest.status).toBe("READY");
  expect(status.profile).toEqual(result.profile);
  expect(status.latest.revision).toBe(result.profile.revision);
  expect((await reader.get("indicators/profiles/standard")).status()).toBe(403);
  expect(result.items[19].sma).toBeCloseTo(
    bars.items.slice(0, 20).reduce((sum, b) => sum + Number(b.close), 0) / 20,
    8,
  );
  await reader.revoke();
  const { csrf } = await (await request.get("/api/v1/settings")).json();
  const apply = async (data) => {
    const r = await request.patch("/api/v1/indicators/profiles/standard", {
      headers: {
        origin,
        "X-CSRF-Token": csrf,
        "Idempotency-Key": crypto.randomUUID(),
      },
      data,
    });
    expect(r.status()).toBe(200);
    return r.json();
  };
  const revised = await apply({
    ...result.profile,
    sma_period: 5,
    volume_period: 5,
    bollinger_period: 5,
    bollinger_deviations: 1.5,
  });
  await expect
    .poll(
      async () =>
        (await (await request.get("/api/v1/" + statusPath)).json()).latest
          ?.revision,
    )
    .toBe(revised.revision);
  const recalculated = await (
    await request.get("/api/v1/market/candles?" + range)
  ).json();
  expect(recalculated.items).toEqual(bars.items);
  expect(recalculated.indicators[3].sma).toBeNull();
  expect(recalculated.indicators[4].sma).toBeCloseTo(
    bars.items.slice(0, 5).reduce((sum, b) => sum + Number(b.close), 0) / 5,
    8,
  );
  await page.getByText("Vérifier la couverture").click();
  await expect(
    page.getByRole("checkbox", { name: /SMA 5 · Bollinger 5 ±1.5σ/ }),
  ).toBeVisible();
  await apply({ ...result.profile, revision: revised.revision });
  expect(bars.items).toHaveLength(24);
  expect(bars.items[0].open_ms).toBe(Date.UTC(2025, 0, 1));
  expect(typeof bars.items[0].taker_quote).toBe("string");
  await page.getByRole("button", { name: "Fermer", exact: true }).click();
  expect((await get("data/watches")).status()).toBe(403);
  await revoke();
  await page.getByText("Suivre en direct").first().click();
  await expect(page.getByRole("status")).toContainText("READY", {
    timeout: 75000,
  });
  await expect(
    page
      .getByRole("img", { name: "Chandeliers et volumes" })
      .locator("canvas")
      .first(),
  ).toBeVisible();

  const start = page.getByText("Activer le suivi continu", { exact: true });
  await page.getByLabel("Instrument à suivre").selectOption("BTCEUR");
  await start.click();
  const stop = page.getByText("Retirer BTCEUR 1m", { exact: true });
  await expect(stop).toBeVisible();
  await expect(page.getByText(/READY\s*· événement/)).toBeVisible({
    timeout: 75000,
  });
  await page.getByText("Arrêter le suivi").click();
  await page.reload();
  await expect(page.getByText(/READY\s*· événement/)).toBeVisible({
    timeout: 75000,
  });
  await stop.click();
  await expect(stop).toHaveCount(0);
  await page.getByLabel("Symbole", { exact: true }).fill("BTCEUR");
  await page.getByText("Rechercher").click();
  await page.getByLabel("Instrument à suivre").selectOption("BTCEUR");
  await start.click();
  await expect(stop).toBeVisible();
  await expect(page.getByText(/READY\s*· événement/)).toBeVisible({
    timeout: 75000,
  });
  expect(typeof body.items[0].filters.rules[0].increment).toBe("string");
  await page.goto("/settings");
  page.on("dialog", (dialog) => dialog.accept());
  await page.getByRole("button", { name: "Désactiver", exact: true }).click();
  await expect(
    page.getByRole("button", { name: "Activer", exact: true }),
  ).toBeVisible();
  await page.goto("/data");
  await expect(page.getByText(/potentiellement périmées/)).toBeVisible();
  expect(
    (await (await request.get("/api/v1/data/watches")).json()).items,
  ).toEqual([]);
});
