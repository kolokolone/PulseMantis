import { test, expect } from "@playwright/test";
const path = "/api/v1/indicators/profiles/standard";
test("Profil standard, validation, concurrence et persistance", async ({
  page,
  request,
}) => {
  const origin = "http://127.0.0.1:18440";
  const { csrf } = await (await request.get("/api/v1/settings")).json();
  const initial = await (await request.get(path)).json();
  const update = (data, id = crypto.randomUUID()) =>
    request.patch(path, {
      headers: { origin, "X-CSRF-Token": csrf, "Idempotency-Key": id },
      data,
    });
  expect((await request.patch(path, { data: initial })).status()).toBe(403);
  expect((await update({ ...initial, period: 1 })).status()).toBe(400);
  expect((await update({ ...initial, deviations: 6 })).status()).toBe(400);
  expect(await (await request.get(path)).json()).toEqual(initial);
  await page.goto("/settings");
  await page.getByLabel("Période commune").fill("5");
  await page.getByLabel("Écarts types").fill("1.5");
  await page.getByText("Appliquer le profil").click();
  await expect(page.getByText(/Profil enregistré/)).toBeVisible();
  await page.reload();
  await expect(page.getByLabel("Période commune")).toHaveValue("5");
  await expect(page.getByLabel("Écarts types")).toHaveValue("1.5");
  const config = await (await request.get(path)).json();
  expect(config).toEqual({
    revision: initial.revision + 1,
    period: 5,
    deviations: 1.5,
  });
  expect((await update(initial)).status()).toBe(409);
  const catalog = await (
    await request.get("/api/v1/indicators/catalog")
  ).json();
  expect(catalog.warmup).toBe(5);
  expect(catalog.profile).toEqual(config);
  const id = crypto.randomUUID();
  const restore = { ...initial, revision: config.revision };
  const saved = await (await update(restore, id)).json();
  expect(saved.revision).toBe(config.revision + 1);
  expect(await (await update(restore, id)).json()).toEqual(saved);
  expect((await update(config, id)).status()).toBe(409);
});
