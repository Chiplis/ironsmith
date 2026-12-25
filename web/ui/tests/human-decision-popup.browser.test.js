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
  { timeout: 60000 },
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
      const base = "http://127.0.0.1:" + server.httpServer.address().port;
      const win = page.locator(".table-phase-divider .desktop-decision-window");
      const body = win.locator(".desktop-decision-window__body");
      await page.goto(base + "/tests/diagnostics-layout.html?kind=select_options&scenario=ordering");
      await win.waitFor();
      const strip = await page.locator(".table-phase-divider").boundingBox();
      const legend = await page.locator(".phase-track-aside").boundingBox();
      const order = await win.boundingBox();
      // The prompt ends where the action column's margin begins.
      const column = await page.locator("[data-human-action-dock]").boundingBox();
      const promptRight = column.x - (strip.x + strip.width - column.x - column.width);
      assert.ok(order.x > strip.x && order.x < legend.x, "four cards extend left only as far as needed");
      assert.ok(Math.abs(order.x + order.width - promptRight) <= 1);
      assert.equal(await win.locator(".decision-stage-chip").textContent(), "Choose");
      assert.equal(await win.locator(".action-strip-decision-title").textContent(), "Order");
      assert.equal(await body.locator(".decision-section-header:visible").count(), 0);
      const cards = win.locator(".decision-ordering-option");
      const tops = await cards.evaluateAll(nodes => nodes.map(n => n.getBoundingClientRect().top));
      assert.equal(tops.length, 4);
      assert.equal(new Set(tops).size, 1, "all four cards share one row");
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

      // Long lists use the entire strip before scrolling inside the same band.
      const checkStripWindow = async (kind) => {
        await page.goto(base + `/tests/diagnostics-layout.html?kind=${kind}`);
        await win.waitFor({ timeout: 30000 });
        await page.waitForTimeout(450);
        const bounds = await win.boundingBox();
        assert.ok(Math.abs(bounds.x - strip.x) <= 1 && Math.abs(bounds.x + bounds.width - promptRight) <= 1, `${kind}: fills the strip up to the action column`);
        assert.equal(bounds.height, order.height, `${kind}: extra choices do not grow the prompt vertically`);
        assert.ok(await win.locator(".decision-stage-chip").isVisible(), `${kind}: the stage is named`);
        assert.ok(await win.locator(".action-strip-decision-title").isVisible(), `${kind}: the title is visible`);
        assert.equal(await page.locator(".battlefield-decision-disclosure-toggle").count(), 0, `${kind}: options never fold away`);

        const options = win.locator(".decision-target-option");
        assert.ok(await options.count() >= 2, `${kind}: options render in the window`);
        const first = await options.nth(0).boundingBox();
        const second = await options.nth(1).boundingBox();
        assert.equal(Math.round(second.y), Math.round(first.y), `${kind}: the first options share a row (columns)`);
        assert.ok(second.x >= first.x + first.width, `${kind}: columns run left to right`);
        assert.ok(first.height >= 24 && first.height <= 32, `${kind}: options are compact chips`);
        const metrics = await body.evaluate((node) => ({
          overflowY: getComputedStyle(node).overflowY,
          scrollWidth: node.scrollWidth,
          clientWidth: node.clientWidth,
          bottom: node.getBoundingClientRect().bottom,
        }));
        assert.equal(metrics.overflowY, "auto", `${kind}: long option lists scroll vertically`);
        assert.ok(metrics.scrollWidth <= metrics.clientWidth + 1, `${kind}: no horizontal overflow`);
        assert.ok(metrics.bottom <= bounds.y + bounds.height + 1, `${kind}: the body stays inside the window`);
        await options.last().scrollIntoViewIfNeeded();
        assert.ok(await body.evaluate(node => node.scrollTop > 0), `${kind}: scrolling reaches the last choice`);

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
