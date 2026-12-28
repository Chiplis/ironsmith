import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

test('looking, combat, and effect ordering keep the primary action in the priority slot', async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch();
  try {
    for (const compactCards of [true, false]) {
      const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
      await page.addInitScript(value => localStorage.setItem('ironsmith.battlefieldAppearance', JSON.stringify({ compactCards: value, compactLands: true })), compactCards);
      await page.route('https://**/*', route => route.abort());
      const button = page.locator('[data-human-action-dock] .decision-main-button');
      const open = async query => {
        await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/zone-piles-table.html?decisionDock&${query}`);
        await button.waitFor({ state: 'visible' });
        await page.waitForTimeout(700);
      };
      const sameSlot = (a, b) => {
        for (const key of ['x', 'y', 'width', 'height']) assert.ok(Math.abs(a[key] - b[key]) <= 1, `${key}: ${a[key]} vs ${b[key]}`);
      };
      await open('motion&look');
      const looking = await button.boundingBox();
      await button.click();
      await page.waitForTimeout(500);
      sameSlot(looking, await button.boundingBox());
      await open('combatCycle');
      assert.match(await button.textContent(), /no attackers/i);
      const prompt = page.locator('.desktop-decision-strip .desktop-decision-window');
      assert.equal(await prompt.getAttribute('data-decision-kind'), 'attackers');
      assert.equal(await prompt.locator('.combat-declaration-empty').textContent(), 'No attackers declared yet.');
      const attacking = await button.boundingBox();
      const instructions = await prompt.locator('.desktop-decision-window__body').boundingBox();
      assert.ok(instructions.x + instructions.width < attacking.x);
      for (let step = 1; step <= 3; step++) {
        await page.getByRole('button', { name: 'Next decision', exact: true }).click();
        await page.waitForTimeout(500);
        sameSlot(attacking, await button.boundingBox());
        if (step === 1) {
          assert.equal(await prompt.getAttribute('data-decision-kind'), 'blockers');
          assert.equal(await prompt.locator('.combat-declaration-empty').textContent(), 'No blockers declared yet.');
        } else {
          assert.equal(await prompt.count(), 0, 'the combat prompt clears when priority returns');
        }
      }
      for (const [kind, label, indices] of [
        ['replacement', 'Apply First', [1]],
        ['trigger', 'Submit Order', [1, 0]],
      ]) {
        await open(`effectOrder=${kind}`);
        assert.equal((await button.textContent()).trim().replace(/\d+$/, ''), label, 'label, minus the shortcut badge digit');
        sameSlot(attacking, await button.boundingBox());
        assert.equal(await page.locator('[data-human-action-dock] .action-strip-decision-stack').count(), 0);
        assert.equal(await page.locator('[data-human-action-dock] .battlefield-decision-disclosure-toggle').count(), 0);
        await button.click();
        assert.deepEqual(JSON.parse(await page.locator('output').textContent()), { type: 'select_options', option_indices: indices });
      }
      await open('stableDecisions&paymentBusy');
      const castingSlot = await button.boundingBox();
      sameSlot(attacking, castingSlot);
      for (let step = 1; step <= 3; step++) {
        await page.getByRole('button', { name: 'Next decision', exact: true }).click();
        await page.waitForTimeout(600);
        if (step !== 2) assert.equal(await prompt.getAttribute('data-decision-kind'), [null, 'select_objects', null, 'targets'][step]);
        else {
          // Payment stacks Pay, Pay & hold and Cancel in the same column, with
          // Pay in the main action's slot.
          assert.equal(await button.count(), 0);
          const actions = page.locator('.desktop-payment-actions');
          await actions.waitFor();
          const pay = actions.locator('[data-space-primary-action]');
          assert.equal((await pay.innerText()).replace(/\s*\d+$/, '').trim().toLowerCase(), 'pay');
          sameSlot(castingSlot, await pay.boundingBox());
          const hold = actions.locator('.desktop-payment-action--hold');
          const cancel = actions.locator('.desktop-payment-action--cancel');
          assert.equal(await cancel.count(), 1, 'payment offers Cancel again');
          const holdBox = await hold.boundingBox();
          const cancelBox = await cancel.boundingBox();
          assert.ok(cancelBox.y >= holdBox.y + holdBox.height - 1 && Math.abs(cancelBox.x - holdBox.x) <= 1, 'Cancel sits under Pay & hold');
          const pipsBox = await page.locator('.desktop-mana-payment-panel .mana-payment-editor').boundingBox();
          const actionsBox = await actions.boundingBox();
          assert.ok(actionsBox.x >= pipsBox.x + pipsBox.width && actionsBox.x - pipsBox.x - pipsBox.width <= 20, 'the actions stand right of the pips');
          assert.equal(await page.locator('[data-action-popover]').count(), 0, 'no Pay menu over the dock');
          continue;
        }
        sameSlot(castingSlot, await button.boundingBox());
        const disclosure=page.locator('[data-human-action-dock] .battlefield-decision-disclosure-toggle');
        if(await disclosure.count()) {
          await disclosure.click();
          await page.waitForTimeout(400);
          sameSlot(castingSlot, await button.boundingBox());
        }
      }
      await page.close();
    }
  } finally {
    await browser.close();
    await vite.close();
  }
});
