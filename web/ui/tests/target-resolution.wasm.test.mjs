import test from 'node:test';
import assert from 'node:assert/strict';
import { WasmGame, castWithOmniscience, passPriority, registerCatalogCards } from './fixtures/rules-audit-game.mjs';
import { finishPuzzlePregame, passToFirstMain } from './fixtures/native-game-setup.mjs';

const object = object => ({ kind: 'object', object });

function scenario(label, cards, run) {
  test(label, () => {
    const game = new WasmGame();
    try {
      registerCatalogCards(game, [...new Set(['Mountain', 'Omniscience', ...cards])]);
      game.resetEmpty(['Alice', 'Bob', 'Carol'], 20, 5);
      const add = (name, seat = 0, zone = 'battlefield') => Number(game.addCardToZone(seat, name, zone, true));
      add('Omniscience');
      let state;
      const start = () => {
        finishPuzzlePregame(game, { players: 3, librarySize: 20 });
        state = passToFirstMain(game);
      };
      const advance = condition => {
        for (let i = 0; i < 40; i++) {
          if (condition(state)) return state;
          assert.equal(state.decision.kind, 'priority');
          state = passPriority(game);
        }
        assert.fail('did not reach expected game state');
      };
      const cast = id => { state = castWithOmniscience(game, state, id); };
      const selectTargets = (...targets) => {
        advance(s => s.decision.kind === 'targets');
        state = game.dispatch({ type: 'select_targets', targets });
        return state;
      };
      const targets = (...targets) => {
        selectTargets(...targets);
        assert.deepEqual(state.stack_objects.at(-1).targets.map(t => t.object ?? t.player),
          targets.map(t => t.object ?? t.player));
      };
      const choose = pattern => {
        advance(s => s.decision.kind === 'select_options' || s.decision.kind === 'modes');
        const option = state.decision.options.find(o => o.legal && pattern.test(o.description));
        assert.ok(option, `Missing option matching ${pattern}`);
        state = game.dispatch({ type: 'select_options', option_indices: [option.index] });
      };
      const finish = () => advance(s => s.decision.kind === 'priority' && !s.stack_objects.length);
      const attachedTo = id => game.exportPublicAuditCheckpoint().objects
        .find(o => Number(o.id) === id).attachedTo?.object ?? null;
      const dispatch = action => (state = game.dispatch(action));
      run({ add, start, cast, advance, choose, targets, selectTargets, finish, attachedTo, dispatch });
    } finally { game.free(); }
  });
}

for (const [source, spell] of [
  ['Kor Outfitter', 'Kor Outfitter'],
  ['Halvar, God of Battle', 'Magnetic Theft'],
  ['Noctis, Heir Apparent', 'Spectral Sailor'],
]) {
  scenario(source + ' moves the selected Equipment after Yes', [source, spell, 'Grizzly Bears', 'Bonesplitter', 'Hill Giant'],
    ({ add, start, cast, advance, choose, targets, finish, attachedTo }) => {
      const first = add('Grizzly Bears'), equipment = add('Bonesplitter'), host = add('Hill Giant');
      const id = add(spell, 0, 'hand');
      if (source !== spell) add(source);
      start();
      if (spell === 'Spectral Sailor') advance(s => /combat/i.test(s.phase) && s.decision.player === 0);
      cast(id);
      if (spell === 'Magnetic Theft') {
        targets(object(equipment), object(first));
        finish();
        assert.equal(attachedTo(equipment), first);
      }
      targets(object(equipment), object(host));
      choose(/^Yes$/);
      finish();
      assert.equal(attachedTo(equipment), host, 'Equipment should be on Hill Giant');
    });
}

scenario('Kor Outfitter can decline after both targets were chosen', ['Kor Outfitter', 'Bonesplitter', 'Hill Giant'],
  ({ add, start, cast, choose, targets, finish, attachedTo }) => {
    const equipment = add('Bonesplitter'), host = add('Hill Giant'), spell = add('Kor Outfitter', 0, 'hand');
    start();
    cast(spell);
    targets(object(equipment), object(host));
    choose(/^No$/);
    finish();
    assert.equal(attachedTo(equipment), null);
  });

for (const dealDamage of [false, true]) {
  scenario('Thorin allows ' + (dealDamage ? 'one target' : 'zero targets') + ' after attaching',
    ['Thorin, Mountain-king', 'Grizzly Bears', 'Bonesplitter', 'Hill Giant'],
    ({ add, start, cast, advance, targets, finish, attachedTo }) => {
      const equipment = add('Bonesplitter'), host = add('Grizzly Bears'), victim = add('Hill Giant', 1);
      const spell = add('Thorin, Mountain-king', 0, 'hand');
      start();
      cast(spell);
      targets(object(equipment), object(host));
      const { decision } = advance(s => s.decision.kind === 'targets');
      assert.equal(attachedTo(equipment), host);
      assert.deepEqual(decision.requirements.map(r => [r.min_targets, r.max_targets]), [[0, 1]]);
      targets(...(dealDamage ? [object(victim)] : []));
      assert.equal(finish().players[1].battlefield.length, dealDamage ? 0 : 1);
    });
}

for (const [attacker, mana] of [['Grizzly Bears', 1], ['Hill Giant', 2], ['Colossal Dreadmaw', 5]]) {
  scenario('The Last Agni Kai adds only excess mana for ' + attacker, ['The Last Agni Kai', attacker, 'Fugitive Wizard'],
    ({ add, start, cast, targets, finish }) => {
      const a = add(attacker), b = add('Fugitive Wizard', 1), spell = add('The Last Agni Kai', 0, 'hand');
      start();
      cast(spell);
      targets(object(a), object(b));
      const state = finish();
      assert.equal(state.players[1].battlefield.length, 0);
      assert.equal(state.players[0].mana_pool.red, mana);
    });
}

scenario('The Last Agni Kai ignores excess dealt back to your creature', ['The Last Agni Kai', 'Fugitive Wizard', 'Hill Giant'],
  ({ add, start, cast, targets, finish }) => {
    const mine = add('Fugitive Wizard'), theirs = add('Hill Giant', 1), spell = add('The Last Agni Kai', 0, 'hand');
    start();
    cast(spell);
    targets(object(mine), object(theirs));
    const state = finish();
    assert.ok(!state.players[0].battlefield.some(p => p.name === 'Fugitive Wizard'));
    assert.equal(state.players[0].mana_pool.red, 0);
  });

for (const seat of [1, 2]) {
  scenario('Rules of Acquisition, 3rd Rule gives cards to the former controller in seat ' + seat, ['Rules of Acquisition', 'Hill Giant'],
    ({ add, start, cast, advance, choose, targets, finish }) => {
      const giant = add('Hill Giant', seat), spell = add('Rules of Acquisition', 0, 'hand');
      start();
      cast(spell);
      choose(/3rd Rule/);
      targets(object(giant));
      const before = advance(s => s.decision.kind === 'priority').players.map(p => p.hand_size);
      const state = finish();
      assert.ok(state.players[0].battlefield.some(p => p.name === 'Hill Giant'));
      assert.deepEqual(state.players.map((p, i) => p.hand_size - before[i]), [0, seat === 1 ? 3 : 0, seat === 2 ? 3 : 0]);
    });
}

scenario('Rules of Acquisition, 98th Rule gives the caster three cards', ['Rules of Acquisition', 'Hill Giant'],
  ({ add, start, cast, advance, choose, targets, finish }) => {
    const giant = add('Hill Giant'), spell = add('Rules of Acquisition', 0, 'hand');
    start();
    cast(spell);
    choose(/98th Rule/);
    targets({ kind: 'player', player: 2 }, object(giant));
    const before = advance(s => s.decision.kind === 'priority').players.map(p => p.hand_size);
    const state = finish();
    assert.ok(state.players[2].battlefield.some(p => p.name === 'Hill Giant'));
    assert.deepEqual(state.players.map((p, i) => p.hand_size - before[i]), [3, 0, 0]);
  });

scenario('Bottle-Cap Blast creates one tapped Treasure per excess damage', ['Bottle-Cap Blast', 'Grizzly Bears'],
  ({ add, start, cast, targets, finish }) => {
    const bear = add('Grizzly Bears', 1), spell = add('Bottle-Cap Blast', 0, 'hand');
    start();
    cast(spell);
    targets(object(bear));
    const treasures = finish().players[0].battlefield.filter(p => p.name === 'Treasure Token');
    assert.equal(treasures.reduce((total, p) => total + p.count, 0), 3);
    assert.ok(treasures.every(p => p.tapped));
  });

test('excess-damage amounts retain their wording in the catalog', () => {
  const game = new WasmGame();
  try {
    const text = route => JSON.parse(game.getEmbeddedCardSourceJson(route)).artifacts[0].payload.canonicalText;
    assert.match(text('the-last-agni-kai'), /add that much \{R\}/i);
    assert.match(text('bottle-cap-blast'), /to a permanent this way, create that many tapped Treasure tokens/i);
  } finally {
    game.free();
  }
});

for (const accept of [false, true]) {
  scenario('Iroh ' + (accept ? 'transfers the permanent and makes an Ally' : 'can decline the transfer'),
    ['Iroh, Tea Master', 'Grizzly Bears'],
    ({ add, start, targets, choose, finish }) => {
      add('Iroh, Tea Master');
      const bear = add('Grizzly Bears');
      start();
      targets({ kind: 'player', player: 2 }, object(bear));
      choose(accept ? /^Yes$/ : /^No$/);
      const { players } = finish();
      assert.ok(players[accept ? 2 : 0].battlefield.some(p => p.name === 'Grizzly Bears'));
      const allies = players[0].battlefield.filter(p => p.name === 'Ally Token');
      assert.equal(allies.length, accept ? 1 : 0);
      if (accept) assert.equal(allies[0].power_toughness, '2/2');
    });
}

scenario("Chandra's Ignition uses one creature for all opponents",
  ["Chandra's Ignition", 'Grizzly Bears', 'Fugitive Wizard'],
  ({ add, start, cast, targets, finish }) => {
    const bear = add('Grizzly Bears'), spell = add("Chandra's Ignition", 0, 'hand');
    add('Fugitive Wizard', 1);
    start();
    cast(spell);
    targets(object(bear));
    const { players } = finish();
    assert.deepEqual(players.map(p => p.life), [20, 18, 18]);
    assert.equal(players[1].battlefield.length, 0);
    assert.ok(players[0].battlefield.some(p => p.name === 'Grizzly Bears'));
  });

scenario('Spawnbroker offers only creatures with legal exchange partners',
  ['Spawnbroker', 'Grizzly Bears', 'Silvercoat Lion', 'Hill Giant'],
  ({ add, start, cast, advance, selectTargets, choose, finish }) => {
    const bear = add('Grizzly Bears'), lion = add('Silvercoat Lion', 1);
    add('Hill Giant', 2);
    const spell = add('Spawnbroker', 0, 'hand');
    start();
    cast(spell);
    const first = advance(s => s.decision.kind === 'targets').decision;
    // Spawnbroker itself is too small to exchange for either opponent's creature.
    assert.deepEqual(first.requirements.map(r => r.legal_targets.map(t => t.object)), [[bear]]);
    const { decision } = selectTargets(object(bear));
    assert.equal(decision.kind, 'targets');
    assert.deepEqual(decision.requirements.map(r => r.legal_targets.map(t => t.object)), [[lion]]);
    const { stack_objects } = selectTargets(object(lion));
    assert.deepEqual(stack_objects.at(-1).targets.map(t => t.object), [bear, lion]);
    choose(/^Yes$/);
    const { players } = finish();
    assert.ok(players[0].battlefield.some(p => p.name === 'Silvercoat Lion'));
    assert.ok(players[1].battlefield.some(p => p.name === 'Grizzly Bears'));
  });

for (const name of ['Role Reversal', 'Shifting Loyalties', 'Legerdemain']) {
  scenario(name + ' rejects mismatched types and accepts an artifact creature as a partner',
    [name, 'Grizzly Bears', 'Bonesplitter', 'Ornithopter', 'Hill Giant'],
    ({ add, start, cast, advance, targets, finish }) => {
      const bear = add('Grizzly Bears'), axe = add('Bonesplitter', 1);
      const thopter = add('Ornithopter', 2);
      add('Hill Giant', 1);
      const spell = add(name, 0, 'hand');
      start();
      cast(spell);
      const { requirements } = advance(s => s.decision.kind === 'targets').decision;
      if (name === 'Legerdemain') {
        const [first, second] = requirements;
        assert.equal(second.pair_constraint.prior_requirement, 0);
        const pairs = second.pair_constraint.allowed_pairs.map(([i, j]) =>
          [first.legal_targets[i].object, second.legal_targets[j].object]);
        assert.ok(pairs.some(([a, b]) => a === bear && b === thopter));
        assert.ok(!pairs.some(([a, b]) => a === bear && (b === bear || b === axe)));
      } else {
        const [slot] = requirements;
        const groups = slot.legal_target_sets.map(set => set.map(i => slot.legal_targets[i].object));
        assert.ok(groups.some(group => group.includes(bear) && group.includes(thopter)));
        assert.ok(groups.some(group => group.includes(axe) && group.includes(thopter)));
        assert.ok(!groups.some(group => group.includes(bear) && group.includes(axe)));
      }
      assert.throws(() => targets(object(bear), object(axe)), /targeting requirements/);
      targets(object(bear), object(thopter));
      const { players } = finish();
      assert.ok(players[0].battlefield.some(p => p.name === 'Ornithopter'));
      assert.ok(players[2].battlefield.some(p => p.name === 'Grizzly Bears'));
    });
}

for (const useSecond of [false, true]) {
  scenario('Friendly Rivalry uses ' + (useSecond ? 'two different sources' : 'just the first source'),
    ['Friendly Rivalry', 'Isamaru, Hound of Konda', 'Grizzly Bears', 'Hill Giant'],
    ({ add, start, cast, advance, targets, finish }) => {
      const legend = add('Isamaru, Hound of Konda'), bear = add('Grizzly Bears');
      const giant = add('Hill Giant', 1), spell = add('Friendly Rivalry', 0, 'hand');
      start();
      cast(spell);
      const [first, second] = advance(s => s.decision.kind === 'targets').decision.requirements;
      assert.notEqual(first.distinct_player_group, undefined);
      assert.equal(second.distinct_player_group, first.distinct_player_group);
      assert.throws(() => targets(object(legend), object(legend), object(giant)), /targeting requirements/);
      if (useSecond) targets(object(bear), object(legend), object(giant));
      else targets(object(legend), object(giant));
      const { players } = finish();
      assert.equal(players[1].battlefield.length, useSecond ? 0 : 1);
      if (!useSecond) assert.equal(players[1].battlefield[0].damage, 2);
    });
}

scenario('Graceful Takedown cannot count an enchanted creature again as its other source',
  ['Graceful Takedown', 'Rancor', 'Grizzly Bears', 'Silvercoat Lion', 'Colossal Dreadmaw'],
  ({ add, start, cast, targets, finish }) => {
    const bear = add('Grizzly Bears'), lion = add('Silvercoat Lion');
    const dino = add('Colossal Dreadmaw', 1), aura = add('Rancor', 0, 'hand');
    const spell = add('Graceful Takedown', 0, 'hand');
    start();
    cast(aura);
    targets(object(bear));
    finish();
    cast(spell);
    assert.throws(() => targets(object(bear), object(bear), object(dino)), /targeting requirements/);
    targets(object(bear), object(lion), object(dino));
    assert.equal(finish().players[1].battlefield.length, 0);
  });

scenario('an exchange spell without a complete pair is unavailable before casting',
  ['Role Reversal', 'Legerdemain', 'Shifting Loyalties', 'Shrewd Negotiation', 'Political Trickery',
    'Trade the Helm', 'Grizzly Bears', 'Bonesplitter'],
  ({ add, start, advance }) => {
    // One creature, artifact, land and enchantment, all under Alice's control.
    add('Grizzly Bears');
    add('Bonesplitter');
    add('Mountain');
    const spells = ['Role Reversal', 'Legerdemain', 'Shifting Loyalties', 'Shrewd Negotiation',
      'Political Trickery', 'Trade the Helm'].map(name => [name, add(name, 0, 'hand')]);
    const control = add('Grizzly Bears', 0, 'hand');
    start();
    const { decision } = advance(s => s.decision.kind === 'priority');
    const canCast = id => decision.actions.some(({ action_ref: ref }) =>
      ref.kind === 'cast_spell' && Number(ref.spell_id) === id);
    assert.ok(canCast(control));
    for (const [name, id] of spells) assert.equal(canCast(id), false, name);
  });

scenario('Gauntlets of Chaos binds two endpoints even with a declaration before the exchange',
  ['Gauntlets of Chaos', 'Grizzly Bears', 'Hill Giant', 'Island'],
  ({ add, start, advance, dispatch, selectTargets, finish }) => {
    for (let i = 0; i < 5; i++) add('Mountain');
    const source = add('Gauntlets of Chaos'), bear = add('Grizzly Bears');
    const giant = add('Hill Giant', 1), island = add('Island', 1);
    start();
    const { decision } = advance(s => s.decision.kind === 'priority');
    const action = decision.actions.find(({ action_ref: ref }) =>
      ref.kind === 'activate_ability' && Number(ref.source) === source);
    const prompt = dispatch({ type: 'priority_action', action_ref: action.action_ref });
    assert.equal(prompt.decision.requirements.length, 2);
    assert.throws(() => selectTargets(object(bear), object(island)), /targeting requirements/);
    const payment = selectTargets(object(bear), object(giant)).decision;
    assert.equal(payment.kind, 'mana_payment');
    const state = dispatch({ type: 'mana_payment', response: {
      action: 'confirm', plan_id: payment.plan_id, request_hash: payment.request_hash,
    } });
    assert.deepEqual(state.stack_objects.at(-1).targets.map(t => t.object), [bear, giant]);
    const { players } = finish();
    assert.ok(players[0].battlefield.some(p => p.name === 'Hill Giant'));
    assert.ok(players[1].battlefield.some(p => p.name === 'Grizzly Bears'));
  });

scenario("The Trickster-God's Heist retains chapter II's shared-type requirement",
  ["The Trickster-God's Heist", 'Grizzly Bears', 'Hill Giant', 'Bonesplitter', 'Sol Ring', 'Glorious Anthem'],
  ({ add, start, cast, advance, dispatch, targets, choose, finish }) => {
    const saga = add("The Trickster-God's Heist", 0, 'hand');
    const bear = add('Grizzly Bears'), giant = add('Hill Giant', 1);
    const axe = add('Bonesplitter'), ring = add('Sol Ring', 1), anthem = add('Glorious Anthem', 1);
    start();
    cast(saga);
    targets(object(bear), object(giant));
    choose(/^No$/);
    finish();
    for (let i = 0; i < 12; i++) {
      const { decision } = advance(s => s.decision.kind !== 'priority');
      if (decision.kind === 'targets') break;
      assert.match(decision.kind, /^(attackers|blockers)$/);
      dispatch({ type: 'declare_' + decision.kind, declarations: [] });
    }
    const [slot] = advance(s => s.decision.kind === 'targets').decision.requirements;
    assert.ok(slot.legal_target_sets.length >= 2);
    assert.throws(() => targets(object(axe), object(anthem)), /targeting requirements/);
    targets(object(axe), object(ring));
    choose(/^Yes$/);
    const { players } = finish();
    assert.ok(players[0].battlefield.some(p => p.name === 'Sol Ring'));
    assert.ok(players[1].battlefield.some(p => p.name === 'Bonesplitter'));
  });

for (const name of ['Deadshot', 'Tandem Takedown', 'Venom Blast', 'Bionic Blow']) {
  scenario(name + ' keeps the damage recipient distinct from the earlier action’s target',
    [name, 'Grizzly Bears', 'Fugitive Wizard'],
    ({ add, start, cast, targets, finish, dispatch }) => {
      const bear = add('Grizzly Bears'), wizard = add('Fugitive Wizard', 1);
      const spell = add(name, 0, 'hand');
      start();
      cast(spell);
      if (name === 'Bionic Blow') dispatch({ type: 'number_choice', value: 0 });
      assert.throws(() => targets(object(bear), object(bear)), /targeting requirements/);
      targets(object(bear), object(wizard));
      const { players } = finish();
      assert.ok(players[0].battlefield.some(p => p.name === 'Grizzly Bears'));
      assert.equal(players[1].battlefield.length, 0);
    });
}
