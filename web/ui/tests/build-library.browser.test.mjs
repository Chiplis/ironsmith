import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

test('Library browses definitions across sets, filters sources, and keeps navigation independent', { timeout: 60000 }, async () => {
  const server = await createServer({ server: { host: '127.0.0.1', port: 0, hmr: false }, logLevel: 'error' });
  await server.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.route('https://**', route => route.abort());
    await page.route('**/custom-sets/index.json', route => route.fulfill({ json: { sets: [] } }));
    await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/tests/build-workspace.html`);
    await page.evaluate(async () => {
      const { saveCommunityItem } = await import('/src/lib/community-library.js');
      const { validateMechanic } = await import('/src/lib/custom-mechanics.js');
      for (const [name, reminder] of [['Embers', 'Draw a card.'], ['Tides', 'Draw two cards.']]) {
        const def = validateMechanic({ keyword: 'Kindle', reminder });
        await saveCommunityItem('set', { name, cards: [{ id: name, draft: { faces: [{ name: `${name} Mage`, cardTypes: ['Creature'], subtypes: ['Moonkin'], oracleText: 'Kindle' }], customMechanics: [def], customSubtypes: [{ singular: 'moonkin', plural: 'moonkin', family: 'Creature' }] } }] });
      }
    });
    await page.getByRole('button', { name: 'Build', exact: true }).click();
    await page.getByRole('tab', { name: 'Sets', exact: true }).click();
    await page.getByLabel('Custom set name', { exact: true }).fill('Unsaved set');
    await page.getByRole('button', { name: /Set mechanics/ }).click();
    assert.equal(await page.getByLabel('Custom set name', { exact: true }).inputValue(), 'Unsaved set');
    await page.getByRole('tab', { name: 'Library', exact: true }).click();
    await page.getByRole('button', { name: 'Refresh library', exact: true }).waitFor();
    await page.getByText('Embers Mage', { exact: true }).waitFor();
    await page.getByRole('button', { name: 'Mechanics', exact: true }).click();
    const panel = page.getByRole('tabpanel', { name: 'Library', exact: true });
    const list = panel.getByTestId('build-catalog-list').first();
    assert.equal(await list.locator('li > div > details').count(), 2);
    assert.equal(await panel.getByTestId('mechanics-panel').count(), 0);
    const editor = panel.getByText('Official mechanics & personal mechanic editor', { exact: true });
    await editor.click();
    await panel.getByTestId('mechanics-panel').waitFor();
    await editor.click();
    await list.locator('summary').first().click();
    await list.getByText('Draw a card.', { exact: true }).waitFor();
    await page.getByLabel('Source set', { exact: true }).selectOption('Tides');
    assert.equal(await list.locator('li > div > details').count(), 1);
    await list.locator('summary').click();
    await list.getByText('Draw two cards.', { exact: true }).waitFor();
    await page.getByRole('button', { name: 'Subtypes', exact: true }).click();
    await list.locator('summary').click();
    await list.getByText('Tides Mage', { exact: true }).waitFor();
    await page.getByLabel('Search library').fill('missing');
    await panel.getByText('No matching entries.', { exact: true }).filter({ visible: true }).waitFor();
    await page.getByLabel('Search library').fill('');
    await page.screenshot({ path: '/tmp/build-library.png' });
    await page.setViewportSize({ width: 390, height: 844 });
    assert.equal(await page.getByRole('tabpanel', { name: 'Library', exact: true }).evaluate(el => el.scrollWidth <= el.clientWidth), true);
    await page.screenshot({ path: '/tmp/build-library-mobile.png' });
    await page.getByRole('tab', { name: 'Sets', exact: true }).click();
    assert.equal(await page.getByLabel('Custom set name', { exact: true }).inputValue(), 'Unsaved set');
    await page.getByRole('tab', { name: 'Card', exact: true }).click();
    await page.getByLabel('Card name', { exact: true }).waitFor();
    assert.deepEqual(errors, []);
  } finally { await browser.close(); await server.close(); }
});

test('Library stays interactive while indexing shipped sets and reuses them on reopen', { timeout: 90000 }, async t => {
  const server = await createServer({ server: { host: '127.0.0.1', port: 0, hmr: false }, logLevel: 'error' });
  await server.listen();
  t.after(() => server.close());
  const browser = await chromium.launch();
  t.after(() => browser.close());
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.route('https://**', route => route.abort());
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/tests/build-workspace.html`);
  const { sets } = await page.evaluate(async () => (await fetch('custom-sets/index.json')).json());
  const total = sets.reduce((count, set) => count + set.cardCount, 0);
  const paths = new Set(sets.map(set => '/' + set.bundlePath));
  let downloads = 0;
  page.on('request', request => { if (paths.has(new URL(request.url()).pathname)) downloads++; });

  // Hold one response so a fast machine cannot mask a wait-for-everything regression.
  let release;
  const held = new Promise(resolve => { release = resolve; });
  await page.route('**/' + sets.at(-1).bundlePath, async route => { await held; await route.continue(); });
  await page.getByRole('button', { name: 'Build', exact: true }).click();
  const tab = name => page.getByRole('tab', { name, exact: true });
  const panel = page.getByRole('tabpanel', { name: 'Library', exact: true });
  const refresh = panel.getByRole('button', { name: 'Refresh library' });
  const search = panel.getByRole('searchbox', { name: 'Search library' });
  await page.evaluate(() => {
    window.libraryLongTasks = [];
    new PerformanceObserver(list => {
      for (const task of list.getEntries()) window.libraryLongTasks.push(task.duration);
    }).observe({ type: 'longtask' });
  });
  await tab('Library').click();
  try {
    const card = panel.getByTestId('build-catalog-list').locator('summary').first();
    await card.waitFor();
    assert.ok(await refresh.isDisabled(), 'partial results are usable while another set is pending');
    await search.fill(sets[0].name);
    await panel.getByTestId('build-catalog-list').getByText(sets[0].name, { exact: true }).first().waitFor();
    await search.clear();
  } finally {
    release();
  }
  await panel.locator('[aria-label="Refresh library"]:enabled').waitFor();
  assert.equal(await panel.getByRole('alert').count(), 0);
  await panel.getByText(`${total} / ${total} entries`, { exact: true }).waitFor();
  for (const kind of ['Mechanics', 'Subtypes']) {
    await panel.getByRole('button', { name: kind, exact: true }).click();
    await panel.getByTestId('build-catalog-list').locator('summary').first().waitFor();
  }
  const firstLoad = downloads;
  assert.equal(firstLoad, sets.length);
  await tab('Card').click();
  await tab('Library').click();
  await panel.getByText(`${total} / ${total} entries`, { exact: true }).waitFor();
  await panel.locator('[aria-label="Refresh library"]:enabled').waitFor();
  assert.equal(downloads, firstLoad, 'browsing the same shipped sets should not download them again');
  const longest = await page.evaluate(() => Math.max(0, ...window.libraryLongTasks));
  assert.ok(longest < 500, `Library blocked the UI thread for ${longest}ms`);
  assert.deepEqual(errors, []);
});
