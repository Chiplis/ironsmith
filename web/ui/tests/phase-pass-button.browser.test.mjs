import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';
import { fileURLToPath } from 'node:url';

test('End turn button sits beside the main decision and toggles passing', async () => {
  const server = await createServer({ root: fileURLToPath(new URL('..', import.meta.url)),
    optimizeDeps: { entries: ['tests/diagnostics-layout.html'] },
    server: { host: '127.0.0.1', port: 0, hmr: false, watch: null }, logLevel: 'silent' });
  await server.listen();
  const browser = await chromium.launch();
  try {
    for (const width of [1024, 1365]) {
      const page = await browser.newPage({ viewport: { width, height: 768 }, reducedMotion: 'reduce' });
      page.setDefaultNavigationTimeout(120000);
      const errors = [];
      page.on('pageerror', error => errors.push(error.message));
      await page.route('https://**/*', route => route.abort());
      await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/tests/diagnostics-layout.html?kind=priority&scenario=phase-controls`, { waitUntil: 'domcontentloaded' });
      const endTurn = page.getByRole('button', { name: 'End turn', exact: true });
      await endTurn.waitFor();
      await page.waitForTimeout(650);
      const main = page.locator('.battlefield-human-decision-panel .decision-main-button:visible').first();
      const mainBox = await main.boundingBox();
      const box = await endTurn.boundingBox();
      assert.ok(box.x >= mainBox.x + mainBox.width - 2 && box.x - mainBox.x - mainBox.width <= 12);
      assert.ok(Math.abs(box.y + box.height / 2 - mainBox.y - mainBox.height / 2) < 8);
      const panel = page.locator('.battlefield-human-decision-panel');
      const phase = await panel.locator('.action-strip-current-phase').boundingBox();
      const pass = await panel.locator('.action-strip-main-title-text').boundingBox();
      const passHint = await panel.locator('.action-strip-main-title-row .priority-shortcut-hint').boundingBox();
      const endHint = await endTurn.locator('.priority-shortcut-hint').boundingBox();
      assert.ok(phase.y >= mainBox.y && phase.y + phase.height <= pass.y, 'phase sits above Pass inside the button');
      assert.ok(Math.abs(pass.y + pass.height / 2 - endHint.y - endHint.height / 2) <= 1,
        'Pass and the End turn shortcut share a center line');
      assert.equal(passHint.y, endHint.y, 'the two shortcut badges line up');
      const face = el => {
        const style = getComputedStyle(el);
        return { radius: style.borderRadius, fill: style.backgroundImage, border: style.borderColor };
      };
      const primary = await main.evaluate(face);
      const secondary = await endTurn.evaluate(face);
      assert.equal(secondary.radius, primary.radius);
      assert.match(primary.fill, /linear-gradient/);
      assert.match(secondary.fill, /linear-gradient/);
      assert.notEqual(secondary.fill, primary.fill);
      assert.notEqual(secondary.border, primary.border);
      assert.equal(await endTurn.getAttribute('aria-pressed'), 'false');
      await endTurn.click();
      assert.equal(await endTurn.getAttribute('aria-pressed'), 'true');
      await endTurn.click();
      assert.equal(await endTurn.getAttribute('aria-pressed'), 'false');
      for (const query of ['kind=priority&scenario=opponent-turn', 'kind=mana_payment']) {
        await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/tests/diagnostics-layout.html?${query}`, { waitUntil: 'domcontentloaded' });
        // Mana payment leaves this container empty, so it has no visible box.
        await page.locator('.battlefield-human-quick-controls').waitFor({ state: 'attached' });
        assert.equal(await endTurn.count(), 0, `End turn must be hidden for ${query}`);
      }
      if (width === 1365) await page.screenshot({ path: '/tmp/ironsmith-phase-pass.png' });
      assert.deepEqual(errors, []);
      await page.close();
    }
  } finally { await browser.close(); await server.close(); }
});
