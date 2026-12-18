import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

test('real table sends gestures to the audio worker, previews and mutes', {timeout: 135000}, async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch({ args: ['--enable-unsafe-swiftshader', '--mute-audio'] });
  try {
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.addInitScript(() => {
      localStorage.setItem('ironsmith.showShortcutsOnStart', 'false');
      localStorage.setItem('ironsmith.effectsVolume', '32');
      // Exercise sound independently of the cost of software-rendered WebGL.
      localStorage.setItem('ironsmith.graphicsQuality', 'off');
      window.played = [];
      window.cues = [];
      const start = AudioBufferSourceNode.prototype.start;
      AudioBufferSourceNode.prototype.start = function(...args) {
        const left = this.buffer.getChannelData(0);
        const right = this.buffer.getChannelData(1);
        window.played.push(this.buffer.numberOfChannels === 2 && left.some((v,i) => v !== right[i]));
        return start.apply(this, args);
      };
      const post = Worker.prototype.postMessage;
      Worker.prototype.postMessage = function(message, ...rest) {
        if (message?.candidates) window.cues.push(message.candidates[0]);
        return post.call(this, message, ...rest);
      };
    });
    const puzzle = { version: 1, players: [
      { name: 'Smith', life: 20, zones: { battlefield: ['Forest', 'Island', 'Llanowar Elves'], hand: ['Forest', 'Grizzly Bears', 'Plains', 'Island', 'Mountain'], library: ['Forest', 'Forest'] } },
      { name: 'Opponent', life: 20, zones: { battlefield: ['Mountain', 'Grizzly Bears'], library: ['Mountain'] } },
    ] };
    const url = 'http://127.0.0.1:' + vite.httpServer.address().port + '/?puzzle=' + Buffer.from(JSON.stringify(puzzle)).toString('base64url');
    await page.goto(url, { waitUntil: 'domcontentloaded', timeout: 90000 });
    const card = page.locator('.hand-card > .game-card-surface').first();
    await card.waitFor({ timeout: 90000 });
    await page.keyboard.press('Shift');
    await page.locator('.battlefield-row-card').first().hover();
    const ring = page.locator('.combat-hold-ring');
    await ring.waitFor({ state: 'attached', timeout: 3000 });
    await ring.waitFor({ state: 'detached', timeout: 3000 });
    assert.ok(!await page.evaluate(() => window.cues.includes('ui_hovercard')));
    const sound = page.getByRole('button', { name: 'Mute sound effects' });
    await sound.click();
    assert.equal(await sound.getAttribute('aria-pressed'), 'true');
    assert.equal(await page.evaluate(() => localStorage.getItem('ironsmith.effectsVolume')), '0');
    await card.hover({ position: { x: 20, y: 25 } });
    await page.waitForTimeout(250);
    assert.ok(!await page.evaluate(() => window.cues.includes('ui_hovercard')));
    await sound.click();
    assert.equal(await sound.getAttribute('aria-pressed'), 'false');
    assert.equal(await page.evaluate(() => localStorage.getItem('ironsmith.effectsVolume')), '32');
    await card.hover({ position: { x: 20, y: 25 } });
    await page.waitForFunction(() => window.cues.includes('ui_hovercard') && window.played.includes(true));
    const pageSounds = () => page.evaluate(() => window.cues.filter(cue =>
      cue === 'ui_hovercard' || cue.startsWith('basicloc_single_card_examine')));
    await card.hover({ position: { x: 26, y: 32 } });
    await page.waitForTimeout(250);
    assert.deepEqual(await pageSounds(), ['ui_hovercard'], 'growing the first card plays one sound');
    // Move directly to the exposed card on the other end of the fan.
    const next = page.locator('.hand-card > .game-card-surface').last();
    const nextBounds = await next.boundingBox();
    await page.mouse.move(nextBounds.x + nextBounds.width - 20, nextBounds.y + 35);
    await page.waitForFunction(() => [...document.querySelectorAll('.hand-card')].at(-1)?.classList.contains('hovered'), null, {timeout: 3000});
    await page.waitForTimeout(250);
    assert.deepEqual(await pageSounds(), ['ui_hovercard', 'ui_hovercard'], 'moving to the next card plays one more');
    await card.hover({ position: { x: 20, y: 25 } });
    await page.waitForFunction(() => document.querySelector('.hand-card')?.classList.contains('hovered'), null, {timeout: 3000});
    await page.waitForTimeout(250);
    assert.deepEqual(await pageSounds(), ['ui_hovercard', 'ui_hovercard', 'ui_hovercard']);
    // Drag to an open part of the table, then return to the hand without casting.
    const bounds = await card.boundingBox();
    const x = bounds.x + bounds.width / 2, y = Math.min(865, bounds.y + 48);
    await page.mouse.move(x,y);
    await page.mouse.down();
    await page.mouse.move(x, y - 32, {steps: 3});
    await page.waitForFunction(() => window.cues.includes('ui_deckbuilding_card_pickup'), null, {timeout:6000});
    // Cross the swish threshold even if software rendering pauses between frames.
    await page.mouse.move(x + 130, y - 254, {steps: 3});
    await page.waitForFunction(() => window.cues.includes('basicloc_place_whoosh'), null, {timeout:6000});
    await page.mouse.move(x, 870);
    await page.mouse.up();
    await page.waitForFunction(() => window.cues.includes('ui_deckbuilding_card_place'), null, {timeout:6000});
    await page.locator('.topbar-menu-trigger:visible, .topbar-brand-menu-trigger:visible').first().click();
    await page.getByRole('tab', { name: 'Settings', exact: true }).click();
    const section = page.locator('[data-sound-settings]');
    await section.locator('summary').click();
    const search = section.getByRole('searchbox');
    await section.getByRole('button', { name:'Tap', exact:true }).click();
    await section.getByText('1 / 4', {exact:true}).waitFor();
    await section.getByRole('button', { name:'Untap', exact:true }).click();
    await section.getByText('1 / 5', {exact:true}).waitFor();
    await search.fill('4059181786');
    await section.getByText('1 / 5', {exact:true}).waitFor();
    await search.fill('ability cycling');
    await section.getByText('1 / 1', {exact:true}).waitFor();
    const previous = await page.evaluate(() => window.played.length);
    await section.getByRole('button', {name:'Preview'}).click();
    await page.waitForFunction(n => window.played.length > n, previous);
    await section.getByRole('button', {name:'Mute', exact:true}).click();
    assert.equal(await page.evaluate(() => localStorage.getItem('ironsmith.effectsVolume')), '0');
    assert.ok(await section.getByRole('button', {name:'Preview'}).isDisabled());
    await section.getByRole('button', {name:'Unmute'}).click();
    assert.equal(await page.evaluate(() => localStorage.getItem('ironsmith.effectsVolume')), '32');
    assert.ok(await page.evaluate(() => window.played.every(Boolean)));
    assert.deepEqual(errors, []);
  } finally { await browser.close(); await vite.close(); }
});

test('the payment editor requests one payout per confirmation, including keyboard and hold', { timeout: 180000 }, async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch({ args: ['--mute-audio'] });
  try {
    const page = await browser.newPage({ viewport: { width: 1100, height: 850 } });
    await page.addInitScript(() => {
      window.cues = [];
      const post = Worker.prototype.postMessage;
      Worker.prototype.postMessage = function(message, ...rest) {
        if (message?.candidates) window.cues.push(message.candidates[0]);
        return post.call(this, message, ...rest);
      };
    });
    for (const action of ['Pay', 'Pay & hold', 'Space', 'Cancel']) {
      await page.goto('http://127.0.0.1:' + vite.httpServer.address().port + '/tests/payment-editor.html',
        { waitUntil: 'domcontentloaded', timeout: 90000 });
      await page.evaluate(async () => {
        const { attachSoundControls, setVolume } = await import('/src/lib/audio/player.js');
        setVolume(45);
        attachSoundControls();
      });
      // Pay and Pay & hold are rows of the payment's action menu, which ignores
      // presses as it opens; a press on open table cancels.
      await page.locator('[data-action-popover] [data-space-primary-action]').waitFor();
      await page.waitForTimeout(200);
      const button = page.getByRole('button', { name: action === 'Space' ? 'Pay' : action, exact: true });
      if (action === 'Space') await button.press('Space');
      else if (action === 'Cancel') await page.locator('[data-workspace-shell]').click({ position: { x: 1080, y: 8 } });
      else await button.click();
      if (action !== 'Cancel') {
        await page.waitForFunction(() => JSON.parse(document.querySelector('[data-commands]').textContent)
          .some(command => command.response?.action === 'confirm'));
      }
      assert.deepEqual(await page.evaluate(() => window.cues),
        [action === 'Cancel' ? 'ui_cancel' : 'mana_payout'], action);
    }
  } finally { await browser.close(); await vite.close(); }
});

test('the audio worker rotates trigger voicings without changing the library preview', { timeout: 45000 }, async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch({ args: ['--mute-audio'] });
  try {
    const page = await browser.newPage();
    const url = 'http://127.0.0.1:' + vite.httpServer.address().port;
    await page.route(url + '/sound-test', route => route.fulfill({ contentType: 'text/html', body: '<title>Sound test</title>' }));
    await page.goto(url + '/sound-test');
    const fingerprints = await page.evaluate(async () => {
      const { variants } = await import('/src/lib/audio/library.js');
      const worker = new Worker('/src/workers/sound.worker.js', { type: 'module' });
      const render = async message => {
        const channels = await new Promise((resolve, reject) => {
          worker.onerror = event => reject(new Error(event.message));
          worker.onmessage = ({ data }) => resolve(data.channels);
          worker.postMessage(message);
        });
        return Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', channels[0]))).join(',');
      };
      const live = { candidates: ['flash_effect'] };
      const preview = { index: variants('flash_effect')[0].index, event: 'sfx_flash_effect', preview: 1 };
      try {
        return [await render(live), await render(live), await render(preview), await render(live), await render(live)];
      } finally { worker.terminate(); }
    });
    const [first, second, preview, third, fourth] = fingerprints;
    assert.equal(new Set([first, second, third]).size, 3);
    assert.equal(preview, first);
    assert.equal(fourth, first);
  } finally { await browser.close(); await vite.close(); }
});

test('a land keeps its dragged face and a spell has one flight per leg with timed impacts', {timeout: 180000}, async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch({ args: ['--enable-unsafe-swiftshader', '--mute-audio'] });
  try {
    const page = await browser.newPage({ viewport: {width: 1440, height: 900} });
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.addInitScript(() => {
      localStorage.setItem('ironsmith.showShortcutsOnStart', 'false');
      localStorage.setItem('ironsmith.graphicsQuality', 'low');
      window.impacts = [];
      window.flights = [];
      const post = Worker.prototype.postMessage;
      Worker.prototype.postMessage = function(message, ...rest) {
        if (message?.candidates) window.impacts.push({
          cue: message.candidates.at(-1), start: message.startAt, requested: message.requested,
        });
        return post.call(this, message, ...rest);
      };
      const animate = Element.prototype.animate;
      Element.prototype.animate = function(frames, timing) {
        if (this.matches('.dragged-full-card, .game-fx-flight') && frames.at(-1).transform) {
          window.flights.push({ held: this.matches('.dragged-full-card'), end: performance.now() + timing.duration });
        }
        return animate.call(this, frames, timing);
      };
    });
    const puzzle = { version: 1, players: [
      {name: 'Smith', life: 20, zones: {hand: ['Ornithopter', 'Forest'], library: ['Island', 'Forest']}},
      {name: 'Bob', life: 20, zones: {library: ['Mountain', 'Mountain']}},
    ] };
    await page.goto('http://127.0.0.1:' + vite.httpServer.address().port + '/?puzzle='
      + Buffer.from(JSON.stringify(puzzle)).toString('base64url'), { waitUntil: 'domcontentloaded', timeout: 90000 });
    const speaker = page.getByRole('button', {name: 'Mute sound effects'});
    await speaker.waitFor({ timeout: 90000 });
    assert.equal(await speaker.getAttribute('aria-pressed'), 'true');
    await speaker.click();
    assert.equal(await page.evaluate(() => localStorage.getItem('ironsmith.effectsVolume')), '45');
    const drop = async name => {
      const box = await page.locator('.hand-card[data-card-name="' + name + '"]').first().boundingBox();
      await page.mouse.move(box.x + box.width / 2, box.y + 26);
      await page.mouse.down();
      await page.mouse.move(680, 550, {steps: 6});
      await page.locator('[data-held-card]').waitFor();
      await page.mouse.up();
    };
    await drop('Forest');
    await page.locator('.battlefield-row-card[data-card-name="Forest"]').waitFor();
    const land = await page.evaluate(() => ({
      flights: window.flights.splice(0), impacts: window.impacts.filter(i => i.cue === 'basicloc_place_impact'),
    }));
    assert.deepEqual(land.flights.map(f => f.held), [true, true], 'release and landing share the held face');
    assert.equal(land.impacts.length, 1);
    assert.ok(Math.abs(land.impacts[0].start + 110 - land.flights.at(-1).end) < 50);
    await drop('Ornithopter');
    await page.waitForFunction(() => {
      const motion = document.querySelector('.card-stack-motion');
      return motion && !motion.style.opacity && !motion.dataset.arriving;
    });
    await page.locator('.decision-main-button').filter({hasText: /resolve/i}).first().click();
    await page.locator('.battlefield-row-card[data-card-name="Ornithopter"]').waitFor();
    const {flights, impacts} = await page.evaluate(() => ({flights: window.flights, impacts: window.impacts}));
    assert.deepEqual(flights.map(f => f.held), [true], 'no second generic flight beside either comet');
    for (const [cue, count] of [['from_table_to_stack', 1], ['basicloc_place_impact', 2]]) {
      const matches = impacts.filter(i => i.cue === cue);
      assert.equal(matches.length, count, cue);
      assert.ok(matches.every(i => Number.isFinite(i.start)), cue + ' follows its animation');
    }
    assert.deepEqual(errors, []);
  } finally { await browser.close(); await vite.close(); }
});
