import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';
import { finishPuzzlePregame, passToFirstMain } from './fixtures/native-game-setup.mjs';
import { WasmGame, register, readPackage, passPriority } from './fixtures/rules-audit-game.mjs';

const name = 'Lórien Revealed';

// Feed the UI actual zone moves, ability labels, stack characteristics and
// inspection results. Leave unrelated cards out of the rendering fixture.
async function scenario(cycle) {
  const game = new WasmGame();
  try {
    await register(game, ['Island', 'Mountain', name, 'Chaoslace', 'Moonlace', 'Thoughtlace']);
    game.resetEmpty(['Alice', 'Bob'], 20, 2);
    for (const land of ['Mountain', 'Island']) {
      for (let i = 0; i < 6; i++) game.addCardToZone(0, land, 'battlefield', true);
    }
    finishPuzzlePregame(game, { filler: 'Island' });
    passToFirstMain(game);
    const id = game.addCardToHand(0, name);
    const laces = new Map(['Chaoslace', 'Moonlace', 'Thoughtlace'].map(card => [card, game.addCardToHand(0, card)]));
    let state = game.uiState();
    function snapshot() {
      const player = state.players[0];
      const hand_cards = player.hand_cards.filter(card => card.name === name);
      const graveyard_cards = player.graveyard_cards.filter(card => card.name === name);
      const object = state.stack_objects[0]?.inspect_object_id ?? id;
      return {
        state: { snapshot_id: state.snapshot_id, decision: state.decision, perspective: 0,
          players: [{ id: 0, name: 'Alice', hand_cards, graveyard_cards }], stack_objects: state.stack_objects },
        details: { [object]: game.objectDetails(BigInt(object)) },
      };
    }
    function act(object, kind) {
      const action = state.decision.actions.find(a => a.kind === kind && a.object_id === Number(object));
      assert.ok(action, kind);
      state = game.dispatch({ type: 'priority_action', action_ref: action.action_ref });
    }
    function pay() {
      assert.equal(state.decision.kind, 'mana_payment');
      const { plan_id, request_hash } = state.decision;
      state = game.dispatch({ type: 'mana_payment', response: { action: 'confirm', plan_id, request_hash } });
    }
    const hand = snapshot();
    act(id, cycle ? 'activate_ability' : 'cast_spell');
    pay();
    const stack = snapshot();
    const spell = state.stack_objects[0];
    if (cycle) {
      assert.equal(spell.ability_kind, 'Activated');
      assert.match(spell.source_ability_text, /Islandcycling/);
      assert.equal(stack.state.players[0].graveyard_cards[0].name, name);
      return { hand, stack };
    }
    assert.deepEqual(spell.colors, ['blue']);
    function recolor(lace, colors) {
      act(laces.get(lace), 'cast_spell');
      state = game.dispatch({ type: 'select_targets', targets: [{ kind: 'object', object: spell.inspect_object_id }] });
      pay();
      assert.equal(state.stack_objects[0].name, lace);
      passPriority(game);
      state = passPriority(game);
      assert.equal(state.stack_objects[0].id, spell.id);
      assert.deepEqual(state.stack_objects[0].colors, colors);
      return snapshot();
    }
    return { hand, stack, red: recolor('Chaoslace', ['red']), colorless: recolor('Moonlace', []),
      restored: recolor('Thoughtlace', ['blue']) };
  } finally { game.free(); }
}

test('Lórien Revealed reuses prepared spell and Islandcycling frames and follows color changes on the stack', {timeout:180000}, async () => {
  const vite = await createServer({server:{host:'127.0.0.1',port:0},logLevel:'silent'});
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const { scryfall } = await readPackage('lorien-revealed');
    for (const cycle of [false, true]) {
      const { hand, stack, red, colorless, restored } = await scenario(cycle);
      const page = await browser.newPage({ viewport:{width:1440,height:900}, reducedMotion:'reduce' });
      const errors = [];
      page.on('pageerror', error => errors.push(error.message));
      await page.route('https://api.scryfall.com/**', route => route.fulfill({
        json: { ...scryfall, name, colors: ['U'], type_line: 'Sorcery' },
      }));
      await page.route('https://cards.scryfall.io/**', route => route.fulfill({
        contentType:'image/svg+xml',body:'<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect width="100" height="100" fill="blue"/></svg>',
      }));
      await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/stack-card-glint.html`, {timeout:60000});
      const show = snapshot => page.evaluate(value => window.showSnapshot(value), snapshot);
      await show(hand);
      await page.locator('.hand-card [data-card-glint-frame="ready"]').waitFor({timeout:45000});
      await page.waitForFunction(() => window.warmed(), null, { polling: 100, timeout: 45000 });
      await show(stack);
      const face = page.locator('.card-stack-face canvas[data-card-glint-frame="ready"]');
      await face.waitFor();
      assert.match(await face.getAttribute('aria-label'), cycle ? /Activated ability\. Islandcycling/ : /Sorcery\. Draw three cards/);
      assert.deepEqual(await page.evaluate(() => window.frames), ['ready/U/false/']);
      if (red) {
        const blue = await face.evaluate(node => node.toDataURL());
        await show(red);
        await page.locator('.card-stack-face [data-card-glint-colors="R"][data-card-glint-frame="ready"]').waitFor();
        const redPixels = await face.evaluate(node => node.toDataURL());
        assert.notEqual(redPixels, blue);
        await show(colorless);
        await page.locator('.card-stack-face [data-card-glint-colors="C"][data-card-glint-frame="ready"]').waitFor();
        const neutralPixels = await face.evaluate(node => node.toDataURL());
        assert.notEqual(neutralPixels, redPixels);
        assert.notEqual(neutralPixels, blue);
        await show(restored);
        await page.locator('.card-stack-face [data-card-glint-colors="U"][data-card-glint-frame="ready"]').waitFor();
        assert.equal(await face.evaluate(node => node.toDataURL()), blue);
        assert.deepEqual(await page.evaluate(() => window.frames),
          ['ready/U/false/', 'updating/R/false/R', 'ready/R/false/',
            'updating/C/false/C', 'ready/C/false/', 'ready/U/false/']);
      }
      assert.deepEqual(errors, []);
      await page.close();
    }
  } finally { await browser.close(); await vite.close(); }
});
