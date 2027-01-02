import test from "node:test";
import assert from "node:assert/strict";
import { Buffer } from "node:buffer";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { createServer } from "vite";

const UI_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

test(
  "decision prompts open on the middle strip with options in columns",
  { timeout: 180000 },
  async () => {
    const server = await createServer({
      root: UI_ROOT,
      server: { host: "127.0.0.1", port: 0 },
      logLevel: "silent",
    });
    let browser;
    try {
      await server.listen();
      browser = await chromium.launch();
      const page = await browser.newPage({ viewport: { width: 1365, height: 594 }, reducedMotion: 'reduce' });
      const errors = [];
      page.on("pageerror", (error) => errors.push(error.message));
      await page.route('https://**/*', route => /scryfall\.io|\.(jpg|png|webp)/.test(route.request().url())
        ? route.fulfill({ status: 200, contentType: 'image/png', body: Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR4nGP4DwQACfsD/fteaysAAAAASUVORK5CYII=', 'base64') }) : route.abort());
      await page.addInitScript(key => localStorage.setItem(key, JSON.stringify(Object.fromEntries(
        ["manamorphose", "scalding tarn", "progenitus"].map(name => [name, "https://cards.scryfall.io/art.png"])))), "ironsmith-custom-card-art-urls");
      const base = "http://127.0.0.1:" + server.httpServer.address().port;
      const win = page.locator(".table-phase-divider .desktop-decision-window");
      const body = win.locator(".desktop-decision-window__body");
      await page.goto(base + "/tests/diagnostics-layout.html?kind=select_options&scenario=ordering");
      await win.waitFor();
      const strip = await page.locator(".table-phase-divider").boundingBox();
      const order = await win.boundingBox();
      // The prompt spans the strip; its choices end where the action column begins.
      const column = await page.locator("[data-human-action-dock]").boundingBox();
      const fillsStrip = (bounds, label) => assert.ok(Math.abs(bounds.x - strip.x) <= 1
        && Math.abs(bounds.width - strip.width) <= 1 && Math.abs(bounds.height - 150) <= 1, `${label}: fills the strip at its one size`);
      const choicesClearColumn = async label => {
        const area = await body.boundingBox();
        assert.ok(area.x + area.width <= column.x, `${label}: choices stop at the action column`);
      };
      fillsStrip(order, "four cards");
      await choicesClearColumn("four cards");
      assert.equal(await win.locator(".desktop-decision-window__kicker").textContent(), "Main");
      assert.equal(await win.locator(".action-strip-decision-title").textContent(), "Order");
      assert.equal(await body.locator(".decision-section-header:visible").count(), 0);
      const cards = win.locator(".decision-ordering-option");
      const tops = await cards.evaluateAll(nodes => nodes.map(n => n.getBoundingClientRect().top));
      assert.equal(tops.length, 4);
      assert.ok(new Set(tops).size <= 2, "the cards run in columns");
      assert.ok(await body.evaluate(n => n.scrollHeight === n.clientHeight && n.scrollWidth === n.clientWidth));
      await cards.first().locator(".decision-order-arrow").last().click();
      await page.locator("[data-human-action-dock] .decision-main-button").click();
      assert.deepEqual(await page.evaluate(() => window.__dispatched), {
        type: "select_options", option_indices: [1, 0, 2, 3],
      });

      await page.setViewportSize({ width: 800, height: 594 });
      await cards.last().scrollIntoViewIfNeeded();
      assert.ok(await body.evaluate(n => n.scrollTop > 0 && n.scrollWidth === n.clientWidth),
        "when the legend disappears the whole strip is available and the last card scrolls into view");
      await page.setViewportSize({ width: 1365, height: 594 });

      await page.setViewportSize({ width: 1706, height: 800 });
      await page.goto(base + "/tests/diagnostics-layout.html?kind=select_options&scenario=library-order");
      await cards.last().waitFor();
      const positions = () => cards.evaluateAll(nodes => nodes.map(n => n.getBoundingClientRect().toJSON()));
      const wide = await positions();
      assert.equal(wide.length, 5);
      assert.ok(wide.every(rect => rect.top === wide[0].top), "five cards fit across the wide strip");
      await page.setViewportSize({ width: 1365, height: 594 });
      const narrow = await positions();
      assert.ok(narrow.every(rect => Math.abs(rect.width - narrow[0].width) < 1),
        "the last position keeps its column width");
      await cards.last().locator(".decision-order-arrow").first().click();
      await page.locator("[data-human-action-dock] .decision-main-button").click();
      assert.deepEqual(await page.evaluate(() => window.__dispatched), {
        type: "select_options", option_indices: [0, 1, 2, 4, 3],
      });

      // Long lists use the entire strip before scrolling inside the same band.
      const checkStripWindow = async (kind) => {
        await page.goto(base + `/tests/diagnostics-layout.html?kind=${kind}`);
        await win.waitFor({ timeout: 30000 });
        await page.waitForTimeout(450);
        const bounds = await win.boundingBox();
        fillsStrip(bounds, kind);
        await choicesClearColumn(kind);
        assert.equal(await win.locator(".desktop-decision-window__kicker").textContent(), "Main", `${kind}: only the phase stands beside the title`);
        assert.ok(await win.locator(".action-strip-decision-title").isVisible(), `${kind}: the title is visible`);
        assert.equal(await page.locator(".battlefield-decision-disclosure-toggle").count(), 0, `${kind}: options never fold away`);

        const options = win.locator(".decision-target-option");
        assert.ok(await options.count() >= 2, `${kind}: options render in the window`);
        const first = await options.nth(0).boundingBox();
        const second = await options.nth(1).boundingBox();
        assert.equal(Math.round(second.y), Math.round(first.y), `${kind}: the first options share a row (columns)`);
        assert.ok(second.x >= first.x + first.width, `${kind}: columns run left to right`);
        assert.ok(first.y >= bounds.y && first.y + first.height <= bounds.y + bounds.height, `${kind}: options fit the strip`);
        const metrics = await body.evaluate((node) => ({
          overflowX: getComputedStyle(node).overflowX,
          scrolls: node.scrollWidth > node.clientWidth,
          extraHeight: node.scrollHeight - node.clientHeight,
        }));
        assert.equal(metrics.overflowX, "auto", `${kind}: long option lists scroll sideways`);
        assert.ok(metrics.scrolls && metrics.extraHeight <= 1, `${kind}: one row, no vertical overflow`);
        await options.last().scrollIntoViewIfNeeded();
        assert.ok(await body.evaluate(node => node.scrollLeft > 0), `${kind}: scrolling reaches the last choice`);

        const actions = page.locator("[data-human-action-dock] .desktop-decision-window-actions");
        assert.ok(await actions.isVisible(), `${kind}: the dock keeps the decision's buttons`);
        assert.equal(await win.locator(".action-strip-submit-button, .decision-cancel-button").count(), 0, `${kind}: no buttons in the window`);

        // A card preview (fixed, z 30010) dropped over the window stays under it.
        const covered = await win.evaluate((node) => {
          const rect = node.getBoundingClientRect();
          const preview = document.createElement("div");
          preview.className = "floating-card-preview";
          Object.assign(preview.style, { position: "fixed", left: `${rect.left}px`, top: `${rect.top}px`, width: `${rect.width}px`, height: `${rect.height}px`, pointerEvents: "auto", background: "red" });
          document.body.appendChild(preview);
          const hit = document.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2);
          preview.remove();
          return !node.contains(hit);
        });
        assert.equal(covered, false, `${kind}: card previews cannot cover the prompt`);
      };
      await checkStripWindow("select_options");
      await checkStripWindow("select_objects");

      await page.locator('[data-zone-pile="graveyard"][data-zone-owner="1"]').evaluate((button) => button.click());
      const opponentGraveyardCard = page.locator('[data-zone-card="graveyard"][data-object-id="1001"]');
      await opponentGraveyardCard.waitFor({ timeout: 5000 });
      assert.match(await opponentGraveyardCard.getAttribute("title"), /2 \+1\/\+1/, "opponent zone hover details name the counter type");
      assert.equal(await opponentGraveyardCard.getAttribute("aria-label"), "Plains", "accessible card name stays concise");
      assert.deepEqual(errors, []);
    } finally {
      await browser?.close();
      await server.close();
    }
  },
);

test(
  "decision prompts fill the strip over the art of the card asking",
  { timeout: 180000 },
  async () => {
    const server = await createServer({
      root: UI_ROOT,
      server: { host: "127.0.0.1", port: 0 },
      logLevel: "silent",
    });
    let browser;
    try {
      await server.listen();
      browser = await chromium.launch();
      const page = await browser.newPage({ viewport: { width: 1365, height: 594 }, reducedMotion: 'reduce' });
      const errors = [];
      page.on("pageerror", (error) => errors.push(error.message));
      await page.route('https://**/*', route => /scryfall\.io|\.(jpg|png|webp)/.test(route.request().url())
        ? route.fulfill({ status: 200, contentType: 'image/png', body: Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR4nGP4DwQACfsD/fteaysAAAAASUVORK5CYII=', 'base64') }) : route.abort());
      await page.addInitScript(key => localStorage.setItem(key, JSON.stringify(Object.fromEntries(
        ["manamorphose", "scalding tarn", "progenitus"].map(name => [name, "https://cards.scryfall.io/art.png"])))), "ironsmith-custom-card-art-urls");
      const base = "http://127.0.0.1:" + server.httpServer.address().port;
      const win = page.locator(".table-phase-divider .desktop-decision-window");
      const body = win.locator(".desktop-decision-window__body");
      await page.goto(base + "/tests/diagnostics-layout.html?kind=select_objects");
      await win.waitFor();
      const strip = await page.locator(".table-phase-divider").boundingBox();
      const column = await page.locator("[data-human-action-dock]").boundingBox();
      const fillsStrip = (bounds, label) => assert.ok(Math.abs(bounds.x - strip.x) <= 1
        && Math.abs(bounds.width - strip.width) <= 1 && Math.abs(bounds.height - 150) <= 1, `${label}: fills the strip at its one size`);

      // The card asking for the decision is the heading, over its own art.
      await page.goto(base + "/tests/diagnostics-layout.html?kind=select_options&scenario=mana-colors");
      await win.waitFor();
      assert.equal(await win.locator(".desktop-decision-window__heading").textContent(), "Manamorphose");
      assert.equal(await win.locator(".desktop-decision-window__titlebar").innerText().then(text => text.replace(/\s+/g, " ").trim().toUpperCase()), "MANAMORPHOSE MAIN");
      await win.locator('.decision-strip-art[data-loaded="true"]').waitFor();
      fillsStrip(await win.boundingBox(), "a card prompt");

      // An ability whose source was sacrificed as a cost still shows its card.
      await page.goto(base + "/tests/diagnostics-layout.html?kind=select_objects&scenario=sacrificed-source");
      await win.waitFor();
      assert.equal(await win.locator(".desktop-decision-window__heading").textContent(), "Scalding Tarn");
      await win.locator('.decision-strip-art[data-loaded="true"]').waitFor();

      // Paying for a spell, an ability or a special action shows it too.
      await page.goto(base + "/tests/diagnostics-layout.html?kind=mana_payment&scenario=progenitus");
      const payment = page.locator(".desktop-mana-payment-panel");
      await payment.locator('.decision-strip-art[data-loaded="true"]').waitFor();
      fillsStrip(await payment.boundingBox(), "a payment");

      // A few short choices without buttons run to the end of the strip.
      await page.goto(base + "/tests/diagnostics-layout.html?kind=select_options&scenario=single-color");
      await win.waitFor();
      fillsStrip(await win.boundingBox(), "five colors");
      const lastColor = await win.locator(".decision-target-option").last().boundingBox();
      assert.ok(lastColor.x + lastColor.width > column.x + column.width / 2);

      // Hundreds of names: every one is listed, in four rows under one search.
      await page.goto(base + "/tests/diagnostics-layout.html?kind=select_options&scenario=type-search");
      await win.waitFor();
      const names = win.locator(".decision-options-many > .decision-target-option");
      await page.waitForFunction(() => document.querySelectorAll(".decision-options-many > *").length === 250);
      const rows = await names.evaluateAll(nodes => nodes.map(n => Math.round(n.getBoundingClientRect().top)));
      assert.equal(new Set(rows).size, 4);
      assert.ok(await body.evaluate(n => n.scrollHeight <= n.clientHeight + 1));
      fillsStrip(await win.boundingBox(), "250 names");
      await win.locator(".desktop-decision-window__search input").fill("Type 24");
      await page.waitForFunction(() => document.querySelectorAll(".decision-options-many > *").length === 11);
      fillsStrip(await win.boundingBox(), "a filtered list");
      assert.deepEqual(errors, []);
    } finally {
      await browser?.close();
      await server.close();
    }
  },
);
