import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';
import { editingRect, rulesEditingRect, splitTitle, typeRect } from '../src/lib/card-glint/edit-regions.mjs';

const near = (actual, expected) => actual.forEach((value, i) => assert.ok(Math.abs(value - expected[i]) < 1e-9, `${actual} is not ${expected}`));

test('title and type controls follow the direction the text reads', () => {
  const across = [.1, .1, .8, .05], up = [.1, .1, .05, .8];
  for (const [rect, rotation, costFirst, axis] of [[across, 0, false, 0], [across, 180, true, 0], [up, -90, true, 1], [up, 90, false, 1]]) {
    const { name, cost } = splitTitle(rect, rotation, 3);
    assert.equal(cost[axis] < name[axis], costFirst, `cost end at ${rotation}`);
    assert.ok(Math.abs(name[axis + 2] + cost[axis + 2] - .8) < 1e-9);
    assert.ok(cost[axis + 2] < .8 * .3, 'a short cost leaves the bar to the name');
    assert.ok(typeRect(rect, rotation)[axis + 2] < .8, 'the set symbol keeps its own control');
  }
});

test('small parts open into a usable editor that stays on the card', () => {
  near(editingRect([.9, .9, .05, .05], .4, .2), [.57, .77, .4, .2]);
  const rules = [.076, .625, .847, .292], stats = [.77, .887, .182, .069];
  const rect = rulesEditingRect(rules, stats);
  assert.ok(rect[1] + rect[3] < stats[1], 'rules never cover the stat box');
});

test('a card is edited directly on its painted face', { timeout: 90000 }, async t => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0, hmr: false, watch: null }, logLevel: 'silent' });
  await vite.listen(); t.after(() => vite.close());
  const browser = await chromium.launch(); t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  page.setDefaultTimeout(20000);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.route('https://**', route => route.abort());
  await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/build-workspace.html`, { waitUntil: 'domcontentloaded', timeout: 40000 });
  await page.getByRole('button', { name: 'Build', exact: true }).click();
  const field = name => page.getByRole('textbox', { name, exact: true });
  const area = name => page.getByRole('button', { name, exact: true });
  const painted = () => page.locator('.card-edit[data-painted="true"]').waitFor();
  await painted();
  assert.equal(await page.locator('.card-forge-grid > *').count(), 2, 'card and compilation are the only columns');

  // Click the pixels, not the element: the overlay must cover the painted parts.
  const card = await page.locator('.card-glint-live__tilt').boundingBox();
  const clickCard = (x, y) => page.mouse.click(card.x + card.width * x, card.y + card.height * y);
  const color = name => field(name).evaluate(node => getComputedStyle(node).color);
  assert.equal(await color('Card name'), 'rgba(0, 0, 0, 0)', 'at rest the painted name shows');
  await clickCard(.2, .078);
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.type('Colossal Sol Ring');
  assert.notEqual(await color('Card name'), 'rgba(0, 0, 0, 0)', 'the edited name is readable');
  await clickCard(.88, .078);
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.type('{4}{G}{G}');
  await clickCard(.4, .75);
  await page.keyboard.type('Trample');
  await clickCard(.82, .92);
  await page.keyboard.type('6');
  await page.keyboard.press('ArrowUp');
  await page.keyboard.press('Tab');
  await page.keyboard.type('6');
  await page.keyboard.press('Escape');
  assert.equal(await area('Add to game').isVisible(), true, 'Escape leaves the field, not Build');

  await clickCard(.3, .59);
  await page.getByRole('checkbox', { name: 'Legendary', exact: true }).click();
  await field('Subtypes').fill('Dinosaur, ');
  assert.equal(await field('Subtypes').inputValue(), 'Dinosaur, ', 'separators survive typing');
  await page.keyboard.press('Escape');
  await clickCard(.5, .3);
  await field('Art URL').waitFor();
  await page.keyboard.press('Escape');

  // Empty credits are advertised on the card; filled ones give way to the print.
  const credits = area('Edit printed credits');
  assert.match(await credits.innerText(), /Artist · Set/);
  await credits.click();
  await field('Artist').fill('Forge Painter');
  await field('Set').fill('FRG');
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => !document.querySelector('.card-edit__credits').textContent);

  await page.waitForFunction(() => window.buildPreviewCalls?.at(-1)?.faces[0].subtypes[0] === 'Dinosaur');
  const face = await page.evaluate(() => window.buildPreviewCalls.at(-1).faces[0]);
  assert.deepEqual([face.name, face.manaCost, face.oracleText, face.power, face.toughness, face.supertypes],
    ['Colossal Sol Ring', '{4}{G}{G}', 'Trample', '7', '6', ['Legendary']]);

  // Both panels of a shared card are editable at once.
  await page.getByRole('combobox', { name: 'Layout', exact: true }).click();
  await page.getByRole('option', { name: 'Adventure', exact: true }).click();
  await field('Adventure Spell: Card name').fill('Forge Journey');
  assert.equal(await page.getByRole('tab', { name: 'Adventure Spell' }).getAttribute('aria-selected'), 'true');
  assert.equal(await field('Main Card: Card name').inputValue(), 'Colossal Sol Ring');

  await page.setViewportSize({ width: 390, height: 844 });
  const narrow = await page.locator('.card-glint-live__tilt').boundingBox();
  assert.ok(narrow.x >= 0 && narrow.x + narrow.width <= 390);
  // Popovers open below the card here and never push the workspace sideways.
  await area('Main Card: Type line').click();
  const popover = await page.locator('.build-popover').boundingBox();
  assert.ok(popover.x >= 0 && popover.x + popover.width <= 390);
  await field('Subtypes').focus();
  assert.deepEqual(await page.locator('.card-forge-sheet, .build-workspace').evaluateAll(nodes => nodes.map(node => node.scrollLeft)), [0, 0]);
  assert.deepEqual(errors, []);
});
