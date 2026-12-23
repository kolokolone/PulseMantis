import { test, expect } from "@playwright/test";
import SwaggerParser from "@apidevtools/swagger-parser";

test("Découverte BACKTEST et droits explicites", async ({ request }) => {
  const origin = "http://127.0.0.1:18440";
  const csrf = (await (await request.get("/api/v1/settings")).json()).csrf;
  const { token, id } = await (
    await request.post("/api/v1/agents/research", {
      headers: { origin, "X-CSRF-Token": csrf },
    })
  ).json();
  const headers = { Authorization: "Bearer " + token };
  const base = "http://127.0.0.1:18441/api/v1/";
  const spec = await (
    await request.get(base + "openapi.json", { headers })
  ).json();
  await SwaggerParser.validate(spec);
  expect(
    spec.paths["/api/v1/plans/{id}/runs"].post.responses["202"],
  ).toBeTruthy();
  const caps = await (
    await request.get(base + "capabilities", { headers })
  ).json();
  expect(caps.modes).toEqual(["BACKTEST"]);
  expect(caps.scopes).toContain("runs:read");
  const response = await request.post(base + "backtests/preflight", {
    headers,
    data: { mode: "DEMO" },
  });
  expect(response.status()).toBe(403);
  await request.post("/api/v1/agents/" + id + "/revoke", {
    headers: { origin, "X-CSRF-Token": csrf },
  });
  expect((await request.get(base + "runs", { headers })).status()).toBe(401);
});

test("BACKTEST Docker · préflight, graphiques et replay", async ({ page }) => {
  const origin = process.env.PM_EDITOR_ORIGIN;
  test.skip(!origin, "Nécessite le jeu synthétique Docker");
  const errors = [];
  page.on("pageerror", (err) => errors.push(err.message));
  await page.goto(origin + "/strategies");
  await page.getByLabel("Nom de la stratégie").fill("Test de replay");
  await page.getByText("Créer depuis le modèle").click();
  await page.getByText("Valider sur données synthétiques").click();
  await page.getByText("Publier une version").click();
  await expect(page.getByRole("button", { name: /^v1 ·/ })).toBeVisible();
  await page.goto(origin + "/backtest");
  await page.getByLabel("Début UTC").fill("2025-01-01T00:00");
  await page.getByLabel("Fin UTC exclue").fill("2025-01-02T00:00");
  await page.getByText("Vérifier le préflight").click();
  await expect(page.getByText(/Premier trou UTC/)).toBeVisible();
  await page.getByLabel("Fin UTC exclue").fill("2025-01-01T00:05");
  await page.getByText("Vérifier le préflight").click();
  await expect(page.getByText(/Prêt · 5 clôtures/)).toBeVisible();
  await page.getByText("Lancer le backtest").click();
  await expect(page.getByText("COMPLETED", { exact: true })).toBeVisible();
  await expect(page.locator(".chart.equity canvas").first()).toBeVisible();
  await page.getByRole("button", { name: "Exécutions", exact: true }).click();
  await expect(page.locator("tbody tr").first()).toContainText("BUY");
  const download = page.waitForEvent("download");
  await page.getByText("Exporter en JSON").click();
  expect((await download).suggestedFilename()).toMatch(/backtest-.*json/);
  const first = page.url();
  await page.getByText("Rejouer le snapshot").click();
  await expect(page).not.toHaveURL(first);
  await expect(page.getByText("COMPLETED", { exact: true })).toBeVisible();
  await page.getByText(/Retour aux backtests/).click();
  const boxes = page.getByRole("checkbox", { name: /^Comparer [a-f0-9]{8}-/ });
  await boxes.nth(0).check();
  await boxes.nth(1).check();
  await page.getByRole("button", { name: "Comparer (2)" }).click();
  await expect(page.getByText("Hypothèses communes")).toBeVisible();
  expect(errors).toEqual([]);
});
