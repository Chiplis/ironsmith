import test from 'node:test';
import assert from 'node:assert/strict';
import { CHECKING_PLAYABLE_ACTIONS, createPriorityStops } from '../src/lib/priority-stops.js';

// Use an actionable priority window unless a test specifies otherwise.
const state = (changes = {}) => ({
  turn_number: 2, active_player: 1, perspective: 0, phase: 'beginning phase', step: 'upkeep',
  stack_size: 0, stack_objects: [], decision: { kind: 'priority', player: 0, actions: [], can_act: true }, ...changes,
});
const pass = { type: 'priority_action', action_ref: { kind: 'pass_priority' } };
const cast = { type: 'priority_action', action_ref: { kind: 'cast_spell' } };
const onStack = (id = 10) => state({ stack_size: 1, stack_objects: [{ id, controller: 0 }] });
test('tracker toggles off (default) / I can act', () => {
  const stops = createPriorityStops({ phaseStopsEnabled: true });
  for (const expected of ['can_act', undefined]) {
    stops.cycleStop('phase:Upkeep', state());
    assert.equal(stops.getSnapshot().stops['phase:Upkeep'], expected);
  }
});

test('I can act stops hold only when the seat can act, and wait while that is unknown', () => {
  const stops = createPriorityStops({ phaseStopsEnabled: true, initialStops: { 'phase:Upkeep': 'can_act' } });
  const canAct = value => state({ decision: { kind: 'priority', player: 0, actions: [], can_act: value } });
  assert.equal(stops.stopReason(state({ decision: { kind: 'priority', player: 1 } })), null);
  assert.equal(stops.stopReason(canAct(false)), null);
  assert.equal(stops.stopReason(canAct(null)), CHECKING_PLAYABLE_ACTIONS);
  assert.equal(stops.awaitsCanAct(canAct(null)), true);
  assert.equal(stops.stopReason(canAct(null), false), null, 'an engine answer overrides the view');
  assert.match(stops.stopReason(canAct(true)), /Upkeep/);
  assert.equal(stops.stopReason(state({ decision: { kind: 'blockers', player: 0 } })), null,
    'required decisions are not priority stops');
  stops.beforeCommand(pass, canAct(true));
  assert.equal(stops.stopReason(canAct(true)), null, 'acting consumes the stop for this step');
  stops.cycleStop('phase:Upkeep', state());
  assert.equal(stops.stopReason(canAct(true)), null, 'off never stops');
  assert.equal(stops.awaitsCanAct(canAct(null)), false);
});

test('I can act counts down on an opponent turn only once the seat can act', () => {
  const stops = createPriorityStops({ phaseStopsEnabled: true, initialStops: { 'phase:Upkeep': 'can_act' } });
  for (const value of [false, null]) {
    stops.observe(state({ decision: { kind: 'priority', player: 0, actions: [], can_act: value } }));
    assert.equal(stops.getSnapshot().window, null);
  }
  stops.observe(state({ decision: { kind: 'priority', player: 0, actions: [], can_act: true } }));
  assert.equal(stops.getSnapshot().window?.kind, 'phase-stop');
});

test('recurring stops do not retrigger in the same step, but return next turn', () => {
  const stops = createPriorityStops({ phaseStopsEnabled: true });
  stops.cycleStop('phase:Upkeep', state());
  stops.beforeCommand(pass, state());
  assert.equal(stops.stopReason(onStack()), null);
  assert.match(stops.stopReason(state({ turn_number: 3 })), /Upkeep/);
});

test('resolving the stack does not consume the main phase stop it returns to', () => {
  const stops = createPriorityStops({ phaseStopsEnabled: true });
  const main = (changes = {}) => state({ active_player: 0, phase: 'precombat main phase', step: null, ...changes });
  assert.match(stops.stopReason(main()), /Main/);
  stops.beforeCommand(cast, main());
  stops.beforeCommand(pass, main({ stack_size: 1, stack_objects: [{ id: 10, controller: 0 }] }));
  assert.match(stops.stopReason(main()), /Main/, 'priority after the resolution still stops in main');
  stops.beforeCommand(pass, main());
  assert.equal(stops.stopReason(main()), null, 'an empty-stack pass moves on from the phase');
});

test('an opponent response that resolves after an empty-stack pass re-arms the stop', () => {
  const stops = createPriorityStops({ phaseStopsEnabled: true });
  const main = (changes = {}) => state({ active_player: 0, phase: 'precombat main phase', step: null, ...changes });
  stops.beforeCommand(pass, main());
  assert.equal(stops.stopReason(main()), null, 'the empty-stack pass consumes the stop');
  const response = main({ stack_size: 1, stack_objects: [{ id: 20, controller: 1 }] });
  stops.beforeCommand(pass, response);
  assert.equal(stops.stopReason(response), null, 'the response itself is a stack decision');
  assert.match(stops.stopReason(main()), /Main/, 'the stop holds again once the response resolves');
  stops.beforeCommand(pass, main());
  assert.equal(stops.stopReason(main()), null, 'passing again moves on');
});

test('own stack objects after an empty-stack pass do not re-arm the stop', () => {
  const stops = createPriorityStops({ phaseStopsEnabled: true });
  const main = (changes = {}) => state({ active_player: 0, phase: 'precombat main phase', step: null, ...changes });
  stops.beforeCommand(pass, main());
  stops.observe(main({ stack_size: 1, stack_objects: [{ id: 21, controller: 0 }] }));
  assert.equal(stops.stopReason(main()), null);
});

test('combat step stops remain independent of a broad combat stop and rearm for extra combat', () => {
  const stops = createPriorityStops({ phaseStopsEnabled: true });
  const combat = step => state({ phase: 'combat phase', step });
  stops.cycleStop('phase:Combat', combat('begin combat'));
  stops.cycleStop('step:DeclareAttackers', combat('begin combat'));
  assert.match(stops.stopReason(combat('begin combat')), /Combat/);
  stops.beforeCommand(pass, combat('begin combat'));
  assert.equal(stops.stopReason(combat('declare attackers')), null);
  assert.match(stops.stopReason(combat('declare blockers')), /DeclareBlockers/);
  stops.beforeCommand(pass, combat('declare blockers'));
  stops.observe(combat('end combat'));
  assert.match(stops.stopReason(combat('begin combat')), /Combat/);
});

test('mana activations never create a post-action timer', () => {
  const stops = createPriorityStops({ phaseStopsEnabled: true });
  stops.beforeCommand({ type: 'priority_action', action_ref: { kind: 'activate_mana_ability' } }, state());
  stops.observe(state());
  assert.equal(stops.getSnapshot().window, null);
  assert.equal(stops.stopReason(state()), null);
});

test('cancelling a cast clears its pending window without consuming future step stops', () => {
  const stops = createPriorityStops({ phaseStopsEnabled: true });
  stops.cycleStop('phase:Draw', state());
  stops.beforeCommand(cast, state());
  stops.cancelAction();
  stops.observe(state());
  assert.equal(stops.getSnapshot().window, null);
  assert.match(stops.stopReason(state({ step: 'draw' })), /Draw/);
});

test('failed submissions restore a stop instead of silently consuming it', () => {
  const stops = createPriorityStops({ phaseStopsEnabled: true });
  stops.cycleStop('phase:Upkeep', state());
  const checkpoint = stops.beforeCommand(pass, state());
  assert.equal(stops.stopReason(state()), null);
  stops.rollbackAction(checkpoint, state());
  stops.resume(state());
  assert.match(stops.stopReason(state()), /Upkeep/);
});

test('first-strike and regular damage have distinct recurring stops', () => {
  const stops = createPriorityStops({ phaseStopsEnabled: true });
  const damage = state({ phase: 'combat phase', step: 'combat damage', combat_damage_step: 'first_strike' });
  for (const key of ['FirstStrikeDamage', 'CombatDamage']) {
    stops.cycleStop(`step:${key}`, state());
  }
  assert.equal(stops.stopReason(damage), 'stop at FirstStrikeDamage');
  stops.beforeCommand(pass, damage);
  assert.equal(stops.stopReason(damage), null);
  const regular = { ...damage, combat_damage_step: 'regular' };
  assert.equal(stops.stopReason(regular), 'stop at CombatDamage');
  stops.beforeCommand(pass, regular);
  assert.equal(stops.stopReason(regular), null);
  assert.equal(stops.stopReason({ ...damage, turn_number: 3 }), 'stop at FirstStrikeDamage');
});

for (const [key, current] of [
  ['phase:Upkeep', state()],
  ['step:DeclareBlockers', state({ phase: 'combat phase', step: 'declare blockers' })],
]) {
  test(`${key} uses the shared countdown on an opponent's turn`, () => {
    let clock = 100;
    const stops = createPriorityStops({ phaseStopsEnabled: true, now: () => clock, initialStops: { [key]: 'can_act' } });
    stops.observe(current);
    const window = stops.getSnapshot().window;
    assert.equal(window.kind, 'phase-stop');
    clock += 3000;
    assert.equal(stops.expire(window.id, current), false, 'wait for presentation');
    stops.armWindow(window.id);
    clock += 1999;
    assert.equal(stops.expire(window.id, current), false);
    clock++;
    assert.equal(stops.expire(window.id, current), true);
    stops.beforeCommand(pass, current);
    assert.equal(stops.stopReason(current), null);
    stops.observe({ ...current, turn_number: 3 });
    assert.ok(stops.getSnapshot().window, 'recurring stop returns next turn');
  });
}

test('holding an opponent phase stop cancels its timer; disabling keeps the stop manual', () => {
  const stops = createPriorityStops({ phaseStopsEnabled: true, initialStops: { 'phase:Upkeep': 'can_act' } });
  stops.observe(state());
  assert.equal(stops.hold(state()), true);
  stops.observe(state());
  assert.equal(stops.getSnapshot().window, null);
  assert.match(stops.stopReason(state()), /held/);
  stops.observe(state({ turn_number: 3 }));
  assert.ok(stops.getSnapshot().window);
  stops.setPhaseStopsEnabled(false);
  assert.equal(stops.stopReason(state({ turn_number: 3 })), 'stop at Upkeep');
  assert.equal(stops.getSnapshot().window, null);
});

test('phase timers never skip own-turn stops, blockers choices, or stack responses', () => {
  for (const current of [state({ active_player: 0 }), onStack(), state({ decision: { kind: 'blockers', player: 0 } })]) {
    const stops = createPriorityStops({ phaseStopsEnabled: true, initialStops: { 'phase:Upkeep': 'can_act' } });
    assert.equal(stops.stopReason(current), current.decision.kind === 'priority' ? 'stop at Upkeep' : null);
    assert.equal(stops.getSnapshot().window, null);
  }
});

for (const kind of ['cast_spell', 'activate_ability']) {
  test(`${kind} does not create a timed hold window`, () => {
    const stops = createPriorityStops({ phaseStopsEnabled: true });
    stops.beforeCommand({ type: 'priority_action', action_ref: { kind } }, state());
    stops.observe(onStack());
    assert.equal(stops.getSnapshot().window, null);
  });
}

test('phase countdown survives analysis updates but cannot pass stale priority', () => {
  let clock = 0;
  const stops = createPriorityStops({ phaseStopsEnabled: true, now: () => clock, initialStops: { 'phase:Upkeep': 'can_act' } });
  stops.observe(state());
  const id = stops.getSnapshot().window.id;
  stops.armWindow(id);
  clock = 1000;
  stops.observe(state({ snapshot_id: 5, __priority_revision: 2 }));
  assert.equal(stops.getSnapshot().window.id, id);
  assert.equal(stops.getSnapshot().window.startedAt, 0);
  clock = 2000;
  assert.equal(stops.expire(id, state({ decision: { kind: 'priority', player: 1 } })), false);
  assert.equal(stops.getSnapshot().window, null);
});

for (const mode of ['off', 'safe']) {
  test(`${mode} ability countdown respects hover, Hold, and expiration`, () => {
    let clock = 0;
    const stops = createPriorityStops({ resolveMode: mode, now: () => clock });
    const current = state({ stack_size: 1, stack_objects: [{ id: 10, ability_kind: 'triggered' }],
      decision: { kind: 'priority', player: 0, analysis_complete: false, actions: [{ kind: 'cast_spell' }] } });
    stops.observe(current);
    const id = stops.getSnapshot().window.id;
    stops.armWindow(id);
    clock = 500;
    stops.pauseWindow(id);
    clock = 3000;
    assert.equal(stops.expire(id, current), false);
    stops.resumeWindow(id);
    clock = 4500;
    assert.equal(stops.expire(id, current), true);
    stops.observe({ ...current, turn_number: 3 });
    stops.hold({ ...current, turn_number: 3 });
    assert.equal(stops.getSnapshot().window, null);
  });
}

test('off counts down spells for either controller even with playable responses', () => {
  for (const controller of [0, 1]) {
    let clock = 0;
    const stops = createPriorityStops({ resolveMode: 'off', now: () => clock });
    const current = state({ stack_size: 1, stack_objects: [{ id: 10, controller }],
      decision: { kind: 'priority', player: 0, actions: [{ kind: 'cast_spell' }] } });
    stops.observe(current);
    const id = stops.getSnapshot().window.id;
    stops.armWindow(id);
    clock = 2000;
    assert.equal(stops.expire(id, current), true);
  }
});

test('white holds whenever any spell is on the stack, including below abilities', () => {
  const stops = createPriorityStops({ resolveMode: 'safe' });
  for (const entries of [[{ id: 1 }], [{ id: 2, ability_kind: 'activated' }, { id: 1 }]]) {
    stops.observe(state({ stack_size: entries.length, stack_objects: entries }));
    assert.equal(stops.getSnapshot().window, null);
  }
});

test('yellow removes every countdown; changing modes applies immediately', () => {
  const stops = createPriorityStops({ resolveMode: 'off', phaseStopsEnabled: true,
    initialStops: { 'phase:Upkeep': 'can_act' } });
  stops.observe(onStack());
  assert.ok(stops.getSnapshot().window);
  stops.setResolveMode('safe');
  stops.observe(onStack());
  assert.equal(stops.getSnapshot().window, null);
  stops.setResolveMode('all');
  for (const current of [onStack(), state(), state({ stack_size: 1,
    stack_objects: [{ id: 20, ability_kind: 'triggered' }] })]) {
    stops.observe(current);
    assert.equal(stops.getSnapshot().window, null);
  }
  stops.setResolveMode('off');
  stops.observe(onStack());
  assert.ok(stops.getSnapshot().window);
});

test('seat stops override defaults independently and persist every mode', async () => {
  const { DEFAULT_PRIORITY_STOPS, priorityStopMode, priorityStopsForPlayer, readStoredPriorityStops, PRIORITY_STOP_KEYS } = await import('../src/lib/priority-stops.js');
  let saved;
  const storage = { getItem: () => saved ?? null, setItem: (_, value) => { saved = value; } };
  const controller = createPriorityStops({ storage });
  assert.deepEqual(controller.getSnapshot().stops, DEFAULT_PRIORITY_STOPS);
  for (const player of [0, 1, 2, 3]) {
    const expected = player === 0 ? { 'phase:Main': 'can_act', 'phase:Main2': 'can_act' }
      : { 'phase:Main': 'can_act', 'phase:End': 'can_act' };
    expected['step:DeclareAttackers'] = 'can_act';
    expected['step:DeclareBlockers'] = 'can_act';
    for (const key of PRIORITY_STOP_KEYS) assert.equal(priorityStopMode(controller.getSnapshot().stops, key, player), expected[key]);
  }
  controller.cycleStop('phase:Main', state(), 1);
  assert.equal(readStoredPriorityStops(storage)['player:1:phase:Main'], 'off');
  let stops = controller.getSnapshot().stops;
  assert.equal(priorityStopMode(stops, 'phase:Main', 1), undefined);
  assert.equal(priorityStopMode(stops, 'phase:Main', 0), 'can_act');
  assert.equal(priorityStopMode(readStoredPriorityStops(storage), 'phase:Main', 1), undefined);
  controller.cycleStop('phase:End', state(), 0);
  stops = readStoredPriorityStops(storage);
  assert.equal(priorityStopMode(stops, 'phase:End', 0), 'can_act');
  assert.equal(priorityStopMode(stops, 'phase:End', 1), 'can_act');
  assert.equal(priorityStopsForPlayer(stops, 1)['phase:Main'], undefined);
  assert.equal(priorityStopsForPlayer(stops, 0)['phase:End'], 'can_act');
  controller.cycleStop('phase:Main', state(), 1);
  assert.equal(controller.getSnapshot().stops['player:1:phase:Main'], undefined, 'back to the default');
});

test('cycling a different seat uses its own defaults and restores any saved global mode', () => {
  const controller = createPriorityStops({ initialStops: { 'phase:End': 'off' } });
  const current = state({ perspective: 2, active_player: 2 });
  for (const [key, expected] of [
    ['phase:Main', ['off', undefined]],
    ['phase:End', ['can_act', undefined]],
  ]) {
    for (const mode of expected) {
      controller.cycleStop(key, current, 0);
      assert.equal(controller.getSnapshot().stops[`player:0:${key}`], mode);
    }
  }
  assert.deepEqual(controller.getSnapshot().stops, { 'phase:End': 'off' });
});

test('version 2 saves convert deliberate every-time stops and inherit the current defaults', async () => {
  const { priorityStopMode, readStoredPriorityStops } = await import('../src/lib/priority-stops.js');
  const storage = { getItem: () => JSON.stringify({ version: 2, stops: {
    'phase:Main': 'always', 'phase:Main2': 'always', 'step:DeclareBlockers': 'always', 'player:1:phase:End': 'off' } }) };
  const stops = readStoredPriorityStops(storage);
  assert.equal(priorityStopMode(stops, 'phase:Main', 0), 'can_act');
  assert.equal(priorityStopMode(stops, 'phase:Main2', 0), 'can_act');
  assert.equal(priorityStopMode(stops, 'step:DeclareBlockers', 0), 'can_act');
  assert.equal(priorityStopMode(stops, 'phase:End', 1), 'can_act');
});

test('pregame advances do not consume the first main phase stop', () => {
  for (const kind of ['keep_opening_hand', 'continue_pregame', 'begin_game']) {
    const stops = createPriorityStops({ phaseStopsEnabled: true });
    const main = state({ phase: 'FirstMain', step: null, active_player: 0 });
    const action = { index: 0, kind: 'pass_priority', action_ref: { kind } };
    const pregame = { ...main, decision: { kind: 'priority', player: 0, actions: [action] } };
    stops.beforeCommand({ type: 'priority_action', action_index: 0, action_ref: { kind } }, pregame);
    assert.equal(stops.stopReason(main), 'stop at Main', kind);
    stops.beforeCommand(pass, main);
    assert.equal(stops.stopReason(main), null, 'a real pass still leaves Main I');
  }
});

test('late action updates preserve the time spent responding to each stack object', () => {
  let clock = 0;
  const stops = createPriorityStops({ now: () => clock });
  for (let size = 4; size > 0; size--) {
    const current = state({ stack_size: size, stack_objects: Array.from({ length: size }, (_, i) => ({ id: size - i })) });
    stops.requestPriorityWindow(current);
    const { id } = stops.getSnapshot().window;
    stops.armWindow(id);
    for (let sequence = 1; sequence <= 3; sequence++) {
      clock += 300;
      stops.observe({ ...current, __priority_analysis_sequence: sequence });
      stops.deferWindow(id);
      clock += 2500;
      assert.equal(stops.expire(id, current), false);
      stops.armWindow(id);
    }
    clock += 100;
    stops.pauseWindow(id);
    clock += 250;
    stops.deferWindow(id);
    clock += 500;
    stops.resumeWindow(id);
    stops.armWindow(id);
    clock += 999;
    assert.equal(stops.expire(id, current), false);
    clock++;
    assert.equal(stops.expire(id, current), true);
  }
});

test('policy countdown pauses, defers, expires once and cancels on changed priority', () => {
 let clock=0;
 const stops=createPriorityStops({resolveMode:'manual',now:()=>clock});
 const current=onStack();
 stops.requestPriorityWindow(current);let pending=stops.getSnapshot().window;
 assert.equal(stops.expire(pending.id,current),false);
 stops.armWindow(pending.id);clock=1000;stops.pauseWindow(pending.id);clock=9000;
 assert.equal(stops.expire(pending.id,current),false);
 stops.resumeWindow(pending.id);clock=9999;assert.equal(stops.expire(pending.id,current),false);
 clock=10001;assert.equal(stops.expire(pending.id,current),true);
 assert.equal(stops.expire(pending.id,current),false);
 stops.requestPriorityWindow(current);assert.equal(stops.getSnapshot().window,null);
 stops.resume(current);stops.requestPriorityWindow(current);pending=stops.getSnapshot().window;
 stops.armWindow(pending.id);clock+=500;stops.deferWindow(pending.id);clock+=5000;
 assert.equal(stops.expire(pending.id,current),false);
 stops.armWindow(pending.id);clock+=3000;
 assert.equal(stops.expire(pending.id,onStack(11)),false);
 stops.requestPriorityWindow(onStack(11));pending=stops.getSnapshot().window;
 stops.armWindow(pending.id);clock+=3000;
 assert.equal(stops.expire(pending.id,{...onStack(11),decision:{kind:'priority',player:1}}),false);
});

for (const active_player of [0, 1]) {
  test(`default post-attack priority on player ${active_player}'s turn precedes blocks`, () => {
    const stops = createPriorityStops({ phaseStopsEnabled: true, initialStops: {} });
    const combat = state({ active_player, phase: 'combat phase', step: 'declare attackers step' });
    const declaring = { ...combat, decision: { kind: 'attackers', player: active_player } };
    stops.beforeCommand({ type: 'declare_attackers' }, declaring);
    assert.equal(stops.stopReason(combat, false), null);
    assert.equal(stops.stopReason(combat, null), CHECKING_PLAYABLE_ACTIONS);
    assert.equal(stops.stopReason(combat, true), 'stop at DeclareAttackers');
    stops.cycleStop('step:DeclareAttackers', combat, active_player);
    assert.equal(stops.stopReason(combat, true), null);
  });

  test(`default post-block priority on player ${active_player}'s turn survives declaring blocks`, () => {
    const stops = createPriorityStops({ phaseStopsEnabled: true, initialStops: {} });
    const combat = state({ active_player, phase: 'combat phase', step: 'declare blockers step' });
    const declaring = { ...combat, decision: { kind: 'blockers', player: 1 - active_player } };
    stops.beforeCommand({ type: 'declare_blockers', declarations: [] }, declaring);
    assert.equal(stops.stopReason(combat, false), null);
    assert.equal(stops.stopReason(combat, null), CHECKING_PLAYABLE_ACTIONS);
    assert.equal(stops.stopReason(combat, true), 'stop at DeclareBlockers');
    stops.beforeCommand(pass, combat);
    assert.equal(stops.stopReason(combat, true), null);
  });
}

test('existing saved stops become conditional and explicit off overrides survive', async () => {
  const { readStoredPriorityStops } = await import('../src/lib/priority-stops.js');
  const stops = { 'player:1:phase:Main2': 'off', 'phase:Upkeep': 'always', 'phase:End': 'can_act' };
  const saved = readStoredPriorityStops({ getItem: () => JSON.stringify({ version: 3, stops }) });
  assert.deepEqual(saved, { ...stops, 'phase:Upkeep': 'can_act' });
});
