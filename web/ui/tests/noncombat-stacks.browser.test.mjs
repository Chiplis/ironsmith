import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

test('noncombat targets split and rejoin, and the badge respects the target limit', async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0, hmr: false, watch: null }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, reducedMotion: 'reduce' });
    page.on('pageerror', error => console.error(error.message));
    await page.route('https://**/*', route => route.abort());
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/combat-decision.html?targetPile`,
      { waitUntil: 'domcontentloaded', timeout: 120000 });
    page.setDefaultTimeout(10000);
    const badge = n => page.locator('.pile-choice-badge').filter({ hasText: '×' + n });
    const card = id => page.locator(`.battlefield-row .game-card[data-object-id="${id}"]`).first();
    await badge(4).waitFor();
    await card(10).click();
    await badge(3).waitFor();
    const chosen = await card(10).boundingBox();
    const remaining = await card(11).boundingBox();
    assert.ok(Math.abs(chosen.x - remaining.x) > chosen.width * .8);
    await card(10).click();
    await badge(4).click();
    await badge(2).waitFor();

    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/combat-decision.html?objectPile`,
      { waitUntil: 'domcontentloaded', timeout: 120000 });
    await badge(4).click();
    await badge(2).waitFor();
    await card(10).locator('.card-selection-check').click();
    await badge(3).waitFor();
  } finally {
    await browser.close();
    await vite.close();
  }
});
