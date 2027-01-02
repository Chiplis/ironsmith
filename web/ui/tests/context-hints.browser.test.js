import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

test('table opens directly and teaches the current shortcut on hover or focus', async t => {
  const server = await createServer({ server: { host: '127.0.0.1', port: 0, watch: null }, logLevel: 'silent' });
  t.after(() => server.close());
  await server.listen();
  const browser = await chromium.launch();
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
  await page.route('https://**/*', route => route.abort());
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/tests/zone-piles-table.html?decisionDock&utilities&mulligan`);
  const tooltip = page.locator('.shortcut-hint');
  const menu = page.locator('.topbar-brand-menu-trigger');
  await menu.waitFor();
  assert.equal(await page.getByRole('dialog').count(), 0);
  assert.equal(await page.getByRole('button', { name: 'Lobby' }).count(), 0);
  for (const [selector, key] of [['.action-strip-mulligan-button', '0'], ['.action-strip-advance-button', '1'], ['.hand-card', 'H']]) {
    await page.locator(selector).first().hover();
    await tooltip.waitFor({ timeout: 2500 });
    assert.equal(await tooltip.locator('kbd').textContent(), key);
    const box = await tooltip.boundingBox();
    assert.ok(box.x >= 0 && box.y >= 0 && box.x + box.width <= 1280 && box.y + box.height <= 720);
    if (key === 'H') {
      const neighbor = page.locator('.hand-card').nth(1);
      for (const lift of ['-100px', '0px']) {
        await neighbor.evaluate((card, y) => { card.style.translate = `0 ${y}`; }, lift);
        await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
        const hint = await tooltip.boundingBox();
        const highest = await page.locator('.hand-card').evaluateAll(cards =>
          Math.min(...cards.map(card => card.getBoundingClientRect().top)));
        assert.ok(hint.y + hint.height <= highest, 'H hint clears the entire hand');
      }
    }
    await page.mouse.move(1, 1);
    await tooltip.waitFor({ state: 'hidden' });
  }
  await page.evaluate(async () => {
    const { setShortcutPreset } = await import('/src/lib/keyboard-preferences.js');
    setShortcutPreset('classic');
  });
  await page.locator('.action-strip-mulligan-button').hover();
  await tooltip.waitFor({ timeout: 2500 });
  assert.equal(await tooltip.locator('kbd').textContent(), 'Alt+0');
  await page.mouse.move(1, 1);
  await page.keyboard.press('Tab');
  await menu.focus();
  await tooltip.waitFor({ timeout: 2500 });
  assert.equal(await tooltip.locator('kbd').textContent(), '?');
  await page.keyboard.press('?');
  await page.getByRole('dialog', { name: 'Keyboard shortcuts' }).waitFor();
  assert.equal(await tooltip.count(), 0);
  await page.keyboard.press('Escape');
  await menu.click();
  for (const name of ['Lobby', 'Build', 'Tutorial']) {
    assert.ok(await page.getByRole('button', { name, exact: true }).isVisible(), name);
  }
  assert.equal(await page.getByRole('dialog').locator('.topbar-discord-trigger, .topbar-github-trigger').count(), 2);
  await page.getByRole('tab', {name: 'Settings'}).click();
  await page.getByRole('checkbox', {name: 'Show shortcut hints'}).click();
  await page.keyboard.press('Escape');
  await page.locator('.action-strip-mulligan-button').hover();
  await page.waitForTimeout(500);
  assert.equal(await tooltip.count(), 0);
});
