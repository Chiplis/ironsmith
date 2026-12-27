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
  for (const viewport of [{ width: 1350, height: 750 }, { width: 844, height: 390 }]) {
    const page = await browser.newPage({ viewport, reducedMotion: "no-preference" });
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.route("https://**/*", route => route.abort());
    await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/tests/hand-cast-release.html?lighting`, { timeout: 120000 });
    const rim = page.locator(".hand-rim-light");
    const turn = page.locator('.battlefield-life.turn-lit, [data-active-turn="true"] .mobile-mtga-hud-life').first();
    const current = page.locator(".action-current:visible").first();
    await current.waitFor();
    await rim.first().waitFor();
    assert.deepEqual(await rim.evaluateAll(lights => lights.map(light => light.parentElement.dataset.objectId)), ["5", "7"]);
    assert.equal(await page.locator(".card-payment-unproven .card-action-border")
      .evaluate(el => getComputedStyle(el).borderColor), "rgb(255, 255, 255)");

    const playable = rim.first().locator("..");
    assert.equal(await playable.evaluate(el => getComputedStyle(el).boxShadow), "none");
    assert.equal(await playable.locator(".card-action-border").isVisible(), false);
    assert.notEqual(await rim.first().evaluate(el => getComputedStyle(el).boxShadow), "none");

    // The life total carries the player colour instead of the turn sun.
    assert.equal(await turn.evaluate(el => getComputedStyle(el, "::after").display), "none");
    const viewportLight = rim.first().locator(".hand-rim-viewport");
    for (const [light, sheet, pseudo] of [[viewportLight, "rim", "::before"], [current, "current", null]]) {
      const result = await light.evaluate(async (el, pseudo) => {
        const style = getComputedStyle(el, pseudo);
        const image = new Image();
        image.src = style.backgroundImage.match(/url\("(.+?)"\)/)?.[1] || "";
        await image.decode();
        return [style.display, style.pointerEvents, style.animationName, image.src];
      }, pseudo);
      assert.deepEqual(result.slice(0, 2), ["block", "none"]);
      assert.equal(result[2], sheet === "rim" ? "hand-rim-row, hand-rim-lap" : "action-light-cycle");
      assert.ok(result[3].endsWith(`/${sheet}.webp`));
    }
    // Seek the actual CSS animation. Each quarter lap should bring the
    // brightest part of the glow to the next edge in clockwise order.
    const lap = await viewportLight.evaluate(async el => {
      const style = getComputedStyle(el, "::before");
      const image = new Image();
      image.src = style.backgroundImage.match(/url\("(.+?)"\)/)[1];
      await image.decode();
      const canvas = document.createElement("canvas");
      const width = canvas.width = image.width / 8;
      const height = canvas.height = image.height / 12;
      const ctx = canvas.getContext("2d", { willReadFrequently: true });
      const animations = el.getAnimations({ subtree: true });
      if (animations.length !== 2 || animations.some(a => a.effect.getTiming().iterations !== Infinity)) {
        throw new Error("The rim must keep moving after the first lap");
      }
      const edges = [];
      for (let frame = 0; frame < 96; frame++) {
        for (const animation of animations) {
          animation.pause();
          animation.currentTime = (96 + frame + .5) * 40 + animation.effect.getTiming().delay;
        }
        const col = Math.round(-new DOMMatrix(style.transform).m41 * 8 / parseFloat(style.width));
        const row = Math.round(-parseFloat(style.translate.split(" ")[1] || "0") * 12 / 100);
        if (row * 8 + col !== frame) throw new Error(`Unexpected rim position at frame ${frame}`);
        ctx.clearRect(0, 0, width, height);
        ctx.drawImage(image, -col * width, -row * height);
        const pixels = ctx.getImageData(0, 0, width, height).data;
        const alpha = (x, y) => pixels[(y * width + x) * 4 + 3];
        if (alpha(width / 2, height / 2)) throw new Error("Rim covers card face");
        for (let x = 0; x < width; x++) {
          if (alpha(x, 0) || alpha(x, height - 1)) throw new Error("Vertical sprite bleed");
        }
        for (let y = 0; y < height; y++) {
          if (alpha(0, y) || alpha(width - 1, y)) throw new Error("Horizontal sprite bleed");
        }
        if (frame % 24 === 0) {
          const midpoints = [alpha(width / 2, 21), alpha(width - 22, height / 2),
            alpha(width / 2, height - 22), alpha(21, height / 2)];
          edges.push(midpoints.indexOf(Math.max(...midpoints)));
        }
      }
      return edges;
    });
    assert.deepEqual(lap, [0, 1, 2, 3]);
    const button = page.locator("button:has(> .action-current):visible").first();
    const highlight = await current.evaluate(el => {
      const style = getComputedStyle(el);
      return [style.backgroundColor, style.backgroundBlendMode];
    });
    assert.deepEqual(highlight, ["rgb(34, 197, 94)", "luminosity"], "the sprite supplies light over the local accent");
    await button.evaluate(el => el.setAttribute("aria-disabled", "true"));
    assert.equal(await current.count(), 0);
    await button.evaluate(el => el.setAttribute("aria-disabled", "false"));
    await current.waitFor();
    await page.emulateMedia({ reducedMotion: "reduce" });
    assert.equal(await page.evaluate(() => document.getAnimations().some(a => ["hand-rim-row", "hand-rim-lap", "action-light-cycle"].includes(a.animationName))), false);
    assert.ok(await rim.first().isVisible());
    assert.ok(await current.isVisible());
    for (const quality of ["low", "off", "high"]) {
      await page.evaluate(async quality => (await import("/src/hooks/useGraphicsQuality.js")).setGraphicsQuality(quality), quality);
      await rim.first().waitFor({ state: quality === "high" ? "visible" : "hidden" });
      assert.equal(await current.isVisible(), quality === "high");
      assert.equal(await playable.locator(".card-action-border").isVisible(), quality !== "high");
    }
    await page.evaluate(() => window.__setPriority(1, 1));
    await page.locator("button.decision-main-button[data-local-action=false]:disabled:visible").first().waitFor();
    assert.equal(await current.count(), 0);
    await page.evaluate(() => window.__setPriority(0, 1));
    await current.waitFor();
    await page.waitForFunction(() => {
      const light = document.querySelector('button.decision-main-button[data-local-action="true"]:enabled > .action-current');
      return light && getComputedStyle(light).backgroundColor === "rgb(242, 140, 40)";
    });
    await button.click();
    await page.waitForFunction(() => window.__dispatched.some(command => command.action_index === 3));
    assert.deepEqual(errors, []);
    await page.close();
  }
});
