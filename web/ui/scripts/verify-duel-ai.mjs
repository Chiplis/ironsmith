// Exercise the generated worker and WASM together. Run after a Vite production build.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { readFile, readdir } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';
import { createServer } from 'vite';

const ui = fileURLToPath(new URL('../', import.meta.url));
const output = path.resolve(process.argv[2] || path.join(ui, 'dist'));
const files = await readdir(path.join(output, 'assets'));
const workers = files.filter(name => /^wasmGameWorker-[\w-]+\.js$/.test(name));
assert.equal(workers.length, 1, 'Expected one production game worker');
// Check the engine that this worker actually loads. A successful test of
// wasm_demo/pkg alone can miss an older engine in the production bundle.
const workerSource = await readFile(path.join(output, 'assets', workers[0]), 'utf8');
const engines = [...new Set(workerSource.match(/engine_bg-[\w-]+\.wasm/g))];
assert.equal(engines.length, 1, 'Expected a single engine asset in the game worker');

async function verifyEngine() {
  const weights = await readFile(path.resolve(ui, '../../crates/ironsmith-duel-ai/guide-long.bin'));
  const bundled = await readFile(path.join(output, 'assets', engines[0]));
  assert.ok(weights.length > 0 && bundled.includes(weights),
    'The production game worker is missing the current Guide Long weights. Rebuild WASM and the frontend.');
  // Different engine builds can carry the same network but disagree on
  // legal actions and how to dispatch them. Test the exact engine we ship.
  const expected = createHash('sha256').update(bundled).digest('hex');
  for (const file of [path.resolve(ui, '../wasm_demo/pkg/engine_bg.wasm'), path.join(output, 'pkg/engine_bg.wasm')]) {
    const hash = createHash('sha256');
    for await (const chunk of createReadStream(file)) hash.update(chunk);
    assert.equal(hash.digest('hex'), expected, `The worker engine differs from ${file}. Rebuild the frontend.`);
  }
}
await verifyEngine();

const cards = [
  'forest', 'mountain', 'monastery-swiftspear', 'raging-goblin', 'lightning-bolt', 'shock', 'goblin-guide', 'jackal-pup',
  'leatherback-baloth', 'kalonian-tusker', 'elvish-warrior', 'giant-spider', 'grizzly-bears',
];
const sources = await Promise.all(cards.map(async card =>
  JSON.parse(await readFile(path.join(ui, 'public/cards', card + '.json'), 'utf8'))));

const server = await createServer({
  root: ui, publicDir: output, logLevel: 'error',
  server: { host: '127.0.0.1', port: 0, hmr: false, watch: null },
});
let browser;
try {
  await server.listen();
  browser = await chromium.launch();
  const page = await browser.newPage();
  await page.route('**/duel-smoke', r => r.fulfill({ contentType: 'text/html', body: '<title>Local duel</title>' }));
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/duel-smoke`);
  const result = await page.evaluate(async ({ url, sources }) => {
    const { createSnapshotDecoder } = await import('/src/lib/snapshot-channel.js');
    const { buildOpponentDecisionCommand } = await import('/src/lib/opponent-decision.js');
    const decoder = createSnapshotDecoder();
    const worker = new Worker(url, { type: 'module' });
    const pending = new Map();
    let serial = 0;
    const ready = new Promise((resolve, reject) => {
      const fail = error => {
        reject(error);
        for (const request of pending.values()) request.reject(error);
        pending.clear();
      };
      worker.onerror = e => fail(new Error(e.message));
      worker.onmessage = ({ data }) => {
        if (data.type === 'error') return fail(new Error(data.error.message));
        if (data.type === 'ready') return resolve();
        if (data.type !== 'result') return;
        const request = pending.get(data.id);
        if (!request) return;
        pending.delete(data.id);
        if (!data.ok) return request.reject(new Error(data.error.message));
        try {
          request.resolve(data.snapshot ? decoder.decode(data.snapshot) : data.result);
        } catch (error) {
          request.reject(error);
        }
      };
    });
    function call(method, ...args) {
      return new Promise((resolve, reject) => {
        const id = ++serial;
        pending.set(id, { resolve, reject });
        worker.postMessage({ type: 'call', id, method, args });
      });
    }
    const game = new Proxy({}, { get: (_, name) => (...args) => call(name, ...args) });
    async function searchCounts() {
      // The worker serializes the WASM typed array as an object with numeric keys.
      const counts = await game.duelAiSearchCounts();
      return [counts[0], counts[1], counts[2]];
    }
    async function start(deck) {
      await game.startMatch({
        playerNames: ['Player', 'IronSmith'], startingLife: 20, seed: 31337, format: 'normal',
        decks: [Array(60).fill('Forest'), deck], startingPlayer: 1,
      });
      await game.setPerspective(0);
      await game.enableDuelAi(1);
      return game.uiState();
    }
    async function commandFor(state) {
      if (state.duel_ai_seat !== 1 || state.perspective !== 0) throw new Error('Unexpected AI seat or perspective');
      // Only the fixture automates the human seat.
      const command = state.decision.player === 1 ? await game.getDuelAiCommand()
        : await buildOpponentDecisionCommand({ ...state, duel_ai_seat: null }, game, { automated: true });
      if (!command) throw new Error('No response to ' + state.decision.kind);
      return command;
    }
    async function firstLand(direct) {
      const spells = [
        'Monastery Swiftspear', 'Raging Goblin', 'Goblin Guide', 'Leatherback Baloth',
        'Kalonian Tusker', 'Elvish Warrior', 'Giant Spider', 'Grizzly Bears',
      ];
      const deck = [...Array(10).fill('Mountain'), ...Array(18).fill('Forest'), ...spells.flatMap(name => Array(4).fill(name))];
      let state = await start(deck);
      for (let step = 0; step < 40 && state.turn_number <= 1; step++) {
        const command = await commandFor(state);
        if (state.decision.player === 1 && command.action_ref?.kind === 'play_land') {
          // Ask both players at the identical, unmodified prompt. Dispatch
          // each choice on its own replay to compare public card names.
          let selected = command;
          if (direct) {
            await game.enableDuelAi(1, 'v115');
            selected = await game.getDuelAiCommand();
            if (selected.action_ref?.kind !== 'play_land' || selected.action_ref.land_id === command.action_ref.land_id) {
              throw new Error('Expected Guide Long to change the first land choice');
            }
          }
          const counts = await searchCounts();
          const next = await game.dispatchForAutomation(selected);
          const land = next.players[1].battlefield.find(card => card.lane === 'lands');
          return { land: land?.name, counts };
        }
        state = await game.dispatchForAutomation(command);
      }
      throw new Error('No first-turn land decision');
    }
    async function play() {
      worker.postMessage({ type: 'init', assetBaseUrl: location.origin + '/', analysisShards: 1 });
      await ready;
      await game.registerExternalCardSourcesJson(JSON.stringify(sources));
      const spells = ['Monastery Swiftspear', 'Raging Goblin', 'Lightning Bolt', 'Shock', 'Goblin Guide', 'Jackal Pup'];
      const deck = [...Array(36).fill('Mountain'), ...spells.flatMap(name => Array(4).fill(name))];
      let state = await start(deck);
      const actions = new Set();
      for (let step = 0; step < 160 && !state.game_over && state.turn_number < 6; step++) {
        const ai = state.decision.player === 1;
        const command = await commandFor(state);
        if (ai) actions.add(command.action_ref?.kind ?? command.type);
        state = await game.dispatchForAutomation(command);
        if (actions.has('declare_attackers') && actions.has('mana_payment') && state.players[0].life < 20) {
          const [probes, scored, changes] = await searchCounts();
          if (scored > 0) {
            await game.enableDuelAi(1, 'v115');
            const reset = await searchCounts();
            const guided = await firstLand(false);
            const direct = await firstLand(true);
            return { probes, scored, changes, reset, actions: [...actions], life: state.players[0].life, guided, direct };
          }
        }
      }
      throw new Error('Guide Long did not search, cast, attack and deal damage');
    }
    let timer;
    try {
      const timeout = new Promise((_, reject) => {
        timer = setTimeout(() => reject(new Error('Duel worker timed out')), 180000);
      });
      return await Promise.race([play(), timeout]);
    } finally {
      clearTimeout(timer);
      worker.terminate();
    }
  }, { url: '/assets/' + workers[0], sources });
  assert.ok(result.probes > 0 && result.scored > 0 && result.life < 20);
  assert.deepEqual(result.reset, [0, 0, 0]);
  assert.equal(result.guided.land, 'Mountain');
  assert.equal(result.direct.land, 'Forest');
  assert.ok(result.guided.counts[1] >= 4 && result.guided.counts[2] === 1);
  assert.deepEqual(result.direct.counts, [0, 0, 0]);
  for (const action of ['play_land', 'cast_spell', 'mana_payment', 'declare_attackers']) {
    assert.ok(result.actions.includes(action), 'Missing ' + action);
  }
  console.log('Guide Long played in the production game worker and switched to v115', result);
} finally {
  await browser?.close();
  await server.close();
}
