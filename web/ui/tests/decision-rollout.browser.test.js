import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

const pixel = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR4nGP4DwQACfsD/fteaysAAAAASUVORK5CYII=', 'base64');

test('decision prompts roll onto the middle strip while the action column stays still', async () => {
  const server = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await server.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1365, height: 850 } });
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.route('https://**/*', route => /scryfall\.io|\.(jpg|png|webp)/.test(route.request().url())
      ? route.fulfill({ status: 200, contentType: 'image/png', body: pixel }) : route.abort());
    for (const scenario of ['priority', 'targets', 'targets&scenario=optional-target', 'select_options', 'mana_payment', 'attackers']) {
      const kind = scenario.split('&')[0];
      await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/tests/diagnostics-layout.html?kind=${scenario}`, { waitUntil: 'domcontentloaded', timeout: 60000 });
      const panel = page.locator('.battlefield-human-decision-panel');
      await panel.waitFor();
      await page.waitForTimeout(650);
      await page.getByRole('button', { name: 'Toggle decision', exact: true }).click();
      await page.waitForTimeout(100);
      await page.getByRole('button', { name: 'Toggle decision', exact: true }).click();
      await panel.waitFor();
      assert.equal(await panel.evaluate(node => node.getAnimations().length), 0, 'the dock does not move');
      if (kind !== 'priority') {
        const windows = page.locator('.table-phase-divider .desktop-decision-window, .desktop-mana-payment-panel');
        await windows.first().waitFor();
        const rolls = await windows.evaluateAll(async nodes => {
          const animations = nodes.flatMap(node => node.getAnimations());
          await Promise.all(animations.map(animation => animation.finished));
          return animations.map(animation => ({
            name: animation.animationName,
            frames: animation.effect.getKeyframes().map(frame => frame.translate),
            duration: animation.effect.getTiming().duration,
          }));
        });
        const expected = [kind === 'mana_payment' ? 'desktop-mana-strip-roll' : 'desktop-decision-strip-roll'];
        assert.deepEqual(rolls.map(roll => roll.name).sort(), expected);
        for (const roll of rolls) {
          assert.ok(roll.duration > 0);
          assert.match(roll.frames[0], /-100%/);
          assert.match(roll.frames.at(-1), /^0px( 0px)?$/);
        }
      }
      await page.waitForFunction(() => getComputedStyle(document.querySelector('.battlefield-human-decision-panel')).translate === 'none');
      assert.equal(await panel.evaluate(node => getComputedStyle(node).translate), 'none', 'container settles without an inline offset');
      if (['targets', 'select_options', 'attackers'].includes(kind)) {
        // The prompt opens on the middle strip; the action column keeps one stack of buttons.
        const win = page.locator('.table-phase-divider .desktop-decision-window');
        await win.waitFor();
        assert.equal(await page.locator('.battlefield-decision-disclosure-toggle').count(), 0, `${kind} has nothing to fold`);
        const fitsDock = async () => panel.evaluate(node => {
          const bounds = node.getBoundingClientRect();
          const buttons = [...node.querySelectorAll('button')].filter(b => b.offsetParent).map(b => b.getBoundingClientRect());
          // Buttons share both edges, stay on screen and never overlap.
          const sorted = [...buttons].sort((a, b) => a.top - b.top);
          const inside = sorted.every((b, i) => b.left === sorted[0].left && b.right === sorted[0].right && b.right <= innerWidth
            && (i === 0 || b.top >= sorted[i - 1].bottom));
          return { height: bounds.height, buttons: sorted.map(b => [Math.round(b.top), Math.round(b.bottom)]), inside };
        });
        const wide = await fitsDock();
        assert.ok(wide.height <= 128 && wide.inside, `${kind} buttons are one stack: ${JSON.stringify(wide)}`);
        await page.setViewportSize({ width: 1024, height: 850 });
        await page.waitForTimeout(350);
        const narrow = await fitsDock();
        assert.ok(narrow.height <= 128 && narrow.inside, `${kind} stack fits the narrow table: ${JSON.stringify(narrow)}`);
        assert.ok(await win.isVisible(), `${kind} window stays open at 1024px`);
        await page.setViewportSize({ width: 1365, height: 850 });
      }
    }
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/tests/diagnostics-layout.html?kind=mana_payment`, { waitUntil: 'domcontentloaded', timeout: 60000 });
    await page.locator('.mana-payment-editor').waitFor();
    await page.locator('.desktop-payment-actions').waitFor();
    assert.deepEqual(await page.locator('.desktop-payment-actions, .desktop-mana-payment-panel')
      .evaluateAll(nodes => nodes.map(node => node.getAnimations().length)), [0, 0]);
    assert.equal(await page.locator('.battlefield-human-decision-panel').evaluate(node => node.getAnimations().length), 0);
    assert.deepEqual(errors, []);
  } finally { await browser.close(); await server.close(); }
});
