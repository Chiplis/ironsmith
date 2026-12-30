import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

const PAY = '.desktop-payment-actions [data-space-primary-action]';
const openBattlefieldPoint = page => page.evaluate(() => {
  for (let y = 120; y < 700; y += 20) for (let x = 200; x < 1400; x += 40) {
    const element = document.elementFromPoint(x, y);
    if (element?.closest('.battlefield-row') && !element.closest('[data-object-id], button, [role="button"], [data-action-popover]')) return { x, y };
  }
  return null;
});

test('desktop payment covers the middle strip, keeps controls visible and opens source choices', async () => {
  const vite = await createServer({server:{host:'127.0.0.1',port:0},logLevel:'silent'});
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({viewport:{width:1600,height:1000},reducedMotion:'reduce'});
    const errors = [];
    page.on('pageerror', e => errors.push(e.message));
    const base = `http://127.0.0.1:${vite.httpServer.address().port}/tests/diagnostics-layout.html`;
    for (const players of [2,4]) {
      await page.goto(`${base}?kind=priority&players=${players}`);
      await page.locator('.navigation-utility-controls').waitFor();
      await page.evaluate(() => document.fonts.ready);
      await page.waitForTimeout(250);
      const brand = await page.locator('.navigation-utility-controls').boundingBox();
      const column = await page.locator('[data-human-action-dock]').boundingBox();
      const strip = await page.locator('.table-phase-divider').boundingBox();
      const playersBox = await page.locator('.phase-track-legend').boundingBox();
      const untap = await page.locator('[data-phase-name="Untap"] .phase-track-stop-icon').boundingBox();
      assert.ok(brand.x > 1400 && brand.y > 900, 'the brand stands in the bottom-right corner');
      assert.ok(column.y >= strip.y - 8 && column.y + column.height <= strip.y + strip.height && column.x + column.width <= strip.x + strip.width, 'the buttons stand in the middle strip');
      assert.ok(untap.x >= playersBox.x + playersBox.width);
      const cleanup = await page.locator('[data-phase-name="Cleanup"]').boundingBox();
      const label = await page.locator('[data-phase-name="Cleanup"] .phase-track-step-label').boundingBox();
      assert.ok(column.x - label.x - label.width >= 75);
      assert.ok(cleanup.x > untap.x);
      const wordmark = page.locator('.topbar-brand-menu-trigger');
      assert.equal((await wordmark.textContent()).trim(), 'IronSmith');
      assert.ok(await wordmark.evaluate(el => getComputedStyle(el).fontFamily.startsWith('Rajdhani')));
    }
    for (const scenario of ['progenitus','long-payment','short-payment','kozilek-command']) {
      await page.goto(`${base}?kind=mana_payment&scenario=${scenario}&cancelable`);
      const editor = page.locator('.desktop-mana-payment .mana-payment-editor');
      await editor.waitFor();
      if (scenario === 'kozilek-command') {
        assert.equal(await editor.locator('.mana-payment-pip-row').count(), 4);
        assert.equal(await editor.getByText("Ugin's Labyrinth", {exact:true}).count(), 2);
        assert.ok(await editor.locator('.mana-payment-source-name').evaluateAll(nodes => nodes.every(node => node.scrollWidth <= node.clientWidth)));
      }
      for (const width of [1600,1100,800]) {
        await page.setViewportSize({width,height:1000});
        await page.waitForTimeout(250);
        const lane = await page.locator('.desktop-mana-payment').boundingBox();
        const bounds = await page.locator('.desktop-mana-payment-panel').boundingBox();
        const strip = await page.locator('.table-phase-divider').boundingBox();
        const track = await page.locator('.table-phase-divider .phase-track:not(.phase-track--combat)').first().boundingBox();
        const pay = await page.locator(PAY).boundingBox();
        const actions = await page.locator('.desktop-payment-actions').boundingBox();
        const hold = await page.locator('.desktop-payment-action--hold').boundingBox();
        const cancel = await page.locator('.desktop-payment-action--cancel').boundingBox();
        assert.equal(await page.locator('.mana-payment-menu-anchor').count(), 0);
        assert.ok(bounds.x >= 0 && bounds.x + bounds.width <= width);
        // The window fills the strip; the pips stop at the action column on its right end.
        assert.ok(Math.abs(lane.x - strip.x) < 1 && Math.abs(lane.width - strip.width) < 1);
        const content = await editor.boundingBox();
        assert.ok(Math.abs(content.x + content.width + 14 - actions.x) < 1, JSON.stringify({scenario,width,content,actions}));
        assert.ok(Math.abs(actions.x + actions.width + 14 - strip.x - strip.width) < 1);
        const padded = {y: track.y - 6, height: track.height + 12};
        assert.ok(Math.abs(lane.height - 150) < 1, 'payment is as tall as every other decision');
        for (const edge of ['x','width','y','height']) assert.ok(Math.abs(bounds[edge] - lane[edge]) < 1, JSON.stringify({scenario,width,edge,lane,bounds}));
        const surface = await page.locator('.desktop-mana-payment-panel').evaluate(el => getComputedStyle(el).backgroundColor);
        assert.equal(surface, 'rgb(17, 19, 24)');
        const band = await page.locator('.table-phase-divider').evaluate(el => { const cs = getComputedStyle(el, '::before'); return { mask: cs.maskImage, width: parseFloat(cs.width), height: parseFloat(cs.height) }; });
        assert.match(band.mask, /linear-gradient/);
        assert.ok(Math.abs(band.width - strip.width) < 1 && Math.abs(band.height - padded.height) < 1, JSON.stringify(band));
        assert.ok(Math.abs(pay.x - hold.x) < 1 && hold.y >= pay.y + pay.height);
        assert.ok(Math.abs(hold.x - cancel.x) < 1 && cancel.y >= hold.y + hold.height);
        for (const box of [pay, hold, cancel]) {
          assert.ok(box.x + box.width <= width && box.y >= actions.y && box.y + box.height <= actions.y + actions.height);
          assert.ok(box.y >= lane.y + 13 && box.y + box.height <= lane.y + lane.height - 13, 'the buttons stand inside the strip');
        }
        const scroll = editor.locator('.mana-payment-editor-scroll');
        await scroll.evaluate(el => { el.scrollLeft = el.scrollWidth; });
        const last = await editor.locator('.mana-payment-pip-row').last().boundingBox();
        const visible = await scroll.boundingBox();
        assert.ok(last.x >= visible.x && last.x + last.width <= visible.x + visible.width + 1);
        await scroll.evaluate(el => { el.scrollLeft = 0; });
        // The title stands left of the chips, which center on the strip where they fit.
        const list = await editor.locator('.mana-payment-pip-list').boundingBox();
        const header = await editor.locator('.mana-payment-editor-header').boundingBox();
        assert.ok(header.x + header.width <= list.x + 1, 'the title stands left of the chips');
        assert.ok(Math.abs(list.y + list.height / 2 - lane.y - lane.height / 2) < 1, 'the chips stand on the strip\'s middle line');
        if (width === 1600 && scenario !== 'long-payment') assert.ok(Math.abs(list.x + list.width / 2 - lane.x - lane.width / 2) < 1, JSON.stringify({scenario,list,lane}));
        if (scenario === 'kozilek-command') assert.ok(await scroll.evaluate(el => el.scrollWidth <= el.clientWidth), 'four chips never scroll');
      }
      await page.setViewportSize({width:1600,height:1000});
      await editor.locator('.mana-payment-pip-row .mana-payment-source-picker').first().click();
      await page.getByRole('dialog', {name:'Choose payment source'}).waitFor();
      await page.keyboard.press('Escape');
      await page.getByRole('dialog', {name:'Choose payment source'}).waitFor({state:'detached'});
      assert.equal(await page.evaluate(() => window.__cancelled), undefined, 'Escape closes the source menu, not the payment');
      await page.locator(PAY).click();
      await page.waitForTimeout(100);
      assert.ok(await page.evaluate(() => window.__dispatched));
    }
    await page.goto(`${base}?kind=mana_payment&scenario=progenitus&paymentReady=false&cancelable`);
    const pay = page.locator(PAY);
    await pay.waitFor();
    assert.ok(await pay.isDisabled());
    assert.ok(await page.locator('.desktop-payment-action--hold').isDisabled());
    await page.keyboard.press('1');
    await page.keyboard.press('2');
    assert.equal(await page.evaluate(() => window.__dispatched), undefined);
    // Presses on the payment strip do not cancel; open battlefield does.
    await page.locator('.desktop-mana-payment .mana-payment-editor-header').click();
    assert.equal(await page.evaluate(() => window.__cancelled), undefined);
    const open = await openBattlefieldPoint(page);
    assert.ok(open, 'an open battlefield point exists');
    await page.mouse.click(open.x, open.y);
    assert.equal(await page.evaluate(() => window.__cancelled), true);
    for (const key of ['1', '2', 'Escape', 'Cancel']) {
      await page.goto(`${base}?kind=mana_payment&scenario=progenitus&cancelable`);
      await page.locator(PAY).waitFor();
      if (key === 'Cancel') await page.locator('.desktop-payment-action--cancel').click();
      else await page.keyboard.press(key);
      if (key === '1' || key === '2') {
        await page.waitForFunction(() => window.__dispatched?.response?.action === 'confirm');
        assert.equal(await page.evaluate(() => window.__cancelled), undefined);
      } else {
        assert.equal(await page.evaluate(() => window.__cancelled), true);
        assert.equal(await page.evaluate(() => window.__dispatched), undefined);
      }
    }
    assert.deepEqual(errors, []);
  } finally { await browser.close(); await vite.close(); }
});
