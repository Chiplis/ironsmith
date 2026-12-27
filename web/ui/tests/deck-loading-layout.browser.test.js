import test from 'node:test';
import assert from 'node:assert/strict';
import {chromium} from 'playwright';
import {createServer} from 'vite';

const COLLECTIONS = [['mono-color', 'Mono Red Burn'], ['last-major-events', 'Boros Energy'], ['last-20-events', 'Dimir Control']];
const entries = COLLECTIONS.flatMap(([collection, name], group) => Array.from({length: 4}, (_, index) => ({
  id: `deck-${group}-${index}`,
  format: 'modern',
  name: `${name} ${index + 1}`,
  archetype: name,
  event: 'MTGO Challenge',
  date: `2026-09-1${index}`,
  placement: index + 1,
  mainboardCount: 60,
  sideboardCount: 0,
  collections: [collection],
  cards: [name],
  cardNames: ['Mountain'],
  ...(index === 0 ? {artCard: 'Atraxa'} : {}),
  manaProfile: {
    colors: ['W', 'U', 'B', 'R'],
    landCount: 24,
    predominantColors: ['R'],
    predominantLands: [{name: 'Mountain', count: 8}],
    metadataCoverage: {complete: true},
  },
  detail: `details/deck-${group}-${index}.json`,
})));
const index = {schemaVersion: 1, format: 'modern', generatedAt: '2026-09-18T00:00:00Z', decks: entries};

async function openWorkspace(server, browser, {locale} = {}) {
  const page = await browser.newPage({viewport: {width: 1440, height: 900}});
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  if (locale) await page.addInitScript((value) => window.localStorage.setItem('ironsmith.locale', value), locale);
  await page.route('**/catalog/*/index.json', (route) => route.fulfill({json: index}));
  await page.route('**/catalog/*/search-index.json', (route) => route.fulfill({status: 404, body: ''}));
  await page.route('**/catalog/*/details/*.json', (route) => route.fulfill({json: {
    id: 'deck', format: 'modern', name: 'Boros Energy 4', archetype: 'Boros Energy',
    mainboard: [{name: 'Mountain', count: 60}], sideboard: [], commander: [],
  }}));
  await page.route('**/cards/*.json', (route) => route.fulfill({status: 404, body: ''}));
  await page.route('**/cards/atraxa.json', (route) => route.fulfill({json: {scryfall: {image_uris: {art_crop: 'data:image/svg+xml,%3Csvg xmlns=%22http://www.w3.org/2000/svg%22 width=%2210%22 height=%2210%22%3E%3C/svg%3E'}}}}));
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/tests/deck-loading-layout.html`, {waitUntil: 'domcontentloaded'});
  await page.locator('[data-deck-workspace]').waitFor();
  return {page, errors};
}

test('Vintage white filter includes decks with incomplete card metadata', async () => {
  const server = await createServer({server: {host: '127.0.0.1', port: 0}, logLevel: 'silent'});
  await server.listen();
  const browser = await chromium.launch();
  try {
    const {page, errors} = await openWorkspace(server, browser);
    const decks = [
      {...entries[0], id: 'vintage-white', format: 'vintage', name: 'White Vintage', manaProfile: {
        colors: ['W', 'U'], metadataCoverage: {complete: false, unresolvedCardNames: ['Black Lotus']},
      }},
      {...entries[1], id: 'vintage-red', format: 'vintage', name: 'Red Vintage', manaProfile: {
        colors: ['R'], metadataCoverage: {complete: true},
      }},
    ];
    await page.route('**/catalog/vintage/index.json', route => route.fulfill({json: {...index, format: 'vintage', decks}}));
    await page.getByLabel('Format', {exact: true}).selectOption('vintage');
    await page.getByRole('button', {name: 'Browse decks', exact: true}).click();
    const list = page.locator('[data-deck-catalog-list]');
    await page.waitForFunction(() => document.querySelectorAll('[data-deck-row]').length === 2);
    const white = page.getByRole('button', {name: 'Filter by W mana', exact: true});
    await white.click();
    await page.waitForFunction(() => document.querySelectorAll('[data-deck-row]').length === 1);
    assert.equal(await white.getAttribute('aria-pressed'), 'true');
    assert.match(await list.textContent(), /White Vintage/);
    assert.doesNotMatch(await list.textContent(), /Red Vintage/);
    // A second immediate pointer click is intentionally debounced.
    await white.press('Enter');
    await page.waitForFunction(() => document.querySelectorAll('[data-deck-row]').length === 2);
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
    await server.close();
  }
});

test('three suggested decks stay visible and assign to the selected player', async () => {
  const server = await createServer({server: {host: '127.0.0.1', port: 0}, logLevel: 'silent'});
  await server.listen();
  const browser = await chromium.launch();
  try {
    const {page, errors} = await openWorkspace(server, browser);
    const workspace = page.locator('[data-deck-workspace]');
    assert.equal(await workspace.locator('[data-deck-catalog]').count(), 0);
    assert.equal(await workspace.locator('[data-player-tabs]').count(), 1);

    await page.getByRole('button', {name: 'Browse decks', exact: true}).click();
    // First-time visitors get three distinct suggestions, fixed above the list.
    const featured = page.locator('[data-featured-decks] [data-featured-deck]');
    await featured.first().waitFor();
    assert.equal(await featured.count(), 3);
    assert.equal(new Set(await featured.evaluateAll(nodes => nodes.map(n => n.dataset.featuredDeck))).size, 3);

    // The collection chips narrow the list below to that same collection.
    const list = page.locator('[data-deck-catalog-list]');
    assert.equal(await list.locator('[data-deck-row]').count(), 12);
    await page.locator('[data-catalog-tab="last-major-events"]').click();
    await page.waitForFunction(() => document.querySelectorAll('[data-deck-row]').length === 4);
    assert.deepEqual(
      await list.locator('[data-deck-row]').evaluateAll((rows) => rows.map((row) => row.querySelector('div > div > span').textContent)),
      ['Boros Energy 4', 'Boros Energy 3', 'Boros Energy 2', 'Boros Energy 1'],
    );
    assert.equal(await page.locator('[data-catalog-tab="last-major-events"]').getAttribute('aria-pressed'), 'true');

    await page.getByRole('button', {name: 'Back to decks', exact: true}).click();
    // Normal goldfish tops out at two players; Commander opens up x4.
    assert.equal(await page.getByRole('button', {name: 'x4'}).count(), 0);
    await page.getByLabel('Format', {exact: true}).selectOption('commander');

    // The player tabs pick who a catalog deck is assigned to.
    await page.getByRole('button', {name: 'x4'}).click();
    const tabs = page.locator('[data-player-tab]');
    assert.equal(await tabs.count(), 4);
    await tabs.nth(2).click();
    assert.equal(await page.locator('[data-player-panel="2"]').count(), 1);
    await page.getByRole('button', {name: 'Browse decks', exact: true}).click();
    await featured.first().getByRole('button', {name: 'Use'}).click();
    // Assigning moves the target on to the next player still without a deck,
    // so the panel follows and the filled player keeps a marker on its tab.
    await page.waitForFunction(() => document.querySelector('[data-player-tab="0"]')?.getAttribute('aria-pressed') === 'true');
    assert.equal(await page.locator('[data-player-panel="0"]').count(), 1);
    await tabs.nth(2).click();
    const charlieDeck = page.getByLabel('Charlie decklist');
    await charlieDeck.waitFor();
    assert.match(await charlieDeck.inputValue(), /60 Mountain/);
    assert.equal(await page.getByLabel('Alice decklist').count(), 0);

    if (globalThis.process?.env?.DECK_LOADING_SCREENSHOT) {
      await tabs.nth(2).click();
      await page.screenshot({path: globalThis.process.env.DECK_LOADING_SCREENSHOT});
    }
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
    await server.close();
  }
});

test('the list shows at least five decks and the panel keeps copy and clear at the top', async () => {
  const server = await createServer({server: {host: '127.0.0.1', port: 0}, logLevel: 'silent'});
  await server.listen();
  const browser = await chromium.launch();
  try {
    const {page, errors} = await openWorkspace(server, browser);
    await page.getByRole('button', {name: 'Browse decks', exact: true}).click();
    await page.locator('[data-deck-row]').first().waitFor();
    assert.equal(await page.locator('[data-player-tabs]').count(), 0);
    const catalog = await page.locator('[data-deck-catalog]').boundingBox();
    assert.ok(catalog.width > page.viewportSize().width * 0.85);

    // Search, filters and deck editing use the same outlined fields as Build.
    const fields = await page.locator('[data-deck-workspace] :is(input, select, textarea)').evaluateAll(nodes =>
      [...new Set(nodes.map(node => {
        const style = getComputedStyle(node);
        return [style.backgroundColor, style.borderTopWidth, style.borderRadius].join(' ');
      }))]);
    assert.deepEqual(fields, ['rgb(28, 30, 34) 1px 6px']);
    const fullyVisibleRows = await page.locator('[data-deck-catalog-list]').evaluate((list) => {
      const bounds = list.getBoundingClientRect();
      return [...list.querySelectorAll('[data-deck-row]')]
        .filter((row) => {
          const box = row.getBoundingClientRect();
          return box.top >= bounds.top - 1 && box.bottom <= bounds.bottom + 1;
        }).length;
    });
    assert.ok(fullyVisibleRows >= 5, `expected at least 5 visible decks, saw ${fullyVisibleRows}`);

    // The screen owns its height: leftover space under the footer is a row of
    // decks the list could have had.
    const belowFooter = await page.evaluate(() => {
      const footer = document.querySelector('[data-deck-catalog]').getBoundingClientRect();
      return Math.round(window.innerHeight - footer.bottom);
    });
    assert.ok(belowFooter <= 16, `the workspace should reach the bottom (${belowFooter}px left over)`);

    // Two columns of decks, each row carrying one Use and no Copy MTGO.
    const columns = await page.locator('[data-deck-row]').evaluateAll(
      (rows) => new Set(rows.map((row) => Math.round(row.getBoundingClientRect().left))).size,
    );
    assert.equal(columns, 2);
    assert.equal(await page.locator('[data-deck-row] button').count(), await page.locator('[data-deck-row]').count());

    // A deck names the card its art comes from; one without art still gets a
    // tile rather than an empty hole.
    await page.waitForFunction(() => document.querySelectorAll('[data-deck-art="loaded"]').length > 0);
    assert.ok(await page.locator('[data-deck-art="placeholder"]').count() > 0);

    await page.locator('[data-catalog-tab="saved"]').click();
    await assert.doesNotReject(page.getByText('You have no saved decks yet.').waitFor());
    await page.locator('[data-catalog-tab="all"]').click();
    await page.locator('[data-featured-decks]').waitFor();
    await page.getByRole('button', {name: 'Back to decks', exact: true}).click();
    // No assignment tabs; the deck list is always the panel's body, with copy
    // and clear above it.
    assert.equal(await page.locator('[data-assign-tab]').count(), 0);
    const panel = page.locator('[data-player-panel="0"]');
    const [copyTop, textareaTop] = await Promise.all([
      panel.getByRole('button', {name: /Copy Alice/}).evaluate((node) => node.getBoundingClientRect().top),
      panel.getByLabel('Alice decklist').evaluate((node) => node.getBoundingClientRect().top),
    ]);
    assert.ok(copyTop < textareaTop, 'copy should sit above the deck list');
    await assert.doesNotReject(panel.getByRole('button', {name: /Clear Alice/}).waitFor());

    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
    await server.close();
  }
});

test('the workspace reads its copy from the translation catalog', async () => {
  const server = await createServer({server: {host: '127.0.0.1', port: 0}, logLevel: 'silent'});
  await server.listen();
  const browser = await chromium.launch();
  try {
    const {page, errors} = await openWorkspace(server, browser, {locale: 'es'});
    await page.getByText('Jugadores / asignación de mazos', {exact:true}).waitFor();
    await page.getByRole('button', {name:'Explorar mazos'}).click();
    for (const label of ['Explorar mazos', 'Prueba un mazo', 'Todos los mazos', 'Mis mazos']) {
      await assert.doesNotReject(page.getByText(label, {exact: true}).first().waitFor(), label);
    }
    await assert.doesNotReject(page.getByPlaceholder('Buscar por nombre, arquetipo, carta, evento…').waitFor());
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
    await server.close();
  }
});


test('Goldfish catalog scrolls inside the lobby and suggestions stay compact', async () => {
  const server = await createServer({server:{host:'127.0.0.1',port:0},logLevel:'silent'});
  await server.listen();
  const browser = await chromium.launch();
  try {
    const {page, errors} = await openWorkspace(server, browser);
    await page.route('**/catalog/*/index.json', route=>route.fulfill({json:{...index,decks:Array.from({length:120},(_,i)=>({...entries[i % entries.length],id:`scroll-${i}`}))}}));
    for (const viewport of [{width:1440,height:900},{width:1280,height:720}]) {
      await page.setViewportSize(viewport);
      await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/tests/deck-loading-layout.html?embedded`);
      await page.getByRole('button',{name:'x1',exact:true}).click();
      await page.getByRole('button', {name: 'Browse decks', exact: true}).click();
      const list = page.locator('[data-deck-catalog-list]');
      await list.locator('[data-deck-row]').first().waitFor();
      const bounds = await list.boundingBox();
      assert.ok(bounds.height > 150 && bounds.y + bounds.height < viewport.height, 'catalog fits within the window');
      const featured = page.locator('[data-featured-decks]');
      const before = await featured.boundingBox();
      assert.ok(before.height < 115, `compact suggestions: ${before.height}px`);
      await page.screenshot({path:`/tmp/ironsmith-goldfish-compact-${viewport.width}.png`});
      await list.hover();
      await page.mouse.wheel(0,500);
      await page.waitForFunction(()=>document.querySelector('[data-deck-catalog-list]').scrollTop > 0);
      assert.deepEqual(await featured.boundingBox(),before,'suggestions stay fixed while the list scrolls');
      await list.evaluate(el=>el.scrollTop=el.scrollHeight);
      await list.locator('[data-deck-row]').last().getByRole('button',{name:'Use',exact:true}).click();
      await page.locator('[data-player-tab="0"]').click();
      await page.waitForFunction(()=>document.querySelector('[data-player-panel="0"] textarea')?.value.includes('60 Mountain'));
    }
    assert.deepEqual(errors,[]);
  } finally {await browser.close();await server.close();}
});

test('saved deck deletion uses an in-app confirmation and defaults to Cancel', async t => {
  const server = await createServer({server: {host: '127.0.0.1', port: 0}, logLevel: 'silent'});
  await server.listen();
  t.after(() => server.close());
  const browser = await chromium.launch();
  t.after(() => browser.close());
  const {page, errors} = await openWorkspace(server, browser);
  await page.evaluate(async () => {
    const {saveSavedDeckPreset} = await import('/src/lib/saved-decks.js');
    await saveSavedDeckPreset('Sample', ['60 Mountain'], ['Alice'], ['modern']);
    document.documentElement.style.setProperty('--ironsmith-ui-font', 'Georgia, serif');
  });
  const presets = page.getByLabel('Saved Deck', {exact: true});
  await presets.selectOption('Sample');
  const remove = page.getByRole('button', {name: 'Delete', exact: true});
  const dialog = page.getByRole('alertdialog');
  await remove.click();
  await dialog.waitFor();
  assert.match(await dialog.innerText(), /Sample/);
  assert.equal(await dialog.getByRole('button', {name: 'Cancel'}).evaluate(node => document.activeElement === node), true);
  assert.match(await dialog.evaluate(node => getComputedStyle(node).fontFamily), /^Georgia/);
  await page.keyboard.press('Escape');
  await dialog.waitFor({state: 'detached'});
  assert.equal(await presets.inputValue(), 'Sample');
  await remove.click();
  await dialog.getByRole('button', {name: 'Delete'}).click();
  await presets.waitFor({state: 'detached'});
  assert.deepEqual(errors, []);
});
