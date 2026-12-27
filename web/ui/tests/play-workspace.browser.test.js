import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';
const decks=Array.from({length:24},(_,i)=>({id:`deck-${i}`,name:`Test deck ${i}`,format:'modern',mainboardCount:60,cardNames:['Mountain'],detail:`details/deck-${i}.json`}));
test('Play tabs fill the viewport, preserve featured decks while scrolling, and separate setup, browsing and editing', {timeout:120000}, async()=>{
  const server=await createServer({server:{host:'127.0.0.1',port:0},logLevel:'silent'});await server.listen();
  const browser=await chromium.launch();
  try {
    const page=await browser.newPage();const errors=[];page.on('pageerror',e=>errors.push(e.message));page.setDefaultTimeout(7000);
    await page.route('**/catalog/*/index.json',r=>r.fulfill({json:{schemaVersion:1,format:'modern',decks}}));
    await page.route('**/catalog/*/search-index.json',r=>r.fulfill({status:404,body:''}));
    await page.route('**/catalog/*/details/*.json',r=>r.fulfill({json:{id:'test',name:'Test deck',format:'modern',mainboard:[{name:'Mountain',count:60}],sideboard:[],commander:[]}}));
    await page.route('**/lobbies',r=>r.fulfill({json:{lobbies:[]}}));
    for(const viewport of [{width:1440,height:900},{width:1280,height:720}]) {
      await page.setViewportSize(viewport);
      await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/tests/play-workspace.html`, { timeout: 90_000 });
      for(const tab of ['New game','Join','Goldfish','Play vs AI','Tournaments']) {
        const local = ['Goldfish','Play vs AI'].includes(tab);
        await page.getByRole('button',{name:local ? 'New game' : tab,exact:true}).first().click();
        if (local) await page.getByLabel('Game type').selectOption({label:tab});
        if (tab === 'Goldfish') {
          await page.locator('[data-player-panel="0"] textarea').fill('60 Island');
          await page.getByRole('button',{name:'Browse decks'}).click();
          assert.equal(await page.locator('[data-player-panel]').count(),0);
          await page.getByRole('button',{name:'Back to decks'}).click();
          assert.deepEqual(errors,[]);
          assert.equal(await page.locator('[data-player-panel="0"] textarea').inputValue(),'60 Island');
        }
        const sheet=await page.locator('.play-workspace').boundingBox();
        assert.equal(Math.round(sheet.width),viewport.width);assert.equal(Math.round(sheet.height),viewport.height);
        if (tab === 'Play vs AI') {
          const launch = page.getByRole('button', { name: 'Start duel', exact: true });
          assert.ok(await launch.isDisabled());
          assert.equal(await page.locator('[data-player-tab]').count(), 2);
          assert.equal(await page.getByLabel('AI difficulty').count(), 0);
          assert.equal(await page.getByRole('combobox', { name: 'Opponent AI' }).count(), 0);
          assert.equal(await page.locator('[data-player-tab="1"]').innerText(), 'IronSmith');
          assert.equal(await page.getByLabel('First turn').locator('option[value="1"]').textContent(), 'IronSmith');
          await page.getByLabel('First turn').selectOption('1');
          await page.getByRole('button',{name:'Browse decks'}).click();
          await page.locator('[data-featured-decks]').getByRole('button', { name: 'Use', exact: true }).first().click();
          await page.locator('[data-player-panel="1"]').waitFor();
          await launch.click();
          await page.waitForFunction(() => window.localMatch?.vsAi);
          const match = await page.evaluate(() => window.localMatch);
          assert.equal(match.format, 'modern');
          assert.equal('aiDifficulty' in match, false);
          assert.equal(match.startingPlayer, 1);
          assert.deepEqual(match.decks, [Array(60).fill('Mountain'), Array(60).fill('Mountain')]);
          await page.locator('[data-player-panel="1"] textarea').fill('60 Island');
          await launch.click();
          await page.waitForFunction(() => window.localMatch?.decks[1][0] === 'Island');
          assert.equal(await page.evaluate(() => window.localMatch.decks[0][0]), 'Mountain');
          assert.equal(await page.evaluate(() => 'aiDifficulty' in window.localMatch), false);
        }
        if(tab==='Join') {
          // Guests pick a deck inside the lobby, once the host's format is known.
          assert.equal(await page.locator('[data-deck-catalog]').count(),0);
          assert.ok(await page.getByRole('button',{name:'Join Lobby',exact:true}).isVisible());
        }
        if(tab==='New game') {
          // The host picks the format before decks (or the lobby) are offered.
          assert.equal(await page.locator('[data-deck-catalog]').count(),0);
          assert.ok(await page.getByRole('button',{name:'Create Lobby',exact:true}).isDisabled());
          await page.getByRole('combobox',{name:'Format',exact:true}).first().selectOption('modern');
          assert.ok(await page.getByRole('button',{name:'Create Lobby',exact:true}).isEnabled());
          assert.ok(await page.getByText('Allow unreleased cards').isVisible());
          assert.equal(await page.locator('.play-deck-sidebar').count(),0);
          await page.getByRole('button',{name:'Browse decks'}).click();
          assert.equal(await page.locator('.play-session-controls, .play-deck-sidebar').count(),0);
          await page.locator('[data-featured-deck]').first().waitFor();
          const featured=page.locator('[data-featured-decks]');const before=await featured.boundingBox();
          const list=page.locator('[data-deck-catalog-list]');await list.evaluate(e=>{e.scrollTop=500});
          assert.deepEqual(await featured.boundingBox(),before);
          const catalog=await page.locator('[data-deck-catalog]').boundingBox();
          assert.ok(before.y+before.height<=catalog.y+catalog.height);
          const clipping=await page.locator('.play-setup-grid, .play-session-controls, .play-deck-sidebar').evaluateAll(nodes=>nodes.filter(e=>e.scrollHeight>e.clientHeight+2).map(e=>({class:e.className,height:e.clientHeight,scroll:e.scrollHeight})));
          assert.deepEqual(clipping,[],`${tab} ${viewport.width}: clipped panels`);
          await featured.getByRole('button',{name:'Use',exact:true}).first().click();
          await page.waitForFunction(()=>document.querySelector('.play-deck-sidebar textarea')?.value.includes('60 Mountain'));
          assert.equal(await page.locator('.play-deck-sidebar textarea').first().inputValue(),'Deck\n60 Mountain');
        }
      }
    }
    await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/tests/play-workspace.html?active`);
    await page.getByRole('button',{name:'Browse decks'}).click();
    assert.equal(await page.locator('.lobby-sheet-sidebar').count(),0);
    await page.getByRole('button',{name:'Back to lobby'}).click();
    assert.ok(await page.locator('.lobby-sheet-sidebar').isVisible());
    await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/tests/play-workspace.html?seat`);
    await page.getByRole('button', { name: 'Player control' }).click();
    const modes = page.getByRole('menuitemradio');
    assert.equal(await modes.count(), 3);
    assert.equal(await page.getByRole('combobox').count(), 0);
    await modes.filter({hasText: 'IronSmith'}).click();
    assert.deepEqual(await page.evaluate(() => window.seatControl), [1, 'ai']);
    assert.deepEqual(errors,[]);
  } finally {await browser.close();await server.close();}
});
