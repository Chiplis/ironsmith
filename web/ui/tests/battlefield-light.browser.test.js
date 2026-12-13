import test from "node:test";
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { createServer } from "vite";

test("combat, turn light and mana effects share a noninteractive overlay", async () => {
  const server = await createServer({server:{host:"127.0.0.1", port:0}, logLevel:"silent"});
  await server.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({viewport:{width:960,height:620}});
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.route("https://**/*", route => route.abort());
    await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/tests/combat-decision.html?effects`);
    await page.locator(".table-atmosphere").waitFor();
    assert.equal(await page.locator(".table-atmosphere").evaluate(el => getComputedStyle(el).pointerEvents), "none");
    await page.locator(".combat-crest").first().waitFor();
    assert.ok(await page.locator(".turn-lit").count());
    await page.evaluate(() => window.dispatchEvent(new CustomEvent("ironsmith:game-effect-animations-debug", {
      detail:{events:["damage","mana_added"].map(kind => ({
        type:"engine-effect", kind, id:kind, stableIds:[10], playerKey:"0", value:2, text:"{U}{G}"
      }))}
    })));
    await page.locator(".game-fx-mana-mote").first().waitFor({state:"attached",timeout:2500});
    await page.waitForFunction(() => !document.querySelector(".game-fx-mana-mote"));
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
    await server.close();
  }
});
