import assert from "node:assert/strict";
import test from "node:test";
import { chromium } from "playwright";
import { createServer } from "vite";

test("flying uses compositor motion and keyword shaders sleep until visible or changed", async t => {
  const server = await createServer({ server: { host: "127.0.0.1", port: 0, watch: null, hmr: false }, logLevel: "silent" });
  await server.listen();
  t.after(() => server.close());
  const browser = await chromium.launch({ args: ["--enable-unsafe-swiftshader"] });
  t.after(() => browser.close());
  const page = await browser.newPage();
  await page.route("**/aura-demo", route => route.fulfill({
    contentType: "text/html",
    body: '<div class="game-card" style="width:150px;height:210px;position:relative"><span></span><canvas style="position:absolute"></canvas></div>',
  }));
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port + '/aura-demo');
  await page.evaluate(async () => {
    const { animateFlyingCard, registerKeywordAura, FX } = await import("/src/lib/keyword-fx/keyword-fx.js");
    const card = document.querySelector(".game-card");
    const front = card.querySelector("canvas");
    const shadow = card.querySelector("span");
    const original = CanvasRenderingContext2D.prototype.drawImage;
    window.copies = 0;
    CanvasRenderingContext2D.prototype.drawImage = function (...args) {
      if (this.canvas === front) window.copies++;
      return original.apply(this, args);
    };
    window.stopFlight = animateFlyingCard(shadow, .5);
    window.startShield = () => registerKeywordAura({ card, front, spec: { flags: FX.hexproof } });
  });
  const card = page.locator(".game-card");
  const flying = () => card.evaluate(el => el.getAnimations({ subtree: true }).length);
  assert.equal(await flying(), 2);
  assert.equal(await page.evaluate(() => window.copies), 0);
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.waitForFunction(() => !document.getAnimations().length);
  assert.equal(await card.evaluate(el => getComputedStyle(el).translate), "0px -9px");
  await page.evaluate(() => { window.shield = window.startShield(); });
  await page.waitForFunction(() => window.copies > 0);
  const assertSleeping = async () => {
    await page.waitForTimeout(150);
    const count = await page.evaluate(() => window.copies);
    await page.waitForTimeout(1100);
    assert.equal(await page.evaluate(() => window.copies), count);
    return count;
  };
  const still = await assertSleeping();
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.waitForFunction(n => window.copies >= n + 3, still);
  assert.equal(await flying(), 2);
  await card.evaluate(el => { el.style.left = "-1000px"; });
  const hidden = await assertSleeping();
  await card.evaluate(el => { el.style.left = "0px"; });
  await page.waitForFunction(n => window.copies > n, hidden);
  await page.evaluate(() => { window.stopFlight(); window.shield.dispose(); });
  assert.equal(await flying(), 0);
  await assertSleeping();
});
