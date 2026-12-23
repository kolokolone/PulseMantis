import { test, expect } from "@playwright/test";
const base = "/api/v1/indicators/profiles/";
const origin = "http://127.0.0.1:18440";
test("Profils : paramètres indépendants, concurrence et persistance", async ({
  page,
  request,
}) => {
  const { csrf } = await (await request.get("/api/v1/settings")).json();
  const standard = await (await request.get(base + "standard")).json();
  expect(standard).toEqual({
    revision: 1,
    sma_period: 20,
    volume_period: 20,
    bollinger_period: 20,
    bollinger_deviations: 2.0,
  });
  const update = (data, id = crypto.randomUUID(), profile = "standard") =>
    request.patch(base + profile, {
      headers: { origin, "X-CSRF-Token": csrf, "Idempotency-Key": id },
      data,
    });
  expect(
    (await request.patch(base + "standard", { data: standard })).status(),
  ).toBe(403);
  expect((await update({ ...standard, sma_period: 1 })).status()).toBe(400);
  expect((await update({ ...standard, bollinger_deviations: 6 })).status()).toBe(
    400,
  );
  expect(await (await request.get(base + "standard")).json()).toEqual(standard);
  await page.goto("/settings");
  await page.getByLabel("Période SMA").fill("5");
  await page.getByLabel("Période volume moyen").fill("6");
  await page.getByLabel("Période Bollinger").fill("5");
  await page.getByLabel("Écarts types").fill("1.5");
  await page.getByText("Appliquer le profil").click();
  await expect(page.getByText(/Profil enregistré/)).toBeVisible();
  await page.reload();
  await expect(page.getByLabel("Période SMA")).toHaveValue("5");
  await expect(page.getByLabel("Période volume moyen")).toHaveValue("6");
  await expect(page.getByLabel("Période Bollinger")).toHaveValue("5");
  await expect(page.getByLabel("Écarts types")).toHaveValue("1.5");
  const config = await (await request.get(base + "standard")).json();
  expect(config).toEqual({
    revision: 2,
    sma_period: 5,
    volume_period: 6,
    bollinger_period: 5,
    bollinger_deviations: 1.5,
  });
  expect((await update(standard)).status()).toBe(409);
  const catalog = await (
    await request.get("/api/v1/indicators/catalog")
  ).json();
  expect(catalog.warmup).toBe(6);
  expect(catalog.profile_id).toBe("standard");
  expect(catalog.profile).toEqual(config);
  const definitions = Object.fromEntries(
    catalog.definitions.map((d) => [d.indicator_id, d]),
  );
  expect(definitions.sma.parameters.period.value).toBe(5);
  expect(definitions.volume_sma.parameters.period.value).toBe(6);
  expect(definitions.bollinger.parameters.period.value).toBe(5);
  expect(definitions.bollinger.parameters.deviations.value).toBe(1.5);
  const key = crypto.randomUUID();
  const restore = { ...standard, revision: config.revision };
  const saved = await (await update(restore, key)).json();
  expect(saved.revision).toBe(3);
  expect(await (await update(restore, key)).json()).toEqual(saved);
  expect((await update(config, key)).status()).toBe(409);
  const short = {
    sma_period: 2,
    volume_period: 3,
    bollinger_period: 4,
    bollinger_deviations: 1,
  };
  const createKey = crypto.randomUUID();
  const created = await update(
    { revision: 0, ...short },
    createKey,
    "short",
  );
  expect(created.status()).toBe(200);
  expect(await created.json()).toEqual({ revision: 1, ...short });
  expect(
    await (await update({ revision: 0, ...short }, createKey, "short")).json(),
  ).toEqual({ revision: 1, ...short });
  expect(
    (
      await update(
        { revision: 0, ...short },
        crypto.randomUUID(),
        "short",
      )
    ).status(),
  ).toBe(409);
  const revised = await update(
    { revision: 1, ...short, volume_period: 4 },
    crypto.randomUUID(),
    "short",
  );
  expect(await revised.json()).toEqual({
    revision: 2,
    ...short,
    volume_period: 4,
  });
  expect((await request.get(base + "unknown")).status()).toBe(404);
  expect(
    (
      await request.get(
        "/api/v1/indicators/catalog?profile=missing",
      )
    ).status(),
  ).toBe(404);
  expect(
    (
      await request.get(
        "/api/v1/indicators/catalog?profile=bad%20name",
      )
    ).status(),
  ).toBe(400);
  expect(
    (
      await request.get(
        "/api/v1/indicators/status?venue=binance&symbol=BTCEUR&timeframe=1m&profile=missing",
      )
    ).status(),
  ).toBe(404);
  const list = await (await request.get("/api/v1/indicators/profiles")).json();
  expect(list.items.map((p) => p.id)).toEqual(["short", "standard"]);
  expect(list.items[0].volume_period).toBe(4);
  expect(list.items[1].sma_period).toBe(20);
});
