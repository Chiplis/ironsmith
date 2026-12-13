import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

function finishHover(face) {
  return face.evaluate(el => Promise.all(el.closest('.game-card').getAnimations()
    .filter(animation => animation.transitionProperty === 'scale').map(animation => animation.finished)));
}

async function checkManaStrip(face, symbolCount) {
  const strip = face.locator('.arena-land-mana-strip');
  const count = face.locator('.battlefield-group-badge');
  // Compare both states at the same hover scale.
  await face.hover();
  await finishHover(face);
  const before = await strip.boundingBox();
  const pile = await count.count() ? await count.boundingBox() : null;
  const finishTransition = () => strip.evaluate(el => Promise.all(el.getAnimations().map(animation => animation.finished)));
  await face.click();
  await strip.locator('button').first().waitFor();
  await finishTransition();
  const after = await strip.boundingBox();
  assert.ok(after.y < before.y, 'mana expands upward');
  assert.ok(Math.abs(after.y + after.height - before.y - before.height) < 0.5, 'bottom stays fixed');
  assert.ok(Math.abs(after.x - before.x) < 0.5 && Math.abs(after.width - before.width) < 0.5);
  if (pile) {
    assert.deepEqual(await count.boundingBox(), pile);
    assert.ok(Math.abs(after.y - pile.y) < 0.5 && Math.abs(after.height - pile.height) < 0.5);
  }
  const symbols = strip.locator('button img');
  assert.equal(await symbols.count(), symbolCount);
  assert.ok(await symbols.evaluateAll(images => images.every(image => {
    const rect = image.getBoundingClientRect();
    const button = image.closest('button').getBoundingClientRect();
    return rect.width > 0 && rect.left >= button.left && rect.right <= button.right
      && rect.top >= button.top && rect.bottom <= button.bottom;
  })), 'each symbol fits its own button');
  await strip.locator('button').first().click();
  await strip.locator('button').first().waitFor({state:'detached'});
  await finishTransition();
}

test('battlefield artwork, token silhouettes and inline mana choices on desktop and mobile', async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage();
    await page.route('https://**/*', route => route.fulfill({ status: 404, body: '' }));
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/mobile-arena-cards.html?cropTest`, { waitUntil: 'domcontentloaded', timeout: 90000 });
    for (const viewport of [{width:1440,height:900}, {width:844,height:390}]) {
      await page.setViewportSize(viewport);
      const tower = page.locator('.arena-permanent').filter({has:page.locator('.arena-permanent-name[title="Command Tower"]')});
      assert.equal(await tower.locator('.arena-land-mana-strip > [data-mana-color]').count(), 5);
      const wastes = page.locator('.arena-permanent').filter({has:page.locator('.arena-permanent-name[title="Wastes"]')});
      assert.equal(await wastes.locator('.arena-land-mana-strip > [data-mana-color="C"]').count(), 1);
      const fetch = page.locator('.arena-permanent').filter({has:page.locator('.arena-permanent-name[title="Misty Rainforest"]')});
      assert.equal(await fetch.locator('.arena-land-mana-strip').count(), 0);
      assert.equal(await fetch.locator('.battlefield-group-badge').innerText(), 'x2');
      const fountain = page.locator('.arena-permanent').filter({has:page.locator('.arena-permanent-name[title="Hallowed Fountain"]')});
      assert.deepEqual(await fountain.locator('.arena-land-mana-strip > [data-mana-color]').evaluateAll(els=>els.map(el=>el.dataset.manaColor)), ['W','U']);
      const strip = await tower.locator('.arena-land-mana-strip').boundingBox();
      const art = await tower.locator('.arena-permanent-art').boundingBox();
      assert.ok(strip.y >= art.y + art.height - 0.5, 'mana sits below the art');
      await page.waitForFunction(() => [...document.querySelectorAll('.arena-permanent-art > img')]
        .every(image => image.naturalWidth > 0));
      const faces = await page.locator('.arena-permanent').evaluateAll(nodes => nodes.map(face => {
        const art = face.querySelector('.arena-permanent-art');
        const image = art.querySelector('img');
        const name = face.querySelector('.arena-permanent-name');
        const indicators = face.querySelector('.arena-permanent-indicators');
        const mana = !!indicators.querySelector('.arena-land-mana-strip');
        const artBottom = art.offsetTop + art.offsetHeight;
        // Use local coordinates so a tapped card is checked before its rotation.
        return { title: name?.title || 'token', artHeight: art.offsetHeight,
          position: getComputedStyle(image).objectPosition,
          fit: getComputedStyle(image).objectFit,
          above: !name || name.offsetTop + name.offsetHeight <= art.offsetTop + 1,
          footer: getComputedStyle(indicators).backgroundImage !== 'none',
          mana, artBottom, indicatorTop: indicators.offsetTop,
          indicatorBottom: indicators.offsetTop + indicators.offsetHeight };
      }));
      for (const face of faces) {
        assert.equal(face.fit, 'cover');
        assert.equal(face.position, '50% 0%', `${face.title} crops only from the bottom`);
        assert.ok(face.artHeight > 0 && face.above, JSON.stringify(face));
        assert.equal(face.footer, face.mana, face.title);
        const edge = face.mana ? face.indicatorTop : face.indicatorBottom;
        assert.ok(Math.abs(edge - face.artBottom) <= 1, JSON.stringify(face));
      }
      const landSaga = page.locator('.arena-permanent').filter({has:page.locator('.arena-permanent-name[title="Urza\'s Saga"]')});
      assert.equal(await landSaga.getAttribute('data-kind'), 'land');
      const saga = page.locator('.arena-permanent[data-kind="saga"]');
      const regular = page.locator('.arena-permanent[data-kind="artifact"]');
      assert.equal(await regular.locator('.arena-land-mana-strip').count(), 1, 'mana artifacts keep the strip');
      const sagaBox = await saga.boundingBox(), regularBox = await regular.boundingBox();
      assert.equal(sagaBox.width, regularBox.width, 'Sagas use the regular tile width');
      assert.equal(sagaBox.height, regularBox.height, 'Sagas use the regular tile height');
      const landSagaBox = await landSaga.boundingBox(), landBox = await tower.boundingBox();
      assert.equal(landSagaBox.width, landBox.width);
      assert.equal(landSagaBox.height, landBox.height);
      const token = page.locator('.arena-permanent[data-token]');
      const ordinary = page.locator('.arena-permanent[data-kind="creature"]:not([data-token])');
      await token.waitFor();
      assert.equal(await token.evaluate(el => getComputedStyle(el).borderTopLeftRadius), '48%');
      assert.equal(await ordinary.evaluate(el => getComputedStyle(el).borderTopLeftRadius), '4px');
      assert.equal(await token.locator('.arena-permanent-name').count(), 0);
      const tokenStack = token.locator('xpath=../..').locator('.battlefield-group-stack-layer');
      assert.equal(await tokenStack.count(), 3);
      assert.deepEqual(await tokenStack.evaluateAll(els => els.map(el => getComputedStyle(el).borderTopLeftRadius)), ['48%', '48%', '48%']);
      const count = await token.locator('.battlefield-group-badge').boundingBox();
      const stats = await token.locator('.arena-permanent-pt').boundingBox();
      const tokenArt = await token.locator('.arena-permanent-art').boundingBox();
      assert.ok(count.x + count.width <= stats.x, 'count stays left of stats');
      assert.ok(Math.abs(count.y - stats.y) < 0.5, 'count and stats line up');
      assert.ok(Math.abs(count.y + count.height - tokenArt.y - tokenArt.height) < 0.5, 'count sits over the bottom of the art');
      const tapped = page.locator('.battlefield-arena-card.tapped');
      for (const pile of [token, fountain]) {
        const front = await pile.boundingBox();
        const root = pile.locator('xpath=../..');
        const slot = await root.boundingBox();
        const edges = await root.locator('.battlefield-group-stack-layer').evaluateAll(
          layers => layers.map(layer => layer.getBoundingClientRect().left)
        );
        assert.ok(edges.length > 0);
        edges.forEach((x, index) => {
          assert.ok(x < (index ? edges[index - 1] : front.x) - 2, 'each copy exposes its left edge');
          assert.ok(x >= slot.x - 1, 'pile fits its slot');
        });
      }
      const transforms = await tapped.evaluate(el => ['.game-card-surface', '.battlefield-group-stack'].map(selector => getComputedStyle(el.querySelector(selector)).transform));
      assert.notEqual(transforms[0], 'none');
      assert.equal(transforms[0], transforms[1], 'backing cards and front face tap together');
      assert.equal(await tapped.locator('.arena-permanent').evaluate(el => getComputedStyle(el).transform), 'none', 'face must not rotate twice');
      await checkManaStrip(wastes, 1);
      await checkManaStrip(tower, 5);
      await checkManaStrip(regular, 2);
      await page.mouse.move(0, 0);
      await finishHover(regular);
    }
    await page.screenshot({path:'/tmp/token-silhouettes.png'});
  } finally { await browser.close(); await vite.close(); }
});
