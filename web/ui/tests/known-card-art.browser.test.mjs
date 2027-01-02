import test from "node:test";
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { createServer } from "vite";
import { encodeBase64UrlUtf8 } from "../src/lib/puzzles.js";
import { RANDOM_CARD_POOL_FORMAT } from "../src/lib/random-card-pool.js";

const id = "132dc07f-74e2-4bd7-bdb1-4f5d5253c7f2";
const name = "Lightning Bolt";
const puzzle = encodeBase64UrlUtf8(JSON.stringify({ version: 1, players: [
  { name: "Alice", zones: { hand: [name] } }, { name: "Bob", zones: {} },
] }));

test("known decks compose the actual hand canvas while WASM is blocked", { timeout: 210000 }, async t => {
  const server = await createServer({ logLevel: "error",
    server: { host: "127.0.0.1", port: 0, hmr: false, watch: null } });
  t.after(() => server.close());
  await server.listen();
  const browser = await chromium.launch();
  t.after(() => browser.close());
  const origin = "http://127.0.0.1:" + server.httpServer.address().port;
  for (const query of ["", "?puzzle=" + puzzle, "?deck=" + encodeBase64UrlUtf8("4 " + name) + "&security=verified"]) {
    await t.test(query ? query.split("=")[0] : "sample board", async () => {
      const page = await browser.newPage({ viewport: { width: 1500, height: 950 } });
      const errors = [], cards = [], scans = [];
      page.on("pageerror", error => errors.push(error.message));
      const trace = [];
      page.on("console", message => {
        if (message.type() === "error") trace.push(message.text().slice(0, 180));
      });
      // The sample match also starts with an undealt deck. Only the puzzle
      // specifies a visible hand before WASM finishes shuffling.
      const isDeck = !query.startsWith("?puzzle");
      const cors = { "Access-Control-Allow-Origin": "*" };
      let onBlocked, releaseEngine;
      const release = new Promise(resolve => { releaseEngine = resolve; });
      const engineBlocked = new Promise(resolve => { onBlocked = resolve; });
      await page.context().route(url => url.origin !== origin ||
        /engine_bg\.wasm|^\/cards\/|^\/catalog\/|^\/hand-frames\/|^\/random-card-pool\.json/.test(url.pathname), route => {
        const url = new URL(route.request().url());
        const path = url.pathname;
        trace.push(path + url.search);
        if (path.endsWith("engine_bg.wasm") && !url.search.includes("import") && !url.search.includes("url")) {
          onBlocked();
          if (query.startsWith("?puzzle")) return release.then(() => route.continue());
          return;
        }
        if (url.origin === origin) {
          if (path.startsWith("/cards/")) cards.push(path);
          if (path.endsWith("/random-card-pool.json")) return route.fulfill({ json: {
            format: RANDOM_CARD_POOL_FORMAT, types: ["Instant"], handChunkSize: 32,
            cards: [[name, [0], [], [], 1, 1, 1, id + "?1787678033"]],
          } });
          if (path === "/hand-frames/0.json") return route.fulfill({ json: [
            { name, mana_cost: "{R}", oracle_text: "Lightning Bolt deals 3 damage to any target." },
          ] });
          if (path.startsWith("/catalog/")) {
            if (path.endsWith("/index.json")) return route.fulfill({ json: { decks: [{ detail: "fixture.json" }] } });
            if (path.endsWith("/fixture.json")) return route.fulfill({ json: { mainboard: [{ name, count: 60 }] } });
            return route.fulfill({ json: {} });
          }
          return route.continue();
        }
        if (url.hostname === "cards.scryfall.io") {
          scans.push(url.href);
          return route.fulfill({ path: "src/assets/mtg-card-back.jpg", headers: cors });
        }
        if (url.hostname === "api.scryfall.com" && path === "/cards/" + id) {
          return route.fulfill({ json: { id, name, colors: ["R"], type_line: "Instant", set: "lea" }, headers: cors });
        }
        return route.fulfill({ status: 404, headers: cors });
      });
      try {
        const requests = [
          new RegExp("/art/front/1/3/" + id),
          ...isDeck ? [] : [new RegExp("/grid/front/1/3/" + id),
            /\/card-glint\/printings\/132\.json|api\.scryfall\.com\/cards\/132dc/,
            /\/card-glint\/shared\/.*\.(?:png|webp|svg)|cdn\.jsdelivr\.net\/gh\//],
        ];
        await Promise.all([
          engineBlocked,
          ...requests.map(pattern => page.waitForResponse(pattern, { timeout: 120000 })),
          page.goto(origin + "/" + query, { waitUntil: "domcontentloaded", timeout: 120000 }),
        ]);
        await page.evaluate(async name => {
          // Use the same module instances as the running table, including
          // Vite's development timestamps, so this reads the actual cache.
          const loaded = performance.getEntriesByType("resource");
          const moduleUrl = path => loaded.find(entry => new URL(entry.name).pathname === path)?.name || path;
          const { handFrameFace, peekHandSource } = await import(moduleUrl('/src/lib/card-glint/hand.mjs'));
          const { peekCardGlintFrame } = await import(moduleUrl('/src/lib/card-glint/session.mjs'));
          const { peekScryfallPrintingMetadata, scryfallImageUrl } = await import(moduleUrl('/src/lib/scryfall.js'));
          window.preparedHand = () => {
            const source = peekHandSource(name), url = scryfallImageUrl(name);
            const printing = peekScryfallPrintingMetadata(url);
            if (!source || !printing) return false;
            const live = { id: 7, name, mana_cost: "{R}", oracle_text: "Compiled wording", card_types: ["instant"] };
            window.dealtCanvas = peekCardGlintFrame(handFrameFace(live, { source, imageUrl: url, printing }))?.canvas;
            return Boolean(window.dealtCanvas);
          };
        }, name);
        await page.waitForFunction(() => window.preparedHand(), null, { timeout: 45000 });
        if (query.startsWith("?puzzle")) {
          await page.evaluate(() => {
            window.firstHandPaint = null;
            const draw = CanvasRenderingContext2D.prototype.drawImage;
            CanvasRenderingContext2D.prototype.drawImage = function (source, ...args) {
              if (source === window.dealtCanvas) window.reusedDeckCanvas = true;
              return draw.call(this, source, ...args);
            };
            const observe = new MutationObserver(() => {
              const el = document.querySelector('.hand-zone-row [data-card-glint-frame]');
              if (el) {
                window.firstHandPaint = el.dataset.cardGlintFrame;
                observe.disconnect();
              }
            });
            observe.observe(document.body, { childList: true, subtree: true });
          });
          releaseEngine();
          await page.waitForFunction(() => window.firstHandPaint, null, { timeout: 60000 });
          assert.equal(await page.evaluate(() => window.firstHandPaint), "ready");
          assert.equal(await page.evaluate(() => window.reusedDeckCanvas), true);
        }
        assert.deepEqual(cards, []);
        assert.deepEqual(errors, []);
        assert.equal(scans.filter(url => /\/art(?:_crop)?\//.test(url)).length, 1);
        if (isDeck) assert.ok(scans.every(url => /\/art(?:_crop)?\//.test(url)));
      } catch (error) {
        t.diagnostic(JSON.stringify({ errors, cards, scans, trace: trace.slice(-18) }));
        throw error;
      } finally {
        await page.close();
      }
    });
  }
});
