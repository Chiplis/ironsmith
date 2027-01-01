import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import { chromium } from 'playwright';
import { createServer } from 'vite';

test('one phase track with a stop dot per player, from either seat', { timeout: 60000 }, async () => {
  const server = await createServer({ server: { host: '127.0.0.1', port: 0, hmr: false }, logLevel: 'error' });
  await server.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
    await page.route('https://**', route => route.abort());
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    const phases = ['Untap', 'Upkeep', 'Draw', 'Main', 'Combat', 'Main2', 'End', 'Cleanup'];
    const base = `http://127.0.0.1:${server.httpServer.address().port}/tests/zone-piles-table.html`;
    const rim = el => {
      const css = getComputedStyle(el);
      return [css.border, css.borderRadius, css.opacity];
    };
    let endTurnRim;
    for (const seat of [0, 1]) {
      await page.goto(`${base}?singleOpponent&utilities&perspective=${seat}`);
      await page.locator('.phase-track-group--players').waitFor();
      const pass = page.locator('.battlefield-human-action-dock .pass-priority-btn:visible').first();
      if (seat === 0) {
        endTurnRim = await page.locator('.battlefield-human-action-dock .decision-phase-pass:visible').first().evaluate(rim);
      }
      assert.deepEqual(await pass.evaluate(rim), endTurnRim);
      if (seat === 1) {
        assert.ok(await pass.isDisabled());
        const tint = await pass.evaluate(el => {
          const css = getComputedStyle(el);
          return { color: css.backgroundColor, image: css.backgroundImage };
        });
        assert.equal(tint.image, 'none');
        // Player 0 is red from the second seat. The muted fill should still be red.
        const [red, green, blue, alpha] = tint.color.match(/[\d.]+/g).map(Number);
        assert.ok(alpha > 0 && alpha < 1, tint.color);
        assert.ok(red > green && red > blue, tint.color);
      }
      const mainTrack = page.locator('.phase-track--sequence:not(.phase-track--combat)');
      assert.equal(await mainTrack.locator('.phase-track-stop-icon').count(), phases.length, 'one icon per phase');
      const order = await mainTrack.locator('[data-stop-player]').evaluateAll(nodes => nodes.map(node => [node.dataset.stopPlayer, node.dataset.stopPhase]));
      assert.deepEqual(order, phases.slice(1, -1).flatMap(phase => [seat, 1 - seat].map(player => [String(player), phase])), 'dots follow turn order from the local seat');
      for (const player of [seat, 1 - seat]) {
        const main2 = mainTrack.locator(`[data-stop-phase="Main2"][data-stop-player="${player}"]`);
        assert.equal(await main2.getAttribute('data-stop'), player === seat ? 'can_act' : 'off');
      }
      // The dots sit between the icon and the label.
      const layout = await mainTrack.locator('[data-phase-name="Upkeep"]').evaluate(cell => {
        const y = selector => cell.querySelector(selector).getBoundingClientRect().top;
        return [y('.phase-track-stop-icon'), y('.phase-track-player-stops'), y('.phase-track-step-label')];
      });
      assert.ok(layout[0] < layout[1] && layout[1] < layout[2], `icon, dots, label: ${layout}`);
      const dot = player => mainTrack.locator(`[data-stop-phase="Upkeep"][data-stop-player="${player}"]`);
      const accent = await dot(seat).evaluate(node => getComputedStyle(node, '::before').borderTopColor);
      for (const [mode, fill] of [['can_act', accent], ['off', 'rgba(0, 0, 0, 0)']]) {
        await dot(seat).click();
        assert.equal(await dot(seat).getAttribute('data-stop'), mode);
        assert.equal(await dot(seat).evaluate(node => getComputedStyle(node, '::before').backgroundColor), fill);
        assert.equal(await dot(seat).evaluate(node => getComputedStyle(node, '::before').borderTopColor), accent, 'border keeps the player color');
        assert.equal(await dot(1 - seat).getAttribute('data-stop'), 'off');
      }
      assert.notEqual(await dot(1 - seat).evaluate(node => getComputedStyle(node, '::before').borderTopColor), accent, 'each player has their own color');
      const combat = mainTrack.locator('[data-phase-name="Combat"] .phase-track-stop-button');
      await combat.hover();
      assert.equal(await combat.getAttribute('aria-expanded'), 'true');
      // The Attackers/Blockers step icons are the legal-participation toggles.
      assert.equal(await page.locator('.phase-track--combat [data-combat-skip]').count(), 2);
      assert.equal(await mainTrack.locator('[data-combat-skip]').count(), 0);
      const attackSkip = page.locator('.phase-track--combat [data-phase-name="DeclareAttackers"] [data-combat-skip="attackers"]');
      await attackSkip.waitFor({ state: 'visible' });
      assert.equal(await attackSkip.getAttribute('aria-pressed'), 'true');
      await attackSkip.click();
      assert.equal(await attackSkip.getAttribute('aria-pressed'), 'false');
      await attackSkip.click();
      assert.equal(await attackSkip.getAttribute('aria-pressed'), 'true');
      const damage = page.locator(`.phase-track--combat [data-stop-phase="CombatDamage"][data-stop-player="${seat}"]`);
      await damage.waitFor({ state: 'visible' });
      const before = await damage.getAttribute('data-stop');
      await damage.click();
      assert.notEqual(await damage.getAttribute('data-stop'), before);
      await page.mouse.move(0, 0);
      await damage.waitFor({ state: 'hidden' });
      const key = page.locator('.phase-stop-key');
      assert.deepEqual(await key.locator('span').allTextContents(), ['No stop', 'Stop if I can act']);
      const keyBox = await key.boundingBox();
      assert.equal(await key.locator('strong').count(), 0);
      assert.equal(await page.locator('.phase-track-legend').count(), 0);
      const cleanup = await mainTrack.locator('[data-phase-name="Cleanup"]').boundingBox();
      assert.ok(keyBox.x - cleanup.x - cleanup.width >= 32, 'leave space after Cleanup');
      if (seat === 0) {
        await mkdir('test-results/phase-turn-groups', { recursive: true });
        await page.locator('.phase-track-group--players').screenshot({ path: 'test-results/phase-turn-groups/stops.png' });
      }
    }
    for (const active of [0, 1]) {
      await page.goto(`${base}?singleOpponent&utilities&activePlayer=${active}`);
      const main = page.locator('.battlefield-human-action-dock .decision-main-button:visible').first();
      const turnColor = await page.locator(`[data-stop-phase="Upkeep"][data-stop-player="${active}"]`)
        .evaluate(node => getComputedStyle(node, '::before').borderTopColor);
      const localColor = await page.locator('[data-stop-phase="Upkeep"][data-stop-player="0"]')
        .evaluate(node => getComputedStyle(node, '::before').borderTopColor);
      const marker = page.locator('.phase-track-cell[data-phase-active="true"] .phase-medallion').first();
      assert.equal(await marker.evaluate(el => getComputedStyle(el).backgroundColor), turnColor);
      assert.equal(await main.evaluate(el => getComputedStyle(el).backgroundColor), localColor);
      assert.equal(await main.evaluate(el => getComputedStyle(el).backgroundImage), 'none');
      assert.equal(await main.locator('.action-current').isVisible(), false);
    }
    await page.goto(`${base}?singleOpponent&utilities&perspective=1&playableHand`);
    const next = page.getByRole('button', { name: 'Next Turn', exact: true });
    assert.equal(await next.evaluate(el => getComputedStyle(el).backgroundImage), 'none');
    await next.click({ timeout: 8000 });
    await page.getByRole('button', { name: 'Hold Priority', exact: true }).click({ timeout: 8000 });
    assert.equal(await next.getAttribute('aria-pressed'), 'false');
    for (const count of [3, 4]) {
      await page.goto(`${base}?playerCount=${count}&utilities`);
      await page.locator('.phase-track-group--players').waitFor();
      assert.equal(await page.locator('.phase-track--sequence:not(.phase-track--combat) .phase-track-stop-icon').count(), phases.length);
      assert.equal(await page.locator('.phase-track--sequence:not(.phase-track--combat) [data-phase-name="Draw"] [data-stop-player]').count(), count);
      const box = await page.locator('.phase-track-group--players').boundingBox();
      assert.ok(box.x + box.width <= 1440);
      await page.locator('.phase-track-group--players').screenshot({ path: `test-results/phase-turn-groups/wide-${count}.png` });
    }
    assert.deepEqual(errors, []);
  } finally { await browser.close(); await server.close(); }
});
