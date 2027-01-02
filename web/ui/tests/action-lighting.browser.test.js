import assert from "node:assert/strict";
import test from "node:test";
import { chromium } from "playwright";
import { createServer } from "vite";

test("action lights follow availability, graphics quality and motion preferences", { timeout: 240000 }, async t => {
  const server = await createServer({ server: { host: "127.0.0.1", port: 0, hmr: false }, logLevel: "silent" });
  await server.listen();
  t.after(() => server.close());
  const browser = await chromium.launch();
  t.after(() => browser.close());
  for (const [viewport, mobile] of [[{ width: 1350, height: 750 }, false], [{ width: 844, height: 390 }, true]]) {
    const page = await browser.newPage({ viewport, reducedMotion: "no-preference" });
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.route("https://**/*", route => route.abort());
    await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/tests/hand-cast-release.html?lighting`, { timeout: 120000 });
    const rim = page.locator(".hand-rim-light");
    const turn = page.locator('.battlefield-life.turn-lit, [data-active-turn="true"] .mobile-mtga-hud-life').first();
    const current = page.locator(".action-current:visible").first();
    const button = page.locator("button:has(> .action-current):visible").first();
    await button.waitFor();
    await rim.first().waitFor();
    assert.deepEqual(await rim.evaluateAll(lights => lights.map(light => light.parentElement.dataset.objectId)), ["5", "7"]);
    assert.equal(await page.locator(".card-payment-unproven .card-action-border")
      .evaluate(el => getComputedStyle(el).borderColor), "rgb(255, 255, 255)");

    const playable = rim.first().locator("..");
    assert.equal(await playable.evaluate(el => getComputedStyle(el).boxShadow), "none");
    assert.equal(await playable.locator(".card-action-border").isVisible(), false);
    assert.ok(await rim.evaluateAll(lights => lights.every(light =>
      getComputedStyle(light).boxShadow !== "none"
      && getComputedStyle(light).pointerEvents === "none"
      && light.getAnimations({ subtree: true }).length === 0
    )), "playable hand cards have a static, non-interactive glow");

    // The life total carries the player colour instead of the turn sun.
    assert.equal(await turn.evaluate(el => getComputedStyle(el, "::after").display), "none");
    // The desktop action column intentionally uses flat buttons.
    assert.equal(await current.isVisible(), mobile);
    if (mobile) {
      const sprite = await current.evaluate(async el => {
        const style = getComputedStyle(el);
        const image = new Image();
        image.src = style.backgroundImage.match(/url\("(.+?)"\)/)?.[1] || "";
        await image.decode();
        return [style.display, style.pointerEvents, style.animationName, image.src];
      });
      assert.deepEqual(sprite.slice(0, 3), ["block", "none", "action-light-cycle"]);
      assert.ok(sprite[3].endsWith("/current.webp"));
      const highlight = await current.evaluate(el => {
        const style = getComputedStyle(el);
        return [style.backgroundColor, style.backgroundBlendMode];
      });
      assert.deepEqual(highlight, ["rgb(34, 197, 94)", "luminosity"], "the sprite supplies light over the local accent");
      await button.evaluate(el => el.setAttribute("aria-disabled", "true"));
      assert.equal(await current.count(), 0);
      await button.evaluate(el => el.setAttribute("aria-disabled", "false"));
      await current.waitFor();
    }
    await page.emulateMedia({ reducedMotion: "reduce" });
    assert.equal(await page.evaluate(() => document.getAnimations().some(a => a.animationName === "action-light-cycle")), false);
    assert.ok(await rim.first().isVisible());
    assert.equal(await current.isVisible(), mobile);
    for (const quality of ["low", "off", "high"]) {
      await page.evaluate(async quality => (await import("/src/hooks/useGraphicsQuality.js")).setGraphicsQuality(quality), quality);
      await rim.first().waitFor({ state: quality === "high" ? "visible" : "hidden" });
      assert.equal(await current.isVisible(), mobile && quality === "high");
      assert.equal(await playable.locator(".card-action-border").isVisible(), quality !== "high");
    }
    await page.evaluate(() => window.__setPriority(1, 1));
    await page.locator("button.decision-main-button[data-local-action=false]:disabled:visible").first().waitFor();
    assert.equal(await current.count(), 0);
    await page.evaluate(() => window.__setPriority(0, 1));
    await button.waitFor();
    if (mobile) {
      await current.waitFor();
      assert.equal(await current.evaluate(el => getComputedStyle(el).backgroundColor),
        "rgb(34, 197, 94)", "local priority keeps the local accent on the opponent's turn");
    }
    await button.click();
    await page.waitForFunction(() => window.__dispatched.some(command => command.action_index === 3));
    assert.deepEqual(errors, []);
    await page.close();
  }
});
