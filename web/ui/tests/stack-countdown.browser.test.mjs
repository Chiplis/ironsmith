import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';
import { encodePuzzlePayload } from '../src/lib/puzzles.js';
import { PRIORITY_HOLD_WINDOW_MS } from '../src/lib/priority-stops.js';

test('clicking the shrinking stack frame keeps priority after the pointer leaves', { timeout: 90000 }, async () => {
  const vite = await createServer({
    define: { 'import.meta.env.VITE_E2E_TEST': JSON.stringify('true') },
    server: { host: '127.0.0.1', port: 0, watch: null, hmr: false },
    logLevel: 'silent',
  });
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
    await page.addInitScript(() => localStorage.setItem('ironsmith.showShortcutsOnStart', 'false'));
    await page.route('https://**/*', route => route.abort());
    const puzzle = encodePuzzlePayload({ version: 1, players: [
      { name: 'Alice', life: 20, zones: { battlefield: ['Omniscience'], hand: ['Grizzly Bears'], library: ['Forest'] } },
      { name: 'Bob', life: 20, zones: { battlefield: ['Island'], library: ['Island'] } },
    ] });
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/?puzzle=${puzzle}`);
    await page.locator('.hand-card[data-card-name="Grizzly Bears"]').waitFor();
    // The hand can render while puzzle setup still blocks input. Poll in
    // the page so each async dispatch completes before checking the stack.
    await page.evaluate(async () => {
      const deadline = performance.now() + 10000;
      do {
        const api = window.__ironsmithE2E;
        const state = await api.runtimeState();
        if (state.stack_objects?.[0]?.name === 'Grizzly Bears') return;
        const cast = state.decision?.actions?.find(action => action.label.includes('without paying'));
        if (cast && !state.stack_size) {
          await api.dispatch({ type: 'priority_action', action_index: cast.index, action_ref: cast.action_ref }, 'Cast');
        }
        await new Promise(resolve => setTimeout(resolve, 100));
      } while (performance.now() < deadline);
      throw new Error('Grizzly Bears did not reach the stack');
    });

    const respond = page.getByRole('button', { name: 'Respond?', exact: true });
    await respond.waitFor();
    const frame = page.locator('.card-stack-slot[data-top] .stack-card--frame');
    // Approach while the clock is draining. Hover pauses it so the frame can settle.
    await page.waitForFunction(() => {
      const fill = document.querySelector('.priority-hold-window-fill')?.getAnimations()[0];
      const top = document.querySelector('.card-stack-slot[data-top] .card-stack-float');
      const scale = top && Number(getComputedStyle(top).getPropertyValue('--card-stack-countdown'));
      return fill?.playState === 'running' && scale > 0 && scale < 0.9;
    });
    const box = await frame.boundingBox();
    const dock = await page.locator('[data-card-stack-anchor]').boundingBox();
    assert.ok(box.y >= dock.y, 'countdown starts below the middle strip');
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    const highest = await frame.evaluate(async card => {
      let top = Infinity;
      const start = performance.now();
      do {
        await new Promise(requestAnimationFrame);
        top = Math.min(top, card.getBoundingClientRect().top);
      } while (performance.now() - start < 350);
      return top;
    });
    assert.ok(highest >= dock.y, 'hover and countdown stay bounded throughout the zoom');
    await frame.click();
    await respond.waitFor({ state: 'hidden', timeout: 1500 });
    await page.mouse.move(5, 5);
    await page.waitForTimeout(PRIORITY_HOLD_WINDOW_MS + 250);
    const state = await page.evaluate(() => window.__ironsmithE2E.runtimeState());
    assert.equal(state.stack_objects[0]?.name, 'Grizzly Bears');
    assert.equal(state.decision.kind, 'priority');
    assert.equal(state.decision.player, 0);
    assert.equal(await respond.count(), 0);
  } finally {
    await browser.close();
    await vite.close();
  }
});
