import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

test('flying card motion leaves the zone column anchored to the battlefield', async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0, watch: null, hmr: false }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
    await page.route('https://**/*', route => route.abort());
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/zone-piles-table.html?singleOpponent`);
    await page.waitForFunction(() => document.querySelector('[data-my-zone] .battlefield-row')?.dataset.sceneMoving === 'false');
    const result = await page.evaluate(async () => {
      const piles = document.querySelector('[data-local-zone-piles="true"]');
      const cards = [...document.querySelectorAll('[data-my-zone] .battlefield-scene-object > .battlefield-row-card')];
      const top = () => piles.style.getPropertyValue('--zone-piles-top');
      const before = top();
      const first = cards[0].getBoundingClientRect().top;
      for (let i = 1; i <= 8; i++) {
        for (const card of cards) card.style.translate = `0 -${i}px`;
        await new Promise(requestAnimationFrame);
      }
      return { before, after: top(), drift: first - cards[0].getBoundingClientRect().top };
    });
    assert.ok(result.before && result.drift > 1);
    assert.equal(result.after, result.before);
  } finally { await browser.close(); await vite.close(); }
});

test('zone hover inspectors stay outside the expanded strip', async () => {
  const vite = await createServer({server:{host:'127.0.0.1',port:0},logLevel:'silent'});
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage();
    for (const viewport of [{width:1440,height:900}, {width:1280,height:720}]) {
      await page.setViewportSize(viewport);
      for (const zone of ['graveyard', 'exile', 'library']) {
        await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/zone-piles-table.html?look`, {waitUntil: "domcontentloaded"});
        await page.locator(`[data-zone-pile="${zone}"][data-zone-owner="0"]`).dispatchEvent("pointerover", {pointerType: "mouse"});
        const card = page.locator(`[data-local-zone-strip="true"] [data-zone-card="${zone}"][data-object-id="${zone === 'graveyard' ? 1000 : zone === 'exile' ? 2000 : 7001}"]`);
        await card.hover();
        const objectId = await card.getAttribute('data-object-id');
        const preview = page.locator(`[data-card-hover-preview][data-visible="true"][data-preview-object-id="${objectId}"]`);
        await preview.waitFor();
        await page.waitForTimeout(350);
        const bounds = await preview.boundingBox();
        const strip = await page.locator(`[data-local-zone-strip="true"]:has([data-zone-card="${zone}"])`).boundingBox();
        assert.ok(bounds.height > 50, 'preview remains visible');
        assert.ok(bounds.y >= 0 && bounds.y + bounds.height <= viewport.height, 'preview fits vertically');
        assert.ok(bounds.y + bounds.height <= strip.y - 7 || bounds.y >= strip.y + strip.height + 7,
          JSON.stringify({zone, viewport, bounds, strip}));
      }
    }
  } finally { await browser.close(); await vite.close(); }
});

test('local graveyard stays fully visible above the desktop panel with and without targets', async () => {
  const vite = await createServer({server:{host:'127.0.0.1',port:0},logLevel:'silent'});
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage();
    for (const viewport of [{width:1440,height:900}, {width:1280,height:720}]) {
      await page.setViewportSize(viewport);
      await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/zone-piles-table.html`);
      const pile = page.locator('[data-local-zone-piles="true"] [data-zone-pile="graveyard"]');
      await pile.waitFor();
      for (const targeting of [false, true]) {
        if (targeting) await page.getByRole('button', {name:'Target graveyard cards'}).click();
        await page.waitForTimeout(350);
        assert.equal(await pile.getAttribute('data-has-targets'), targeting ? 'true' : null);
        const visibility = await pile.evaluate((element) => {
          const slot = element.parentElement;
          const bounds = slot.getBoundingClientRect();
          // Hit-test the label and every part of the card, including the
          // portion lifted above the local battlefield panel.
          return [0.05, 0.25, 0.5, 0.9].every((y) => [0.1, 0.5, 0.9].every((x) =>
            slot.contains(document.elementFromPoint(bounds.left + bounds.width * x, bounds.top + bounds.height * y))
          ));
        });
        assert.ok(visibility, `full graveyard visible at ${viewport.width}x${viewport.height}, targeting=${targeting}`);
      }
    }
  } finally { await browser.close(); await vite.close(); }
});

test('zone piles align, scroll, animate and require a separate target click', async () => {
  const vite = await createServer({server:{host:'127.0.0.1',port:0},logLevel:'silent'});
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({viewport:{width:1000,height:800}});
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/zone-piles.html`);
    const pile = page.locator('[data-zone-pile="graveyard"]');
    await pile.waitFor();
    await page.waitForTimeout(300);
    const pileBox = await pile.boundingBox();
    const cardBox = await page.locator('.battlefield-row-card').boundingBox();
    assert.ok(pileBox.width < cardBox.width);
    // Zones are glyph-and-count chips in one right-aligned column: Exile,
    // Graveyard, then Deck nearest our side of the table.
    const right = (box) => box.x + box.width;
    const deckBox = await page.locator('[data-zone-pile="library"]').boundingBox();
    assert.ok(Math.abs(right(deckBox) - right(pileBox)) < 2, 'Deck shares the zone column');
    assert.ok(deckBox.y >= pileBox.y + pileBox.height, 'Deck sits below Graveyard');
    assert.ok(pileBox.x > cardBox.x);
    const exileBox = await page.locator('[data-zone-pile="exile"]').boundingBox();
    assert.ok(Math.abs(right(exileBox) - right(pileBox)) < 2);
    assert.ok(exileBox.y + exileBox.height <= pileBox.y, 'Exile sits above Graveyard');
    // Both zones open on hover and stay open while browsing the card strip.
    for (const zone of ['graveyard', 'exile']) {
      await page.locator(`[data-zone-pile="${zone}"]`).hover();
      const strip = page.locator('.zone-pile-menu');
      await strip.waitFor();
      await strip.locator('.zone-pile-card-row').first().hover();
      await page.waitForTimeout(200);
      assert.equal(await strip.isVisible(), true);
      assert.equal(await page.locator('output').textContent(), 'none');
      await page.mouse.move(900, 700);
      await strip.waitFor({state:'hidden'});
    }
    await page.getByRole('button',{name:'Toggle targeting'}).click();
    assert.equal(await pile.getAttribute('data-has-targets'),'true');
    await page.waitForFunction(() => getComputedStyle(document.querySelector('[data-zone-pile=graveyard]')).borderTopColor === 'rgb(255, 255, 255)');
    await pile.hover();
    assert.equal(await page.locator('output').textContent(),'none');
    const menu = page.locator('.zone-pile-menu');
    await menu.waitFor();
    assert.equal(await menu.locator('header').count(),0);
    await page.waitForTimeout(300);
    const menuBox = await menu.boundingBox();
    const fieldBox = await page.locator('.has-zone-piles').boundingBox();
    assert.ok(Math.abs(menuBox.x - fieldBox.x) <= 2, JSON.stringify({menuBox,fieldBox,pileBox}));
    const representative = menu.locator('[data-object-id="20"]');
    assert.equal(await representative.count(), 1);
    const representativeBox = await representative.boundingBox();
    assert.ok(Math.abs(representativeBox.x - pileBox.x) < 1);
    assert.ok(Math.abs(representativeBox.y - pileBox.y) < 1);
    assert.equal(await pile.evaluate(el => getComputedStyle(el).opacity), '0');
    const expandedCard = await page.locator('.zone-pile-card-row').first().boundingBox();
    assert.ok(Math.abs(expandedCard.width - pileBox.width) < 1);
    assert.ok(expandedCard.width < cardBox.width);
    const rowBoxes = await page.locator('.zone-pile-card-row').evaluateAll(rows=>rows.slice(0,2).map(row=>({x:row.getBoundingClientRect().x,y:row.getBoundingClientRect().y})));
    assert.equal(rowBoxes[0].y,rowBoxes[1].y);
    assert.ok(rowBoxes[1].x > rowBoxes[0].x);
    assert.equal(await menu.evaluate(el=>getComputedStyle(el).animationDuration),'0.22s');
    assert.deepEqual(await page.locator('.zone-pile-card-row').evaluateAll(rows=>rows.slice(0,3).map(row=>row.dataset.objectId)),['19','18','17']);
    assert.ok(await page.locator('.zone-pile-card-list').evaluate(el=>el.scrollWidth>el.clientWidth));
    assert.equal(await page.locator('.zone-pile-card-row[aria-disabled="true"]').count(),19);
    await page.locator('.zone-pile-card-row[data-object-id="20"]').click();
    assert.equal(await page.locator('output').textContent(),'20');
    await menu.waitFor({state:'hidden'});
    await page.setViewportSize({width:600,height:800});
    await pile.hover();
    await page.waitForTimeout(300);
    await page.screenshot({path:'/tmp/zone-piles-verified.png'});
  } finally { await browser.close(); await vite.close(); }
});


test('all four players can browse piles and select a graveyard target on the full table', async () => {
  const vite = await createServer({server:{host:'127.0.0.1',port:0},logLevel:'silent'});
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({viewport:{width:1600,height:1000}});
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/zone-piles-table.html`);
    await page.locator('[data-zone-pile]').first().waitFor();
    assert.equal(await page.locator('[data-zone-pile]').count(),12);
    await page.waitForTimeout(350);
    const stack = await page.locator('.my-zone-stack-rail').boundingBox();
    const field = await page.locator('[data-my-zone] .my-zone-board-shell').boundingBox();
    const topCard = await page.locator('[data-my-zone] .battlefield-row-card').evaluateAll(cards=>Math.min(...cards.map(card=>card.getBoundingClientRect().top)));
    assert.ok(Math.abs(stack.y-topCard)<2);
    // The stack starts just past our mana column, inside the field.
    const manaRight = await page.evaluate(() => Math.max(0, ...[...document.querySelectorAll('[data-my-zone] .my-zone-mana-rail, .fc-local-mana-rail, .local-player-mana-dock')]
      .map(el => el.getBoundingClientRect()).filter(r => r.width > 0 && r.width < 160).map(r => r.right)));
    assert.ok(stack.x >= Math.max(field.x - 2, manaRight), JSON.stringify({ stack, field, manaRight }));
    await page.screenshot({path:'/tmp/stack-left-zones-right-verified.png'});
    for(const owner of ['0','1','2','3']) {
      await page.locator(`[data-zone-pile="graveyard"][data-zone-owner="${owner}"]`).hover();
      await page.keyboard.press('Escape');
      await page.locator('.zone-pile-menu').waitFor({state:'hidden'});
    }
    await page.evaluate(()=>{
      window.zoneTargetEvents=[];
      window.addEventListener('ironsmith:target-choice',event=>window.zoneTargetEvents.push(event.detail.target));
    });
    await page.getByRole('button',{name:'Target graveyard cards'}).click();
    const opponentPile=page.locator('[data-zone-pile="graveyard"][data-zone-owner="1"]');
    assert.equal(await opponentPile.getAttribute('data-has-targets'),'true');
    await opponentPile.hover();
    assert.deepEqual(await page.evaluate(()=>window.zoneTargetEvents),[]);
    await page.locator('.zone-pile-card-row[data-object-id="1001"]').click();
    assert.deepEqual(await page.evaluate(()=>window.zoneTargetEvents),[{kind:'object',object:1001}]);
  } finally { await browser.close(); await vite.close(); }
});

test('shortcut preview highlights and opens both off-battlefield zones while still at priority', async () => {
  const vite = await createServer({server:{host:'127.0.0.1',port:0},logLevel:'silent'});
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({viewport:{width:1200,height:800}});
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/zone-piles.html`);
    await page.getByRole('button',{name:'Start shortcut targeting'}).click();
    for (const [zone, target] of [['graveyard','20'],['exile','31']]) {
      const pile = page.locator(`[data-zone-pile="${zone}"]`);
      await page.waitForFunction(zone => document.querySelector(`[data-zone-pile="${zone}"]`).dataset.hasTargets === 'true', zone);
      await pile.hover();
      await page.locator('.zone-pile-menu').waitFor();
      assert.equal(await page.locator(`.zone-pile-card-row[data-object-id="${target}"]`).getAttribute('data-target-legal'),'true');
      assert.equal(await page.locator('output').textContent(),'none');
      await page.mouse.move(900,700);
      await page.keyboard.press('Escape');
      await page.locator('.zone-pile-menu').waitFor({state:'hidden'});
    }
  } finally { await browser.close(); await vite.close(); }
});

test('cast choices portal above inspector and an open zone list and remain clickable', async () => {
  const vite = await createServer({server:{host:'127.0.0.1',port:0},logLevel:'silent'});
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({viewport:{width:1200,height:800}});
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/zone-piles.html`);
    await page.locator('[data-zone-pile="graveyard"]').hover();
    await page.getByRole('button',{name:'Show cast choices'}).evaluate(el=>el.click());
    const choices=page.locator('[data-action-popover]');
    await choices.waitFor();
    await page.waitForTimeout(300);
    assert.equal(await choices.evaluate(el=>el.parentElement === document.body),true);
    assert.ok(await choices.evaluate(el=>Number(getComputedStyle(el).zIndex)>Number(getComputedStyle(document.querySelector('.floating-card-preview')).zIndex)));
    assert.ok(await choices.evaluate(el=>Number(getComputedStyle(el).zIndex)>Number(getComputedStyle(document.querySelector('.zone-pile-menu')).zIndex)));
    await choices.locator('[role=button]').first().click();
    assert.equal(await page.locator('output').textContent(),'cast');
  } finally { await browser.close(); await vite.close(); }
});

test('zone card inspectors leave the clicked card and expanded strip uncovered', async () => {
  const vite = await createServer({server:{host:'127.0.0.1',port:0},logLevel:'silent'});
  await vite.listen();
  const browser = await chromium.launch();
  try {
    for (const viewport of [{width:1200,height:800}, {width:600,height:800}, {width:600,height:400}]) {
      const page = await browser.newPage({viewport});
      await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/zone-piles.html`);
      for (const [zone, ids] of [['graveyard', ['20','19','18']], ['exile', ['31']]]) {
        await page.locator(`[data-zone-pile="${zone}"]`).hover();
        for (const id of ids) {
          const card = page.locator(`[data-zone-card="${zone}"][data-object-id="${id}"]`);
          await card.click();
          const preview = page.locator(`[data-card-hover-preview][data-preview-object-id="${id}"][data-visible="true"]`);
          await preview.waitFor();
          await page.waitForTimeout(300);
          const cardBox = await card.boundingBox();
          const stripBox = await page.locator('.zone-pile-menu').boundingBox();
          const previewBox = await preview.boundingBox();
          await preview.locator('.interactive-card-frame-stage[data-render-ready="true"]').waitFor();
          // Every zone inspects through the same live frame: a card in a pile
          // is rendered like one on the battlefield, never as a printing with
          // a separate details panel over it.
          assert.notEqual(await preview.locator('.interactive-card-frame-stage').getAttribute('data-frame-mode'), 'original', 'pile previews render a live frame');
          assert.equal(await preview.locator('.original-card-details').count(), 0, 'no details panel is stacked over the frame');
          assert.ok(previewBox.width > 50 && previewBox.height > 50, JSON.stringify({viewport, zone, id, previewBox, stripBox}));
          assert.ok(previewBox.y >= stripBox.y + stripBox.height || previewBox.y + previewBox.height <= stripBox.y,
            JSON.stringify({viewport,zone,id,previewBox,stripBox}));
          assert.ok(previewBox.x >= 0 && previewBox.x + previewBox.width <= viewport.width + 1);
          assert.ok(previewBox.y >= 0 && previewBox.y + previewBox.height <= viewport.height + 1);
          assert.ok(await card.evaluate((el, point) => el.contains(document.elementFromPoint(point.x, point.y)),
            {x:cardBox.x + cardBox.width / 2,y:cardBox.y + cardBox.height / 2}));
        }
        await page.keyboard.press('Escape');
        await page.locator('.zone-pile-menu').waitFor({state:'hidden'});
      }
      await page.close();
    }
  } finally { await browser.close(); await vite.close(); }
});

test('opponent zones fit inside the clipped panel', async () => {
  const vite = await createServer({server:{host:'127.0.0.1',port:0},logLevel:'silent'});
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage();
    for (const viewport of [{width:1440,height:900}, {width:1280,height:720}, {width:1440,height:650}]) {
      await page.setViewportSize(viewport);
      for (const commander of [false, true]) {
        await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/zone-piles-table.html?singleOpponent&${commander ? 'commander' : ''}`, {waitUntil:'domcontentloaded'});
        const rail = page.locator('[data-opponent-zone-piles="true"]').first();
        await rail.waitFor();
        await page.waitForTimeout(350);
        const geometry = await rail.evaluate(element => {
          const panel = element.closest('.battlefield-subpanel').getBoundingClientRect();
          return [...element.querySelectorAll(':scope > .zone-icon-row, :scope > .zone-pile-slot')].map(slot => {
            const rect = slot.getBoundingClientRect();
            return {zone:slot.querySelector('[data-zone-pile]').dataset.zonePile, top:rect.top, bottom:rect.bottom, panelTop:panel.top, panelBottom:panel.bottom};
          });
        });
        assert.deepEqual(geometry.map(rect => rect.zone),
          commander ? ['command', 'library', 'graveyard', 'exile'] : ['library', 'graveyard', 'exile']);
        for (const rect of geometry) {
          assert.ok(rect.top >= rect.panelTop && rect.bottom <= rect.panelBottom - 3,
            JSON.stringify({viewport, commander, ...rect}));
        }
      }
    }
  } finally { await browser.close(); await vite.close(); }
});
