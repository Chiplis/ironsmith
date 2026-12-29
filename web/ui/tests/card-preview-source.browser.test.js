import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

test('battlefield hover shows a live frame with its art while card images are still downloading', { timeout: 60000 }, async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch();
  let releaseImages;
  const imageGate = new Promise(resolve => { releaseImages = resolve; });
  try {
    const page = await browser.newPage();
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.route('https://cards.scryfall.io/**', async route => {
      await imageGate;
      await route.fulfill({ contentType: 'image/svg+xml', headers: { 'access-control-allow-origin': '*' }, body: '<svg xmlns="http://www.w3.org/2000/svg" width="488" height="684"><rect width="488" height="684" fill="#917659"/></svg>' });
    });
    await page.route('https://api.scryfall.com/**', route => route.fulfill({ status: 404, body: '' }));
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/card-preview-source.html`, { waitUntil: 'domcontentloaded' });
    await page.getByAltText('Field card 1').hover();
    const frame = page.locator('[data-card-hover-preview][data-visible="true"] [data-loading-frame="true"]');
    await frame.waitFor();
    assert.equal(await frame.getAttribute('aria-hidden'), 'false');
    assert.match(await frame.innerText(), /Same name, different field images/);
    assert.match(await frame.innerText(), /Flying/);
    assert.match(await frame.innerText(), /Artifact/);
    // The placeholder is our own frame with the art crop in its art box; the
    // bare printing or art crop is never shown in its place.
    assert.equal(
      await frame.locator('.interactive-card-frame__art img').getAttribute('src'),
      (await page.getByAltText('Field card 1').getAttribute('src')).replace('/normal/', '/art/').replace('.jpg', '.webp'),
    );
    assert.equal(await page.locator('.card-frame-art-preview').count(), 0);
    releaseImages();
    await page.waitForFunction(() => !document.querySelector('[data-card-hover-preview] [data-loading-frame="true"]'));
    await page.locator('[data-card-hover-preview][data-visible="true"] [data-render-ready="true"]').waitFor();
    assert.equal(await page.locator('.card-frame-art-preview').count(), 0);
    await page.waitForFunction(() => {
      const source = document.querySelector('.battlefield-row-card[data-object-id="1"]').getBoundingClientRect();
      const preview = document.querySelector('[data-card-hover-preview][data-visible="true"]')?.getBoundingClientRect();
      return preview && Math.abs(preview.left - source.right - 8) < 2;
    });
    const glow = page.locator('.battlefield-row-card[data-object-id="1"] .card-inspector-source-glow');
    assert.equal(await glow.evaluate(el => getComputedStyle(el).borderRadius), '4px');
    await page.getByRole('button', { name: 'Clear hover' }).focus();
    await page.keyboard.press('Enter');
    await page.waitForTimeout(600);
    await page.locator('.battlefield-row-card[data-object-id="2"]').evaluate(el => {
      Object.assign(el.style, { position: 'fixed', right: '20px', top: '140px', marginTop: '0' });
    });
    await page.getByAltText('Field card 2').hover();
    await page.waitForFunction(() => {
      const source = document.querySelector('.battlefield-row-card[data-object-id="2"]').getBoundingClientRect();
      const preview = document.querySelector('[data-card-hover-preview][data-visible="true"][data-preview-object-id="2"]')?.getBoundingClientRect();
      return preview && Math.abs(source.left - preview.right - 8) < 2 && preview.left >= 8;
    });
    await page.screenshot({ path: '/tmp/hover-preview-beside-card.png' });
    assert.deepEqual(errors, []);
  } finally { releaseImages(); await browser.close(); await vite.close(); }
});

test('hover reuses the displayed object image and follows per-object changes', { timeout: 60000 }, async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage();
    const requests = [], errors = [];
    page.on('request', request => requests.push(request.url()));
    page.on('pageerror', error => errors.push(error.message));
    await page.route('https://cards.scryfall.io/**', async route => {
      if (/\/art(?:_crop)?\//.test(route.request().url())) await new Promise(resolve => setTimeout(resolve, 1500));
      await route.fulfill({ contentType: 'image/svg+xml', headers: { 'access-control-allow-origin': '*' }, body: '<svg xmlns="http://www.w3.org/2000/svg" width="488" height="684"><rect width="488" height="684" fill="#917659"/></svg>' });
    });
    await page.route('https://api.scryfall.com/**', route => route.fulfill({ status: 404, body: '' }));
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/card-preview-source.html`);
    const first = page.getByAltText('Field card 1');
    await first.hover();
    const placeholderArt = page.locator('[data-card-hover-preview][data-visible="true"] [data-loading-frame="true"] .interactive-card-frame__art img');
    await placeholderArt.waitFor();
    assert.equal(await placeholderArt.getAttribute('src'), (await first.getAttribute('src')).replace('/normal/', '/art/').replace('.jpg', '.webp'));
    assert.equal(await page.locator('.interactive-card-frame-stage').getAttribute('data-render-ready'), 'false', 'field art appears in the placeholder frame before art-crop reconstruction finishes');
    await page.getByRole('button', { name: 'Change field image' }).click();
    await page.waitForFunction(() => {
      const src = document.querySelector('[alt="Field card 1"]').getAttribute('src');
      const node = document.querySelector('[data-card-hover-preview][data-visible="true"] .interactive-card-frame-stage');
      const shown = node?.querySelector('.original-card-fallback > img, .interactive-card-frame__art img')?.getAttribute('src') || node?.style.getPropertyValue('--source-frame-image');
      return [src, `url("${src}")`].includes(shown);
    });
    await page.getByRole('button', { name: 'Clear hover' }).focus();
    await page.keyboard.press('Enter');
    await page.waitForTimeout(600);
    await page.getByAltText('Field card 2').hover();
    await page.waitForFunction(() => document.querySelector('[data-card-hover-preview][data-visible="true"]')?.dataset.previewObjectId === '2');
    // A per-object image remains authoritative in every frame mode, including
    // a custom frame that displays it inside the art box.
    const fieldTwoSource = await page.getByAltText('Field card 2').getAttribute('src');
    await page.locator('[data-card-hover-preview][data-visible="true"][data-preview-object-id="2"] .interactive-card-frame-stage').waitFor();
    const previewSource = await page.locator('[data-card-hover-preview][data-visible="true"] .interactive-card-frame-stage').evaluate(node =>
      node.querySelector('.original-card-fallback > img, .interactive-card-frame__art img')?.getAttribute('src') || node.style.getPropertyValue('--source-frame-image'));
    assert.ok([fieldTwoSource, `url("${fieldTwoSource}")`].includes(previewSource), previewSource);
    assert.equal(requests.some(url => url.includes('/cards/named') || url.includes('/cards/same-name-different-field-images')), false, 'displayed assets must not trigger a name-based image lookup');
    assert.equal(requests.filter(url => url.includes('cards.scryfall.io')).every(url => /\/back\/a\/b\/aaaaaaaa-bbbb-cccc-dddd-000000000077\.(?:jpg|webp)\?printing=selected/.test(url)), true);
    assert.deepEqual(errors, []);
  } finally { await browser.close(); await vite.close(); }
});
