import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import initEngine, { WasmGame } from '../../wasm_demo/pkg/engine.js';
import { buildOpponentDecisionCommand } from '../src/lib/opponent-decision.js';
import { buildGameRecord } from '../src/lib/game-records.js';
import { replayRecord, aiResult, wilson } from '../scripts/game-records.mjs';

await initEngine({ module_or_path: await readFile(new URL('../../wasm_demo/pkg/engine_bg.wasm', import.meta.url)) });

const routes = ['forest', 'mountain', 'monastery-swiftspear', 'raging-goblin', 'lightning-bolt', 'shock', 'goblin-guide', 'jackal-pup',
  'grizzly-bears', 'centaur-courser', 'leatherback-baloth', 'runeclaw-bear', 'elvish-warrior', 'trained-armodon', 'kalonian-tusker', 'giant-spider'];
const sources = await Promise.all(routes.map(async route =>
  JSON.parse(await readFile(new URL(`../public/cards/${route}.json`, import.meta.url)))));
const prepare = async game => {
  assert.deepEqual(JSON.parse(game.registerExternalCardSourcesJson(JSON.stringify(sources))).failed, []);
  game.setDeferredPriorityAnalysis(true);
  game.setDeferredManaOptions(true);
};
const fingerprint = s => ({ turn: s.turn_number, phase: s.phase, step: s.step ?? null, activePlayer: s.active_player,
  stackSize: s.stack_size, battlefieldSize: s.battlefield_size, decisionKind: s.decision?.kind ?? null, decisionPlayer: s.decision?.player ?? null });

test('a recorded human-vs-AI game replays exactly and yields the human decisions', async () => {
  const game = new WasmGame();
  await prepare(game);
  const entries = [];
  const call = (method, ...args) => {
    const result = game[method](...args);
    entries.push({ seq: entries.length + 1, method, runtimeBranch: null, args: structuredClone(args),
      after: result && typeof result === 'object' && 'turn_number' in result ? fingerprint(result) : null, argsOmitted: false, error: null });
    return result;
  };
  const red = [...Array(36).fill('Mountain'), ...['Monastery Swiftspear', 'Raging Goblin', 'Lightning Bolt', 'Shock', 'Goblin Guide', 'Jackal Pup'].flatMap(n => Array(4).fill(n))];
  const green = [...Array(28).fill('Forest'), ...['Grizzly Bears', 'Centaur Courser', 'Leatherback Baloth', 'Runeclaw Bear', 'Elvish Warrior', 'Trained Armodon', 'Kalonian Tusker', 'Giant Spider'].flatMap(n => Array(4).fill(n))];
  call('startMatch', { playerNames: ['Human', 'AI'], startingLife: 20, seed: 4242, format: 'normal', decks: [green, red], startingPlayer: 0 });
  call('setPerspective', 0);
  call('enableDuelAi', 1, 'guide-long');
  let state = game.uiState();
  let human = 0;
  for (let step = 0; step < 120 && !state.game_over && state.turn_number < 6; step++) {
    let command;
    if (state.decision.player === 1) command = game.getDuelAiCommand();
    else {
      human += 1;
      command = await buildOpponentDecisionCommand({ ...state, duel_ai_seat: null }, game, { automated: true });
    }
    assert.ok(command);
    state = call('dispatchForAutomation', command);
  }
  const journal = { version: 2, policy: 'full', overflowed: false, entries };
  const { record } = buildGameRecord(journal, { seats: { 0: 'human', 1: 'ai:guide-long' }, gameOver: state.game_over || null });
  assert.ok(record);
  const rows = [];
  const replayed = await replayRecord(new WasmGame(), record, { prepare, onHumanDecision: row => rows.push(row) });
  assert.equal(replayed.divergence, null);
  assert.equal(replayed.decisions, human);
  assert.equal(rows.length, human);
  assert.ok(rows.every(row => row.player === 0 && row.decision && row.command));
  game.free();
});

test('AI score against humans and its interval', () => {
  assert.deepEqual(aiResult({ seats: { 0: 'human', 1: 'ai:guide-long' }, result: { winner: 1 } }), { difficulty: 'guide-long', score: 1 });
  assert.deepEqual(aiResult({ seats: { 0: 'human', 1: 'ai:forge' }, result: { winner: null } }), { difficulty: 'forge', score: 0.5 });
  assert.equal(aiResult({ seats: { 0: 'human', 1: 'human' }, result: { winner: 1 } }), null);
  const [lo, hi] = wilson(60, 100);
  assert.ok(lo > 0.50 && lo < 0.51 && hi > 0.69 && hi < 0.70);
});
