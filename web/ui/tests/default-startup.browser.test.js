import test from 'node:test';
import assert from 'node:assert/strict';
import { Buffer } from 'node:buffer';
import { chromium } from 'playwright';
import { createServer } from 'vite';
import { fileURLToPath } from 'node:url';
const runtimePath = fileURLToPath(new URL('../../wasm_demo/pkg/ironsmith.js', import.meta.url));

test('phones require an explicit preview link before loading the table', async t => {
  const vite = await createServer({
    server: { host: '127.0.0.1', port: 0, hmr: false, watch: null },
    optimizeDeps: { entries: ['index.html'] }, logLevel: 'silent',
  });
  t.after(() => vite.close());
  await vite.listen();
  const browser = await chromium.launch({ args: ['--enable-unsafe-swiftshader'] });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true });
  page.setDefaultNavigationTimeout(90000);
  await page.addInitScript(() => localStorage.setItem('ironsmith.showShortcutsOnStart', 'false'));
  const origin = `http://127.0.0.1:${vite.httpServer.address().port}`;
  const link = page.getByRole('link', { name: 'Try the mobile preview' });
  const workers = [];
  page.on('worker', worker => workers.push(worker.url()));
  await page.goto(origin, { waitUntil: 'domcontentloaded' });
  await link.waitFor();
  assert.match(await page.getByRole('heading').innerText(), /still working on the mobile version/i);
  assert.match(await page.getByRole('main').innerText(), /desktop or laptop/i);
  assert.equal(await link.getAttribute('href'), `${origin}/?mobile=true`);
  await page.setViewportSize({ width: 844, height: 390 });
  const puzzle = Buffer.from(JSON.stringify({
    version: 1, players: ['Pat', 'Sam'].map(name => ({
      name, life: 20, zones: { battlefield: ['Mountain'], hand: ['Forest'], library: ['Island', 'Island'] },
    })),
  })).toString('base64url');
  const previewUrl = `${origin}/index.html?name=A%2BB&mobile=true&puzzle=${puzzle}#table`;
  for (const flag of ['mobile', 'mobile=1', 'mobile=false']) {
    await page.goto(previewUrl.replace('mobile=true', flag), { waitUntil: 'domcontentloaded' });
    await link.waitFor();
    assert.equal(await link.getAttribute('href'), previewUrl);
  }
  assert.deepEqual(workers, []);

  await page.setViewportSize({ width: 1280, height: 720 });
  const workspace = page.locator('[data-workspace-shell]');
  await workspace.waitFor({ timeout: 90000 });
  const engine = page.workers().find(worker => worker.url().includes('wasmGameWorker'));
  assert.ok(engine);
  await page.setViewportSize({ width: 844, height: 390 });
  await link.waitFor();
  assert.equal(await workspace.count(), 0);
  await page.setViewportSize({ width: 1280, height: 720 });
  await workspace.waitFor();
  assert.ok(page.workers().includes(engine), 'resizing should keep the same game running');

  await page.setViewportSize({ width: 844, height: 390 });
  await link.tap();
  await page.waitForURL(previewUrl);
  await page.locator('[data-mobile-battle-scene]').waitFor({ timeout: 90000 });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.getByRole('heading', { name: 'Rotate your phone' }).waitFor();
});

// Unlike the small puzzle fixture, normal startup registers entire catalog
// decks. Stale baked artifacts take the source compiler fallback in the worker,
// where an unoptimized engine can exhaust the smaller browser worker stack.
test('default catalog startup reaches a playable table without poisoning WASM', async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch({ args: ['--enable-unsafe-swiftshader'] });
  try {
    const page = await browser.newPage();
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/`, {
      waitUntil: 'domcontentloaded', timeout: 90000,
    });
    await page.waitForFunction(() => document.querySelector('[data-workspace-shell]')
      || document.body.textContent.includes('Game initialization failed'), null, { timeout: 90000 });
    assert.equal(await page.locator('[data-workspace-shell]').count(), 1,
      (await page.locator('body').innerText()).slice(0, 500));
    await page.waitForSelector('.forge-board canvas');
    assert.deepEqual(errors, []);
  } finally { await browser.close(); await vite.close(); }
});

test('commander URL overrides saved two-player and fixed-board settings', async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch({ args: ['--enable-unsafe-swiftshader'] });
  try {
    const page = await browser.newPage();
    await page.addInitScript(() => {
      localStorage.setItem('ironsmith.tableSetup', JSON.stringify({ playerNames: 'Saved A,Saved B', startingLife: 7 }));
      localStorage.setItem('ironsmith.fixedStartingBoard', 'true');
    });
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/?commander=true`, { waitUntil: "domcontentloaded", timeout: 90000 });
    await page.waitForFunction(() => document.querySelector('[data-workspace-shell]')
      || document.body.textContent.includes('Game initialization failed'), null, { timeout: 90000 });
    assert.equal(await page.locator('[data-workspace-shell]').count(), 1,
      (await page.locator('body').innerText()).slice(0, 500));
    const body = await page.locator('body').innerText();
    for (const name of ['Alice', 'Bob', 'Charlie', 'Diana']) assert.ok(body.includes(name), body);
    assert.ok(!body.includes('Saved A'));
    assert.equal(await page.evaluate(() => JSON.parse(localStorage.getItem('ironsmith.tableSetup')).startingLife), 7);
    assert.equal(await page.evaluate(() => localStorage.getItem('ironsmith.fixedStartingBoard')), 'true');
  } finally { await browser.close(); await vite.close(); }
});

test('source registration for Endurance fits the browser worker stack', async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage();
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/forge-board.html`);
    const result = await page.evaluate(async runtimePath => {
      const source = await (await fetch('/cards/endurance.json')).json();
      // Force the actual current source compiler, independent of artifact age.
      delete source.artifacts;
      const moduleUrl = new URL(`/@fs${runtimePath}`, location.href).href;
      const code = `import init,{WasmGame} from ${JSON.stringify(moduleUrl)};
        onmessage=async({data})=>{try {
          await init({compiler:false,verifier:false});
          const game=new WasmGame();
          const result=game.registerExternalCardSources(data);
          const usable=game.isKnownCardName('Endurance');
          postMessage({result,usable});
        } catch(error) {postMessage({error:String(error)});}};`;
      const url = URL.createObjectURL(new Blob([code], { type: 'text/javascript' }));
      const worker = new Worker(url, { type: 'module' });
      try {
        return await new Promise((resolve, reject) => {
          const timeout = setTimeout(() => reject(new Error('Source-registration worker timed out')), 60000);
          worker.onmessage = event => { clearTimeout(timeout); resolve(event.data); };
          worker.onerror = event => { clearTimeout(timeout); reject(new Error(event.message)); };
          worker.postMessage(source);
        });
      } finally { worker.terminate(); URL.revokeObjectURL(url); }
    }, runtimePath);
    assert.equal(result.error, undefined);
    assert.deepEqual(result.result.failed, []);
    assert.equal(result.usable, true);
  } finally { await browser.close(); await vite.close(); }
});
