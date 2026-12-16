import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

test('combat instructions share the phase strip and disappear on priority', async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
    await page.route('https://**/*', route => route.abort());
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/zone-piles-table.html?decisionDock&combatCycle&utilities`);
    const hint = page.locator('.table-phase-divider .phase-combat-hint');
    const legend = page.locator('.phase-track-stop-legend');
    const next = page.getByRole('button', { name: 'Next decision', exact: true });
    await hint.waitFor();
    await page.evaluate(() => document.fonts.ready);
    async function checkHint(label) {
      await hint.filter({ hasText: label }).waitFor();
      const box = await hint.boundingBox();
      const stops = await legend.boundingBox();
      const brand = await page.locator('.navigation-utility-controls').boundingBox();
      assert.ok(box.x > stops.x + stops.width && box.x + box.width < brand.x);
      assert.ok(Math.abs(box.y - stops.y) < 1 && Math.abs(box.height - stops.height) < 1);
      assert.equal(await page.locator('[data-human-action-dock] .combat-floating-hint strong').count(), 0);
    }
    await checkHint(/choose attackers/i);
    await next.click();
    await checkHint(/choose blockers/i);
    await page.setViewportSize({ width: 860, height: 800 });
    await legend.waitFor({ state: 'hidden' });
    const narrow = await hint.boundingBox();
    assert.ok(narrow.x + narrow.width <= 860);
    assert.ok(await hint.evaluate(el => el.scrollHeight <= el.clientHeight));
    await next.click();
    await hint.waitFor({ state: 'detached' });
  } finally {
    await browser.close();
    await vite.close();
  }
});
