import test from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'vite';
import { chromium } from 'playwright';

test('known library cards mark the Deck chip with an eye and open on hover in library order', async () => {
  const vite = await createServer({server:{host:'127.0.0.1',port:0},logLevel:'silent'});
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({viewport:{width:1440,height:900}});
    const url = `http://127.0.0.1:${vite.httpServer.address().port}/tests/zone-piles-table.html`;
    const deck = page.locator('[data-zone-pile="library"][data-zone-owner="0"]');
    await page.goto(url);
    await deck.waitFor();
    assert.equal(await deck.getAttribute('data-looking'), null, 'an unknown library shows no eye');
    assert.equal(await deck.locator('.zone-pile-count').textContent(), '40');
    await page.goto(`${url}?libraryVisible=2`);
    await deck.waitFor();
    assert.equal(await deck.getAttribute('data-looking'), 'true');
    assert.equal(await deck.locator('.zone-pile-look').count(), 1);
    assert.equal(await deck.locator('.zone-pile-count').textContent(), '40', 'the count stays the deck size');
    const deckBounds = await deck.boundingBox();
    await page.mouse.move(deckBounds.x + deckBounds.width / 2, deckBounds.y + deckBounds.height / 2);
    const strip = page.locator('[data-local-zone-strip="true"]');
    await strip.waitFor();
    // Deepest first, so the top card ends the strip beside the deck.
    assert.deepEqual(await strip.locator('[data-zone-card="library"]').evaluateAll(cards => cards.map(card => card.dataset.objectId)), ['7102', '7101']);
    assert.equal(await strip.locator('.zone-pile-position').first().textContent(), '2');
    assert.equal(await strip.locator('.zone-pile-position').last().textContent(), 'Top');
  } finally { await browser.close(); await vite.close(); }
});

test('physical decks, card flights and field hover notes', async () => {
  const vite = await createServer({server:{host:'127.0.0.1',port:0,watch:null,hmr:false},logLevel:'silent'});
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({viewport:{width:1440,height:900}});
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.route('https://**/*', route => route.abort());
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/zone-piles-table.html?singleOpponent&presentation`, {waitUntil:'domcontentloaded',timeout:120000});
    const card = page.locator('.field-card[data-object-id="1"]').first();
    await card.waitFor();
    assert.notEqual(await card.evaluate(el => getComputedStyle(el).rotate), 'none');
    const shadow = card.locator('.battlefield-cast-shadow');
    const restingShadow = await shadow.evaluate(el => getComputedStyle(el).boxShadow);
    assert.notEqual(restingShadow, 'none');
    await card.hover();
    const notes = page.locator('.floating-card-preview[data-visible="true"] .card-hover-notes');
    await notes.waitFor();
    await page.waitForFunction(() => getComputedStyle(document.querySelector('.field-card[data-object-id="1"]')).rotate === 'none');
    assert.notEqual(await shadow.evaluate(el => getComputedStyle(el).boxShadow), restingShadow);
    const source = await card.boundingBox();
    const panel = await notes.boundingBox();
    assert.ok(panel.x >= source.x + source.width || panel.x + panel.width <= source.x ||
      panel.y >= source.y + source.height || panel.y + panel.height <= source.y);
    assert.ok(await page.locator('.library-stack__face:visible').count() >= 2);
    await page.evaluate(() => window.dispatchEvent(new CustomEvent('ironsmith:game-effect-animations-debug', {
      detail:{events:[{type:'draw-burst',id:'draw',playerKey:'0',count:1},{type:'return-burst',id:'return',playerKey:'1',count:1}]}
    })));
    await page.locator('[data-deck-flight="out"]').waitFor({state:'attached',timeout:2000});
    assert.equal(await page.locator('[data-deck-flight="in"]').count(),1);
    assert.deepEqual(await page.locator('.floating-card-preview [data-keyword-helper]').evaluateAll(
      nodes => nodes.map(node => node.dataset.keywordHelper).sort()
    ), ['action-701-21-sacrifice', 'action-701-24-shuffle', 'ability-702-10-haste'].sort());
    assert.deepEqual(errors, []);
    assert.deepEqual(await notes.locator('strong').allTextContents(),['Tapped','Summoning sickness','Flying','Vigilance']);
    await card.click();
    await page.locator('.floating-card-preview[data-visible="true"] [data-keyword-helper="ability-702-10-haste"]').click({ timeout: 6000 });
    const help = page.locator('[data-ui-layer="tooltip"]').filter({ hasText: 'Haste' });
    await help.waitFor({ timeout: 4000 });
    assert.match(await help.innerText(), /can attack/i);
  } finally {
    await browser.close();
    await vite.close();
  }
});
