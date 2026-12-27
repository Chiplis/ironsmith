// From web/ui: node scripts/profiling/ui-cpu.mjs [captured build directory]
// Set PROFILE_OUTPUT to keep a named production build for alternating trials.
// PROFILE_IDLE=1 measures two 10 s windows, including a flight segment change.
// PROFILE_CROWDED=1 runs the idle workload with 64 permanents, 20 flyers and 10 playable cards.
// PROFILE_CPU=1 also records diagnostic JS profiles (omit for timed runs).
import assert from 'node:assert/strict';
import { mkdir, mkdtemp, readdir, symlink, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';
import { build, preview } from 'vite';
import { chromium } from 'playwright';
import { encodePuzzlePayload } from '../../src/lib/puzzles.js';

const output = process.env.PROFILE_OUTPUT ? resolve(process.env.PROFILE_OUTPUT) : await mkdtemp(resolve(tmpdir(), 'ironsmith-cpu-'));
await mkdir(output, { recursive: true });
const outDir = process.argv[2] ? resolve(process.argv[2]) : resolve(output, 'app');
if (!process.argv[2]) {
  await build({ logLevel: 'error', build: { outDir, copyPublicDir: false, sourcemap: 'hidden' } });
  for (const file of await readdir('public')) await symlink(resolve('public', file), resolve(outDir, file));
}
const field = ['Forest', 'Island', 'Mountain', 'Plains', 'Swamp', 'Sol Ring', 'Llanowar Elves', 'Elvish Mystic', 'Grizzly Bears', 'Runeclaw Bear', 'Hill Giant'];
const crowded = process.env.PROFILE_CROWDED === '1';
const fullField = [
  ...field, 'Birds of Paradise', 'Serra Angel', 'Shivan Dragon', 'Air Elemental', 'Sengir Vampire',
  'Ornithopter', 'Wind Drake', 'Storm Crow', 'Mahamoti Djinn', 'Aven Fisher', 'Arcane Signet',
  'Wall of Roots', 'Wall of Wood', 'Fellwar Stone', 'Savannah Lions', 'Elvish Archdruid',
  'Silvercoat Lion', 'Centaur Courser', 'Craw Wurm', 'Seal of Fire', 'Mind Stone',
];
const hand = ['Memnite', 'Ornithopter', 'Welding Jar', 'Island', 'Lightning Bolt', 'Giant Growth', 'Counterspell'];
if (crowded) hand.push("Mishra's Bauble", "Tormod's Crypt", 'Black Lotus', 'Mox Jet');
const puzzle = encodePuzzlePayload({ version: 1, players: [
  { name: 'Alice', life: 20, zones: { battlefield: crowded ? fullField : [...field, 'Seal of Fire', 'Arcane Signet', 'Birds of Paradise', 'Wall of Roots'], hand, library: Array(12).fill('Forest') } },
  { name: 'Bob', life: 20, zones: { battlefield: crowded ? fullField : [...field, 'Wall of Wood'], library: Array(12).fill('Forest') } },
] });
const server = await preview({ build: { outDir }, preview: { host: '127.0.0.1', port: 0 } });
const errors = [];
const samples = {};
let browser, page;
async function benchmark() {
  browser = await chromium.launch({ channel: process.env.PROFILE_CHANNEL || 'chrome' });
  console.log(browser.version(), outDir, output);
  page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  page.setDefaultTimeout(10000);
  await page.route('https://**/*', route => route.abort());
  page.on('pageerror', e => errors.push(e.message));
  const cdp = await page.context().newCDPSession(page);
  const system = await browser.newBrowserCDPSession();
  console.log((await system.send('SystemInfo.getInfo')).gpu.auxAttributes.glRenderer);
  await cdp.send('Performance.enable', { timeDomain: 'threadTicks' });
  if (process.env.PROFILE_CPU) await cdp.send('Profiler.enable');
  async function read() {
    const { processInfo } = await system.send('SystemInfo.getProcessInfo');
    const { metrics } = await cdp.send('Performance.getMetrics');
    const result = Object.fromEntries(metrics.map(metric => [metric.name, metric.value]));
    result.cpu = 0;
    for (const { type, cpuTime } of processInfo) {
      result.cpu += cpuTime;
      result[type] = (result[type] || 0) + cpuTime;
    }
    return result;
  }
  async function measure(name, action) {
    if (process.env.PROFILE_CPU) await cdp.send('Profiler.start');
    // Count frames in the compositor instead of waking the page with rAF.
    // A busy GPU can otherwise look cheaper simply by drawing fewer frames.
    let frames = 0;
    const countFrames = ({ value }) => {
      for (const event of value) if (event.name === 'DrawFrame') frames++;
    };
    if (crowded) {
      cdp.on('Tracing.dataCollected', countFrames);
      await cdp.send('Tracing.start', { categories: '-*,disabled-by-default-devtools.timeline.frame' });
    }
    const start = await read();
    await action();
    const end = await read();
    const sample = {};
    if (crowded) {
      const complete = new Promise(resolve => cdp.once('Tracing.tracingComplete', resolve));
      await cdp.send('Tracing.end');
      await complete;
      cdp.off('Tracing.dataCollected', countFrames);
      assert.ok(frames, 'expected the compositor to draw frames');
      sample.drawnFrames = frames;
    }
    for (const key of ['Timestamp', 'cpu', 'renderer', 'GPU', 'TaskDuration', 'ScriptDuration', 'LayoutDuration', 'RecalcStyleDuration', 'LayoutCount', 'RecalcStyleCount']) {
      sample[key] = Math.round((end[key] - start[key]) * (key.endsWith('Count') ? 1 : 1000));
    }
    console.log(name, JSON.stringify(sample));
    samples[name] = sample;
    if (process.env.PROFILE_CPU) {
      const { profile } = await cdp.send('Profiler.stop');
      await writeFile(resolve(output, name + '.cpuprofile'), JSON.stringify(profile));
      console.log(await page.evaluate(() => [...new Set(document.getAnimations().map(a => a.animationName || a.transitionProperty))]));
    }
  }
  const pause = ms => page.waitForTimeout(ms);
  const rest = async ms => { await page.mouse.move(1430, 890); await pause(ms); };
  const button = name => page.getByRole('button', { name, exact: true }).first();
  const fieldCard = name => page.locator('.battlefield-row-card[data-card-name="' + name + '"]').first();
  const handCard = name => page.locator('.hand-card[data-card-name="' + name + '"]');
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port + '/?puzzle=' + puzzle, { waitUntil: 'domcontentloaded' });
  await handCard('Memnite').waitFor({ timeout: 90000 });
  const toggle = page.getByRole('button', { name: /^Stack priority:/ }).first();
  for (let i = 0; i < 2 && await toggle.getAttribute('aria-label') !== 'Stack priority: Hold'; i++) await toggle.click();
  await button('Stack priority: Hold').waitFor();
  await rest(crowded ? 15000 : 5000);
  const count = () => page.locator('.battlefield-row-card').count();
  assert.equal(await count(), crowded ? 64 : 27);
  assert.equal(await page.locator('.hand-rim-light').count(), crowded ? 10 : 6);
  if (crowded || process.env.PROFILE_IDLE) {
    // Sample only at the boundaries. Checking every frame would itself wake
    // the main thread and hide compositor-only improvements.
    const pose = () => page.evaluate(() => {
      const shadows = [...document.querySelectorAll('.keyword-aura--shadow')];
      const rims = [...document.querySelectorAll('.hand-rim-viewport')];
      return {
        glow: rims.map(el => getComputedStyle(el, '::before').transform),
        flight: shadows.map(el => getComputedStyle(el.closest('.game-card')).translate),
        shadow: shadows.map(el => getComputedStyle(el).translate),
        opacity: shadows.map(el => getComputedStyle(el).opacity),
      };
    });
    if (crowded) {
      assert.equal(await page.locator('.battlefield-row').evaluateAll(rows =>
        rows.every(row => row.scrollHeight <= row.clientHeight && row.scrollWidth <= row.clientWidth)
      ), true, 'all permanents should fit without scrolling');
    }
    let previous = await pose();
    assert.equal(previous.flight.length, crowded ? 20 : 1);
    assert.equal(previous.glow.length, crowded ? 10 : 6);
    for (const name of ['table', 'warm']) {
      await measure(name, () => pause(10000));
      const current = await pose();
      for (const key of Object.keys(current)) {
        assert.equal(current[key].length, previous[key].length);
        current[key].forEach((value, i) => assert.notEqual(value, previous[key][i], key + ' ' + i + ' should move'));
      }
      previous = current;
    }
    return;
  }
  await measure('table', () => pause(10000));
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await pause(1000);
  await measure('reducedMotion', () => pause(3000));
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await rest(3500);
  await measure('inspect', async () => {
    for (const name of [...field, 'Seal of Fire']) {
      await fieldCard(name).hover();
      await pause(180);
    }
    await rest(550);
  });
  await measure('hand', async () => {
    const cards = await page.locator('.hand-card').evaluateAll(nodes => nodes.map(n => n.getBoundingClientRect().x + n.clientWidth / 2));
    for (const x of [...cards, ...cards.reverse()]) {
      await page.mouse.move(x, 840, { steps: 6 });
      await pause(80);
    }
    await rest(550);
  });
  const resolveStack = async () => {
    for (let pass = 0; pass < 6 && await page.locator('.card-stack-slot:not([data-leaving])').count(); pass++) {
      await page.locator('.decision-main-button').first().click();
      await pause(700);
    }
    await rest(1700);
    assert.equal(await page.locator('.card-stack-slot:not([data-leaving])').count(), 0);
  };
  await measure('cast', async () => {
    const box = await handCard('Memnite').boundingBox();
    await page.mouse.move(box.x + box.width / 2, box.y + 24);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width / 2, box.y - 150, { steps: 12 });
    await page.mouse.move(900, 460, { steps: 10 });
    await page.mouse.up();
    await pause(500);
    if (await button('Pay').isVisible()) await button('Pay').click();
    await page.locator('.stack-card[data-card-name="Memnite"]').first().waitFor();
    await rest(1600);
    await resolveStack();
    await fieldCard('Memnite').waitFor();
  });
  await measure('target', async () => {
    await fieldCard('Seal of Fire').click();
    await pause(700);
    const submit = page.getByRole('button', { name: /^Submit Targets/ });
    if (!await submit.isVisible()) await page.getByRole('button', { name: /^(?:Activate )?Seal of Fire:/ }).first().click();
    const bear = page.locator('[data-opponent-zone] .game-card[data-card-name="Grizzly Bears"]');
    await page.locator('[data-opponent-zone] .target-legal[data-card-name="Grizzly Bears"]').waitFor();
    await pause(1000);
    await bear.click();
    if (await submit.isVisible()) await submit.click();
    await page.locator('.stack-card').first().waitFor();
    await rest(1500);
    await resolveStack();
    await bear.waitFor({ state: 'detached' });
    assert.equal(await count(), 26);
  });
  await page.locator('.topbar-brand-menu-trigger').click();
  await button('Lobby').click();
  const format = page.getByLabel('Format', { exact: true }).first();
  await format.selectOption('modern');
  await rest(1800);
  await measure('lobby', () => pause(3000));
  let details = 0;
  page.on('request', request => { if (request.url().includes('/catalog/modern/details/')) details++; });
  await measure('catalog', async () => {
    await button('Browse decks').click();
    const list = page.locator('[data-deck-catalog-list]');
    await list.locator('[data-deck-row]').first().waitFor();
    const search = page.getByLabel('Search the catalog');
    for (const query of ['burn', 'control', '']) {
      await search.fill('');
      if (query) await search.pressSequentially(query, { delay: 100 });
      await pause(350);
    }
    await list.hover();
    for (let i = 0; i < 10; i++) { await page.mouse.wheel(0, 600); await pause(100); }
    assert.ok(await list.evaluate(n => n.scrollTop > 0));
    await page.locator('[data-featured-decks]').getByRole('button', { name: 'Use', exact: true }).first().click();
    await page.waitForFunction(() => document.querySelector('.play-deck-sidebar textarea')?.value.length > 20);
    await pause(700);
  });
  samples.catalog.detailRequests = details;
  console.log('Deck detail requests', details);
  await page.keyboard.press('Escape');
  await page.locator('.play-workspace').waitFor({ state: 'hidden' });
  await page.waitForFunction(() => document.getAnimations().some(a => a.animationName === 'hand-rim-lap' && a.playState === 'running'));
}

try {
  await benchmark();
  assert.deepEqual(errors, []);
  await writeFile(resolve(output, 'metrics.json'), JSON.stringify(samples, null, 2));
} catch (error) {
  console.error(errors, (await page?.locator('body').innerText())?.slice(0, 650));
  await page?.screenshot({ path: resolve(output, 'failure.png') });
  throw error;
} finally {
  server.httpServer.closeAllConnections();
  await Promise.all([server.close(), browser?.close()]);
}
