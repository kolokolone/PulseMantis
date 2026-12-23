import {test,expect} from "@playwright/test";
import SwaggerParser from "@apidevtools/swagger-parser";

test("Droits et contrat des stratégies",async({request})=>{
 const origin="http://127.0.0.1:18440";
 const csrf=(await (await request.get("/api/v1/settings")).json()).csrf;
 const {token}=await (await request.post("/api/v1/agents/strategies/research",{headers:{origin,"X-CSRF-Token":csrf}})).json();
 const headers={Authorization:"Bearer "+token};
 const base="http://127.0.0.1:18441/api/v1/";
 const spec=await (await request.get(base+"openapi.json",{headers})).json();
 await SwaggerParser.validate(spec);
 expect(spec.paths["/api/v1/strategies/{id}/draft"].patch).toBeTruthy();
 const draft=(await (await request.get(base+"strategies/templates",{headers})).json()).items[0];
 const post=(path,data)=>request.post(base+path,{headers:{...headers,"Idempotency-Key":crypto.randomUUID()},data});
 const created=await (await post("strategies",{name:"Isolation",...draft})).json();
 const response=await post("strategies/"+created.id+"/validate",{expected_revision:1});
 expect(response.status()).toBe(503);
 expect((await response.json()).code).toBe("ISOLATED_RUNTIME_UNAVAILABLE");
});

test("Création depuis le modèle sans crypto.randomUUID",async({page})=>{
 const base=process.env.PM_EDITOR_ORIGIN||"http://127.0.0.1:18440";
 await page.addInitScript(()=>{
   Object.defineProperty(Crypto.prototype,"randomUUID",{value:undefined,configurable:true});
 });
 await page.goto(base+"/strategies");
 await page.getByLabel("Nom de la stratégie").fill("Sans randomUUID");
 await page.getByText("Créer depuis le modèle").click();
 await expect(page.locator(".cm-content")).toContainText("class Plan",{timeout:4000});
});

test("Paramètres typés et actions distinctes",async({page})=>{
 const base=process.env.PM_EDITOR_ORIGIN||"http://127.0.0.1:18440";
 await page.goto(base+"/strategies");
 await page.getByLabel("Nom de la stratégie").fill("Paramètres typés");
 await page.getByText("Créer depuis le modèle").click();
 await expect(page.locator(".cm-content")).toContainText("class Plan");
 const size=page.locator('[data-param="size"]');
 await expect(size).toHaveValue("10");
 await size.fill("25");
 await page.getByText("Enregistrer le brouillon").click();
 await expect(page.getByText(/Brouillon r2/)).toBeVisible();
 await expect(page.locator("button.save")).toBeVisible();
 await expect(page.locator("button.validate")).toBeVisible();
 await expect(page.locator("button.publish")).toBeVisible();
 await expect(page.locator("button.duplicate")).toBeVisible();
});

test("Diagnostic de manifeste localisé",async({page})=>{
 const base=process.env.PM_EDITOR_ORIGIN||"http://127.0.0.1:18440";
 const name="Manifeste "+Date.now();
 await page.goto(base+"/strategies");
 await page.getByLabel("Nom de la stratégie").fill(name);
 await page.getByText("Créer depuis le modèle").click();
 await expect(page.locator(".cm-content")).toContainText("class Plan");
 const manifest=page.locator("textarea").first();
 await manifest.fill(JSON.stringify({sdk:1,instruments:["BTC/EUR"],timeframe:"invalid",history:3,indicators:[{name:"sma",period:3}],schema:{size:"decimal"}},null,2));
 await page.getByText("Enregistrer le brouillon").click();
 await page.getByText("Valider sur données synthétiques").click();
 const diagnostic=page.getByRole("button",{name:/manifest · MANIFEST · timeframe/});
 await expect(diagnostic).toBeVisible();
 await diagnostic.click();
 await expect(manifest).toBeFocused();
});

test("Éditeur et validation",async({page})=>{
 const base=process.env.PM_EDITOR_ORIGIN||"http://127.0.0.1:18440";
 await page.goto(base+"/strategies");
 await page.getByLabel("Nom de la stratégie").fill("Test UI");
 await page.getByText("Créer depuis le modèle").click();
 const editor=page.locator(".cm-content");
 await expect(editor).toContainText("class Plan");
 const save=page.getByText("Enregistrer le brouillon");
 const check=page.getByText("Valider sur données synthétiques");
 const publish=page.getByText("Publier une version");
 await editor.click();
 await page.keyboard.press("Control+Home");
 await page.keyboard.insertText("def invalid(:\n");
 await save.click();
 await expect(page.getByText(/Brouillon r2/)).toBeVisible();
 await expect(publish).toBeDisabled();
 if(!process.env.PM_EDITOR_ORIGIN)return;
 await check.click();
 await expect(page.getByText(/SYNTAX/)).toBeVisible();
 await editor.click();await page.keyboard.press("Control+Home");
 await page.keyboard.press("Shift+ArrowDown");
 await page.keyboard.press("Backspace");
 await save.click();
 await expect(page.getByText(/Brouillon r3/)).toBeVisible();
 await check.click();
 await expect(page.getByText(/Validation réussie/)).toBeVisible();
 await publish.click();
 await page.getByRole("button",{name:/^v1 ·/}).click();
 await expect(page.locator("pre")).toContainText("class Plan");
 page.once("dialog", dialog=>dialog.accept());
 await page.getByText("Définir comme référence").click();
 await expect(page.getByText(/Référence opérateur · [a-f0-9]{8}/)).toBeVisible();
});
