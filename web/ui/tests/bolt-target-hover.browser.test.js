import test from "node:test";
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { createServer } from "vite";

test("Lightning Bolt hover does not remeasure zone piles", { timeout: 120000 }, async (t) => {
  const vite = await createServer({ server: { host: "127.0.0.1", port: 0 }, logLevel: "silent" });
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    // Random opening hands cannot guarantee the spell or four legal targets.
    const puzzle = { version: 1, players: [
      { name: "Smith", life: 20, zones: { hand: ["Lightning Bolt"], battlefield: ["Mountain", "Grizzly Bears", "Llanowar Elves"], library: ["Forest"] } },
      { name: "Bob", life: 20, zones: { battlefield: ["Grizzly Bears", "Llanowar Elves"], library: ["Forest"] } },
    ] };
    await page.addInitScript(() => {
      localStorage.setItem("ironsmith.showShortcutsOnStart", "false");
      localStorage.setItem("ironsmith.graphicsQuality", "off");
    });
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/?puzzle=${Buffer.from(JSON.stringify(puzzle)).toString("base64url")}`, { waitUntil: "domcontentloaded" });
    await page.locator(".decision-main-button:visible").first().waitFor({ timeout: 90000 });
    const bolt = page.locator('.hand-card[data-card-name="Lightning Bolt"]').first();
    await page.locator('.battlefield-row-card[data-card-name="Mountain"]').first().waitFor();
    const box = await bolt.boundingBox();
    await page.mouse.move(box.x + box.width / 2, box.y + 24);
    await page.mouse.down();
    await page.mouse.move(400, 470, { steps: 12 });
    await page.mouse.up();
    await page.locator(".game-card.field-card.target-legal").nth(3).waitFor({ timeout: 10000 });
    const targets = await page.locator(".game-card.field-card.target-legal:visible")
      .evaluateAll(cards => cards.map(card => card.dataset.objectId));
    assert.equal(targets.length, 4);
    // Exclude the casting layout transition from the hover-only measurement.
    await page.waitForTimeout(900);
    await page.evaluate(() => {
      window.__pileReads = 0;
      for (const pile of document.querySelectorAll(".player-zone-piles")) {
        const measure = pile.getBoundingClientRect.bind(pile);
        pile.getBoundingClientRect = () => { window.__pileReads++; return measure(); };
      }
      window.__hoverFrames = [];
      let last = performance.now();
      const tick = at => {
        window.__hoverFrames.push(at - last);
        last = at;
        window.__hoverRaf = requestAnimationFrame(tick);
      };
      window.__hoverRaf = requestAnimationFrame(tick);
    });
    for (let i = 0; i < 24; i++) {
      const id = targets[i % targets.length];
      const selector = `.game-card.target-legal[data-object-id="${id}"]`;
      await page.locator(selector).hover({ timeout: 4000 });
      // After release the lift is CSS-driven. The drag-only .hovered class
      // no longer tracks the pointer once the targeting decision is open.
      await page.waitForFunction(selector => {
        const card = document.querySelector(selector + ":hover");
        return card && parseFloat(getComputedStyle(card).scale) > 1;
      }, selector, { timeout: 3000 });
    }
    const result = await page.evaluate(() => {
      cancelAnimationFrame(window.__hoverRaf);
      return { reads: window.__pileReads, maxFrame: Math.max(...window.__hoverFrames) };
    });
    assert.equal(result.reads, 0, "target highlights must not trigger zone-pile geometry reads");
    t.diagnostic(`Maximum frame interval across 24 target switches: ${result.maxFrame.toFixed(1)} ms`);
    await page.keyboard.press("Escape");
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
    await vite.close();
  }
});
