import test from 'node:test';
import process from 'node:process';
import assert from 'node:assert/strict';
import {chromium} from 'playwright';
import {createServer} from 'vite';

test('phased-out permanents show at half opacity on the battlefield', {timeout: 150000}, async () => {
  const vite = await createServer({server: {host: '127.0.0.1', port: 0, hmr: false, watch: null}, logLevel: 'error'});
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({viewport: {width: 960, height: 680}, reducedMotion: 'reduce'}), errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.route('https://**', route => route.abort());
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/phased-out-permanent.html`, {timeout: 90000});
    await page.locator('.game-card').first().waitFor();
    const opacity = (id, index) => page.locator(`.game-card[data-object-id="${id}"]`).nth(index)
      .evaluate(node => Number(getComputedStyle(node).opacity));
    // Portrait cards first, then the compact battlefield tiles.
    for (const index of [0, 1]) {
      assert.equal(await opacity(1, index), 1, 'a present permanent is opaque');
      assert.equal(await opacity(2, index), 0.5);
      assert.equal(await opacity(3, index), 0.5, 'tapped');
      assert.ok(await opacity(4, index) < 0.5, 'a card being moved keeps its drag opacity');
    }
    await page.locator('.game-card[data-object-id="3"]').first().hover();
    await page.waitForTimeout(300);
    assert.equal(await opacity(3, 0), 0.5, 'hovering a tapped one does not restore it');
    if (process.env.PHASE_SHOT) await page.screenshot({path: process.env.PHASE_SHOT});
    assert.deepEqual(errors, []);
  } finally { await browser.close(); await vite.close(); }
});
