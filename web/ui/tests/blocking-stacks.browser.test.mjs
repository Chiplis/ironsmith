import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

function createCombatFixtureServer() {
  return createServer({
    optimizeDeps: {entries: ['tests/combat-decision.html']},
    server: {host: '127.0.0.1', port: 0, hmr: false, watch: null},
    logLevel: 'silent',
  });
}

test('stack badges pair blockers, while a card face takes the entire selection', async () => {
  const vite = await createCombatFixtureServer();
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
    page.setDefaultTimeout(8000);
    page.on('pageerror', error => console.error(error.message));
    await page.route('https://**/*', route => route.abort());
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/combat-decision.html?blocking`, { waitUntil: "domcontentloaded", timeout: 90000 });
    const card = id => page.locator(`.battlefield-row .game-card[data-object-id="${id}"]`).first();
    const select = page.getByRole('button', { name: 'Select all 4 blockers' });
    const pair = page.getByRole('button', { name: 'Block 3 attackers one-to-one' });
    const arrows = async count => {
      await page.waitForFunction(n => JSON.parse(document.querySelector('[data-combat-arrows]').dataset.combatArrows).length === n, count);
      return JSON.parse(await page.locator('[data-combat-arrows]').getAttribute('data-combat-arrows'));
    };
    const scale = () => select.evaluate(el => Number(el.closest('.battlefield-row').dataset.sceneScale));
    const initialScale = await scale();
    await select.click();
    await pair.click();
    const blocks = await arrows(3);
    assert.deepEqual(blocks.map(a => a.toId).sort(), [20, 21, 22]);
    const draftScale = await card(10).evaluate(el => Number(el.closest('.battlefield-row').dataset.sceneScale));
    assert.ok(draftScale < initialScale && draftScale >= 0.91 * initialScale);
    for (const block of blocks) await card(block.fromId).click();
    await arrows(0);
    await select.click();
    assert.equal(await scale(), initialScale);
    await card(20).click();
    assert.ok((await arrows(4)).every(a => a.toId === 20));
    await page.getByRole('button', { name: 'Block 2 attackers one-to-one' }).waitFor();
  } finally {
    await browser.close();
    await vite.close();
  }
});
