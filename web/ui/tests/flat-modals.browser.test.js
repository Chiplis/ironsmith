import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

const SURFACE = 'rgb(16, 17, 19)';

// Each modal, and the control that opens it.
const MODALS = [
  ['decklist', '[data-open="decklist"]'],
  ['log', '[data-open="log"]'],
  ['random game', '[data-open="random"]'],
  ['add card', '[data-open="addcard"]'],
  ['diagnostics', '[data-open="diagnostics"]'],
  ['verify match', '[data-open="verify"]'],
  ['card forge', '[data-open="forge"]'],
  ['loop proposal', '[data-open="loop"]'],
  ['priority preferences', '[data-open="priority"]'],
  ['lobby', '[data-open="lobby"]'],
  ['table settings', '.topbar-menu-trigger'],
];

// One type scale everywhere: five sizes, nothing under 12px, nothing lighter
// than medium. Rendered cards and keycaps keep their own typography.
const textOffScale = (element) => {
  const scale = new Set([12, 14, 15, 17, 20]);
  const found = [];
  const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const owner = node.parentElement;
    if (!node.textContent.trim() || !owner.getClientRects().length) continue;
    if (owner.closest('.sr-only, code, kbd, .game-card, [data-card-era], .card-glint-live')) continue;
    const style = getComputedStyle(owner);
    const size = Math.round(parseFloat(style.fontSize) * 10) / 10;
    if (!scale.has(size) || Number(style.fontWeight) < 500) {
      found.push(`${size}px/${style.fontWeight} "${node.textContent.trim().slice(0, 24)}"`);
    }
  }
  return found;
};

// Dialogs that are not Radix sheets but share the type scale.
const SURFACES = [
  ['keyboard shortcuts', '[data-open="shortcuts"]', '.keyboard-shortcuts-panel'],
  ['load decks', '[data-open="loaddecks"]', '.deck-loading-screen'],
];

test('every modal wears the flat dark chrome', async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/flat-modals.html`);
    await page.locator('[data-open="decklist"]').waitFor();

    for (const [name, opener] of MODALS) {
      await page.locator(opener).first().click();
      const sheet = page.locator('[data-slot="sheet-content"]');
      await sheet.waitFor();
      const chrome = await sheet.evaluate((element) => {
        const style = getComputedStyle(element);
        const header = element.querySelector('[data-slot="sheet-header"]');
        const title = element.querySelector('[data-slot="sheet-title"]');
        const ornament = getComputedStyle(element, '::before');
        return {
          background: style.backgroundColor,
          gradient: style.backgroundImage,
          floating: element.matches('[data-side="center"]:not(.workspace-sheet, .play-workspace)'),
          borderWidth: style.borderTopWidth,
          radius: style.borderTopLeftRadius,
          header: header ? getComputedStyle(header).backgroundColor : null,
          titleFont: title ? getComputedStyle(title).fontFamily : null,
          ornament: ornament.content,
        };
      });
      assert.equal(chrome.background, SURFACE, `${name} surface`);
      assert.equal(chrome.gradient, 'none', `${name} keeps no gradient`);
      assert.equal(chrome.borderWidth, chrome.floating ? '1px' : '0px', `${name} border`);
      assert.equal(chrome.radius, chrome.floating ? '10px' : '0px', `${name} corner radius`);
      assert.equal(chrome.ornament, 'none', `${name} rune ornament`);
      if (chrome.header !== null) assert.equal(chrome.header, SURFACE, `${name} header`);
      if (chrome.titleFont !== null) {
        assert.ok(/Rajdhani/.test(chrome.titleFont), `${name} title font: ${chrome.titleFont}`);
      }
      const offScale = await sheet.evaluate(textOffScale);
      assert.deepEqual(offScale, [], `${name} text off the modal type scale`);
      await page.keyboard.press('Escape');
      await sheet.waitFor({ state: 'detached' });
    }

    for (const [name, opener, root] of SURFACES) {
      await page.locator(opener).click();
      const surface = page.locator(root);
      await surface.waitFor();
      assert.deepEqual(await surface.evaluate(textOffScale), [], `${name} text off the modal type scale`);
      await page.keyboard.press('Escape');
    }
  } finally {
    await browser.close();
    await vite.close();
  }
});

test('the selected interface font reaches other menus and their fields', async t => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await vite.listen();
  t.after(() => vite.close());
  const browser = await chromium.launch();
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
  await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/flat-modals.html`);
  await page.locator('.topbar-menu-trigger').click();
  await page.getByRole('tab', { name: 'Settings' }).click();
  await page.getByLabel('Interface font').selectOption('Alegreya Sans SC');
  await page.keyboard.press('Escape');
  await page.locator('.settings-sheet').waitFor({ state: 'detached' });
  for (const [name, opener, selector = '[data-slot="sheet-content"]'] of [...MODALS, ...SURFACES]) {
    await page.locator(opener).first().click();
    const root = page.locator(selector);
    await root.waitFor();
    const fonts = await root.locator('h1, h2, h3, button, label, input, select, kbd, textarea')
      .evaluateAll(nodes => [...new Set(nodes.filter(node => node.getClientRects().length)
        .map(node => getComputedStyle(node).fontFamily.split(',')[0]))]);
    assert.deepEqual(fonts, ['"Alegreya Sans SC"'], name);
    await page.keyboard.press('Escape');
  }
});

test('the game menu fits small screens and shares typography and fidelity with Build', async t => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await vite.listen();
  t.after(() => vite.close());
  const browser = await chromium.launch();
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
  await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/flat-modals.html`);
  await page.locator('.topbar-menu-trigger').click();
  const menu = page.locator('.settings-sheet');
  const tab = name => menu.getByRole('tab', { name, exact: true });
  const fonts = root => root.locator('[data-slot="sheet-title"], [role="tab"], h2, input, select')
    .evaluateAll(nodes => [...new Set(nodes.map(node => getComputedStyle(node).fontFamily.split(',')[0]))]);
  await menu.getByRole('button', { name: 'Add player' }).click();
  assert.equal(await menu.getByRole('textbox').count(), 3);
  await menu.locator('.settings-seat-remove').last().click();
  assert.equal(await menu.getByRole('textbox').count(), 2);
  await tab('Settings').click();
  const panel = menu.getByRole('tabpanel');
  assert.ok(await panel.evaluate(el => el.scrollHeight <= el.clientHeight), 'desktop settings fit without scrolling');
  await menu.getByLabel('Interface font').selectOption('Alegreya Sans SC');
  await page.evaluate(() => document.fonts.ready);
  const expected = ['"Alegreya Sans SC"'];
  assert.deepEqual(await fonts(menu), expected);
  await menu.getByRole('button', { name: 'About graphics and card finishes' }).click();
  await page.locator('.workspace-help').waitFor();
  await page.keyboard.press('Escape');
  await menu.locator('[data-sound-settings] summary').click();
  await menu.getByRole('searchbox', { name: 'Search sounds' }).waitFor();
  for (const [width, height] of [[390, 844], [812, 375]]) {
    await page.setViewportSize({ width, height });
    for (const name of ['Settings', 'Play', 'Table', 'Developer']) {
      await tab(name).click();
      assert.ok(await panel.evaluate(el => el.scrollWidth <= el.clientWidth), name + ' fits at ' + width);
      await panel.evaluate(el => { el.scrollTop = el.scrollHeight; });
      await tab(name).click({ trial: true });
    }
  }
  const slider = menu.getByRole('slider', { name: 'Card fidelity threshold' });
  assert.equal(await slider.getAttribute('aria-valuenow'), '0');
  await slider.press('ArrowRight');
  await menu.getByRole('button', { name: 'Compile Card' }).click();
  const build = page.locator('.card-forge-sheet');
  await build.waitFor();
  assert.deepEqual(await fonts(build), expected);
  assert.equal(await build.getByRole('slider', { name: 'Card fidelity threshold' }).getAttribute('aria-valuenow'), '1');
  await build.getByRole('button', { name: 'Card types' }).click();
  assert.equal(await page.getByRole('menuitemcheckbox').first().evaluate(el => getComputedStyle(el).fontFamily.split(',')[0]), expected[0]);
});

test('shortcuts fit the viewport and launch the practice table with the current players', async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0, watch: null }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage();
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/flat-modals.html`);
    await page.locator('[data-open="shortcuts"]').click();
    const panel = page.getByRole('dialog', { name: 'Welcome to IronSmith' });
    await panel.waitFor();
    await page.evaluate(() => document.fonts.ready);
    const hideOnStart = panel.locator('header').getByRole('checkbox', { name: "Don't show this when a game starts" });
    assert.equal(await hideOnStart.isChecked(), true);
    await hideOnStart.click();
    assert.equal(await page.evaluate(() => localStorage.getItem('ironsmith.showShortcutsOnStart')), 'true');
    const start = panel.getByRole('button', { name: 'Play tutorial' });
    const versusBot = panel.getByRole('button', { name: 'Play vs bot' });
    const online = panel.getByRole('button', { name: 'Play online' });
    for (const [width, height] of [[1440, 900], [1280, 720], [1024, 600], [390, 844], [812, 375]]) {
      await page.setViewportSize({ width, height });
      assert.deepEqual(await panel.boundingBox(), { x: 0, y: 0, width, height });
      assert.ok(await hideOnStart.isVisible());
      const picker = panel.locator('.keyboard-shortcuts-picker button');
      const compact = width < 960;
      assert.equal(await picker.first().isVisible(), compact);
      for (const name of ['Essentials', 'Hand and casting', 'Priority and yields']) {
        if (compact) await panel.getByRole('button', { name }).click();
        const group = panel.getByRole('region', { name });
        assert.ok(await group.isVisible());
        assert.ok(await group.locator('kbd').count() >= 7);
        const fits = await panel.evaluate(element =>
          [element, element.querySelector('.keyboard-shortcuts-content')].every(node =>
            node.scrollHeight <= node.clientHeight && node.scrollWidth <= node.clientWidth));
        assert.ok(fits, `${name} should fit at ${width}×${height}`);
        await start.click({ trial: true });
        await versusBot.click({ trial: true });
        await online.click({ trial: true });
      }
    }
    await page.keyboard.press('Escape');
    await panel.waitFor({ state: 'detached' });
    await page.keyboard.press('?');
    await panel.waitFor();
    assert.equal(await hideOnStart.isChecked(), false);
    await page.evaluate(async () => {
      const { setTutorialLoader } = await import('/src/lib/tutorial.js');
      window.practiceGames = [];
      setTutorialLoader(game => { window.practiceGames.push(game); return true; });
    });
    await start.click();
    await panel.waitFor({ state: 'detached' });
    await page.keyboard.press('?');
    await panel.getByRole('button', { name: 'Resume tutorial' }).click();
    await panel.waitFor({ state: 'detached' });
    assert.deepEqual(await page.evaluate(() => window.practiceGames.map(game =>
      game.players.map(player => player.name))), [['Alice', 'Bob']]);
  } finally {
    await browser.close();
    await vite.close();
  }
});
