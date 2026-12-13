import assert from 'node:assert/strict';
import test from 'node:test';
import {finishPuzzlePregame, passToFirstMain} from './fixtures/native-game-setup.mjs';
import {WasmGame, registerCatalogCards, castWithOmniscience, passPriority} from './fixtures/rules-audit-game.mjs';
import {filterCryptoRequirementsForCommand} from '../src/hooks/peer-lobby/shared.js';

const chancellor = 'Chancellor of the Tangle';
const caverns = 'Gemstone Caverns';

function start(game, seats, handSize, config = {}) {
  game.startMatch({
    format: 'normal', playerNames: Array.from({length: seats}, (_, i) => 'Player ' + i),
    startingLife: 20, seed: 42, startingPlayer: 0, openingHandSize: handSize,
    decks: Array.from({length: seats}, () => Array(60).fill('Plains')), ...config,
  });
}

function decisionForActor(game) {
  game.setPerspective(game.uiState().decision.player);
  return game.uiState().decision;
}

function act(game, kind, source) {
  const decision = decisionForActor(game);
  const action = decision.actions.find(({action_ref: ref}) =>
    ref.kind === kind && (source === undefined || BigInt(ref.card_id) === source));
  assert.ok(action, `Expected ${kind} for seat ${decision.player}`);
  return game.dispatch({type: 'priority_action', action_ref: action.action_ref});
}

function select(game, count) {
  const decision = decisionForActor(game);
  assert.equal(decision.kind, 'select_objects');
  assert.equal(decision.min, count);
  assert.equal(decision.max, count);
  return game.dispatch({type: 'select_objects', object_ids: decision.candidates.slice(0, count).map(c => c.id)});
}

function checkHand(game, viewer, owner, ids) {
  game.setPerspective(viewer);
  const hand = game.uiState().players[owner];
  assert.deepEqual(hand.hand_cards.map(card => BigInt(card.id)).sort(), [...ids].sort());
  assert.equal(hand.can_view_hand, ids.length > 0);
  for (const id of ids) assert.equal(game.hiddenObjectViewableBy(id, viewer), true);
}

function publicHandNames(game, owner) {
  const zones = game.manabrewPublicState().gameView.zones;
  const hand = zones.find(zone => zone.zone === 'hand' && zone.ownerId === `player-${owner}`);
  return hand.cards.map(card => card.identity.name).sort();
}

test('CR 103.6b keeps every revealed copy in each hand visible through the other opening actions', () => {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, ['Plains', chancellor]);
    start(game, 3, 1);
    const first = game.addCardToHand(0, chancellor);
    const second = game.addCardToHand(0, chancellor);
    const third = game.addCardToHand(1, chancellor);
    for (let i = 0; i < 3; i++) act(game, 'keep_opening_hand');
    act(game, 'use_pregame_action', first);
    checkHand(game, 2, 0, [first]);
    act(game, 'use_pregame_action', second);
    assert.ok(decisionForActor(game).actions.every(a => a.action_ref.kind !== 'use_pregame_action'));
    checkHand(game, 1, 0, [first, second]);
    act(game, 'continue_pregame');
    checkHand(game, 2, 0, [first, second]);
    act(game, 'use_pregame_action', third);
    act(game, 'continue_pregame');
    checkHand(game, 2, 0, [first, second]);
    checkHand(game, 2, 1, [third]);
    assert.deepEqual(publicHandNames(game, 0), [chancellor, chancellor]);
    assert.deepEqual(publicHandNames(game, 1), [chancellor]);
    act(game, 'begin_game');
    checkHand(game, 2, 0, []);
    checkHand(game, 2, 1, []);
    assert.deepEqual(publicHandNames(game, 0), []);
    assert.equal(game.hiddenObjectViewableBy(first, 2), false);
  } finally { game.free(); }
});

test('CR 702.57b keeps a Forecast card public after resolution through the end of upkeep', () => {
  const game = new WasmGame();
  try {
    const pride = 'Pride of the Clouds';
    registerCatalogCards(game, ['Plains', 'Island', 'Mountain', pride]);
    game.resetEmpty(['Alice', 'Bob'], 20, 2);
    const card = game.addCardToHand(0, pride);
    game.addCardToHand(0, 'Plains');
    for (const land of ['Island', 'Plains', 'Plains', 'Plains']) game.addCardToZone(0, land, 'battlefield', true);
    let state = finishPuzzlePregame(game);
    const activate = state.decision.actions.find(a => a.action_ref.kind === 'activate_ability' && BigInt(a.object_id) === card);
    assert.ok(activate);
    const {decision} = game.dispatch({type: 'priority_action', action_ref: activate.action_ref});
    assert.equal(decision.kind, 'mana_payment');
    state = game.dispatch({type: 'mana_payment', response: {
      action: 'confirm', plan_id: decision.plan_id, request_hash: decision.request_hash,
    }});
    assert.equal(state.stack_objects.length, 1);
    checkHand(game, 1, 0, [card]);
    for (let i = 0; i < 4 && state.stack_objects.length; i++) state = passPriority(game);
    assert.equal(state.stack_objects.length, 0);
    assert.equal(state.step, 'upkeep step');
    checkHand(game, 1, 0, [card]);
    assert.deepEqual(publicHandNames(game, 0), [pride]);
    passToFirstMain(game);
    checkHand(game, 1, 0, []);
    assert.equal(game.hiddenObjectViewableBy(card, 1), false);
    assert.deepEqual(publicHandNames(game, 0), []);
  } finally { game.free(); }
});

test('an opposing seat cannot count or identify unannounced Serum Powder or Chancellor actions', () => {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, ['Plains', 'Serum Powder', chancellor]);
    start(game, 2, 2);
    game.addCardToHand(0, 'Serum Powder');
    game.addCardToHand(0, chancellor);
    for (const atOpening of [false, true]) {
      if (atOpening) for (let i = 0; i < 2; i++) act(game, 'keep_opening_hand');
      assert.ok(decisionForActor(game).actions.some(a => a.action_ref.kind === 'use_pregame_action'));
      game.setPerspective(1);
      assert.ok(game.uiState().decision.actions.every(a => a.action_ref.kind !== 'use_pregame_action'));
    }
  } finally { game.free(); }
});

for (const others of [0, 1, 2]) {
  test(`Gemstone Caverns enters with ${others} other opening-hand cards and exiles as many as required`, () => {
    const game = new WasmGame();
    try {
      registerCatalogCards(game, ['Plains', caverns, chancellor]);
      start(game, 2, 0);
      const firstPlayerLand = game.addCardToHand(0, caverns);
      const land = game.addCardToHand(1, caverns);
      const companionCards = Array.from({length: others}, () => game.addCardToHand(1, chancellor));
      for (let i = 0; i < 2; i++) act(game, 'keep_opening_hand');
      assert.ok(decisionForActor(game).actions.every(a => BigInt(a.action_ref.card_id ?? 0) !== firstPlayerLand));
      act(game, 'continue_pregame');
      if (others) act(game, 'use_pregame_action', companionCards[0]);
      let state = act(game, 'use_pregame_action', land);
      assert.ok(state.players[1].battlefield.find(card => card.name === caverns).counters
        .some(counter => counter.kind.toLowerCase() === 'luck' && counter.amount === 1));
      if (others) {
        const choice = decisionForActor(game);
        assert.equal(choice.min, 1);
        assert.equal(choice.max, 1);
        state = game.dispatch({type: 'select_objects', object_ids: [Number(companionCards[0])]});
        assert.ok(state.players[1].exile_cards.some(card => card.name === chancellor));
        checkHand(game, 0, 1, []);
      }
      assert.equal(state.players[1].hand_size, Math.max(0, others - 1));
      assert.ok(state.decision.actions.some(a => a.action_ref.kind === 'begin_game'));
    } finally { game.free(); }
  });
}

test('CR 103.5 waits for every player to choose and order their cards before simultaneously bottoming', () => {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, ['Plains']);
    start(game, 2, 3);
    for (const count of [1, 2]) {
      for (let i = 0; i < 2; i++) act(game, 'take_mulligan');
      for (const seat of [0, 1]) {
        assert.equal(game.uiState().decision.player, seat);
        assert.deepEqual(game.uiState().players.map(p => p.hand_size), [3, 3]);
        select(game, count);
        if (count === 2) {
          assert.equal(decisionForActor(game).kind, 'select_options');
          assert.deepEqual(game.uiState().players.map(p => p.hand_size), [3, 3]);
          game.dispatch({type: 'select_options', option_indices: [1, 0]});
        }
      }
      assert.deepEqual(game.uiState().players.map(p => p.hand_size), [3 - count, 3 - count]);
    }
  } finally { game.free(); }
});

for (const mulliganers of [[], [0], [0, 1]]) {
  test(`CR 103.5 preserves ${mulliganers.length} actual peer shuffles on the final keep`, () => {
    const game = new WasmGame();
    try {
      registerCatalogCards(game, ['Plains']);
      start(game, 3, 7);
      for (let seat = 0; seat < 3; seat++) {
        const kind = mulliganers.includes(seat) ? 'take_mulligan' : 'keep_opening_hand';
        decisionForActor(game);
        const before = game.uiState();
        const command = {type: 'priority_action', action_ref: {kind}};
        const after = game.dispatch(command);
        const shuffles = filterCryptoRequirementsForCommand(command, before, after.crypto_requirements)
          .filter(requirement => requirement.type === 'verifiable_shuffle');
        assert.deepEqual(shuffles.map(requirement => requirement.owner).sort(), seat === 2 ? mulliganers : []);
      }
    } finally { game.free(); }
  });
}

test('CR 805.3a and 103.6c let a team choose a different order for mulligans and opening-hand actions', () => {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, ['Plains', chancellor]);
    start(game, 4, 1, {format: 'two_headed_giant', teams: [[0, 1], [2, 3]]});
    const first = game.uiState().decision.player;
    const teammate = first ^ 1;
    const team = Math.floor(first / 2);
    const change = decisionForActor(game).actions.find(a => a.action_ref.kind === 'choose_pregame_teammate'
      && a.action_ref.player === teammate);
    assert.ok(change, 'the team can change its order through a normal game command');
    game.dispatch({type: 'priority_action', action_ref: change.action_ref});
    assert.equal(game.uiState().decision.player, teammate);
    const card = game.addCardToHand(first, chancellor);
    for (let i = 0; i < 4; i++) act(game, 'keep_opening_hand');
    // A choice in one declaration round does not bind the later opening actions.
    assert.equal(game.uiState().decision.player, first);
    act(game, 'use_pregame_action', card);
    game.setSharedTeamMemberOrder(team, [teammate, first]);
    assert.equal(game.uiState().decision.player, first, 'a reveal and the rest of that player’s actions stay together');
    act(game, 'continue_pregame');
    assert.equal(game.uiState().decision.player, teammate);
  } finally { game.free(); }
});

test('CR 807.4b permits Gemstone Caverns for Grand Melee’s second turn-marker holder', () => {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, ['Plains', caverns]);
    start(game, 10, 1, {format: 'grand_melee'});
    const markers = game.uiState().grand_melee.markers;
    const first = markers.find(marker => marker.number === 1).holder;
    const second = markers.find(marker => marker.number === 2).holder;
    game.addCardToHand(first, caverns);
    const land = game.addCardToHand(second, caverns);
    for (let i = 0; i < 10; i++) act(game, 'keep_opening_hand');
    assert.equal(game.uiState().decision.player, first);
    assert.ok(decisionForActor(game).actions.every(a => a.action_ref.kind !== 'use_pregame_action'));
    for (let i = 0; i < 10 && game.uiState().decision.player !== second; i++) act(game, 'continue_pregame');
    assert.equal(game.uiState().decision.player, second);
    act(game, 'use_pregame_action', land);
    select(game, 1);
    assert.ok(game.uiState().players[second].battlefield.some(c => c.name === caverns));
  } finally { game.free(); }
});

test('CR 805.6 lets teammates choose independent orders for redrawing and bottoming cards', () => {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, ['Plains']);
    start(game, 4, 4, {format: 'two_headed_giant', teams: [[0, 1], [2, 3]]});
    const first = game.uiState().decision.player;
    const teammate = first ^ 1;
    const team = Math.floor(first / 2);
    function chooseSeat(seat) {
      const decision = decisionForActor(game);
      assert.equal(decision.kind, 'select_options');
      const choice = decision.options.find(option => option.description === 'Player ' + seat);
      assert.ok(choice);
      return game.dispatch({type: 'select_options', option_indices: [choice.index]});
    }
    for (let i = 0; i < 4; i++) act(game, i < 2 ? 'take_mulligan' : 'keep_opening_hand');
    assert.equal(game.uiState().players[first].hand_size, 0);
    assert.equal(game.uiState().players[teammate].hand_size, 0);
    assert.equal(decisionForActor(game).options.length, 2);
    assert.throws(() => game.dispatch({type: 'select_options', option_indices: [2]}));
    assert.equal(game.uiState().players[first].hand_size, 0);
    let state = chooseSeat(teammate);
    const redraws = state.zone_transitions.filter(move => move.from_zone.toLowerCase() === 'library'
      && move.to_zone.toLowerCase() === 'hand').slice(-8);
    assert.deepEqual(redraws.map(move => move.owner), [...Array(4).fill(teammate), ...Array(4).fill(first)]);
    for (const count of [1, 2]) {
      for (let i = 0; i < 2; i++) act(game, 'take_mulligan');
      state = chooseSeat(first);
      assert.equal(state.players[first].hand_size, 4);
      assert.equal(state.players[teammate].hand_size, 4);
      chooseSeat(teammate);
      assert.equal(game.uiState().decision.player, teammate);
      select(game, count);
      if (count === 2) {
        game.setSharedTeamMemberOrder(team, [first, teammate]);
        assert.equal(game.uiState().decision.player, teammate, 'the selected cards stay with their owner for ordering');
        game.dispatch({type: 'select_options', option_indices: [0, 1]});
      }
      assert.equal(game.uiState().decision.player, first);
      select(game, count);
      if (count === 2) game.dispatch({type: 'select_options', option_indices: [1, 0]});
      assert.equal(game.uiState().players[first].hand_size, 4 - count);
      assert.equal(game.uiState().players[teammate].hand_size, 4 - count);
    }
  } finally { game.free(); }
});

for (const handSize of [0, 1]) {
  test(handSize ? 'Manabrew offers Serum Powder alongside keep and mulligan' : 'Manabrew can keep a zero-card opening hand', () => {
    const game = new WasmGame();
    try {
      registerCatalogCards(game, ['Plains', 'Serum Powder']);
      start(game, 2, handSize);
      if (handSize) game.addCardToHand(0, 'Serum Powder');
      game.manabrewAttach('opening-hands', Uint8Array.from([0, 1]), false);
      assert.equal(game.manabrewView(1).prompt, undefined);
      const {prompt, error} = game.manabrewView(0);
      assert.ok(!error, JSON.stringify(error));
      assert.equal(prompt.input.type, 'chooseFromSelection');
      const options = prompt.input.options.map(o => o.label);
      assert.deepEqual(options, handSize ? ['Keep hand', 'Mulligan', 'Use Serum Powder'] : ['Keep hand']);
      const response = game.manabrewRespond(0, prompt.promptId, {type: 'chooseFromSelection',
        output: {type: 'selectionDecision', chosenIndices: [options.length - 1]}});
      assert.ok(!response.error, JSON.stringify(response.error));
      const state = game.uiState();
      assert.equal(state.decision.player, handSize ? 0 : 1);
      if (handSize) {
        assert.equal(state.players[0].hand_size, 2);
        assert.equal(state.players[0].exile_cards.length, 2);
        assert.equal(game.manabrewView(0).prompt.input.type, 'mulligan');
      }
    } finally { game.free(); }
  });
}

function nontraditionalDeck(game, type, size) {
  return Array.from({length: size}, (_, i) => {
    const name = `Opening Hand ${type} ${i}`;
    game.createCustomCard({
      draft: {faces: [{name, cardTypes: [type], oracleText: ''}]},
      playerIndex: 0, zoneName: 'hand', skipTriggers: true,
    });
    return name;
  });
}

for (const seats of [2, 3]) {
  for (const format of ['archenemy', 'archenemy_commander', 'supervillain_rumble']) {
    if (seats === 2 && format === 'supervillain_rumble') continue;
    test(`CR 103.5c counts the first mulligan in ${seats}-seat ${format} correctly`, () => {
      const game = new WasmGame();
      try {
        const commander = 'Isamaru, Hound of Konda';
        const commanderGame = format === 'archenemy_commander';
        registerCatalogCards(game, commanderGame ? ['Plains', commander] : ['Plains']);
        const schemes = nontraditionalDeck(game, 'Scheme', 10);
        const deck = commanderGame ? schemes : schemes.flatMap(name => [name, name]);
        const setup = {format, schemeDecks: Array.from({length: seats}, (_, i) =>
          i === 0 || format === 'supervillain_rumble' ? deck : [])};
        if (commanderGame) {
          setup.decks = Array.from({length: seats}, () => Array(99).fill('Plains'));
          setup.commanders = Array.from({length: seats}, () => [commander]);
        }
        start(game, seats, 7, setup);
        const mulliganer = game.uiState().decision.player;
        act(game, 'take_mulligan');
        for (let i = 1; i < seats; i++) act(game, 'keep_opening_hand');
        if (seats === 2) select(game, 1);
        assert.equal(game.uiState().decision.player, mulliganer);
        assert.equal(game.uiState().players[mulliganer].hand_size, seats === 2 ? 6 : 7);
        act(game, 'keep_opening_hand');
      } finally { game.free(); }
    });
  }
}

test('CR 800.1 and 904.12a require a multiplayer table for Supervillain Rumble', () => {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, ['Plains']);
    const deck = nontraditionalDeck(game, 'Scheme', 10).flatMap(name => [name, name]);
    assert.throws(() => start(game, 2, 7, {format: 'supervillain_rumble', schemeDecks: [deck, deck]}),
      /at least three players/i);
  } finally { game.free(); }
});

test('CR 901.5 publishes the starting plane after every opening hand action', () => {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, ['Plains']);
    const deck = nontraditionalDeck(game, 'Plane', 10).map(name => ({name}));
    start(game, 2, 7, {format: 'planechase', planarDecks: [deck, deck]});
    for (const step of ['keep_opening_hand', 'keep_opening_hand', 'continue_pregame', 'begin_game']) {
      assert.deepEqual(game.uiState().planechase.face_up, []);
      assert.deepEqual(game.manabrewPublicState().gameView.activePlaneNames, []);
      act(game, step);
    }
    const names = game.uiState().planechase.face_up.map(card => card.name);
    assert.equal(names.length, 1);
    assert.deepEqual(game.manabrewPublicState().gameView.activePlaneNames, names);
  } finally { game.free(); }
});

test('a mulligan with a depleted library bottoms every available card and can finish', () => {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, ['Plains', 'Serum Powder']);
    start(game, 2, 60, {decks: [
      [...Array(59).fill('Plains'), 'Serum Powder'], Array(60).fill('Plains'),
    ]});
    act(game, 'take_mulligan');
    act(game, 'keep_opening_hand');
    const firstBottom = decisionForActor(game).candidates.find(c => c.name === 'Plains');
    game.dispatch({type: 'select_objects', object_ids: [firstBottom.id]});
    act(game, 'use_pregame_action');
    assert.equal(game.uiState().players[0].hand_size, 1);
    act(game, 'take_mulligan');
    select(game, 1);
    assert.equal(game.uiState().players[0].hand_size, 0);
    assert.deepEqual(decisionForActor(game).actions.map(a => a.action_ref.kind), ['keep_opening_hand']);
    act(game, 'keep_opening_hand');
    act(game, 'continue_pregame');
    act(game, 'begin_game');
    assert.equal(game.uiState().game_over?.player, 1, 'the failed draw loses the game at the first SBA check');
  } finally { game.free(); }
});

for (const spelling of ["doesn't", 'doesn’t']) {
  test(`Shahrazad (${spelling}) conceals the subgame’s starting plane throughout the new pregame`, () => {
    const game = new WasmGame();
    try {
      registerCatalogCards(game, ['Plains', 'Omniscience']);
      const deck = nontraditionalDeck(game, 'Plane', 10).map(name => ({name}));
      start(game, 2, 7, {format: 'planechase', planarDecks: [deck, deck]});
      game.addCardToZone(0, 'Omniscience', 'battlefield', true);
      const spell = game.createCustomCard({
        draft: {faces: [{name: 'Shahrazad', cardTypes: ['Sorcery'], manaCost: '{W}{W}',
          oracleText: `Players play a Magic subgame, using their libraries as their decks. Each player who ${spelling} win the subgame loses half their life, rounded up.`}]},
        playerIndex: 0, zoneName: 'hand', skipTriggers: true,
      });
      for (const kind of ['keep_opening_hand', 'keep_opening_hand', 'continue_pregame', 'begin_game']) act(game, kind);
      const parentPlane = game.uiState().planechase.face_up[0].stable_id;
      let state = castWithOmniscience(game, passToFirstMain(game), spell);
      for (let i = 0; i < 8 && state.decision?.actions?.some(a => a.action_ref.kind === 'pass_priority'); i++) {
        state = passPriority(game);
      }
      for (const kind of ['keep_opening_hand', 'keep_opening_hand', 'continue_pregame', 'begin_game']) {
        assert.deepEqual(game.uiState().planechase.face_up, []);
        act(game, kind);
      }
      const [childPlane] = game.uiState().planechase.face_up;
      assert.ok(childPlane);
      assert.notEqual(childPlane.stable_id, parentPlane);
    } finally { game.free(); }
  });
}

test('CR 121.2c deals opening hands starting with the chosen player', () => {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, ['Plains']);
    start(game, 3, 2, {startingPlayer: 2});
    const draws = game.uiState().zone_transitions.filter(move =>
      move.from_zone.toLowerCase() === 'library' && move.to_zone.toLowerCase() === 'hand');
    assert.deepEqual(draws.map(move => move.owner), [2, 2, 0, 0, 1, 1]);
  } finally { game.free(); }
});
