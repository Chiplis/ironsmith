import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

test('compact plays show only their automatic destination; moves retain compact outlines', { timeout: 150000 }, async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch();
  try {
    for (const compactCards of [true, false]) {
      const page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
      const errors = [];
      page.on('pageerror', e => errors.push(String(e)));
      await page.route('https://**/*', route => route.fulfill({ status: 404, body: '' }));
      await page.addInitScript(compactCards => localStorage.setItem('ironsmith.battlefieldAppearance', JSON.stringify({ compactCards, compactLands: true })), compactCards);
      await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/battlefield-stable-slots.html`, {waitUntil:'domcontentloaded',timeout:60000});
      await page.waitForFunction(() => window.placementFixture);
      const slots = page.locator('[data-battlefield-drop-slot]');
      for (const [type, row] of [['Creature', 1], ['Land', 2], ['Planeswalker', 1], ['Battle', 1]]) {
        await page.evaluate(type => window.placementFixture.start({ id: 999, name: 'Preview', type_line: type }, type === 'Land' ? 'play_land' : 'cast_spell', true), type);
        await page.waitForTimeout(100);
        if (compactCards) {
          assert.equal(await slots.count(), 1);
          assert.equal(await slots.first().getAttribute('data-row'), String(row));
          const before = await slots.first().boundingBox();
          await page.evaluate(() => { const r = document.querySelector('.battlefield-row').getBoundingClientRect(); window.placementFixture.move(r.right - 20, r.bottom - 20); });
          await page.waitForTimeout(100);
          assert.deepEqual(await slots.first().boundingBox(), before, 'pointer does not select another destination');
          if (type === 'Land') assert.ok(before.width / before.height > 1, 'land uses its compact tile');
        } else assert.ok(await slots.count() > 1, 'full layout retains selectable grid');
        await page.evaluate(() => window.placementFixture.end());
      }
      await page.evaluate(() => window.placementFixture.start({ id: 1, stable_id: 1, type_line: 'Artifact Creature', lane: 'creatures' }, 'move_battlefield'));
      await page.waitForTimeout(100);
      assert.ok(await slots.count() > 1, 'moving retains the grid');
      if (compactCards) {
        const box = await slots.first().boundingBox();
        assert.ok(box.width > box.height, 'move outline has the compact aspect ratio');
      }
      await page.evaluate(() => window.placementFixture.end());
      if (compactCards) {
        await page.emulateMedia({reducedMotion:'reduce'});
        const settle = async () => {
          await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
          await page.waitForFunction(() => document.querySelector('.battlefield-row').dataset.sceneMoving === 'false');
        };
        const existing = page.locator('.battlefield-row-card[data-object-id="1"] .arena-permanent');
        const outline = page.locator('[data-placement-id]');
        const advance = async stage => {
          await page.evaluate(next => window.placementFixture.advance(next), stage);
          await settle();
        };
        await settle();
        const original = await existing.boundingBox();
        const bear = { name:'Bear', type_line:'Creature' };
        for (const [outcome, card] of [
          ['cancelled', bear], ['countered', bear], ['arrived', bear],
          ['arrived', {name:'Forest', card_types:['Land']}],
          ['arrived', {name:'Fiery Islet', type_line:'Land', oracle_text:'{T}, Pay 1 life: Add {U} or {R}.'}],
          ['arrived', {name:'Arid Mesa', type_line:'Land', oracle_text:'{T}, Pay 1 life, Sacrifice this land: Search your library.'}],
          ['arrived', {name:'Walker', type_line:'Planeswalker'}],
          ['arrived', {name:'Siege', type_line:'Battle'}],
        ]) {
          const land = card.type_line === 'Land' || card.card_types?.includes('Land');
          await page.evaluate(({card, land}) => window.placementFixture.start(
            {id:999, stable_id:99, ...card}, land ? 'play_land' : 'cast_spell'), {card, land});
          await outline.waitFor();
          await settle();
          const destination = await outline.boundingBox();
          const displaced = await existing.boundingBox();
          if (card === bear) assert.notDeepEqual(displaced, original);
          await page.evaluate(() => window.placementFixture.move(5, 5));
          await settle();
          assert.deepEqual(await outline.boundingBox(), destination);
          await page.evaluate(() => window.placementFixture.release());
          await settle();
          assert.equal(await slots.count(), 0, 'a reservation cannot receive another drop');
          assert.deepEqual(await outline.boundingBox(), destination);
          assert.deepEqual(await existing.boundingBox(), displaced);
          if (!land && outcome !== 'cancelled') {
            await advance('stack');
            assert.deepEqual(await outline.boundingBox(), destination);
            assert.deepEqual(await existing.boundingBox(), displaced);
          }
          await advance(outcome);
          assert.equal(await outline.count(), 0);
          if (outcome !== 'arrived') {
            assert.deepEqual(await existing.boundingBox(), original);
          } else {
            assert.deepEqual(await existing.boundingBox(), displaced);
            const landed = await page.locator('[data-object-id="1001"] .arena-permanent').boundingBox();
            for (const prop of ['x','y','width','height']) assert.ok(Math.abs(landed[prop]-destination[prop]) < .5,
              JSON.stringify({card,prop,landed,destination}));
            await advance('reset');
          }
        }
      }
      assert.deepEqual(errors, []);
      await page.close();
    }
  } finally { await browser.close(); await vite.close(); }
});
