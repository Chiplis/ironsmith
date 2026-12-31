import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

test('combat declarations show only the main button: no strip, no instructions', async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch();
  try {
    for (const compactCards of [true, false]) {
      const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
      await page.addInitScript(value => localStorage.setItem('ironsmith.battlefieldAppearance',
        JSON.stringify({ compactCards: value, compactLands: true })), compactCards);
      await page.route('https://**/*', route => route.abort());
      await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/zone-piles-table.html?decisionDock&combatCycle&utilities`);
      const button = page.locator('[data-human-action-dock] .decision-main-button');
      const next = page.getByRole('button', { name: 'Next decision', exact: true });
      for (const label of [/^no attackers/i, /^no blockers/i]) {
        await button.filter({ hasText: label }).waitFor();
        assert.equal(await page.locator('.desktop-decision-window').count(), 0);
        assert.equal(await page.getByText(/choose (attackers|blockers)/i).count(), 0);
        assert.ok(await page.locator('.topbar-phase-shell').isVisible(), 'the phase track stays in place');
        await next.click();
      }
      await page.close();
    }
  } finally {
    await browser.close();
    await vite.close();
  }
});
