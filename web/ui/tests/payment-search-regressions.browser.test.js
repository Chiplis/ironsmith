import test from "node:test";
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { createServer } from "vite";

test("Pay survives a replacement plan and viewed search cards select legal candidates", async () => {
  const vite = await createServer({server:{host:"127.0.0.1",port:0},logLevel:"silent"});
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({viewport:{width:1400,height:900}});
    const errors = [];
    page.on("pageerror", e => errors.push(e.message));
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/payment-search-regressions.html`, {waitUntil:"domcontentloaded"});
    await page.getByRole("button", {name: "Pay", exact:true}).click();
    await page.waitForFunction(() => JSON.parse(document.querySelector("[data-commands]").textContent).length === 1);
    assert.deepEqual(JSON.parse(await page.locator("[data-commands]").textContent()), [{type:"mana_payment",response:{action:"confirm",plan_id:"initial",request_hash:"request"}}]);
    await page.getByRole("button", {name: "Finish planning"}).click();
    await page.waitForTimeout(50);
    assert.equal(JSON.parse(await page.locator("[data-commands]").textContent()).length, 1);
    await page.getByRole("button", {name: "Fetch land",exact:true}).click();
    assert.equal(await page.getByRole("button", {name:"Lightning Bolt", exact:true}).count(), 0);
    assert.equal(await page.locator('.decision-option-row[aria-pressed="true"]').count(),0);
    await page.locator(".decision-option-row").filter({hasText:"Swamp"}).click();
    // The only choice allowed is complete with one card, so it submits itself.
    await page.waitForFunction(() => JSON.parse(document.querySelector("[data-commands]").textContent).length === 2);
    assert.deepEqual(JSON.parse(await page.locator("[data-commands]").textContent()).at(-1), {type:"select_objects",object_ids:[11]});
    assert.deepEqual(errors, []);
  } finally { await browser.close(); await vite.close(); }
});


test("editing a payment source stops optional optimization and automatically submits preferences", async () => {
  const vite = await createServer({server:{host:"127.0.0.1",port:0},logLevel:"silent"});
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({viewport:{width:1400,height:900}});
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/payment-editor.html`, {waitUntil:"domcontentloaded"});
    await page.waitForFunction(() => JSON.parse(document.querySelector('[data-background]').textContent).starts === 1);
    await page.getByRole('button', { name: 'Choose payment for Prism', exact: true }).click();
    await page.waitForTimeout(200);
    await page.getByRole('dialog', { name: 'Choose payment source' }).locator('[data-action-row]').nth(1).click();
    await page.waitForFunction(() => JSON.parse(document.querySelector('[data-background]').textContent).stops === 1);
    await page.waitForFunction(() => JSON.parse(document.querySelector('[data-commands]').textContent).length === 1);
    assert.deepEqual(JSON.parse(await page.locator('[data-commands]').textContent())[0].response.required_activations.map(pin => pin.source_id), ['2']);
    assert.equal(JSON.parse(await page.locator('[data-background]').textContent()).starts, 1);
  } finally { await browser.close(); await vite.close(); }
});
