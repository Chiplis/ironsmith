import test from "node:test";
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { createServer } from "vite";

/** Somewhere on the table that holds nothing a click could pick. */
const deadSpace = (page) => page.evaluate(async () => {
  const { castHoverTargetAtPoint } = await import("/src/lib/hand-drag-intent.js");
  const mine = document.querySelector("[data-my-zone]");
  const rect = mine.getBoundingClientRect();
  const chrome = ".game-card, button, a, input, [role='button'], [role='dialog'],"
    + " [data-action-popover], .interactive-card-frame-stage, .table-persistent-utility-strip";
  for (let y = Math.ceil(rect.top) + 10; y < rect.bottom - 10; y += 8) {
    for (let x = Math.ceil(rect.left) + 10; x < rect.right - 10; x += 8) {
      const el = document.elementFromPoint(x, y);
      if (!el || !el.closest("[data-drop-zone]") || el.closest(chrome)) continue;
      if (castHoverTargetAtPoint(x, y)) continue;
      return { x, y };
    }
  }
  return null;
});

test("hand and pseudo-hand drops fly to the stack before aiming", { timeout: 180000 }, async t => {
  const vite = await createServer({ server: { host: "127.0.0.1", port: 0 }, logLevel: "silent" });
  await vite.listen();
  const browser = await chromium.launch();
  t.after(async () => { await browser.close(); await vite.close(); });
  for (const mode of ["bolt", "overTarget", "untargeted", "two", "reduced", "pseudo", "pseudo&untargeted", "pseudo&ability", "pseudo&reduced"]) {
    const pseudo = mode.includes("pseudo");
    await t.test(mode, async () => {
      const page = await browser.newPage({ viewport: { width: 1400, height: 900 },
        reducedMotion: mode.includes("reduced") ? "reduce" : "no-preference" });
      const errors = [];
      page.on("pageerror", error => errors.push(error.message));
      await page.route("https://**", route => route.abort());
      await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/hand-cast-release.html?keyboardTargets&${mode}`);
      const hand = page.locator(pseudo ? '.pseudo-hand-zone-card[data-object-id="5"]' : '.game-card.hand-card[data-object-id="5"]').first();
      await hand.waitFor({ timeout: 10000 });
      const box = await hand.boundingBox();
      const point = await deadSpace(page);
      await page.mouse.move(box.x + box.width / 2, box.y + 24);
      await page.mouse.down();
      await page.mouse.move(point.x, point.y, { steps: 12 });
      await page.locator('[data-held-card="5"]').waitFor({ timeout: 3000 });
      assert.deepEqual(await page.evaluate(() => window.__dispatched), []);
      assert.equal(await page.locator(".cast-intent-drag-arrow").count(), 0);
      const target = page.locator('.field-card[data-object-id="20"]').first();
      if (mode === "overTarget") {
        const rect = await target.boundingBox();
        await page.mouse.move(rect.x + rect.width / 2, rect.y + rect.height / 2);
      }
      assert.equal(await page.locator('[data-keyboard-target], [data-stack-flight]').count(), 0);
      await page.mouse.up();
      if (mode === "two") {
        const choices = page.locator("[data-action-popover] [data-action-row]");
        await choices.first().waitFor({timeout:5000});
        assert.equal(await choices.count(), 2);
        assert.deepEqual(await page.evaluate(() => window.__dispatched), []);
        await choices.first().click();
      }
      const card = page.locator('.stack-card--frame[data-object-id="90"]');
      const arrow = page.locator('path[marker-end="url(#arrowhead-drag)"]');
      if (!mode.includes("reduced")) {
        await page.waitForFunction(() => document.querySelector('[data-stack-flight="5"]')?.getAnimations().length,
          null, { timeout: 5000 });
        assert.equal(await arrow.count(), 0);
        if (mode === "bolt") await page.mouse.move(950, 380);
        // Atomic: the flight can land between two separate queries.
        assert.deepEqual(await page.evaluate(() => {
          const slot = document.querySelector('.stack-card--frame[data-receiving-drop]');
          return { receiving: Boolean(slot), shown: [...(slot?.querySelectorAll("*") ?? [])]
            .filter(node => getComputedStyle(node).visibility !== "hidden").map(node => node.className) };
        }), { receiving: true, shown: [] });
      }
      await card.waitFor({ timeout: 5000 });
      assert.equal(await page.locator("[data-stack-flight]").count(), 0);
      assert.equal(await page.evaluate(() => window.__dispatched.length), 1);
      if (mode.includes("untargeted")) assert.equal(await arrow.count(), 0);
      else {
        if (mode === "bolt") {
          await page.waitForFunction(() => window.__arrow?.x === 950 && window.__arrow?.y === 380, null, {timeout:3000});
        }
        await page.mouse.move(1000, 350);
        await page.waitForFunction(() => document.querySelector('path[marker-end="url(#arrowhead-drag)"]')?.getAttribute("d"),
          null, { timeout: 3000 });
        assert.equal(await page.evaluate(() => window.__arrow.fromId), 90);
        const rect = await card.boundingBox();
        const start = await arrow.evaluate(node => { const p = node.getPointAtLength(0); return [p.x, p.y]; });
        assert.ok(start[0] >= rect.x - 14 && start[0] <= rect.x + rect.width + 14
          && start[1] >= rect.y - 14 && start[1] <= rect.y + rect.height + 14);
        if (mode === "bolt") {
          await page.mouse.click(point.x, point.y);
          await page.waitForFunction(() => window.__cancelled === 1, null, {timeout:3000});
        } else if (mode === "overTarget") {
          await target.click();
          await page.waitForFunction(() => window.__dispatched.some(c => c.type === "select_targets"), null, {timeout:3000});
        }
      }
      assert.deepEqual(errors, []);
      await page.close();
    });
  }
});

test("a legal target finishes its CardGlint frame while the cast arrow stays on it", { timeout: 120000 }, async () => {
  const vite = await createServer({ server: { host: "127.0.0.1", port: 0 }, logLevel: "silent" });
  await vite.listen();
  const browser = await chromium.launch();
  let release;
  const gate = new Promise(resolve => { release = resolve; });
  try {
    const page = await browser.newPage({ viewport: { width: 1400, height: 900 } });
    await page.addInitScript(() => localStorage.setItem("ironsmith.battlefieldAppearance", JSON.stringify({ compactCards: false })));
    await page.route("**/card-glint/**/magic-presentation.js", async route => {
      await gate;
      await route.continue();
    });
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.route("https://**", route => route.abort());
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/hand-cast-release.html?keyboardTargets`);
    const hand = page.locator('.game-card.hand-card[data-object-id="5"]');
    const start = await hand.boundingBox();
    const point = await deadSpace(page);
    await page.mouse.move(start.x + start.width / 2, start.y + 24);
    await page.mouse.down();
    await page.mouse.move(point.x, point.y, {steps:12});
    await page.mouse.up();
    await page.locator('.stack-card--frame[data-object-id="90"]').waitFor({timeout:5000});
    const target = page.locator('.field-card.target-legal[data-object-id="20"]');
    await target.locator(".card-frame-fallback").waitFor();
    const box = await target.boundingBox();
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await page.locator('.field-card.target-legal:hover[data-object-id="20"]').waitFor();
    release();
    await target.locator('[data-card-glint-frame="ready"]').waitFor();
    await target.locator(".simple-card-frame").waitFor({ state: "detached" });
    assert.ok(await target.evaluate(card => card.matches(":hover")));
    assert.ok(await page.locator('path[marker-end="url(#arrowhead-drag)"]').isVisible());
    assert.deepEqual(errors, []);
  } finally { release(); await browser.close(); await vite.close(); }
});

test("board-only targeting and payment", {timeout:120000}, async t => {
  const vite = await createServer({ server: { host: "127.0.0.1", port: 0 }, logLevel: "silent" });
  await vite.listen();
  const browser = await chromium.launch();
  t.after(async () => { await browser.close(); await vite.close(); });
  for (const mode of ["self", "double", "mixed"]) {
    await t.test(mode, async () => {
      const page = await browser.newPage({viewport:{width:1440,height:900}, reducedMotion:"reduce"});
      page.setDefaultTimeout(6000);
      const errors = [];
      page.on("pageerror", error => errors.push(error.message));
      await page.route("https://**", route => route.abort());
      await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/hand-cast-release.html?bolt&keyboardTargets&pay&${mode}`, {timeout:45000});
      const box = await page.locator('.hand-card[data-object-id="5"]').boundingBox();
      const point = await deadSpace(page);
      await page.mouse.move(box.x+box.width/2,box.y+24);
      await page.mouse.down();
      await page.mouse.move(point.x, point.y, {steps:12});
      await page.mouse.up();
      await page.locator('.stack-card--frame[data-object-id="90"]').waitFor();
      const prompt = page.locator('.desktop-decision-window');
      if (mode === "mixed") {
        await prompt.waitFor();
      } else {
        await page.locator('.decision-cancel-button:visible').first().waitFor();
        assert.equal(await prompt.count(),0);
        assert.equal(await page.locator('.decision-submit-button:visible').count(),0);
        if (mode === "double") {
          await page.locator('[data-player-target-name="1"]:visible').first().click();
          assert.equal(await page.evaluate(()=>window.__dispatched.length),1);
        }
        await page.locator('[data-player-target-name="0"]:visible').first().click();
        await page.locator('.desktop-mana-payment-panel').waitFor();
        assert.deepEqual(await page.evaluate(()=>window.__dispatched.at(-1)),{
          type:"select_targets", targets:(mode === "double" ? [1,0] : [0]).map(player=>({kind:"player",player})),
        });
        await page.waitForFunction(n => document.querySelectorAll('path[marker-end="url(#arrowhead-confirmed)"][d^="M"]').length === n, mode === "double" ? 2 : 1);
        assert.equal(await page.locator('.player-header-perspective-menu:visible').count(),0);
        // Probe the actual stacking order, even when the current curve misses the panel.
        assert.ok(await page.evaluate(() => {
          const overlay = document.querySelector('.action-arrow-overlay');
          const panel = document.querySelector('.desktop-mana-payment-panel');
          const rect = panel.getBoundingClientRect();
          overlay.style.setProperty("pointer-events", "all", "important");
          const layers = document.elementsFromPoint(rect.x + rect.width / 2, rect.y + rect.height / 2);
          overlay.style.removeProperty("pointer-events");
          const menu = layers.findIndex(node => panel.contains(node));
          return menu >= 0 && layers.indexOf(overlay) > menu;
        }), "payment is painted over targeting arrows");
        await page.keyboard.press("Escape");
        await page.waitForFunction(() => !document.querySelector('path[marker-end="url(#arrowhead-confirmed)"]'));
      }
      assert.deepEqual(errors,[]);
      await page.close();
    });
  }
});
