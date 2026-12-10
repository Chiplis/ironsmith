import assert from 'node:assert/strict';
import test from 'node:test';
import {finishPuzzlePregame, passToFirstMain} from './fixtures/native-game-setup.mjs';
import {WasmGame, castWithOmniscience, passPriority, register} from './fixtures/rules-audit-game.mjs';

test('Burning Chains wins only when the opponent chosen during transformation loses', async () => {
  const game = new WasmGame();
  try {
    const front = 'Zenos yae Galvus';
    const back = 'Shinryu, Transcendent Rival';
    await register(game, [front, back, 'Grizzly Bears', 'Lightning Bolt', 'Omniscience', 'Mountain']);
    game.resetEmpty(['Alice', 'Bob', 'Carol', 'Dan'], 20, 5);
    game.addCardToZone(0, 'Omniscience', 'battlefield', true);
    const bears = game.addCardToZone(1, 'Grizzly Bears', 'battlefield', true);
    const zenos = game.addCardToZone(0, front, 'hand', true);
    const bolts = Array.from({length: 3}, () => game.addCardToZone(0, 'Lightning Bolt', 'hand', true));
    game.addLifeDelta(1, -17);
    game.addLifeDelta(2, -17);
    finishPuzzlePregame(game, {players: 4});
    let state = passToFirstMain(game);
    let choseBob = false;

    function resolve(id, target) {
      state = castWithOmniscience(game, state, id);
      for (let i = 0; i < 40 && !state.game_over; i++) {
        const decision = state.decision;
        if (decision.kind === 'priority') {
          if (!state.stack_objects.length) return;
          state = passPriority(game);
        } else if (decision.kind === 'targets') {
          const selected = decision.requirements[0].legal_targets.find(target);
          assert.ok(selected, decision.context);
          state = game.dispatch({type: 'select_targets', targets: [selected]});
        } else if (decision.kind === 'select_objects') {
          assert.ok(decision.candidates.some(card => card.legal && Number(card.id) === Number(bears)));
          state = game.dispatch({type: 'select_objects', object_ids: [Number(bears)]});
        } else {
          assert.equal(decision.source_name, back);
          const bob = decision.options.find(option => option.description === 'Bob' && option.legal);
          assert.ok(bob);
          state = game.dispatch({type: 'select_options', option_indices: [bob.index]});
          choseBob = true;
        }
      }
      assert.ok(state.game_over, 'The spell and its triggers should finish resolving');
    }

    resolve(zenos);
    resolve(bolts[0], t => t.kind === 'object' && Number(t.object) === Number(bears));
    assert.ok(choseBob);
    assert.ok(state.players[0].battlefield.some(card => card.name === back));
    resolve(bolts[1], t => t.kind === 'player' && t.player === 2);
    assert.equal(state.players[2].life, 0);
    assert.ok(!state.game_over, 'Carol losing leaves Alice, Bob, and Dan in the game');
    resolve(bolts[2], t => t.kind === 'player' && t.player === 1);
    assert.equal(state.game_over?.player, 0, 'Alice wins while Dan is still in the game');
  } finally {
    game.free();
  }
});

test('Treasure Nabber watches who tapped Victory Chimes even when the other player receives its mana', async () => {
  const game = new WasmGame();
  try {
    await register(game, ['Treasure Nabber', 'Victory Chimes', 'Mountain']);
    for (const nabberController of [0, 1]) {
      game.resetEmpty(['Alice', 'Bob'], 20, 4);
      const chimes = game.addCardToZone(0, 'Victory Chimes', 'battlefield', true);
      game.addCardToZone(nabberController, 'Treasure Nabber', 'battlefield', true);
      finishPuzzlePregame(game);
      let state = passToFirstMain(game);
      const tap = state.decision.actions.find(a => a.kind === 'activate_mana_ability' && Number(a.object_id) === Number(chimes));
      assert.ok(tap);
      state = game.dispatch({type: 'priority_action', action_ref: tap.action_ref});
      const bob = state.decision.options.find(option => option.description === 'Bob');
      assert.ok(bob);
      state = game.dispatch({type: 'select_options', option_indices: [bob.index]});
      assert.equal(state.players[1].mana_pool.colorless, 1, 'Bob receives the mana');
      assert.equal(state.stack_objects.filter(entry => entry.name === 'Treasure Nabber').length, nabberController,
        'Only an opponent of the player who tapped the artifact triggers');
      for (let i = 0; state.stack_objects.length && i < 6; i++) state = passPriority(game);
      assert.ok(state.players[nabberController].battlefield.some(card => card.name === 'Victory Chimes'));
    }
  } finally {
    game.free();
  }
});

test('Curse of Vengeance remembers the enchanted player as they leave the game', async () => {
  const game = new WasmGame();
  try {
    const curse = 'Curse of Vengeance';
    await register(game, [curse, 'Mountain', 'Omniscience', 'Lightning Bolt']);
    game.resetEmpty(['Alice', 'Bob', 'Carol'], 20, 7);
    game.addCardToZone(0, 'Omniscience', 'battlefield', true);
    const aura = game.addCardToZone(0, curse, 'hand', true);
    const bolt = game.addCardToZone(0, 'Lightning Bolt', 'hand', true);
    game.addLifeDelta(1, -17);
    finishPuzzlePregame(game, {players: 3});
    let state = passToFirstMain(game);
    function castAtBob(id) {
      state = castWithOmniscience(game, state, id);
      assert.equal(state.decision.kind, 'targets');
      const bob = state.decision.requirements[0].legal_targets.find(t => t.kind === 'player' && t.player === 1);
      assert.ok(bob);
      state = game.dispatch({type: 'select_targets', targets: [bob]});
      for (let i = 0; state.stack_objects.length && i < 20; i++) state = passPriority(game);
      assert.equal(state.stack_objects.length, 0);
    }
    castAtBob(aura);
    const permanent = state.players[0].battlefield.find(card => card.name === curse);
    assert.ok(permanent);
    game.addObjectCountersForSetup(BigInt(permanent.id), 'spite', 2);
    state = game.uiState();
    assert.deepEqual(state.players[0].battlefield.find(card => card.name === curse).counters,
      [{kind: 'spite', amount: 2}]);
    const before = state.players[0].library_size;
    castAtBob(bolt);
    assert.equal(state.players[1].life, 0);
    assert.equal(state.players[0].life, 22);
    assert.equal(before - state.players[0].library_size, 2);
  } finally {
    game.free();
  }
});
