import test from 'node:test';
import assert from 'node:assert/strict';
import {WasmGame, registerCatalogCards, castWithOmniscience, passPriority} from './fixtures/rules-audit-game.mjs';
import {finishPuzzlePregame, passToFirstMain} from './fixtures/native-game-setup.mjs';
import {knownFaceDownNames} from '../src/lib/look-pile.js';

function setup(cards, play) {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, [...new Set(['Mountain', 'Island', 'Plains', 'Hooded Hydra', ...cards])]);
    game.resetEmpty(['Alice', 'Bob', 'Cara'], 20, 5);
    for (let i = 0; i < 3; i++) game.addCardToZone(0, 'Mountain', 'battlefield', true);
    play(game);
  } finally {
    game.free();
  }
}

function start(game) {
  finishPuzzlePregame(game, {players: 3});
  return passToFirstMain(game);
}

function pay(game, state) {
  assert.equal(state.decision.kind, 'mana_payment');
  const {plan_id, request_hash} = state.decision;
  return game.dispatch({type: 'mana_payment', response: {action: 'confirm', plan_id, request_hash}});
}

function propose(game, state, id) {
  const cast = state.decision.actions.find(action =>
    Number(action.object_id) === Number(id) && /face.down|morph|disguise/i.test(action.label));
  assert.ok(cast);
  return game.dispatch({type: 'priority_action', action_ref: cast.action_ref});
}

function passUntil(game, state, condition) {
  for (let step = 0; step < 12; step++) {
    if (condition(state)) return state;
    assert.equal(state.decision.kind, 'priority');
    state = passPriority(game);
  }
  assert.fail('Priority did not reach the expected state');
}

function perspective(game, player) {
  game.setPerspective(player);
  try { return game.uiState(); }
  finally { game.setPerspective(0); }
}

function inspect(game, id, name, zone, viewers) {
  for (const player of [0, 1, 2]) {
    const state = perspective(game, player);
    const cards = state.players.flatMap(p => p.persistent_look_cards).filter(c => c.id === id);
    assert.deepEqual(cards.map(c => c.name), viewers.includes(player) ? [name] : [], `${zone} seat ${player}`);
    assert.equal(knownFaceDownNames(state, zone).get(String(id)), viewers.includes(player) ? name : undefined);
    assert.equal(game.hiddenObjectViewableBy(BigInt(id), player), viewers.includes(player));
    game.setPerspective(player);
    try {
      const details = game.objectDetails(BigInt(id));
      assert.deepEqual(details.color_identity, []);
      assert.equal(details.raw_compilation, '');
      if (name === "Aurelia's Vindicator") {
        assert.match(details.abilities.join(' '), /ward/i);
        assert.doesNotMatch(details.abilities.join(' '), /flying|lifelink/i);
      }
    } finally { game.setPerspective(0); }
    const adapter = game.manabrewView(player).state.gameView;
    let physical;
    if (zone === 'stack') {
      const stack = adapter.stack.find(entry => entry.identity?.name === 'Face-down creature');
      assert.ok(stack, 'Manabrew includes the pending or committed spell');
      physical = stack.sourceCard;
      assert.equal(state.stack_objects.find(card => card.inspect_object_id === id)?.name, 'Face-down creature');
    } else {
      const permanent = state.players.flatMap(p => p.battlefield).find(c => c.id === id);
      assert.deepEqual(permanent.color_identity, []);
      physical = adapter.zones.flatMap(zone => zone.cards).find(card =>
        card.isFaceDown && card.id === 'card-' + permanent.stable_id);
    }
    assert.ok(physical?.isFaceDown);
    assert.equal(physical.identity.name, viewers.includes(player) ? name : 'Face-down creature');
    assert.equal(physical.power, '2');
    assert.equal(physical.toughness, '2');
  }
}

function activate(game, state, id) {
  const action = state.decision.actions.find(a => a.kind === 'activate_ability' && Number(a.object_id) === Number(id));
  assert.ok(action);
  return game.dispatch({type: 'priority_action', action_ref: action.action_ref});
}

function target(game, state, id) {
  assert.equal(state.decision.kind, 'targets');
  const choice = state.decision.requirements[0].legal_targets.find(t => t.object === id);
  assert.ok(choice);
  return game.dispatch({type: 'select_targets', targets: [choice]});
}

for (const [name, inspector] of [
  ['Hooded Hydra', 'Found Footage'],
  ['Den Protector', 'Keeper of the Lens'],
  ["Aurelia's Vindicator", 'Lens of Clarity'],
]) {
  test(`${name} can be inspected during casting and by ${inspector} only after resolution`, () =>
    setup([name, inspector], game => {
      game.addCardToZone(1, inspector, 'battlefield', true);
      const id = game.addCardToZone(0, name, 'hand', true);
      let state = propose(game, start(game), id);
      const spell = state.stack_objects[0].inspect_object_id;
      inspect(game, spell, name, 'stack', [0]);
      state = pay(game, state);
      inspect(game, spell, name, 'stack', [0]);
      state = passUntil(game, state, state => !state.stack_objects.length);
      const permanent = state.players[0].battlefield.find(card => card.face_down);
      assert.equal(permanent.name, 'Face-down creature');
      assert.notEqual(permanent.id, spell);
      inspect(game, permanent.id, name, 'battlefield', [0, 1]);
      assert.ok(!perspective(game, 0).players[0].persistent_look_cards.some(c => c.id === spell));
    }));
}

for (const inspector of ['Smoke Teller', 'Aven Soulgazer', 'Lumbering Laundry']) {
  test(`${inspector} lets its controller inspect the printed face in a three-player game`, () =>
    setup([inspector, 'Grizzly Bears'], game => {
      const source = game.addCardToZone(1, inspector, 'battlefield', true);
      for (const land of ['Plains', 'Mountain', 'Island']) game.addCardToZone(1, land, 'battlefield', true);
      const hydra = game.addCardToZone(0, 'Hooded Hydra', 'hand', true);
      const other = game.addCardToZone(2, 'Grizzly Bears', 'hand', true);
      game.moveHandCardToBattlefieldFaceDown(2, other, 0);
      let state = propose(game, start(game), hydra);
      state = passUntil(game, pay(game, state), state => !state.stack_objects.length && state.decision.player === 1);
      const face = state.players[0].battlefield.find(c => c.face_down).id;
      inspect(game, face, 'Hooded Hydra', 'battlefield', [0]);
      state = activate(game, state, source);
      if (inspector !== 'Lumbering Laundry') state = target(game, state, face);
      state = passUntil(game, pay(game, state), state => !state.stack_objects.length);
      if (inspector === 'Lumbering Laundry') {
        inspect(game, face, 'Hooded Hydra', 'battlefield', [0, 1]);
        const nextTurn = passToFirstMain(game, {seat: 1, turn: 2});
        assert.ok(nextTurn.turn_number >= 2);
        assert.equal(game.hiddenObjectViewableBy(BigInt(face), 1), false);
      } else {
        const look = perspective(game, 1).viewed_cards;
        assert.equal(look.subject, 0);
        assert.deepEqual(look.cards.map(c => [c.id, c.name]), [[face, 'Hooded Hydra']]);
        assert.match(look.cards[0].oracle_text, /counter/i);
        assert.ok(!perspective(game, 2).viewed_cards);
        assert.equal(game.hiddenObjectViewableBy(BigInt(face), 1), false);
      }
    }));
}

test('Aethersnatch transfers the right to inspect a face-down spell', () =>
  setup(['Aethersnatch', 'Omniscience'], game => {
    game.addCardToZone(1, 'Omniscience', 'battlefield', true);
    const snatch = game.addCardToZone(1, 'Aethersnatch', 'hand', true);
    const hydra = game.addCardToZone(0, 'Hooded Hydra', 'hand', true);
    let state = propose(game, start(game), hydra);
    const spell = state.stack_objects[0].inspect_object_id;
    state = passUntil(game, pay(game, state), state => state.decision.player === 1);
    state = target(game, castWithOmniscience(game, state, snatch), spell);
    state = passUntil(game, state, state => !state.stack_objects.some(card => card.name === 'Aethersnatch'));
    inspect(game, spell, 'Hooded Hydra', 'stack', [1]);
    if (state.decision.kind === 'select_options') {
      const decline = state.decision.options.find(option => option.description === 'No');
      assert.ok(decline);
      state = game.dispatch({type: 'select_options', option_indices: [decline.index]});
    }
    state = passUntil(game, state, state => !state.stack_objects.length);
    const permanent = state.players[1].battlefield.find(card => card.face_down);
    assert.ok(permanent);
    inspect(game, permanent.id, 'Hooded Hydra', 'battlefield', [1]);
  }));

test('Ixidron leaves Clone’s physical face available to its controller after copying Grizzly Bears', () =>
  setup(['Grizzly Bears', 'Clone', 'Ixidron', 'Omniscience'], game => {
    game.addCardToZone(0, 'Grizzly Bears', 'battlefield', true);
    game.addCardToZone(0, 'Omniscience', 'battlefield', true);
    const clone = game.addCardToZone(0, 'Clone', 'hand', true);
    const ixidron = game.addCardToZone(0, 'Ixidron', 'hand', true);
    let state = castWithOmniscience(game, start(game), clone);
    state = passUntil(game, state, state => state.decision.kind === 'select_options');
    const choice = state.decision.options.find(o => o.description === 'Enter as a copy of Grizzly Bears');
    assert.ok(choice);
    state = game.dispatch({type: 'select_options', option_indices: [choice.index]});
    assert.equal(state.players[0].battlefield.filter(c => c.name === 'Grizzly Bears')
      .reduce((sum, c) => sum + c.count, 0), 2);
    state = castWithOmniscience(game, state, ixidron);
    state = passUntil(game, state, state => !state.stack_objects.length);
    const faces = state.players[0].persistent_look_cards;
    assert.deepEqual(faces.map(c => c.name).sort(), ['Clone', 'Grizzly Bears']);
    assert.match(faces.find(c => c.name === 'Clone').oracle_text, /copy/i);
    assert.ok(!perspective(game, 2).players[0].persistent_look_cards.length);
  }));

test('the controller can inspect a phased-out face-down permanent', () =>
  setup(['Slip Out the Back', 'Omniscience', 'Grizzly Bears', 'Found Footage'], game => {
    game.addCardToZone(1, 'Found Footage', 'battlefield', true);
    game.addCardToZone(0, 'Omniscience', 'battlefield', true);
    const slip = game.addCardToZone(0, 'Slip Out the Back', 'hand', true);
    const bears = game.addCardToZone(0, 'Grizzly Bears', 'hand', true);
    game.moveHandCardToBattlefieldFaceDown(0, bears, 0);
    let state = start(game);
    const id = state.players[0].battlefield.find(c => c.face_down).id;
    state = target(game, castWithOmniscience(game, state, slip), id);
    state = passUntil(game, state, state => !state.stack_objects.length);
    const physical = game.manabrewView(0).state.gameView.zones.flatMap(zone => zone.cards)
      .find(c => c.isFaceDown && c.phasedOut);
    assert.ok(physical);
    assert.equal(physical.identity.name, 'Grizzly Bears');
    assert.equal(game.hiddenObjectViewableBy(BigInt(id), 1), false);
    assert.equal(knownFaceDownNames(perspective(game, 0)).get(String(id)), 'Grizzly Bears');
    assert.equal(knownFaceDownNames(perspective(game, 2)).get(String(id)), undefined);
  }));

for (const [sourceName, viewers] of [['Keeper of the Lens', [0, 1]], ['Control Magic', [1]]]) {
  test(`${sourceName} requests the correct private opening for a sealed creature`, () => {
    const game = new WasmGame();
    try {
      registerCatalogCards(game, ['Mountain', sourceName, 'Omniscience', 'Hooded Hydra']);
      const seats = ['Alice', 'Bob', 'Cara'];
      const deck = Array(60).fill('Hooded Hydra');
      let state = game.startMatch({
        playerNames: seats, startingLife: 20, seed: 1, startingPlayer: 1, openingHandSize: 1,
        decks: seats.map(() => []), publicDecklists: seats.map(() => deck),
        hiddenDeckManifests: seats.map((_, owner) => ({
          owner, deckCount: deck.length, commitmentRoot: 'ziffle:face-' + owner,
          slotCommitments: deck.map((_, slot) => ({slot, commitment: `ziffle:face-${owner}:${slot}`})),
        })),
      });
      for (let i = 0; i < 35 && state.phase !== 'first main phase'; i++) {
        const action = state.decision.actions.find(a =>
          ['keep_opening_hand', 'continue_pregame', 'begin_game', 'pass_priority'].includes(a.action_ref.kind));
        assert.ok(action);
        state = game.dispatch({type: 'priority_action', action_ref: action.action_ref});
      }
      assert.equal(state.phase, 'first main phase');
      const hand = game.getHiddenCardState().objects.find(o => o.zone === 'hand' && o.hiddenCard.owner === 0);
      const id = Number(game.moveHandCardToBattlefieldFaceDown(0, BigInt(hand.id), 0));
      game.addCardToZone(1, 'Omniscience', 'battlefield', true);
      const effect = game.addCardToZone(1, sourceName, 'hand', true);
      state = castWithOmniscience(game, game.uiState(), effect);
      if (sourceName === 'Control Magic') state = target(game, state, id);
      let requests;
      for (let i = 0; i < 6 && state.stack_objects.length; i++) {
        const cmd = {type: 'priority_action', action_ref: {kind: 'pass_priority'}};
        const preview = game.previewCryptoRequirements(cmd);
        state = game.dispatch(cmd);
        if (!state.stack_objects.length) {
          requests = state.crypto_requirements;
          const project = reqs => reqs.map(r => [r.type, r.owner, r.viewer, r.objectId, r.zone]);
          assert.deepEqual(project(preview), project(requests));
        }
      }
      assert.ok(requests);
      const opens = requests.filter(r => r.type.endsWith('_open'));
      assert.deepEqual(opens.map(r => [r.type, r.owner, r.viewer, r.objectId, r.zone]),
        [['private_open', 0, 1, id, 'face_down_permanent']]);
      const view = requests.find(r => r.type === 'private_view_window' && r.owner === 0 && r.viewer === 1);
      assert.ok(view);
      assert.equal(Boolean(opens[0].ownerBlind), !viewers.includes(0));
      assert.equal(Boolean(view.ownerBlind), !viewers.includes(0));
      assert.equal(knownFaceDownNames(perspective(game, 1)).get(String(id)), undefined);
      game.revealHiddenObject({objectId: id, cardName: 'Hooded Hydra',
        slot: opens[0].slot, commitment: opens[0].commitment});
      inspect(game, id, 'Hooded Hydra', 'battlefield', viewers);
      assert.ok(!game.previewCryptoRequirements({type: 'priority_action', action_ref: {kind: 'pass_priority'}})
        .some(r => r.type === 'private_open' && r.objectId === id));
    } finally { game.free(); }
  });
}

test('inspection follows each physical component of a merged permanent', () =>
  setup(['Grizzly Bears', 'Cloudpiercer', 'Ixidron', 'Omniscience', 'Smoke Teller'], game => {
    game.addCardToZone(0, 'Mountain', 'battlefield', true);
    game.addCardToZone(0, 'Omniscience', 'battlefield', true);
    const mutate = game.addCardToZone(0, 'Cloudpiercer', 'hand', true);
    const ixidron = game.addCardToZone(0, 'Ixidron', 'hand', true);
    const bears = game.addCardToZone(0, 'Grizzly Bears', 'hand', true);
    const host = Number(game.moveHandCardToBattlefieldFaceDown(0, bears, 0));
    let state = start(game);
    const cast = state.decision.actions.find(a => Number(a.object_id) === Number(mutate) && /mutate/i.test(a.label));
    state = target(game, game.dispatch({type: 'priority_action', action_ref: cast.action_ref}), host);
    state = passUntil(game, pay(game, state), s => s.decision.kind === 'select_options');
    const top = state.decision.options.find(o => o.description === 'Put the mutating spell on top');
    assert.ok(top);
    state = game.dispatch({type: 'select_options', option_indices: [top.index]});
    const covered = perspective(game, 0).players[0].persistent_look_cards;
    assert.deepEqual(covered.map(c => c.name), ['Grizzly Bears']);
    assert.deepEqual(covered.map(c => c.zone), ['battlefield']);
    assert.ok(!perspective(game, 2).players[0].persistent_look_cards.length);
    const components = viewer => Object.values(game.manabrewView(viewer).inspectableMergedFaces || {}).flat();
    assert.deepEqual(components(0).map(c => c.name), ['Grizzly Bears']);
    assert.deepEqual(components(1), []);
    state = passUntil(game, state, s => s.decision.kind === 'select_options');
    const decline = state.decision.options.find(o => o.description === 'No');
    state = game.dispatch({type: 'select_options', option_indices: [decline.index]});
    state = passUntil(game, state, s => !s.stack_objects.length && s.decision.player === 0);
    state = castWithOmniscience(game, state, ixidron);
    state = passUntil(game, state, s => !s.stack_objects.length);
    const names = ['Cloudpiercer', 'Grizzly Bears'];
    assert.deepEqual(components(0).map(c => c.name).sort(), names);
    assert.deepEqual(state.players[0].persistent_look_cards.map(c => c.name).sort(), names);
    assert.deepEqual(components(2), []);

    const teller = game.addCardToZone(1, 'Smoke Teller', 'battlefield', true);
    game.addCardToZone(1, 'Island', 'battlefield', true);
    game.addCardToZone(1, 'Mountain', 'battlefield', true);
    state = passUntil(game, game.uiState(), s => s.decision.player === 1);
    state = target(game, activate(game, state, teller), host);
    passUntil(game, pay(game, state), s => !s.stack_objects.length);
    const looked = perspective(game, 1).viewed_cards.cards;
    assert.deepEqual(looked.map(c => c.name).sort(), names);
    assert.ok(looked.every(c => c.zone === 'battlefield'));
    assert.deepEqual(components(1).map(c => c.name).sort(), names);
    assert.ok(!perspective(game, 2).viewed_cards);
  }));
