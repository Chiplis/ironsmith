import test from 'node:test';
import assert from 'node:assert/strict';
import { createPriorityPolicy } from '../src/lib/priority-policy.js';
import { createPriorityStops } from '../src/lib/priority-stops.js';
import { isDecisionCommandCompatible, isOwnPassCancellation, resolveSyncedCommand } from '../src/lib/sync-commands.js';
import { resolveSyncedCommand as resolveLive } from '../src/lib/sync-command-resolve.js';
import { sharedPriorityPolicy, sharedPriorityEdit, withSharedPriority, validSharedPolicy } from '../src/lib/shared-priority.js';

const pass = { type: 'priority_action', action_ref: { kind: 'pass_priority' } };
const base = () => ({
  priority_policies: [null, null, null, null], perspective: 1, active_player: 0, turn_number: 3,
  phase: 'beginning phase', step: 'Upkeep', stack_objects: [], stack_size: 0,
  decision: { kind: 'priority', player: 1, actions: [{ kind: 'pass_priority', action_ref: pass.action_ref }] },
});
function setup(state, initialStops = {}) {
  const stops = createPriorityStops({ initialStops });
  const policy = createPriorityPolicy({ stops, storage: null });
  const get = (enabled = true) => sharedPriorityPolicy(state, policy.status(state), stops.getSnapshot().stops, enabled);
  return { stops, policy, get };
}

test('only unconditional public permission leaves the client, with per-player combat and main phase stops', () => {
  const state = base();
  const { get } = setup(state, { 'player:2:step:FirstStrikeDamage': 'can_act', 'player:3:phase:Combat': 'can_act' });
  const before = get();
  assert.deepEqual(before, { windows: [
    2047 ^ 4 ^ 16 ^ 32 ^ 1024, 2047 ^ 4 ^ 16 ^ 32 ^ 512,
    2047 ^ 4 ^ 16 ^ 32 ^ 64 ^ 1024, 2047 ^ 4 ^ 504 ^ 1024,
  ], stack: 'hold' });
  state.players = [{ id: 1, hand_cards: [{ name: 'Private card' }] }];
  state.decision.can_act = true;
  assert.deepEqual(get(), before);
  state.decision.can_act = false;
  assert.deepEqual(get(), before);
  assert.deepEqual(get(false), { windows: [0, 0, 0, 0], stack: 'hold' });
});

test('first grant rides an existing command and both replay normalizers preserve it, unchanged passes cost no extra bytes', () => {
  const state = base();
  const { get, stops } = setup(state);
  assert.equal(sharedPriorityEdit(state, get()), null);
  for (const command of [pass, { type: 'priority_action', action_ref: { kind: 'keep_opening_hand' } },
    { type: 'select_objects', object_ids: [12] }, { type: 'declare_attackers', declarations: [] }]) {
    const signed = withSharedPriority(command, state, get());
    assert.deepEqual(signed.priority_policy, get());
    for (const normalize of [resolveSyncedCommand, resolveLive]) {
      assert.deepEqual(normalize(JSON.parse(JSON.stringify(signed))), signed);
    }
  }
  state.priority_policies[1] = get();
  assert.equal(withSharedPriority(pass, state, get()), pass);
  assert.equal(sharedPriorityEdit(state, get()), null);
  state.decision.player = 3;
  stops.setStop('phase:Upkeep', 'can_act', state, 0);
  const edit = sharedPriorityEdit(state, get());
  assert.deepEqual(edit, { type: 'set_priority_policy', player: 1, policy: get() });
  assert.equal(isDecisionCommandCompatible(state.decision, edit), true);
  assert.equal(isOwnPassCancellation(edit, 1), true);
  assert.equal(isOwnPassCancellation(edit, 3), false);
  assert.equal(withSharedPriority(pass, state, get()), pass);
  state.priority_policies[1] = edit.policy;
  assert.equal(sharedPriorityEdit(state, get()), null);
});

test('turn and stack yields expire, conditional decisions, full control, and hold override shared passing', () => {
  const state = base();
  const { policy, get } = setup(state);
  const hold = { windows: [0, 0, 0, 0], stack: 'hold' };
  policy.start('turn', state);
  assert.deepEqual(get(), { windows: [2047, 2047, 2047, 2047], turn: 3, stack: 'pass' });
  state.turn_number++;
  assert.equal(get().turn, undefined);
  policy.start('responses', state);
  assert.equal(get().stack, 'own');
  policy.start('until', state, { player: 2, key: 'step:BeginCombat' });
  assert.deepEqual(get(), { windows: [2047, 2047, 2039, 2047], turn: 4, stack: 'hold' });
  state.stack_objects = [{ id: 40, controller: 3 }];
  state.stack_size = 1;
  policy.start('stack', state);
  assert.deepEqual(get(), { ...hold, turn: 4, stack: 'current' });
  state.stack_objects = [{ id: 41, controller: 3 }];
  assert.equal(get().stack, 'hold');
  policy.start('no_play', state);
  assert.deepEqual(get(), hold);
  policy.setStackMode('pass', state);
  assert.equal(get().stack, 'pass');
  policy.setFullControl(true, state);
  assert.deepEqual(get(), hold);
  policy.setFullControl(false, state);
  policy.holdNextPriority(state);
  assert.deepEqual(get(), hold);
});

test('a jump directly to the same step next turn honors the selected future stop', () => {
  const state = base();
  const { policy, get } = setup(state);
  policy.start('until', state, { anyPlayer: true, key: 'phase:Upkeep' });
  assert.equal(get().windows[0] & 1, 0);
  assert.ok(policy.evaluate(state));
  state.turn_number++;
  state.active_player++;
  assert.equal(policy.evaluate(state), null);
  assert.equal(policy.status(state).yield, null);
});

test('permission update rejects unbounded, unknown, cross-seat, and nondecision sidecars', () => {
  const state = base();
  const policy = setup(state).get();
  for (const malformed of [null, {}, { ...policy, player: 2 }, { ...policy, stack: 'always' },
    { ...policy, turn: -1 }, ...[[], [-1], [2048], [0.5], ['1'], Array(257).fill(1)].map(windows => ({ ...policy, windows }))]) {
    assert.equal(validSharedPolicy(malformed), false);
    assert.equal(isDecisionCommandCompatible(state.decision, { ...pass, priority_policy: malformed }), false);
    assert.equal(isOwnPassCancellation({ type: 'set_priority_policy', policy: malformed, player: 1 }, 1), false);
  }
  assert.equal(isDecisionCommandCompatible(state.decision, { type: 'cancel_decision', priority_policy: policy }), false);
  assert.equal(isDecisionCommandCompatible(state.decision, { type: 'set_priority_policy', player: 1, policy, priority_policy: policy }), false);
  assert.equal(sharedPriorityPolicy({ ...state, priority_policies: undefined }, {}, {}, true), null);
});

test('Next Turn keeps shared passes revocable and stops at a stack addition even in Pass mode', () => {
  const state = base();
  const { policy, get } = setup(state);
  policy.setStackMode('pass', state);
  policy.start('next_turn', state);
  const hold = { windows: [0, 0, 0, 0], stack: 'hold' };
  assert.deepEqual(get(), hold);
  assert.ok(policy.evaluate(state));
  state.stack_size = 1;
  state.stack_objects = [{ id: 12, controller: 0 }];
  assert.deepEqual(get(), hold);
  assert.equal(policy.evaluate(state, true), null);
  assert.equal(policy.status(state).yield, null);
});
