import test from 'node:test';
import assert from 'node:assert/strict';
import {WasmGame, registerCatalogCards, castWithOmniscience, passPriority} from './fixtures/rules-audit-game.mjs';
import {finishPuzzlePregame, passToFirstMain} from './fixtures/native-game-setup.mjs';

const centaur = 'Centaur of Attention';

function setup(cards, run) {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, ['Mountain', 'Omniscience', centaur, ...cards]);
    game.resetEmpty(['Alice', 'Bob'], 20, 5);
    game.addCardToZone(0, 'Omniscience', 'battlefield', true);
    run(game);
  } finally { game.free(); }
}

function castCentaur(game) {
  const hand = game.addCardToZone(0, centaur, 'hand', true);
  finishPuzzlePregame(game);
  return castWithOmniscience(game, passToFirstMain(game), hand);
}

function advance(game, state, until) {
  for (let i = 0; i < 50; i++) {
    if (until(state)) return state;
    const d = state.decision;
    if (d.description === 'Choose new targets for the copy') {
      state = game.dispatch({type: 'select_options', option_indices: [d.options.find(o => o.description === 'No').index]});
    } else if (d.choice_kind === 'trigger_order') {
      state = game.dispatch({type: 'select_options', option_indices: d.options.map(o => o.index)});
    } else {
      assert.equal(d.kind, 'priority', JSON.stringify(d));
      state = passPriority(game);
    }
  }
  assert.fail('did not reach the expected decision');
}

function resolve(game, state) {
  return advance(game, state, s => s.decision.kind === 'priority' && !s.stack_objects.length);
}

function battlefieldCentaur(state) {
  return state.players[0].battlefield.find(c => c.name === centaur);
}

function storedResults(game, id, count, result) {
  for (const seat of [0, 1]) {
    game.setPerspective(seat);
    try {
      const label = 'Stored d6 results: ' + Array(count).fill(result).join(', ');
      const card = battlefieldCentaur(game.uiState());
      assert.ok(card.chosen_values?.includes(label), JSON.stringify(card.chosen_values));
      assert.ok(game.objectDetails(BigInt(id)).chosen_values.includes(label));
    } finally { game.setPerspective(0); }
  }
}

for (const sources of [[], ['Panharmonicon'], ['Yarok, the Desecrated'], ['Elesh Norn, Mother of Machines'],
  ['Virtue of Knowledge'], ['Panharmonicon', 'Yarok, the Desecrated']]) {
  test(`Centaur retains every entry roll with ${sources.join(' and ') || 'one trigger'}`, () => setup(sources, game => {
    for (const source of sources) game.addCardToZone(0, source, 'battlefield', true);
    const count = 5 * (1 + sources.length);
    for (let i = 0; i < count; i++) game.forceNextDieRoll(3);
    let state = castCentaur(game);
    state = advance(game, state, s => battlefieldCentaur(s) && s.decision.kind === 'priority' && s.stack_objects.length);
    assert.equal(state.stack_objects.length, 1 + sources.length);
    state = resolve(game, state);
    const card = battlefieldCentaur(state);
    assert.equal(card.power_toughness, `${3 + count}/${3 + count}`);
    storedResults(game, card.id, count, 3);
    state = advance(game, state, s => s.decision.kind === 'select_options');
    if (state.decision.options.some(o => o.description === 'Yes')) {
      const yes = state.decision.options.find(o => o.description === 'Yes');
      state = game.dispatch({type: 'select_options', option_indices: [yes.index]});
    }
    assert.equal(state.decision.max, count);
    assert.equal(state.decision.options.length, count);
    game.forceNextDieRoll(6);
    state = game.dispatch({type: 'select_options', option_indices: [count - 1]});
    assert.equal(battlefieldCentaur(state).power_toughness, `${count + 2}/${count + 2}`);
  }));
}

for (const spell of ['Unsummon', 'Murder']) {
  test(`the entry ability rolls all five dice after ${spell} removes its source`, () => setup([spell, 'Brazen Dwarf', 'Mr. House, President and CEO'], game => {
    game.addCardToZone(0, 'Mr. House, President and CEO', 'battlefield', true);
    for (let i = 0; i < 5; i++) game.forceNextDieRoll(4);
    game.addCardToZone(0, 'Brazen Dwarf', 'battlefield', true);
    game.addCardToZone(1, 'Omniscience', 'battlefield', true);
    const answer = game.addCardToZone(1, spell, 'hand', true);
    let state = castCentaur(game);
    state = advance(game, state, s => battlefieldCentaur(s) && s.decision.player === 1 && s.stack_objects.length);
    const id = battlefieldCentaur(state).id;
    state = castWithOmniscience(game, state, answer);
    const target = state.decision.requirements[0].legal_targets.find(t => t.object === id);
    assert.ok(target);
    state = game.dispatch({type: 'select_targets', targets: [target]});
    state = advance(game, state, s => !battlefieldCentaur(s));
    assert.ok(state.stack_objects.some(o => o.name === centaur));
    state = resolve(game, state);
    assert.equal(state.players[1].life, 19, 'Brazen Dwarf triggers once for the simultaneous roll');
    const robots = state.players[0].battlefield.filter(c => c.name === 'Robot Token');
    assert.equal(robots.reduce((n, c) => n + (c.count ?? 1), 0), 5, 'Mr. House triggers once for each of the five fours');
  }));
}

for (const pending of [false, true]) test('Mirrorweave keeps copied dice separate when the original trigger ' +
  (pending ? 'is on the stack' : 'has resolved'), () => setup(['Mirrorweave'], game => {
  const donor = game.addCardToZone(1, centaur, 'battlefield', true);
  const weave = game.addCardToZone(0, 'Mirrorweave', 'hand', true);
  for (let i = 0; i < 5; i++) game.forceNextDieRoll(3);
  let state = castCentaur(game);
  state = pending
    ? advance(game, state, s => battlefieldCentaur(s) && s.decision.kind === 'priority' && s.decision.player === 0 && s.stack_objects.length === 1)
    : resolve(game, state);
  assert.equal(battlefieldCentaur(state).power_toughness, pending ? '3/3' : '8/8');
  state = castWithOmniscience(game, state, weave);
  const target = state.decision.requirements[0].legal_targets.find(t => t.object === Number(donor));
  state = game.dispatch({type: 'select_targets', targets: [target]});
  state = resolve(game, state);
  assert.equal(battlefieldCentaur(state).power_toughness, '3/3');
  for (let i = 0; i < 100 && state.turn_number === 1; i++) {
    const d = state.decision;
    if (d.kind === 'priority') state = passPriority(game);
    else if (d.kind === 'attackers' || d.kind === 'blockers') state = game.dispatch({type: 'declare_' + d.kind, declarations: []});
    else if (d.kind === 'select_options') {
      const yes = d.options.find(o => o.description === 'Yes');
      if (yes) state = game.dispatch({type: 'select_options', option_indices: [yes.index]});
      else {
        assert.equal(d.max, 0, 'the newly acquired reroll ability cannot read the original five dice');
        state = game.dispatch({type: 'select_options', option_indices: []});
      }
    } else assert.fail(JSON.stringify(d));
  }
  assert.equal(state.turn_number, 2);
  assert.equal(battlefieldCentaur(state).power_toughness, '8/8');
}));

test('a blinked Centaur rolls for both entry triggers and stores dice only on the returning permanent', () => setup(['Cloudshift', 'Brazen Dwarf'], game => {
  game.addCardToZone(0, 'Brazen Dwarf', 'battlefield', true);
  const blink = game.addCardToZone(0, 'Cloudshift', 'hand', true);
  for (const result of [3,3,3,3,3,6,6,6,6,6]) game.forceNextDieRoll(result);
  let state = advance(game, castCentaur(game), s => battlefieldCentaur(s) && s.decision.player === 0 && s.stack_objects.length);
  const original = battlefieldCentaur(state).id;
  state = castWithOmniscience(game, state, blink);
  const target = state.decision.requirements[0].legal_targets.find(t => t.object === original);
  state = game.dispatch({type: 'select_targets', targets: [target]});
  state = resolve(game, state);
  const returned = battlefieldCentaur(state);
  assert.notEqual(returned.id, original);
  assert.equal(returned.power_toughness, '8/8');
  assert.equal(state.players[1].life, 18);
  storedResults(game, returned.id, 5, 3);
}));

test('Strionic Resonator copies the entry ability and both resolutions store their own results', () => setup(['Strionic Resonator'], game => {
  const resonator = game.addCardToZone(0, 'Strionic Resonator', 'battlefield', true);
  for (let i = 0; i < 2; i++) game.addCardToZone(0, 'Mountain', 'battlefield', true);
  for (const result of [1,1,1,1,1,1,1,2,2,2]) game.forceNextDieRoll(result);
  let state = advance(game, castCentaur(game), s => battlefieldCentaur(s) && s.decision.player === 0 && s.stack_objects.length === 1);
  const trigger = state.stack_objects[0].inspect_object_id;
  const activate = state.decision.actions.find(a => a.action_ref.kind === 'activate_ability' && Number(a.action_ref.source) === Number(resonator));
  assert.ok(activate);
  state = game.dispatch({type: 'priority_action', action_ref: activate.action_ref});
  for (let i = 0; i < 5 && state.decision.kind !== 'priority'; i++) {
    if (state.decision.kind === 'targets') {
      const legal = state.decision.requirements[0].legal_targets;
      const target = legal.find(t => t.object === trigger) ?? (legal.length === 1 && legal[0]);
      assert.ok(target, JSON.stringify(legal));
      state = game.dispatch({type: 'select_targets', targets: [target]});
    } else if (state.decision.kind === 'mana_payment') {
      const {plan_id, request_hash} = state.decision;
      state = game.dispatch({type: 'mana_payment', response: {action: 'confirm', plan_id, request_hash}});
    } else assert.fail(JSON.stringify(state.decision));
  }
  assert.equal(state.stack_objects.length, 2);
  state = resolve(game, state);
  const card = battlefieldCentaur(state);
  assert.equal(card.power_toughness, '10/10');
  assert.ok(card.chosen_values?.includes('Stored d6 results: 1, 1, 1, 1, 1, 1, 1, 2, 2, 2'));
}));
