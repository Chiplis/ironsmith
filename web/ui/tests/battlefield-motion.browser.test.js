import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

test('a permanent travels from hand to its slot and land copies keep their pile identity', async () => {
  const server = await createServer({ server: { host: '127.0.0.1', port: 0, hmr: false, watch: null }, logLevel: 'silent' });
  await server.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1280, height: 800 }, reducedMotion: 'no-preference' });
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.route('https://**/*', route => route.abort());
    await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/tests/hand-cast-release.html?permanent&piles`,
      { timeout: 180000 });
    const land = id => page.locator(`.field-card[data-object-id="${id}"]`);
    await land(30).waitFor();
    await page.evaluate(() => {
      window.originalPile = document.querySelector('.field-card[data-object-id="30"]');
      window.motions = [];
      // Record starts, since a compositor animation can finish between two
      // browser assertions on a busy machine.
      // This fixture resolves the spell immediately. The held face is
      // handed to the stack flight before a stack slot can animate it.
      const releases = new MutationObserver(records => {
        if (records.some(record => [...record.addedNodes].some(node => node.matches?.('[data-stack-flight="5"]')))) {
          window.motions.push('release');
          releases.disconnect();
        }
      });
      releases.observe(document.body, { childList: true });
      const animate = Element.prototype.animate;
      Element.prototype.animate = function (frames, options) {
        if (frames[0]?.rotate && this.matches('.field-card')) window.motions.push('split');
        if (frames[0]?.rotate && this.matches('.battlefield-group-stack-layer')) window.motions.push('merge');
        return animate.call(this, frames, options);
      };
    });
    const hand = await page.locator('.hand-card[data-object-id="5"]').boundingBox();
    await page.mouse.move(hand.x + hand.width / 2, hand.y + 18);
    await page.mouse.down();
    await page.mouse.move(700, 520, { steps: 5 });
    const held = page.locator('[data-held-card="5"]');
    await held.waitFor();
    await held.evaluate(node => {
      new MutationObserver(() => {
        if (new DOMMatrix(getComputedStyle(node).transform).m13) window.tilted = true;
      }).observe(node, { attributes: true, attributeFilter: ['style'] });
    });
    await page.mouse.move(915, 466, { steps: 3 });
    await page.waitForFunction(() => window.tilted);
    await page.waitForFunction(() => {
      const node = document.querySelector('[data-held-card][data-over-field]');
      return node && new DOMMatrix(getComputedStyle(node).transform).m13 === 0;
    });
    assert.equal(await held.evaluate(node => getComputedStyle(node).opacity), '1');
    await page.mouse.up();
    await page.locator('.field-card[data-object-id="50"]').waitFor();
    await page.locator('.dragged-full-card').waitFor({ state: 'detached' });
    assert.equal(await page.evaluate(() => window.__dispatched.length), 1);

    await page.evaluate(() => window.__setTappedCount(1));
    await land(30).locator('.arena-tapped-mark').waitFor();
    assert.equal(await land(31).evaluate(node => node === window.originalPile), true);
    assert.equal(await land(31).locator('.battlefield-group-badge').count(), 0);
    assert.equal(await land(31).locator('.battlefield-group-stack-layer').count(), 2);
    await page.waitForFunction(() => !document.querySelector('[data-scene-moving="true"]'));
    const tapped = await land(30).boundingBox();
    const ready = await land(31).boundingBox();
    assert.ok(Math.abs(tapped.x - ready.x) > ready.width * 0.8, 'the two states have separate faces');
    await page.waitForFunction(() => window.motions.includes('split'));
    await page.evaluate(() => window.__setTappedCount(2));
    await page.waitForFunction(() => window.motions.includes('merge'));
    assert.equal(await land(30).locator('.battlefield-group-stack-layer').count(), 1);
    assert.equal(await land(32).evaluate(node => node === window.originalPile), true);

    await page.emulateMedia({ reducedMotion: 'reduce' });
    await page.evaluate(() => window.__setTappedCount(0));
    await land(30).locator('.battlefield-group-badge', { hasText: '×4' }).waitFor();
    await page.waitForFunction(() => !document.querySelector('[data-scene-moving="true"]'));
    assert.deepEqual(await page.evaluate(() => window.motions), ['release', 'split', 'merge']);
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
    await server.close();
  }
});
