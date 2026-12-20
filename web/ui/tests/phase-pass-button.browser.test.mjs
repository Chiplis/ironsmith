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
      // Pass shows only "current → next" phase, centred in the button.
      assert.equal(await panel.locator('.action-strip-main-title-text').count(), 0, 'no separate Pass title');
      const flow = await panel.locator('.action-strip-phase-flow:not(.action-strip-phase-flow-sizer)').boundingBox();
      assert.match(await panel.locator('.action-strip-phase-flow:not(.action-strip-phase-flow-sizer)').innerText(), /→/);
      assert.ok(Math.abs(flow.y + flow.height / 2 - mainBox.y - mainBox.height / 2) <= 2, 'phase flow is centred in the button');
      const endLabel = await endTurn.evaluate(el => { const r = document.createRange(); r.selectNodeContents(el.firstChild); const b = r.getBoundingClientRect(); return { y: b.y, height: b.height }; });
      assert.ok(Math.abs(endLabel.y + endLabel.height / 2 - box.y - box.height / 2) <= 2, 'End turn is centred in its button');
      // Both shortcut badges sit in their button's bottom-right corner.
      const passHint = await panel.locator('.action-strip-main-title-row .priority-shortcut-hint').boundingBox();
      const endHint = await endTurn.locator('.priority-shortcut-hint').boundingBox();
      for (const [hint, owner] of [[passHint, mainBox], [endHint, box]]) {
        assert.ok(owner.x + owner.width - (hint.x + hint.width) <= 8, 'badge at the right edge');
        assert.ok(owner.y + owner.height - (hint.y + hint.height) <= 8, 'badge at the bottom edge');
      }
      assert.ok(Math.abs(passHint.y - endHint.y) <= 1, 'the two shortcut badges line up');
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
