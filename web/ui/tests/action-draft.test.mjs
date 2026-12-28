import test from 'node:test';
import assert from 'node:assert/strict';
import { createActionDraft } from '../src/lib/action-draft.js';
import { createOptimisticMatch } from '../src/lib/optimistic-match.js';
import { WasmGame, registerCatalogCards } from './fixtures/rules-audit-game.mjs';
import { finishPuzzlePregame, passToFirstMain } from './fixtures/native-game-setup.mjs';

const cast = { type: 'priority_action', action_ref: { kind: 'cast_spell', spell_id: 1 } };
const target = { type: 'select_targets', targets: [] };
const confirm = { type: 'mana_payment', response: { action: 'confirm' } };
const replan = n => ({ type: 'mana_payment', response: { action: 'replan', n } });
const state = (kind, extra = {}) => ({ perspective: 0, cancelable: kind !== 'priority',
  decision: { kind, player: 0 }, ...extra });

// A stand-in engine: cast -> targets -> payment -> priority.
function fakeEngine() {
  const saved = new Map();
  const engine = { mode: 'off', log: [], state: state('priority'), turn: 1, next: 0 };
  Object.assign(engine, {
    uiState: async () => engine.state,
    setActionDraftMode: async mode => { engine.mode = mode; },
    createRuntimeSavepoint: async () => { saved.set(++engine.next, [engine.mode, engine.state, engine.turn]); return engine.next; },
    restoreRuntimeSavepoint: async handle => {
      assert.ok(saved.has(handle)); [engine.mode, engine.state, engine.turn] = saved.get(handle); saved.delete(handle); return engine.state;
    },
    releaseRuntimeSavepoint: async handle => { assert.ok(saved.delete(handle)); },
    dispatch: async command => {
      assert.equal(engine.mode, 'active', 'a step only ever runs on the draft');
      if (command.fail) throw new Error('illegal choice');
      engine.log.push(command);
      const kind = command === cast ? 'targets' : command === target || command.response?.action === 'replan'
        ? 'mana_payment' : 'priority';
      return engine.state = state(kind);
    },
  });
  engine.savepoints = saved;
  engine.draft = createActionDraft({ game: () => engine, apply: engine.dispatch,
    needsPeers: async command => Boolean(command?.random) });
  return engine;
}

test('an action is handed over only once it is paid, and the match never moves before that', async () => {
  const engine = fakeEngine(), { draft } = engine, base = engine.state;
  const announced = await draft.take(cast, 'cast');
  assert.equal(announced.state.decision.kind, 'targets');
  assert.equal(announced.state.__actionDraft.base, base);
  await draft.take(target);
  await draft.take(replan(1));
  await draft.take(replan(2));
  const { steps } = await draft.take(confirm);
  assert.deepEqual(steps.map(step => step.command), [cast, target, replan(2), confirm]);
  assert.equal(engine.state, base);
  assert.equal(engine.mode, 'off');
  assert.equal(draft.active(), false);
  assert.equal(engine.savepoints.size, 0);
});

test('cancelling returns to the match without handing over a single step', async () => {
  const engine = fakeEngine(), base = engine.state;
  await engine.draft.take(cast);
  await engine.draft.take(target);
  assert.equal(await engine.draft.cancel(), base);
  assert.equal(engine.state, base);
  assert.equal(engine.draft.active(), false);
  assert.equal(engine.savepoints.size, 0);
});

test('passing priority is never drafted', async () => {
  const engine = fakeEngine();
  assert.equal(await engine.draft.take({ type: 'priority_action', action_ref: { kind: 'pass_priority' } }), null);
  assert.equal(engine.savepoints.size, 0);
});

test('a rejected step keeps the steps before it', async () => {
  const engine = fakeEngine();
  await engine.draft.take(cast);
  await assert.rejects(engine.draft.take({ type: 'select_targets', fail: true }), /illegal choice/);
  assert.equal(engine.draft.active(), true);
  assert.equal(engine.state.decision.kind, 'targets');
  await engine.draft.cancel();
  assert.equal(engine.savepoints.size, 0);
});

test('a step that needs another seat ends the draft, so its result cannot be peeked at', async () => {
  const engine = fakeEngine();
  await engine.draft.take(cast);
  const flip = { type: 'select_options', random: true };
  const before = engine.log.length;
  const { steps } = await engine.draft.take(flip);
  assert.deepEqual(steps.map(step => step.command), [cast, flip]);
  assert.equal(engine.log.length, before, 'the step itself was not calculated in private');
});

test('a step that shows the player something new is final', async () => {
  const engine = fakeEngine();
  await engine.draft.take(cast);
  engine.dispatch = null;
  const draft = createActionDraft({ game: () => engine, needsPeers: async () => false,
    apply: async () => engine.state = state('mana_payment', { cancelable: false }) });
  await engine.draft.cancel();
  assert.equal((await draft.take(cast)).steps.length, 1);
});

test('an update from another seat is applied to the match and the draft carries on', async () => {
  const engine = fakeEngine(), { draft } = engine;
  await draft.take(cast);
  const published = [];
  let calculatedFrom;
  const match = createOptimisticMatch({ equivalent: () => true, restoreVerified: async () => {},
    calculate: async () => {
      await draft.lift(); calculatedFrom = engine.state.decision.kind;
      return { state: engine.state = state('priority', { stops: 'edited' }) };
    },
    publish: async next => { published.push((await draft.resume(next)).state); } });
  await match.start('m', 0);
  await match.stage({ matchId: 'm' });
  assert.equal(calculatedFrom, 'priority');
  assert.equal(published[0].decision.kind, 'targets');
  assert.equal(published[0].__actionDraft.base.stops, 'edited');
  // Once the player may no longer act, the draft is dropped instead.
  await draft.lift();
  engine.state = { ...state('priority'), decision: { kind: 'priority', player: 1 } };
  const dropped = await draft.resume(engine.state);
  assert.equal(dropped.dropped, true);
  assert.equal(draft.active(), false);
  assert.equal(engine.savepoints.size, 0);
});

test('the real engine drafts a spell without touching its public checkpoint', async () => {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, ['Lightning Bolt', 'Mountain', 'Island']);
    game.resetEmpty(['Alice', 'Bob'], 20, 1);
    game.addCardToZone(0, 'Mountain', 'battlefield', true);
    game.addCardToZone(0, 'Lightning Bolt', 'hand', true);
    finishPuzzlePregame(game, { filler: 'Island' });
    const base = passToFirstMain(game);
    const checkpoint = game.exportPublicAuditCheckpoint();
    const draft = createActionDraft({ game: () => game, needsPeers: async () => false,
      apply: async command => game.dispatch(command) });
    const bolt = base.decision.actions.find(action => action.kind === 'cast_spell');
    const steps = [{ type: 'priority_action', action_ref: bolt.action_ref },
      { type: 'select_targets', targets: [{ kind: 'player', player: 1 }] }];
    let result;
    for (const step of steps) result = await draft.take(step);
    assert.equal(result.state.decision.kind, 'mana_payment');
    const { plan_id, request_hash } = result.state.mana_payment;
    const confirmation = { type: 'mana_payment', response: { action: 'confirm', plan_id, request_hash } };
    result = await draft.take(confirmation);
    assert.equal(result.steps.length, 3);
    assert.deepEqual(game.exportPublicAuditCheckpoint(), checkpoint);
    // The same steps, reviewed plan included, are accepted by the match.
    let after;
    for (const step of result.steps) after = game.dispatch(step.command);
    assert.equal(after.decision.kind, 'priority');
    assert.equal(after.stack_size, 1);
  } finally { game.free(); }
});
