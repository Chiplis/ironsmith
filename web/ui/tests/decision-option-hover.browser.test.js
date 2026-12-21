import test from "node:test";
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { createServer } from "vite";

const ART = "https://cards.scryfall.io/art_crop/front/a/b/x.jpg";
const PRINTING = {
  name: "Fixture Card",
  frame: "2015",
  type_line: "Creature",
  image_uris: { art_crop: ART, normal: ART },
};

async function withFixture(run) {
  const vite = await createServer({ server: { host: "127.0.0.1", port: 0 }, logLevel: "silent" });
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1500, height: 950 }, reducedMotion: "reduce" });
    const errors = [];
    page.on("pageerror", (error) => errors.push(String(error?.message || error)));
    // Echo the requested name back: the image lookup keys on it, and without a
    // match the card frame never reports ready and the preview stays hidden.
    const named = (url) => {
      const parsed = new URL(url);
      return parsed.searchParams.get("exact")
        || parsed.searchParams.get("fuzzy")
        || decodeURIComponent(parsed.pathname.split("/").pop().replace(/\.json$/, ""));
    };
    await page.route("**/api.scryfall.com/**", (r) =>
      r.fulfill({ json: { ...PRINTING, name: named(r.request().url()) } }));
    await page.route("**/cards/*.json", (r) =>
      r.fulfill({ json: { scryfall: { ...PRINTING, name: named(r.request().url()) } } }));
    await page.route("**/cards.scryfall.io/**", (r) => r.fulfill({
      contentType: "image/svg+xml",
      headers: { "access-control-allow-origin": "*" },
      body: '<svg xmlns="http://www.w3.org/2000/svg" width="488" height="680"><rect width="488" height="680" fill="#dac9a8"/></svg>',
    }));
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/decision-option-hover.html`);
    await page.locator(".decision-option-row").first().waitFor({ timeout: 30000 });
    await run(page);
    assert.deepEqual(errors, [], "no page errors");
  } finally {
    await browser.close();
    await vite.close();
  }
}

// Target rows by the object they stand for, not by index: the decision renders
// both a strip and a panel, so indices are not stable. Playwright's .hover()
// can also land without leaving the previous row, hiding the mouseleave these
// handlers depend on, so move the pointer explicitly.
async function hoverOptionFor(page, objectId) {
  const row = page.locator(`[data-decision-option-object="${objectId}"]`).first();
  const box = await row.boundingBox();
  await page.mouse.move(box.x + (box.width / 2), box.y + (box.height / 2));
}

async function hoverOptionWithoutObject(page) {
  const row = page.locator(".decision-option-row:not([data-decision-option-object])").first();
  const box = await row.boundingBox();
  await page.mouse.move(box.x + (box.width / 2), box.y + (box.height / 2));
}

async function moveAway(page) {
  await page.mouse.move(750, 20);
}

test("choice previews clear the middle strip and fade in place, including on short screens", { timeout: 120000 }, async () => {
  await withFixture(async (page) => {
    await page.emulateMedia({ reducedMotion: "no-preference" });
    const preview = page.locator('.floating-card-preview[data-preview-object-id="20"]');
    const row = page.locator('.desktop-decision-window [data-decision-option-object="20"]');
    const submit = row.locator("..").locator(".decision-target-quick-submit");
    for (const height of [950, 594]) {
      await page.setViewportSize({ width: 1500, height });
      await row.hover();
      await page.waitForFunction(() => {
        const preview = document.querySelector('.floating-card-preview[data-preview-object-id="20"]');
        return preview && getComputedStyle(preview).opacity === "1";
      });
      const frame = await preview.boundingBox();
      const druid = await page.locator('.game-card[data-object-id="20"]').boundingBox();
      const strip = await page.locator(".desktop-decision-window").boundingBox();
      const choice = await row.boundingBox();
      const action = await submit.boundingBox();
      assert.ok(frame.y >= strip.y + strip.height && frame.y + frame.height <= height);
      assert.ok(frame.x >= druid.x + druid.width || frame.x + frame.width <= druid.x,
        "the permanent remains visible beside its preview");
      const label = await row.locator(".decision-object-label").boundingBox();
      assert.ok(action.y >= choice.y && action.y + action.height <= choice.y + choice.height);
      assert.ok(action.x >= label.x + label.width && action.x + action.width <= choice.x + choice.width,
        "Submit fits inside the option without covering the label");
      assert.equal(await preview.locator(".inspector-priority-settings").count(), 0);
      await submit.hover();
      assert.deepEqual(await preview.boundingBox(), frame, "Submit is part of the same preview");
      await preview.evaluate(node => {
        window.exitFrames = [];
        const sample = () => {
          if (!node.dataset.previewObjectId) return;
          const { x, y, width, height } = node.getBoundingClientRect();
          window.exitFrames.push({ x, y, width, height });
          requestAnimationFrame(sample);
        };
        sample();
      });
      if (height === 594) await page.mouse.move(frame.x + 10, frame.y + 10);
      else await moveAway(page);
      await preview.waitFor({state: "detached", timeout: 5000});
      const exitFrames = await page.evaluate(() => window.exitFrames);
      assert.ok(exitFrames.length > 1);
      for (const bounds of exitFrames) assert.deepEqual(bounds, frame, "no jump during fade");
    }
  });
});

test("an option for a pseudo-hand card lifts it in the hand without opening a frame", { timeout: 120000 }, async () => {
  await withFixture(async (page) => {
    const handCard = page.locator('[data-hand-host] .game-card.hand-card[data-object-id="50"]');
    await handCard.waitFor({ timeout: 10000 });
    await hoverOptionFor(page, 50);
    await page.waitForFunction(
      () => document.querySelector('[data-hand-host] .game-card[data-object-id="50"]')?.classList.contains("hovered"),
      null,
      { timeout: 10000 },
    );
    await page.waitForTimeout(800);
    // The preview never even picks the card up, so it cannot fade in later.
    assert.equal(
      await page.locator('.floating-card-preview[data-preview-object-id="50"]').count(),
      0,
      "the hand lift is the preview; no frame opens",
    );
    // A battlefield option still takes its object into the preview.
    await hoverOptionFor(page, 20);
    await page.locator('.floating-card-preview[data-preview-object-id="20"]').first().waitFor({ state: "attached", timeout: 10000 });
  });
});

test("an option with no object behind it leaves the board alone", { timeout: 120000 }, async () => {
  await withFixture(async (page) => {
    await hoverOptionWithoutObject(page);
    await page.waitForTimeout(900);
    assert.equal(await page.evaluate(() => window.__hovered ?? null), null);
    assert.deepEqual(await page.evaluate(() => window.__zoneViews), []);
    assert.equal(
      await page.locator('.floating-card-preview[data-visible="true"]').count(),
      0,
      "nothing to preview means nothing is previewed",
    );
  });
});

test("clicking the object itself takes the option that names it", { timeout: 120000 }, async () => {
  await withFixture(async (page) => {
    assert.equal(await page.evaluate(() => window.__dispatched ?? null), null);

    await page.locator('.game-card[data-object-id="20"]').first().click();
    await page.waitForFunction(() => window.__dispatched != null, null, { timeout: 10000 });

    // Option 0 is the one naming object 20, and single-select submits at once.
    assert.deepEqual(await page.evaluate(() => window.__dispatched.command), {
      type: "select_options",
      option_indices: [0],
    });
  });
});

test("inspecting an unrelated permanent keeps its menu inside the locked frame", { timeout: 120000 }, async () => {
  await withFixture(async (page) => {
    // Object 10 is on the battlefield but no option stands for it.
    await page.locator('.game-card[data-object-id="10"]').first().click();
    const frame = page.locator('.floating-card-preview[data-locked="true"][data-visible="true"]');
    const settings = frame.locator(".inspector-priority-settings");
    await settings.waitFor({timeout: 5000});
    const visual = await frame.locator(".card-frame-presentation__visual").boundingBox();
    const menu = await settings.boundingBox();
    assert.ok(menu.x >= visual.x && menu.x - visual.x < 16);
    assert.ok(menu.y + menu.height <= visual.y + visual.height && visual.y + visual.height - menu.y - menu.height < 16);
    await page.evaluate(() => window.addEventListener("ironsmith:priority-menu", () => { window.menuOpened = true; }));
    await settings.click();
    assert.equal(await page.evaluate(() => window.menuOpened), true);
    assert.equal(await page.evaluate(() => window.__dispatched ?? null), null,
      "an unrelated card must not take an option");
  });
});
