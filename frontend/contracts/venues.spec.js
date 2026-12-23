import { test, expect } from "@playwright/test";
import Ajv from "ajv";
const origin = "http://127.0.0.1:18440";
const base = "/api/v1/";
const agent = "http://127.0.0.1:18441/api/v1/";

test("Registre, activation, isolation, flux et restrictions sans accès externe", async ({
  page,
  request,
}) => {
  test.setTimeout(80000);
  const { csrf } = await (await request.get(base + "settings")).json();
  const headers = (id = crypto.randomUUID()) => ({
    origin,
    "x-csrf-token": csrf,
    "idempotency-key": id,
  });
  const read = async (path) => {
    const r = await request.get(base + path);
    expect(path.startsWith("jobs/") ? [200, 202] : [200]).toContain(r.status());
    return r.json();
  };
  const post = (path, data, id) =>
    request.post(base + path, { headers: headers(id), data });
  const settings = async () => {
    await page.goto("/settings");
    await expect(page.getByText(/CI Alpha · vtest/)).toBeVisible();
  };
  const card = (name) => page.locator("article").filter({ hasText: name });
  const activate = async (name) => {
    const panel = card(name);
    await panel.getByRole("button", { name: "Activer", exact: true }).click();
    await panel.getByText("Synchroniser le catalogue").click();
    await expect(panel.getByText("Consulter les instruments")).toBeVisible();
  };
  await settings();
  expect((await read("exchanges")).map((v) => v.descriptor.venue_id)).toEqual([
    "binance",
    "test-a",
    "test-b",
    "test-c",
    "test-offline",
  ]);
  await activate("CI Alpha");
  await expect(card("CI Alpha").getByText(/Horloge distante/)).toBeVisible();
  const pref = "exchanges/test-a/preferences";
  const edit = (stream_interval, id) =>
    request.patch(base + pref, {
      headers: headers(id),
      data: { stream_interval },
    });
  expect((await edit("1m")).status()).toBe(400);
  const id = crypto.randomUUID();
  expect((await edit("3m", id)).status()).toBe(200);
  expect((await edit("5m", id)).status()).toBe(409);
  const saved = page.waitForResponse(
    (r) => r.url().endsWith(pref) && r.request().method() === "PATCH",
  );
  await card("CI Alpha")
    .getByLabel("Intervalle du graphique direct")
    .selectOption("5m");
  expect((await saved).status()).toBe(200);
  await settings();
  await expect(
    card("CI Alpha").getByLabel("Intervalle du graphique direct"),
  ).toHaveValue("5m");
  await activate("CI Beta");
  await activate("CI Catalogue");
  await expect(
    card("CI Catalogue").getByText(/Historique indisponible/),
  ).toBeVisible();
  await card("CI Indisponible")
    .getByRole("button", { name: "Activer", exact: true })
    .click();
  await card("CI Indisponible").getByText("Synchroniser le catalogue").click();
  await expect(card("CI Indisponible").getByRole("alert")).toContainText(
    "PROVIDER_UNAVAILABLE",
  );
  expect((await read("exchanges/test-a/health")).diagnostic).toBe("SYNCED");
  expect((await read("exchanges/binance")).state).toBe("DISABLED");
  await card("CI Catalogue").getByText("Consulter les instruments").click();
  await expect(page.getByLabel("Plateforme")).toHaveValue("test-c");
  await page.locator("summary").first().click();
  await expect(page.getByText("Historique OHLCV")).toHaveCount(0);
  const w = {
    venue: "test-a",
    symbol: "BTCEUR",
    timeframe: "5m",
    from_ms: 0,
    to_ms: 24 * 300000,
  };
  const watch = {
    venue: w.venue,
    symbol: w.symbol,
    timeframe: "1m",
    enabled: true,
  };
  expect((await post("data/watches", watch)).status()).toBe(400);
  expect((await post("data/imports", { ...w, venue: "test-c" })).status()).toBe(
    400,
  );
  expect((await post("data/imports", { ...w, timeframe: "1m" })).status()).toBe(
    400,
  );
  expect(
    (
      await post("exchanges/test-a/commands", {
        action: "ENABLE",
        api_key: "forbidden",
      })
    ).status(),
  ).toBe(422);
  await page.goto("/data?venue=test-a");
  await page.locator("summary").first().click();
  await page.getByText("Suivre en direct").first().click();
  await expect(page.getByRole("status")).toContainText("READY");
  await expect(
    page.getByRole("heading", { name: /test-a · BTCEUR · Spot public · 5m/ }),
  ).toBeVisible();
  await expect(page.locator("canvas").first()).toBeVisible();
  await page.getByText("Arrêter le suivi").click();
  await page.getByText("Historique OHLCV").first().click();
  await expect(
    page.getByRole("combobox", { name: "Période", exact: true }),
  ).toHaveValue("3m");
  const ingest = async (range, expected = "DONE") => {
    const r = await post("data/imports", range);
    expect([200, 202]).toContain(r.status());
    const job = await r.json();
    await expect
      .poll(async () => (await read("jobs/" + job.id)).status)
      .toBe(expected);
  };
  await ingest(w);
  await ingest(w);
  const query = new URLSearchParams(w);
  const bars = await read("market/candles?" + query);
  expect(bars.items).toHaveLength(24);
  expect(bars.freshness).toBe("STALE");
  expect(bars.items[0].close).toBe("123.45");
  const catalog = await read("data/catalog?venue=test-a&symbol=BTCEUR");
  expect(catalog.items[0]).toMatchObject({
    revision: 24,
    missing: 0,
    rows_count: 24,
  });
  expect(catalog.items[0].payload_bytes).toBeGreaterThan(0);
  const other = new URLSearchParams({ ...w, venue: "test-b" });
  expect((await read("market/candles?" + other)).items).toHaveLength(0);
  await ingest({ ...w, symbol: "LTCEUR" }, "ERROR");
  expect((await post("data/imports", w)).status()).toBe(429);
  await ingest({ ...w, venue: "test-b" });
  expect((await read("market/candles?" + other)).items).toHaveLength(24);

  const client = await (await post("agents/indicators")).json();
  const get = (path) =>
    request.get(agent + path, {
      headers: { authorization: "Bearer " + client.token },
    });
  const spec = await (await get("openapi.json")).json();
  const invalidPage = await get("instruments?venue=test-b&limit=0");
  expect(invalidPage.status()).toBe(400);
  const invalidBody = await invalidPage.json();
  expect(invalidBody.code).toBe("INVALID_PAGE");
  expect(invalidBody.request_id).toBe(invalidPage.headers()["x-request-id"]);
  const unsupported = await get(
    "market/candles?" +
      new URLSearchParams({
        venue: "test-b",
        symbol: "BTCEUR",
        timeframe: "1m",
        from_ms: 0,
        to_ms: 300000,
      }),
  );
  expect(unsupported.status()).toBe(400);
  expect((await unsupported.json()).code).toBe("UNSUPPORTED_INTERVAL");
  const list = await (await get("instruments?venue=test-b&limit=1")).json();
  expect(list.items.map((i) => i.symbol)).toEqual(["BTCEUR"]);
  const second = await (
    await get(
      "instruments?venue=test-b&limit=1&after=" +
        list.next +
        "&revision=" +
        list.snapshot.synced_ms,
    )
  ).json();
  expect(second.items.map((i) => i.symbol)).toEqual(["ETHEUR"]);
  expect((await get("instruments?venue=test-b&mode=LIVE")).status()).toBe(400);
  expect((await get("instruments?venue=binance")).status()).toBe(403);
  const routes = [
    "market/candles?" + other,
    "data/coverage?" + other,
    "indicators?" + other,
    "indicators/status?venue=test-b&symbol=BTCEUR&timeframe=5m",
  ];
  for (const route of routes) {
    const response = await get(route);
    expect(response.status()).toBe(200);
    const payload = await response.json();
    const schema =
      spec.paths[base + route.split("?")[0]].get.responses["200"].content[
        "application/json"
      ].schema;
    expect(new Ajv().validate(schema, payload)).toBe(true);
    expect(payload.age_ms).toBeGreaterThan(0);
    expect((await request.get(agent + route)).status()).toBe(401);
  }
  expect(
    (await get("market/candles?" + other + "&environment=Demo")).status(),
  ).toBe(400);
  await settings();
  page.on("dialog", (d) => d.accept());
  await card("CI Beta").getByText("Désactiver", { exact: true }).click();
  await expect(
    card("CI Beta").getByText("Activer", { exact: true }),
  ).toBeVisible();
  for (const route of routes) expect((await get(route)).status()).toBe(403);
  expect((await read("market/candles?" + other)).items).toEqual(bars.items);
  await post("agents/" + client.id + "/revoke");
  expect((await get(routes[0])).status()).toBe(401);
  await card("CI Beta").getByText("Activer", { exact: true }).click();
  await expect(
    card("CI Beta").getByText("Désactiver", { exact: true }),
  ).toBeVisible();
  expect((await read("health")).live).toBe(false);
});
