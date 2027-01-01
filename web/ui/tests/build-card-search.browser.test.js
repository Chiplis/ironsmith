import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

test('Build searches supported and custom cards and retains the card editor', { timeout: 60000 }, async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.route('https://**', route => route.abort());
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/build-card-search.html`);
    const button = name => page.getByRole('button', { name, exact: true });
    const search = page.getByRole('searchbox', { name: 'Search cards' });
    const name = page.getByRole('textbox', { name: 'Card name' });
    await button('Build').click();
    await search.fill('Light');
    await button('Lightning Bolt').waitFor();
    await search.press('ArrowDown');
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => document.querySelector('.card-forge-inline-name').value === 'Lightning Bolt');
    await page.getByRole('combobox', { name: 'Player' }).selectOption('1');
    await page.getByRole('combobox', { name: 'Zone' }).selectOption('graveyard');
    await page.getByRole('checkbox', { name: 'Skip triggers' }).check();
    await button('Add to game').click();
    await page.getByRole('dialog').waitFor({ state: 'hidden' });
    assert.deepEqual(await page.evaluate(() => window.additions[0]), { kind: 'supported', args: [1, 'Lightning Bolt', 'graveyard', true] });

    await button('Build').click();
    await button('New card').click();
    await name.fill('Cleveland');
    await button('Save card').click();
    await page.getByRole('status').filter({ hasText: 'Saved Cleveland.' }).waitFor();
    await button('New card').click();
    await page.getByRole('checkbox', { name: 'Include custom cards' }).check();
    await search.fill('Cleveland');
    await button('Cleveland · Custom').click();
    await button('Add to game').click();
    await page.getByRole('dialog').waitFor({ state: 'hidden' });
    assert.equal(await page.evaluate(() => window.additions[1].kind), 'custom');
    assert.equal(await page.evaluate(() => window.additions[1].args.draft.faces[0].name), 'Cleveland');

    await button('Build').click();
    await button('Expand preview').click();
    assert.equal(await page.getByRole('combobox', { name: 'Layout' }).count(), 0, 'the expanded card hides the other column');
    await page.keyboard.press('Escape');
    assert.equal(await name.inputValue(), 'Cleveland');
    await page.setViewportSize({ width: 390, height: 844 });
    await search.fill('Forest');
    await button('Forest').waitFor();
    await search.press('Escape');
    await button('Forest').waitFor({ state: 'hidden' });
    assert.equal(await name.inputValue(), 'Cleveland');
    assert.equal(await page.getByRole('dialog').count(), 1);
    const dialog = await page.getByRole('dialog').boundingBox();
    assert.ok(dialog.x >= -1 && dialog.x + dialog.width <= 391);
    await page.screenshot({ path: '/tmp/ironsmith-build-search.png' });
    assert.deepEqual(errors, []);
  } finally { await browser.close(); await vite.close(); }
});
