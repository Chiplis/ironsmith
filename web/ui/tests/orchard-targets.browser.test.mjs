import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';
import { WasmGame, registerCatalogCards } from './fixtures/rules-audit-game.mjs';
import { finishPuzzlePregame, passToFirstMain } from './fixtures/native-game-setup.mjs';

test('Forbidden Orchard targets after tapping directly or paying for Flash', {timeout:90000}, async t => {
  const vite = await createServer({server:{host:'127.0.0.1',port:0}, logLevel:'silent'});
  await vite.listen();
  const browser = await chromium.launch();
  t.after(async () => { await browser.close(); await vite.close(); });
  for (const pay of [false, true]) await t.test(pay ? 'Pay for Flash' : 'tap Orchard', async t => {
    const game = new WasmGame();
    const page = await browser.newPage({viewport:{width:1440,height:900}, reducedMotion:'reduce'});
    t.after(async () => { await page.close(); game.free(); });
    registerCatalogCards(game,['Flash','Forbidden Orchard','Boseiju, Who Endures','Mountain','Atraxa, Grand Unifier']);
    game.resetEmpty(['Alice','Bob'],20,5);
    const land = Number(game.addCardToZone(0,'Forbidden Orchard','battlefield',true));
    game.addCardToZone(0,'Boseiju, Who Endures','battlefield',true);
    const flash = Number(game.addCardToZone(0,'Flash','hand',true));
    game.addCardToZone(0,'Atraxa, Grand Unifier','hand',true);
    finishPuzzlePregame(game);
    passToFirstMain(game);
    const action = game.uiState().decision.actions.find(a => a.object_id === (pay ? flash : land));
    const initial = game.dispatch({type:'priority_action',action_ref:action.action_ref});
    const commands = [];
    await page.addInitScript(s => { window.__initialState = s; }, JSON.parse(JSON.stringify(initial)));
    await page.exposeFunction('__engineDispatch', command => {
      commands.push(command);
      return JSON.parse(JSON.stringify(game.dispatch(command)));
    });
    await page.route('https://**', route => route.abort());
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/hand-cast-release.html`);
    page.setDefaultTimeout(7000);
    if (pay) await page.locator('.desktop-payment-action--pay').click();
    else await page.getByRole('button',{name:'Blue',exact:true}).click();
    // Hold the input cooldown open until the forced arrow has been painted.
    await page.waitForFunction(() => window.__arrows?.some(a => a.toPlayerId === 1));
    assert.equal(await page.evaluate(() => window.__arrows.find(a => a.toPlayerId === 1).fromId), land);
    assert.equal(commands.length, 1);
    await page.evaluate(() => { window.__clock = 101; });
    await page.waitForFunction(() => !document.querySelector('.decision-cancel-button'));
    assert.deepEqual(commands.slice(1), [{type:'select_targets',targets:[{kind:'player',player:1}]}]);
    const state = game.uiState();
    assert.equal(state.decision.kind,'priority');
    assert.equal(state.stack_objects[0].name,'Forbidden Orchard');
    assert.equal(state.stack_objects[0].targets[0].player,1);
    if (pay) assert.deepEqual(state.stack_objects.find(o => o.name === 'Flash').targets, []);
  });
});
