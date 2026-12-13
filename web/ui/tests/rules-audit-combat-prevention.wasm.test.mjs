import assert from 'node:assert/strict';
import test from 'node:test';
import {WasmGame, castWithOmniscience, passPriority, registerCatalogCards} from './fixtures/rules-audit-game.mjs';
import {add, attack, block, player} from './fixtures/combat-rules.mjs';
import {finishPuzzlePregame, passToFirstMain} from './fixtures/native-game-setup.mjs';

const ria = 'Ria Ivor, Bane of Bladehold';
function until(game, state, predicate) {
  for (let i = 0; i < 100; i++) {
    if (predicate(state)) return state;
    if (state.decision.kind === 'blockers' && !state.decision.blocker_options?.length) {
      state = block(game, []);
      continue;
    }
    assert.equal(state.decision.kind, 'priority', JSON.stringify(state.decision));
    state = passPriority(game);
  }
  assert.fail('turn did not reach expected decision');
}

for (const attackFirst of [false, true]) {
  for (const protectAgain of [false, true]) {
    test('Ria Ivor across two combats, first attack=' + attackFirst + ', renew protection=' + protectAgain, () => {
      const game = new WasmGame();
      try {
        registerCatalogCards(game, ['Mountain', 'Omniscience', 'Fervor', 'Grizzly Bears', 'Deadly Insect', 'Relentless Assault', ria]);
        game.resetEmpty(['Alice', 'Bob'], 20, 5);
        add(game, 0, 'Fervor');
        add(game, 0, 'Omniscience');
        const knight = add(game, 0, ria);
        const bears = add(game, 0, 'Grizzly Bears');
        const assault = add(game, 0, 'Relentless Assault', 'hand');
        add(game, 1, 'Deadly Insect');
        finishPuzzlePregame(game);
        let state = passToFirstMain(game);
        for (let combat = 1; combat <= 2; combat++) {
          state = until(game, state, s => s.decision.kind === 'targets');
          assert.equal(state.decision.requirements.length, 1);
          assert.ok(!state.decision.requirements[0].legal_targets.some(target => target.name === 'Deadly Insect'));
          state = game.dispatch({type: 'select_targets', targets: [{kind: 'object',
            object: combat === 1 || protectAgain ? bears : knight}]});
          state = until(game, state, s => s.decision.kind === 'attackers');
          const attacking = combat === 2 || attackFirst;
          state = attack(game, attacking ? [[bears, player(1)]] : []);
          if (attacking) {
            state = until(game, state, s => s.decision.kind === 'blockers');
            state = block(game, []);
          }
          state = until(game, state, s => /main/i.test(s.phase));
          if (combat === 1) {
            assert.equal(state.players[1].life, 20);
            state = castWithOmniscience(game, state, assault);
          }
        }
        assert.equal(state.players[1].life, protectAgain ? 20 : 18, 'second combat damage');
        const mites = state.players[0].battlefield.filter(row => /mite/i.test(row.name));
        assert.equal(mites.reduce((total, row) => total + row.count, 0),
          2 * (Number(attackFirst) + Number(protectAgain)));
      } finally { game.free(); }
    });
  }
}

for (const attackFirst of [false, true]) {
  test('Awe Strike targets its damage source and prevents the first hit this turn, first attack=' + attackFirst, () => {
    const game = new WasmGame();
    try {
      registerCatalogCards(game, ['Mountain', 'Omniscience', 'Fervor', 'Grizzly Bears',
        'Deadly Insect', 'Awe Strike', 'Relentless Assault']);
      game.resetEmpty(['Alice', 'Bob'], 20, 5);
      add(game, 0, 'Fervor');
      add(game, 0, 'Omniscience');
      add(game, 1, 'Deadly Insect');
      const bears = add(game, 0, 'Grizzly Bears');
      const awe = add(game, 0, 'Awe Strike', 'hand');
      const assault = add(game, 0, 'Relentless Assault', 'hand');
      finishPuzzlePregame(game);
      let state = castWithOmniscience(game, passToFirstMain(game), awe);
      assert.equal(state.decision.kind, 'targets');
      assert.equal(state.decision.requirements.length, 1);
      assert.ok(!state.decision.requirements[0].legal_targets.some(target => target.name === 'Deadly Insect'));
      state = game.dispatch({type: 'select_targets', targets: [{kind: 'object', object: bears}]});
      for (let combat = 1; combat <= 2; combat++) {
        state = until(game, state, s => s.decision.kind === 'attackers');
        const attacking = combat === 2 || attackFirst;
        state = attack(game, attacking ? [[bears, player(1)]] : []);
        if (attacking) {
          state = until(game, state, s => s.decision.kind === 'blockers');
          state = block(game, []);
        }
        state = until(game, state, s => /main/i.test(s.phase));
        if (combat === 1) state = castWithOmniscience(game, state, assault);
      }
      assert.equal(state.players[0].life, 22);
      assert.equal(state.players[1].life, attackFirst ? 18 : 20);
    } finally { game.free(); }
  });
}

test('Awe Strike loses its only target before resolution', () => {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, ['Mountain', 'Omniscience', 'Fervor', 'Grizzly Bears',
      'Horned Turtle', 'Awe Strike', 'Reality Ripple']);
    game.resetEmpty(['Alice', 'Bob'], 20, 5);
    add(game, 0, 'Omniscience');
    add(game, 0, 'Fervor');
    const bears = add(game, 0, 'Grizzly Bears');
    const turtle = add(game, 0, 'Horned Turtle');
    const awe = add(game, 0, 'Awe Strike', 'hand');
    const ripple = add(game, 0, 'Reality Ripple', 'hand');
    finishPuzzlePregame(game);
    let state = castWithOmniscience(game, passToFirstMain(game), awe);
    assert.equal(state.decision.kind, 'targets');
    state = game.dispatch({type: 'select_targets', targets: [{kind: 'object', object: bears}]});
    state = until(game, state, s => s.decision.kind === 'priority' && s.decision.player === 0);
    state = castWithOmniscience(game, state, ripple);
    state = game.dispatch({type: 'select_targets', targets: [{kind: 'object', object: bears}]});
    state = until(game, state, s => s.decision.kind === 'attackers');
    assert.ok(!state.decision.attacker_options.some(o => Number(o.creature) === bears));
    state = attack(game, [[turtle, player(1)]]);
    // With no defending creatures the engine can continue directly to damage.
    for (let i = 0; i < 60 && !/main/i.test(state.phase); i++) {
      state = state.decision.kind === 'blockers' ? block(game, []) : passPriority(game);
    }
    assert.match(state.phase, /main/i);
    assert.equal(state.players[0].life, 20);
    assert.equal(state.players[1].life, 19);
    assert.ok(state.players[0].graveyard_cards.some(card => card.name === 'Awe Strike'));
  } finally { game.free(); }
});
