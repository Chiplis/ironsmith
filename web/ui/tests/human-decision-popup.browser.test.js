import test from "node:test";
import assert from "node:assert/strict";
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
      // The prompt is a window on the middle strip, from the stops legend to
      // the screen's right edge; its buttons stay in the bottom-right dock.
      const checkStripWindow = async (kind) => {
        await page.goto(base + `/tests/diagnostics-layout.html?kind=${kind}`);
        const win = page.locator(".table-phase-divider .desktop-decision-window");
        await win.waitFor({ timeout: 30000 });
        await page.waitForTimeout(450);
        const bounds = await win.boundingBox();
        const legend = await page.locator(".phase-track-aside").boundingBox();
        assert.ok(Math.abs(bounds.x + bounds.width - 1365) <= 1, `${kind}: the window reaches the right edge`);
        assert.ok(Math.abs(bounds.x - legend.x) <= 2, `${kind}: the window starts at the stops legend`);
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
        const body = await win.locator(".desktop-decision-window__body").evaluate((node) => ({
          overflowY: getComputedStyle(node).overflowY,
          scrollWidth: node.scrollWidth,
          clientWidth: node.clientWidth,
          bottom: node.getBoundingClientRect().bottom,
        }));
        assert.equal(body.overflowY, "auto", `${kind}: long option lists scroll vertically`);
        assert.ok(body.scrollWidth <= body.clientWidth + 1, `${kind}: no horizontal overflow`);
        assert.ok(body.bottom <= bounds.y + bounds.height + 1, `${kind}: the body stays inside the window`);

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
