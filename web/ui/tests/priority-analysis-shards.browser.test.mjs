import { setupWidePriorityFixture } from './fixtures/incremental-priority-scenario.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';
import { createServer } from 'vite';
import initEngine, { WasmGame } from '../../wasm_demo/pkg/engine.js';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
// Each action with whether its payment was proven: both must survive the merge.
const refs = actions => actions.map(a => JSON.stringify([a.action_ref, a.payment_proven ?? null])).sort();

test('desktop menus agree across shard counts and AI duels analyse locally only at visible stops', { timeout: 240000 }, async t => {
  await initEngine({ module_or_path: await readFile(new URL('../../wasm_demo/pkg/engine_bg.wasm', import.meta.url)) });
  const sources = await Promise.all(['mountain', 'sunbillow-verge', 'nova-hellkite', 'magmatic-hellkite', 'icetill-explorer', 'ornithopter'].map(async route =>
    JSON.parse(await readFile(new URL(`../public/cards/${route}.json`, import.meta.url)))));
  const game = new WasmGame();
  let expected;
  try {
    game.registerExternalCardSourcesJson(JSON.stringify(sources));
    await setupWidePriorityFixture((method, ...args) => game[method](...args));
    expected = refs(game.uiState().decision.actions);
  } finally { game.free(); }
  assert.ok(expected.some(ref => ref.includes('cast_spell') && ref.endsWith('true]')) && expected.some(ref => ref.includes('play_land')));
  assert.ok(expected.some(ref => ref.includes('cast_spell') && ref.endsWith('false]')), 'the board has an unaffordable spell');

  const server = await createServer({ root, configFile: path.join(root, 'vite.config.js'), logLevel: 'error', server: { host: '127.0.0.1', port: 0, hmr: false, watch: null } });
  await server.listen();
  const browser = await chromium.launch();
  const page = await browser.newPage();
  t.after(async () => {
    await page.unrouteAll({ behavior: 'wait' });
    await browser.close();
    await server.close();
  });
  page.on('console', message => { if (message.type() === 'error') console.error(message.text()); });
  const errors = []; page.on('pageerror', error => errors.push(error.message));
  await page.route('**/analysis-shards-test', route => route.fulfill({ contentType: 'text/html', body: '<title>Sharded analysis regression</title>' }));
  // Each analysis worker announces which shard it was handed.
  await page.route('**/src/workers/priorityAnalysisWorker.js*', async route => {
    const response = await route.fetch();
    let body = await response.text();
    const marker = 'const began = shards > 1';
    assert.ok(body.includes(marker));
    body = body.replace(marker, `new BroadcastChannel('shard-probe').postMessage({ shard, shards });\n  ${marker}`);
    await route.fulfill({ response, body });
  });
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/analysis-shards-test`);
  const result = await page.evaluate(async ({ sources }) => {
    const { createSnapshotDecoder } = await import('/src/lib/snapshot-channel.js');
    const { setupWidePriorityFixture, advancePriorityFixture } = await import('/tests/fixtures/incremental-priority-scenario.mjs');
    const run = async (analysisShards, duel = false) => {
      const decoder = createSnapshotDecoder(), requests = new Map(), messages = [], waiters = [], engaged = [];
      let captures = 0;
      const probe = new BroadcastChannel('shard-probe');
      probe.onmessage = ({ data }) => engaged.push(data);
      const worker = new Worker('/src/workers/wasmGameWorker.js', { type: 'module' });
      let nextId = 0;
      const ready = new Promise((resolve, reject) => {
        worker.onerror = e => reject(new Error(e.message));
        worker.onmessage = ({ data }) => {
          if (data.completed?.kind === 'priority_analysis_capture') captures++;
          if (data.type === 'ready') return resolve();
          if (data.type === 'error' || data.type === 'priorityAnalysisError') {
            const error = new Error(`${data.type}: ${data.error?.stack || data.error?.message || 'worker failed'}`);
            reject(error); for (const entry of waiters) entry.reject(error); return;
          }
          if (data.type === 'priorityAnalysis') {
            messages.push(data);
            for (const entry of [...waiters]) if (entry.match(data)) { waiters.splice(waiters.indexOf(entry), 1); entry.resolve(data); }
          }
          if (data.type === 'result') {
            const entry = requests.get(data.id); if (!entry) return;
            requests.delete(data.id);
            if (!data.ok) entry.reject(new Error(data.error.message));
            else entry.resolve(data.snapshot ? decoder.decode(data.snapshot) : data.result);
          }
        };
      });
      const call = (method, args = [], runtimeBranch) => new Promise((resolve, reject) => {
        const id = ++nextId; requests.set(id, { resolve, reject }); worker.postMessage({ type: 'call', id, method, args, runtimeBranch });
      });
      const wait = match => {
        const found = messages.find(match); if (found) return Promise.resolve(found);
        return new Promise((resolve, reject) => waiters.push({ match, resolve, reject }));
      };
      const complete = revision => Promise.race([
        wait(m => m.revision === revision && m.decision.analysis_complete === true),
        new Promise((_, reject) => setTimeout(() => reject(new Error(`analysis with ${analysisShards} shard(s) never completed`)), 60000)),
      ]);
      worker.postMessage({ type: 'init', assetBaseUrl: location.origin + '/', analysisShards });
      try {
        await ready;
        await call('registerExternalCardSourcesJson', [JSON.stringify(sources)]);
        if (duel) {
          await call('startMatch', [{ playerNames: ['Alice', 'Bob'], startingLife: 20, seed: 31337,
            format: 'normal', decks: [Array(60).fill('Mountain'), Array(60).fill('Mountain')], startingPlayer: 0 }]);
          await call('setPerspective', [0]);
          await call('enableDuelAi', [1]);
          const stop = await advancePriorityFixture((method, ...args) =>
            call(method === 'dispatch' ? 'dispatchForAutomation' : method, args));
          const before = captures;
          await call('getPriorityCanAct');
          // Give a wrongly scheduled zero-delay capture a chance to run.
          await new Promise(resolve => setTimeout(resolve, 100));
          const speculative = captures - before;
          const visible = await call('uiState');
          const menu = await complete(visible.__priority_revision);
          return { speculative, engaged, pending: stop.decision.analysis_complete === false,
            seat: visible.duel_ai_seat, actions: menu.decision.actions };
        }
        // Intermediate upkeep passes have a smaller workload. Only request
        // the visible main-phase menu when measuring its replica count.
        await setupWidePriorityFixture((method, ...args) =>
          call(method === 'dispatch' ? 'dispatchForAutomation' : method, args));
        const state = await call('uiState');
        const main = await call('createRuntimeSavepoint');
        const coldStarted = performance.now();
        const cold = await complete(state.__priority_revision);
        const coldMs = performance.now() - coldStarted;
        // The same menu again on warm replicas: pass, then restore the board.
        await call('dispatchForAutomation', [{ type: 'priority_action', action_ref: { kind: 'pass_priority' } }]);
        const warmStarted = performance.now();
        const reset = await call('copyRuntimeSavepoint', [main]);
        const warm = await complete(reset.__priority_revision);
        const warmMs = performance.now() - warmStarted;
        await call('releaseRuntimeSavepoint', [main]);
        return { cold: cold.decision, warm: warm.decision, coldMs, warmMs, engaged };
      } finally { worker.terminate(); probe.close(); }
    };
    return { sharded: await run(3), single: await run(1), duel: await run(3, true) };
  }, { sources });
  assert.equal(result.duel.seat, 1);
  assert.equal(result.duel.pending, true);
  assert.equal(result.duel.speculative, 0);
  assert.deepEqual(result.duel.engaged, []);
  assert.equal(result.duel.actions.filter(a => a.action_ref.kind === 'play_land').length, 7);
  for (const name of ['sharded', 'single']) {
    const outcome = result[name];
    assert.deepEqual(refs(outcome.cold.actions), expected, `${name} cold menu`);
    assert.deepEqual(refs(outcome.warm.actions), expected, `${name} warm menu`);
  }
  const shardsSeen = outcome => [...new Set(outcome.engaged.map(entry => `${entry.shard}/${entry.shards}`))].sort();
  assert.deepEqual(shardsSeen(result.sharded), ['0/3', '1/3', '2/3']);
  assert.deepEqual(shardsSeen(result.single), ['0/1']);
  assert.deepEqual(errors, []);
  t.diagnostic(JSON.stringify({ actions: expected.length,
    sharded: { coldMs: Math.round(result.sharded.coldMs), warmMs: Math.round(result.sharded.warmMs) },
    single: { coldMs: Math.round(result.single.coldMs), warmMs: Math.round(result.single.warmMs) } }));
});
