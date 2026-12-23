import { test, expect } from "@playwright/test";
test("PAPER Docker · plans, commandes et rapports", async ({ page }) => {
  test.setTimeout(110000);
  const origin = process.env.PM_PAPER_ORIGIN;
  test.skip(!origin, "Fournisseurs de recette Docker uniquement");
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("dialog", (d) => d.accept());
  await page.goto(origin + "/wallet");
  await expect(page.getByText("Soldes réconciliés")).toHaveCount(2);
  await page.goto(origin + "/live");
  await page.getByText("Nouveau plan", { exact: true }).click();
  await page.getByLabel("Nom du plan").fill("Test navigateur");
  await page.getByLabel("Capital initial").fill("200");
  await page.getByText("Vérifier le plan").click();
  await page.getByText("Enregistrer le plan").click();
  const card = page.locator("article").filter({ hasText: "Test navigateur" });
  await card.getByText("Démarrer").click();
  await expect(page.getByText("RUNNING", { exact: true })).toBeVisible();
  await expect(page.getByText("Journal WS · Connecté")).toBeVisible();
  await page.getByRole("button", { name: "Pause", exact: true }).click();
  await expect(page.getByText("PAUSED", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Reprendre" }).click();
  await expect(page.getByText("RUNNING", { exact: true })).toBeVisible();
  await expect(page.getByText(/Flux public BTC\/EUR/)).toBeVisible();
  const link = page
    .getByRole("button", { name: "Signal #1", exact: true })
    .first();
  await expect(link).toBeVisible({ timeout: 75000 });
  await link.click();
  const trace = page.getByLabel("Parcours du signal");
  await expect(trace).toContainText("Accepté");
  await expect(trace).toContainText("OPEN");
  await page.getByRole("button", { name: "Arrêter", exact: true }).click();
  await expect(page.getByText("STOPPED", { exact: true })).toBeVisible();
  const download = page.waitForEvent("download");
  await page.getByText("Exporter en JSON").click();
  expect((await download).suggestedFilename()).toContain("paper-");
  await page.setViewportSize({ width: 375, height: 800 });
  await expect
    .poll(() => page.evaluate(() => document.documentElement.scrollWidth))
    .toBeLessThanOrEqual(375);
  await page.getByText("Vérifier l’intégrité").click();
  await expect(
    page.locator("summary").filter({ hasText: "PASS" }),
  ).toBeVisible();
  expect(errors).toEqual([]);
});
