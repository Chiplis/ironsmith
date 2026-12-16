import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

test(
  'local frames, fonts, set icons and printing metadata need only the illustration from Scryfall',
  { timeout: 90000 },
  async () => {
    const vite = await createServer({
      server: { host: '127.0.0.1', port: 0, hmr: false, watch: null },
      logLevel: 'error',
    });
    await vite.listen();
    const browser = await chromium.launch();
    try {
      const page = await browser.newPage(),
        unexpected = [],
        art = [],
        local = [];
      const origin = 'http://127.0.0.1:' + vite.httpServer.address().port;
      await page.route('**/*', (route) => {
        const url = new URL(route.request().url());
        if (url.origin === origin) {
          if (url.pathname.startsWith('/card-glint/')) local.push(url.pathname);
          return route.continue();
        }
        if (url.hostname === 'cards.scryfall.io' && url.pathname.startsWith('/art_crop/')) {
          art.push(url.pathname);
          return route.fulfill({
            path: 'src/assets/mtg-card-back.jpg',
            headers: { 'Access-Control-Allow-Origin': '*' },
          });
        }
        unexpected.push(url.href);
        return route.abort();
      });
      await page.goto(origin + '/tests/card-glint.html?warm');
      const result = await page.evaluate(async () => {
        const { resolveScryfallImageUrl, resolveScryfallPrintingMetadata, resolveScryfallFlavorText } =
          await import('/src/lib/scryfall.js');
        const { renderCardGlint } = await import('/src/lib/card-glint/session.mjs');
        const { cardGlintFace } = await import('/src/lib/card-glint/card.mjs');
        const imageUrl = await resolveScryfallImageUrl('Lightning Bolt');
        const [printing, flavor] = await Promise.all([
          resolveScryfallPrintingMetadata(imageUrl),
          resolveScryfallFlavorText(imageUrl),
        ]);
        const face = cardGlintFace(
          { name: 'Lightning Bolt', type_line: 'Instant', mana_cost: '{R}' },
          { imageUrl, printing },
        );
        for (const style of ['match', '4ed', '8ed', 'm21']) {
          await renderCardGlint({ ...face, printingChoice: { style } });
        }
        return {
          id: printing.id,
          artist: printing.artist,
          icon: printing.printingSymbol.code,
          flavorMatches: flavor === (printing.flavor_text ?? '').trim(),
        };
      });
      assert.ok(result.artist && result.icon && result.flavorMatches);
      assert.ok(art.some((path) => path.includes(result.id)));
      assert.deepEqual(unexpected, []);
      assert.equal(local.filter((path) => path.endsWith('/' + result.id.slice(0, 3) + '.json')).length, 1);
      assert.ok(local.some((path) => path.endsWith('/sets.json')));
      for (const extension of ['.svg', '.png', '.ttf'])
        assert.ok(
          local.some((path) => path.includes('/shared/') && path.endsWith(extension)),
          extension,
        );
    } finally {
      await browser.close();
      await vite.close();
    }
  },
);
