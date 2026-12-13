import assert from 'node:assert/strict';
import test from 'node:test';
import {WasmGame, castWithOmniscience, passPriority, registerCatalogCards} from './fixtures/rules-audit-game.mjs';
import {add, phaseOut} from './fixtures/combat-rules.mjs';
import {finishPuzzlePregame, passToFirstMain} from './fixtures/native-game-setup.mjs';

function sharedGame(game, order) {
  game.resetEmpty(['Alice', 'Carol', 'Bob', 'Dan'], 20, 5);
  game.setTeams([[0, 1], [2, 3]]);
  game.setSharedTeamTurns(true);
  game.setSharedTeamMemberOrder(0, order);
  game.setAutoCleanupDiscard(false);
}

function firstMain(game, players = 4) {
  const start = finishPuzzlePregame(game, {players});
  return passToFirstMain(game, {seat: start.active_player});
}

function fillHand(game, seat, size, cardName) {
  while (game.uiState().players[seat].hand_size < size) add(game, seat, cardName, 'hand');
}

function advance(game, state, until) {
  for (let i = 0; i < 120; i++) {
    if (until(state)) return state;
    const d = state.decision;
    if (d.kind === 'priority') state = passPriority(game);
    else if (['attackers', 'blockers'].includes(d.kind)) {
      state = game.dispatch({type: 'declare_' + d.kind, declarations: []});
    } else if (d.choice_kind === 'order' || d.choice_kind === 'trigger_order') {
      state = game.dispatch({type: 'select_options', option_indices: d.options.map(o => o.index)});
    } else assert.fail(JSON.stringify(d));
  }
  assert.fail('did not reach expected turn decision');
}
const isDiscard = s => s.decision.kind === 'select_objects' && s.decision.reason === 'Discard';
const sizes = state => state.players.map(p => [p.hand_size, p.graveyard_size]);
const pick = (game, state, name) => {
  game.setPerspective(state.decision.player);
  const d = game.uiState().decision;
  const ids = d.candidates.filter(card => card.name === name).slice(0, d.min).map(card => card.id);
  assert.equal(ids.length, d.min);
  return game.dispatch({type: 'select_objects', object_ids: ids});
};

for (const order of [[0, 1], [1, 0]]) {
  for (const replacement of [false, true]) {
    test('shared cleanup keeps both selections private until everyone commits, in order ' +
      order.join(', ') + (replacement ? ' with Rest in Peace' : ' with normal discards'), () => {
      const game = new WasmGame();
      try {
        registerCatalogCards(game, ['Mountain', 'Island', 'Swamp', 'Rest in Peace']);
        sharedGame(game, order);
        if (replacement) game.addCardToZone(2, 'Rest in Peace', 'battlefield', true);
        let state = firstMain(game);
        const cards = ['Island', 'Swamp'];
        for (const player of [0, 1, 2]) {
          fillHand(game, player, 9, cards[player] ?? 'Mountain');
        }
        state = advance(game, game.uiState(), isDiscard);
        for (const player of order) {
          assert.equal(state.decision.player, player);
          assert.equal(state.decision.min, 2);
          assert.deepEqual(sizes(state), [[9, 0], [9, 0], [9, 0], [0, 0]]);
          assert.equal(state.decision.reveal_policy, 'none', 'choosing a card does not publicly open it yet');
          assert.ok(state.decision.candidates.every(c => c.reveal_policy === 'none'));
          state = pick(game, state, cards[player]);
        }
        state = advance(game, state, s => s.turn_number === 2);
        for (const player of order) {
          assert.equal(state.players[player].hand_size, 7);
          assert.equal(state.players[player].graveyard_size, replacement ? 0 : 2);
          assert.equal(state.players[player].exile_cards.length, replacement ? 2 : 0);
        }
        assert.equal(state.players[2].graveyard_size, 0);
      } finally { game.free(); }
    });
  }
}

for (const creature of ['Horned Turtle', 'Ancient Adamantoise']) {
  for (const phased of [false, true]) {
    test(creature + (phased ? ' phased out' : ' phased in') + ' loses or retains marked damage at cleanup', () => {
      const game = new WasmGame();
      try {
        registerCatalogCards(game, ['Mountain', 'Omniscience', 'Pyroclasm', 'Reality Ripple', creature]);
        game.resetEmpty(['Alice', 'Bob'], 20, 5);
        add(game, 0, 'Omniscience');
        const target = add(game, 0, creature);
        const damage = add(game, 0, 'Pyroclasm', 'hand');
        const ripple = add(game, 0, 'Reality Ripple', 'hand');
        let state = castWithOmniscience(game, firstMain(game, 2), damage);
        state = advance(game, state, s => s.stack_objects.length === 0);
        const object = () => game.exportPublicAuditCheckpoint().objects.find(o => Number(o.id) === target);
        assert.equal(object().damageMarked, 2, 'damage before cleanup');
        if (phased) state = phaseOut(game, state, ripple, target, 0);
        state = advance(game, state, s => s.turn_number === 2);
        assert.equal(object().phasedOut, phased);
        assert.equal(object().damageMarked, creature === 'Ancient Adamantoise' && !phased ? 2 : 0);
      } finally { game.free(); }
    });
  }
}

for (const order of [[0, 1], [1, 0]]) {
  test('Rielle triggers for each teammate and forces a second shared cleanup, order ' + order.join(', '), () => {
    const game = new WasmGame();
    try {
      const rielle = 'Rielle, the Everwise';
      registerCatalogCards(game, ['Mountain', 'Island', 'Swamp', rielle]);
      sharedGame(game, order);
      for (const player of order) add(game, player, rielle);
      let state = firstMain(game);
      const cards = ['Island', 'Swamp'];
      for (const player of order) {
        fillHand(game, player, 9, cards[player]);
      }
      for (const round of [0, 1]) {
        state = advance(game, game.uiState(), isDiscard);
        for (const player of order) {
          assert.equal(state.decision.player, player);
          assert.deepEqual(sizes(state).slice(0, 2), [[9, 2 * round], [9, 2 * round]]);
          state = pick(game, state, cards[player]);
        }
        if (round === 0) {
          state = advance(game, state, s => s.decision.kind === 'priority');
          assert.match(state.step, /cleanup/i);
          assert.deepEqual(state.stack_objects.map(o => o.name), [rielle, rielle]);
          assert.deepEqual(state.stack_objects.map(o => o.controller).sort(), [0, 1]);
        }
      }
      state = advance(game, state, s => s.turn_number === 2);
      assert.deepEqual(sizes(state).slice(0, 2), [[7, 4], [7, 4]]);
    } finally { game.free(); }
  });
}

for (const order of [[0, 1], [1, 0]]) {
  test('both teammates choose their cards before either chooses a replacement, order ' + order.join(', '), () => {
    const game = new WasmGame();
    try {
      const colossus = 'Blightsteel Colossus';
      const rest = 'Rest in Peace';
      registerCatalogCards(game, ['Mountain', colossus, rest]);
      sharedGame(game, order);
      add(game, 2, rest);
      let state = firstMain(game);
      for (const player of order) {
        fillHand(game, player, 7, 'Mountain');
        add(game, player, colossus, 'hand');
      }
      const libraries = state.players.map(p => p.library_size);
      state = advance(game, game.uiState(), isDiscard);
      for (const player of order) {
        assert.ok(isDiscard(state));
        assert.equal(state.decision.player, player);
        state = pick(game, state, colossus);
      }
      for (const player of order) {
        game.setPerspective(player);
        state = game.uiState();
        assert.equal(state.decision.choice_kind, 'replacement_effect');
        assert.equal(state.decision.player, player);
        assert.deepEqual(sizes(state).slice(0, 2), [[8, 0], [8, 0]]);
        assert.deepEqual(state.players.slice(0, 2).map(p => p.exile_cards.length), [0, 0]);
        const choice = state.decision.options.find(o => o.description === (player === 0 ? rest : colossus));
        assert.ok(choice, JSON.stringify(state.decision.options));
        state = game.dispatch({type: 'select_options', option_indices: [choice.index]});
      }
      state = advance(game, state, s => s.turn_number === 2);
      assert.deepEqual(sizes(state).slice(0, 2), [[7, 0], [7, 0]]);
      assert.deepEqual(state.players[0].exile_cards.map(o => o.name), [colossus]);
      assert.equal(state.players[0].library_size, libraries[0]);
      assert.equal(state.players[1].exile_cards.length, 0);
      assert.equal(state.players[1].library_size, libraries[1] + 1);
    } finally { game.free(); }
  });
}

test('cleanup is game-rule caused for each teammate even under Tamiyo and Obstinate Baloth', () => {
  const game = new WasmGame();
  try {
    const baloth = 'Obstinate Baloth';
    const tamiyo = 'Tamiyo, Collector of Tales';
    registerCatalogCards(game, ['Mountain', baloth, tamiyo]);
    sharedGame(game, [0, 1]);
    for (const seat of [0, 1]) add(game, seat, tamiyo);
    let state = firstMain(game);
    for (const seat of [0, 1]) {
      fillHand(game, seat, 7, 'Mountain');
      add(game, seat, baloth, 'hand');
    }
    state = advance(game, game.uiState(), isDiscard);
    for (const seat of [0, 1]) {
      assert.equal(state.decision.player, seat);
      state = pick(game, state, baloth);
    }
    state = advance(game, state, s => s.turn_number === 2);
    for (const seat of [0, 1]) {
      assert.equal(state.players[seat].life, 20);
      assert.deepEqual(state.players[seat].graveyard_cards.map(o => o.name), [baloth]);
    }
  } finally { game.free(); }
});

for (const towerOwner of [0, 1]) {
  test('Reliquary Tower exempts only its controller on a shared turn, seat ' + towerOwner, () => {
    const game = new WasmGame();
    try {
      registerCatalogCards(game, ['Mountain', 'Reliquary Tower']);
      sharedGame(game, [0, 1]);
      add(game, towerOwner, 'Reliquary Tower');
      firstMain(game);
      for (const seat of [0, 1]) fillHand(game, seat, 8, 'Mountain');
      let state = advance(game, game.uiState(), isDiscard);
      const discarder = 1 - towerOwner;
      assert.equal(state.decision.player, discarder);
      assert.equal(state.decision.min, 1);
      state = pick(game, state, 'Mountain');
      state = advance(game, state, s => s.turn_number === 2);
      assert.equal(state.players[towerOwner].hand_size, 8);
      assert.equal(state.players[towerOwner].graveyard_size, 0);
      assert.equal(state.players[discarder].hand_size, 7);
      assert.equal(state.players[discarder].graveyard_size, 1);
    } finally { game.free(); }
  });
}
