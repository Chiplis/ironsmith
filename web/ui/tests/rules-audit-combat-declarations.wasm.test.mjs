import assert from 'node:assert/strict';
import {finishPuzzlePregame, passToFirstMain} from './fixtures/native-game-setup.mjs';
import {castWithOmniscience, passPriority} from './fixtures/rules-audit-game.mjs';
import {add, advance, attack, beginCombat, block, phaseOut, planeswalker, player, reset, scenario} from './fixtures/combat-rules.mjs';

const bear = 'Grizzly Bears';
const globalLimits = new Map([['Silent Arbiter', 1], ['Dueling Grounds', 1], ['Caverns of Despair', 2]]);
const directLimits = new Map([['Crawlspace', 2], ['Judoon Enforcers', 1]]);
const attackTaxes = [
  'Ghostly Prison', 'Propaganda', 'Windborn Muse', 'Koskun Falls', 'Collective Restraint',
  'Elephant Grass', "Norn's Annex", 'Archangel of Tithes', 'Archon of Absolution',
  'Baird, Steward of Argive', 'Sphere of Safety', 'Nils, Discipline Enforcer',
];

for (const [name, cap] of globalLimits) {
  scenario(name + ' counts the blockers in a shared team declaration', [name], game => {
    reset(game, {players: 4, team: true});
    add(game, 0, 'Fervor');
    const attacker = add(game, 0, bear);
    add(game, 0, name);
    const blockers = [2, 3, 2].map(seat => [add(game, seat, bear), attacker]);
    beginCombat(game, 4);
    advance(game, attack(game, [[attacker, player(2)]]), 'blockers');
    assert.throws(() => block(game, blockers.slice(0, cap + 1)), /at most|more than/i);
    assert.equal(block(game, blockers.slice(0, cap)).decision.kind, 'priority');
  });
}

scenario('Tromokratis checks which defending creatures actually block it', ['Tromokratis'], game => {
  reset(game, {players: 4, team: true});
  add(game, 0, 'Fervor');
  const attacker = add(game, 0, 'Tromokratis');
  const bob = [add(game, 2, bear), add(game, 2, bear)];
  const dan = add(game, 3, bear);
  beginCombat(game, 4);
  advance(game, attack(game, [[attacker, player(2)]]), 'blockers');
  assert.throws(() => block(game, [[bob[0], attacker], [dan, attacker]]), /block/i);
  assert.equal(block(game, bob.map(id => [id, attacker])).decision.kind, 'priority');
});

for (const name of [...globalLimits.keys(), ...directLimits.keys(), ...attackTaxes]) {
  scenario(name + ' stops restricting attacks while phased out',
    [name, 'Clever Concealment', 'Reality Ripple', 'Omniscience', 'Island'], game => {
      for (const phased of [false, true]) {
        reset(game);
        add(game, 0, 'Fervor');
        const attacks = Array.from({length: 3}, () => [add(game, 0, bear), player(1)]);
        if (name === 'Nils, Discipline Enforcer') {
          for (const [id] of attacks) game.addObjectCountersForSetup(BigInt(id), '+1/+1', 1);
        }
        add(game, 1, 'Omniscience');
        add(game, 1, 'Island');
        const source = add(game, 1, name);
        const spell = name === 'Archon of Absolution' ? 'Reality Ripple' : 'Clever Concealment';
        const concealment = add(game, 1, spell, 'hand');
        finishPuzzlePregame(game);
        let state = passToFirstMain(game);
        if (phased) state = phaseOut(game, state, concealment, source);
        advance(game, state, 'attackers');
        if (phased) {
          assert.equal(attack(game, attacks).decision.kind, 'priority');
        } else if (name === "Norn's Annex") {
          assert.equal(attack(game, attacks).decision.kind, 'select_options');
        } else {
          assert.throws(() => attack(game, attacks), /attack|cost/i);
        }
      }
    });
}

for (const [name, cap] of directLimits) {
  scenario(name + ' distinguishes attacks on a player from attacks on their planeswalker',
    [name, 'Jace Beleren', 'Goblin Brigand'], game => {
      reset(game);
      add(game, 0, 'Fervor');
      const creatures = Array.from({length: cap + 1}, () => add(game, 0, 'Goblin Brigand'));
      add(game, 1, name);
      const walker = add(game, 1, 'Jace Beleren');
      beginCombat(game);
      const direct = creatures.map(id => [id, player(1)]);
      assert.throws(() => attack(game, direct), /at most|more than/i);
      assert.throws(() => attack(game, direct.slice(0, cap)), /must attack|requirements/i);
      const split = [...direct.slice(0, cap), [creatures[cap], planeswalker(walker)]];
      assert.equal(attack(game, split).decision.kind, 'priority');
    });
}

for (const name of ['Trove of Temptation', 'Seeker of Slaanesh']) {
  scenario(name + ' requires an attack from each opposing teammate who can attack', [name], game => {
    reset(game, {players: 4, team: true});
    const attackers = [0, 1].map(seat => {
      add(game, seat, 'Fervor');
      return [add(game, seat, bear), player(2)];
    });
    add(game, 2, name);
    beginCombat(game, 4);
    assert.throws(() => attack(game, attackers.slice(0, 1)), /must attack|requirements/i);
    assert.equal(attack(game, attackers).decision.kind, 'priority');
  });
}
scenario('Seeker of Slaanesh imposes no attack requirement on teammates', ['Seeker of Slaanesh'], game => {
  reset(game, {players: 4, team: true});
  add(game, 0, 'Seeker of Slaanesh');
  add(game, 1, 'Fervor');
  add(game, 1, bear);
  beginCombat(game, 4);
  assert.equal(attack(game, []).decision.kind, 'priority');
});

for (const [name, cap] of globalLimits) {
  scenario(name + ' counts only attackers its controller can see', [name], game => {
    for (const sourceSeat of [2, 3]) {
      reset(game, {players: 4, team: true, range: [1, 1, 1, 1]});
      add(game, sourceSeat, name);
      for (const seat of [0, 1]) add(game, seat, 'Fervor');
      const alice = Array.from({length: cap + 1}, () => [add(game, 0, bear), player(3)]);
      const carol = [add(game, 1, bear), player(2)];
      beginCombat(game, 4);
      if (sourceSeat === 3) assert.throws(() => attack(game, alice), /at most|more than/i);
      assert.equal(attack(game, [...alice.slice(0, cap), carol]).decision.kind, 'priority');
    }
  });
}

scenario('an attack tax cannot charge an attacker outside the source’s range', ['Ghostly Prison'], game => {
  reset(game, {players: 4, range: [2, 1, 1, 1]});
  add(game, 0, 'Fervor');
  const attacker = add(game, 0, bear);
  add(game, 2, 'Ghostly Prison');
  beginCombat(game, 4);
  assert.equal(attack(game, [[attacker, player(2)]]).decision.kind, 'priority');
});

scenario('a bandmate can become blocked through banding despite menace', ['Benalish Hero', 'Boggart Brute'], game => {
  reset(game);
  add(game, 0, 'Fervor');
  const hero = add(game, 0, 'Benalish Hero');
  const brute = add(game, 0, 'Boggart Brute');
  const blocker = add(game, 1, bear);
  beginCombat(game);
  const attackers = attack(game, [[hero, player(1)], [brute, player(1)]]);
  game.setAttackingBand([hero, brute]);
  advance(game, attackers, 'blockers');
  assert.throws(() => block(game, [[blocker, brute]]), /block/i);
  assert.equal(block(game, [[blocker, hero]]).decision.kind, 'priority');
});

scenario('Caverns of Despair lets two different free-for-all defenders each declare two blockers',
  ['Caverns of Despair'], game => {
    reset(game, {players: 4});
    add(game, 0, 'Fervor');
    add(game, 0, 'Caverns of Despair');
    const attackers = [add(game, 0, bear), add(game, 0, bear)];
    const blocks = [1, 2].map((seat, i) =>
      [add(game, seat, bear), add(game, seat, bear)].map(id => [id, attackers[i]]));
    beginCombat(game, 4);
    let state = advance(game, attack(game, attackers.map((id, i) => [id, player(i + 1)])), 'blockers');
    for (let i = 0; i < 2; i++) {
      assert.equal(state.decision.player, i + 1);
      state = block(game, blocks[i]);
    }
    assert.equal(state.decision.kind, 'priority');
  });

scenario('Silent Arbiter counts only defending teammates within the source’s range', ['Silent Arbiter'], game => {
  reset(game, {players: 4, team: true, range: [1, 1, 1, 1]});
  add(game, 1, 'Silent Arbiter');
  add(game, 1, 'Fervor');
  const attacker = add(game, 1, bear);
  const visible = [add(game, 2, bear), add(game, 2, bear)];
  const remote = add(game, 3, bear);
  beginCombat(game, 4);
  advance(game, attack(game, [[attacker, player(2)]]), 'blockers');
  assert.throws(() => block(game, visible.map(id => [id, attacker])), /at most|more than/i);
  assert.equal(block(game, [[visible[0], attacker], [remote, attacker]]).decision.kind, 'priority');
});

scenario('one defending team may use one blocker per opponent after Mirri attacks',
  ['Mirri, Weatherlight Duelist'], game => {
    reset(game, {players: 4, team: true});
    add(game, 0, 'Fervor');
    const mirri = add(game, 0, 'Mirri, Weatherlight Duelist');
    const bob = [add(game, 2, bear), add(game, 2, bear)];
    const dan = add(game, 3, bear);
    beginCombat(game, 4);
    advance(game, attack(game, [[mirri, player(2)]]), 'blockers');
    assert.throws(() => block(game, bob.map(id => [id, mirri])), /at most|more than/i);
    assert.equal(block(game, [[bob[0], mirri], [dan, mirri]]).decision.kind, 'priority');
  });

scenario('The Eternal Wanderer caps attacks on itself independently of Crawlspace',
  ['The Eternal Wanderer', 'Crawlspace'], game => {
    reset(game);
    add(game, 0, 'Fervor');
    const bears = [add(game, 0, bear), add(game, 0, bear), add(game, 0, bear)];
    const walker = add(game, 1, 'The Eternal Wanderer');
    add(game, 1, 'Crawlspace');
    beginCombat(game);
    assert.throws(() => attack(game, bears.slice(0, 2).map(id => [id, planeswalker(walker)])), /at most|more than/i);
    assert.equal(attack(game, [
      [bears[0], planeswalker(walker)], [bears[1], player(1)], [bears[2], player(1)],
    ]).decision.kind, 'priority');
  });

scenario('even a direct attack limit cannot affect a creature outside its controller’s range', ['Crawlspace'], game => {
  reset(game, {players: 4, range: [2, 1, 1, 1]});
  add(game, 0, 'Fervor');
  add(game, 2, 'Crawlspace');
  const bears = Array.from({length: 3}, () => [add(game, 0, bear), player(2)]);
  beginCombat(game, 4);
  assert.equal(attack(game, bears).decision.kind, 'priority');
});

scenario('Seeker of Slaanesh requires an attack only from an opponent within its range', ['Seeker of Slaanesh'], game => {
  reset(game, {players: 4, range: [2, 1, 1, 1]});
  add(game, 0, 'Fervor');
  add(game, 0, bear);
  add(game, 2, 'Seeker of Slaanesh');
  beginCombat(game, 4);
  assert.equal(attack(game, []).decision.kind, 'priority');
});

scenario('Crawlspace does not limit attacks on a battle its controller protects', ['Crawlspace', 'Invasion of Zendikar'], game => {
  reset(game);
  add(game, 0, 'Fervor');
  const battle = add(game, 0, 'Invasion of Zendikar');
  add(game, 1, 'Crawlspace');
  const bears = Array.from({length: 4}, () => add(game, 0, bear));
  const state = beginCombat(game);
  assert.ok(state.decision.attacker_options[0].valid_targets.some(target => target.kind === 'battle' && target.object === battle));
  const split = bears.map((id, i) => [id, i < 2 ? player(1) : {kind: 'battle', object: battle}]);
  assert.equal(attack(game, split).decision.kind, 'priority');
});

scenario('either required Goblin Brigand may attack through Silent Arbiter', ['Goblin Brigand', 'Silent Arbiter'], game => {
  for (const choice of [0, 1]) {
    reset(game);
    add(game, 0, 'Fervor');
    add(game, 1, 'Silent Arbiter');
    const goblins = [add(game, 0, 'Goblin Brigand'), add(game, 0, 'Goblin Brigand')];
    beginCombat(game);
    assert.throws(() => attack(game, []), /must attack|requirements/i);
    const suggestion = game.getDefaultSelectionCommand();
    assert.equal(suggestion?.declarations.length, 1);
    assert.ok(goblins.includes(suggestion.declarations[0].creature));
    assert.equal(attack(game, [[goblins[choice], player(1)]]).decision.kind, 'priority');
  }
});

scenario('any eligible creature may fulfill Trove of Temptation', ['Trove of Temptation'], game => {
  reset(game);
  add(game, 0, 'Fervor');
  add(game, 1, 'Trove of Temptation');
  const bears = [add(game, 0, bear), add(game, 0, bear)];
  const state = beginCombat(game);
  const alternative = state.decision.attacker_options.find(option => !option.must_attack);
  assert.ok(bears.includes(alternative.creature));
  assert.throws(() => attack(game, []), /must attack|requirements/i);
  assert.equal(attack(game, [[alternative.creature, player(1)]]).decision.kind, 'priority');
});

scenario('Defensive Formation transfers the damage assignment only while present',
  ['Defensive Formation', 'War Mammoth', 'Omniscience', 'Clever Concealment'], game => {
    for (const phased of [false, true]) {
      reset(game);
      add(game, 0, 'Fervor');
      const mammoth = add(game, 0, 'War Mammoth');
      add(game, 1, 'Omniscience');
      const source = add(game, 1, 'Defensive Formation');
      const spell = add(game, 1, 'Clever Concealment', 'hand');
      const blockers = [add(game, 1, bear), add(game, 1, bear)];
      finishPuzzlePregame(game);
      let state = passToFirstMain(game);
      if (phased) state = phaseOut(game, state, spell, source);
      advance(game, state, 'attackers');
      advance(game, attack(game, [[mammoth, player(1)]]), 'blockers');
      state = advance(game, block(game, blockers.map(id => [id, mammoth])), 'select_options');
      assert.equal(state.decision.choice_kind, 'distribution');
      assert.equal(state.decision.player, phased ? 0 : 1);
    }
  });

scenario('Collective Restraint counts land types only from phased-in lands',
  ['Collective Restraint', 'Reality Ripple', 'Island', 'Omniscience'], game => {
    reset(game);
    add(game, 0, 'Fervor');
    const bears = add(game, 0, bear);
    add(game, 1, 'Omniscience');
    add(game, 1, 'Collective Restraint');
    const land = add(game, 1, 'Island');
    const spell = add(game, 1, 'Reality Ripple', 'hand');
    finishPuzzlePregame(game);
    advance(game, phaseOut(game, passToFirstMain(game), spell, land), 'attackers');
    assert.equal(attack(game, [[bears, player(1)]]).decision.kind, 'priority');
  });

scenario('a resolved Forbidding Spirit trigger still taxes attackers after the Spirit phases out',
  ['Forbidding Spirit', 'Leyline of Anticipation', 'Omniscience', 'Clever Concealment'], game => {
    reset(game);
    add(game, 0, 'Fervor');
    const bears = add(game, 0, bear);
    add(game, 1, 'Omniscience');
    add(game, 1, 'Leyline of Anticipation');
    const spirit = add(game, 1, 'Forbidding Spirit', 'hand');
    const concealment = add(game, 1, 'Clever Concealment', 'hand');
    finishPuzzlePregame(game);
    let state = passToFirstMain(game);
    while (state.decision.player !== 1) state = passPriority(game);
    state = castWithOmniscience(game, state, spirit);
    for (let i = 0; i < 35 && state.stack_objects.length; i++) state = passPriority(game);
    const permanent = state.players[1].battlefield.find(card => card.name === 'Forbidding Spirit');
    advance(game, phaseOut(game, state, concealment, Number(permanent.id)), 'attackers');
    assert.throws(() => attack(game, [[bears, player(1)]]), /attack|cost/i);
  });

scenario('phasing Heat Wave out removes its life payment for blocking',
  ['Heat Wave', 'Omniscience', 'Clever Concealment'], game => {
    for (const phased of [false, true]) {
      reset(game);
      add(game, 0, 'Omniscience');
      add(game, 0, 'Fervor');
      const attacker = add(game, 0, bear);
      const blocker = add(game, 1, bear);
      const heatWave = add(game, 0, 'Heat Wave', 'hand');
      const concealment = add(game, 0, 'Clever Concealment', 'hand');
      finishPuzzlePregame(game);
      let state = castWithOmniscience(game, passToFirstMain(game), heatWave);
      for (let i = 0; i < 20 && state.stack_objects.length; i++) state = passPriority(game);
      const source = state.players[0].battlefield.find(card => card.name === 'Heat Wave');
      if (phased) state = phaseOut(game, state, concealment, Number(source.id), 0);
      advance(game, state, 'attackers');
      advance(game, attack(game, [[attacker, player(1)]]), 'blockers');
      state = block(game, [[blocker, attacker]]);
      assert.equal(state.players[1].life, phased ? 20 : 19);
    }
  });

scenario('tapped Mirri caps attacks on its controller while their planeswalker may still be attacked',
  ['Mirri, Weatherlight Duelist', 'Frost Breath', 'Omniscience', 'Jace Beleren'], game => {
    reset(game);
    add(game, 0, 'Fervor');
    add(game, 1, 'Omniscience');
    const spell = add(game, 1, 'Frost Breath', 'hand');
    const mirri = add(game, 1, 'Mirri, Weatherlight Duelist');
    const walker = add(game, 1, 'Jace Beleren');
    const bears = [add(game, 0, bear), add(game, 0, bear)];
    finishPuzzlePregame(game);
    let state = passToFirstMain(game);
    while (state.decision.player !== 1) state = passPriority(game);
    state = castWithOmniscience(game, state, spell);
    state = game.dispatch({type: 'select_targets', targets: [{kind: 'object', object: mirri}]});
    advance(game, state, 'attackers');
    assert.throws(() => attack(game, bears.map(id => [id, player(1)])), /at most|more than/i);
    assert.equal(attack(game, [[bears[0], player(1)], [bears[1], planeswalker(walker)]]).decision.kind, 'priority');
  });

scenario('Firkraag distinguishes a creature’s own attack requirement from Trove of Temptation',
  ['Firkraag, Cunning Instigator', 'Trove of Temptation', 'Goblin Brigand'], game => {
    for (const name of [bear, 'Goblin Brigand']) {
      reset(game, {players: 4});
      add(game, 0, 'Fervor');
      const attacker = add(game, 0, name);
      add(game, 1, 'Trove of Temptation');
      const firkraag = add(game, 2, 'Firkraag, Cunning Instigator');
      const initialHand = beginCombat(game, 4).players[2].hand_size;
      let state = attack(game, [[attacker, player(1)]]);
      state = advance(game, state, 'blockers');
      state = block(game, []);
      for (let i = 0; i < 60 && /combat/i.test(state.phase); i++) {
        assert.equal(state.decision.kind, 'priority');
        state = passPriority(game);
      }
      assert.match(state.phase, /main/i);
      assert.equal(state.players[1].life, 18);
      const dragon = state.players[2].battlefield.find(card => Number(card.id) === firkraag);
      const triggers = Number(name === 'Goblin Brigand');
      assert.equal(dragon.counters.find(c => c.kind === '+1/+1')?.amount ?? 0, triggers);
      assert.equal(state.players[2].hand_size - initialHand, triggers);
    }
  });

scenario('Tomik grants each planeswalker a separate one-attacker limit',
  ['Tomik, Orzhov Lawmage', 'Jace Beleren', 'Chandra Nalaar'], game => {
    reset(game);
    add(game, 0, 'Fervor');
    add(game, 1, 'Tomik, Orzhov Lawmage');
    const jace = add(game, 1, 'Jace Beleren');
    const chandra = add(game, 1, 'Chandra Nalaar');
    const bears = [add(game, 0, bear), add(game, 0, bear)];
    beginCombat(game);
    assert.throws(() => attack(game, bears.map(id => [id, planeswalker(jace)])), /at most|more than/i);
    assert.equal(attack(game, [[bears[0], planeswalker(jace)], [bears[1], planeswalker(chandra)]]).decision.kind, 'priority');
  });

scenario('Norn’s Annex cannot impose a payment outside its controller’s range', ["Norn's Annex"], game => {
  reset(game, {players: 4, range: [2, 1, 1, 1]});
  add(game, 0, 'Fervor');
  const attacker = add(game, 0, bear);
  add(game, 2, "Norn's Annex");
  beginCombat(game, 4);
  assert.equal(attack(game, [[attacker, player(2)]]).decision.kind, 'priority');
});

scenario('a phased-out blocking tax no longer excuses a creature from blocking Prized Unicorn',
  ['Prized Unicorn', 'Heat Wave', 'Omniscience', 'Clever Concealment'], game => {
    for (const phased of [false, true]) {
      reset(game);
      add(game, 0, 'Fervor');
      add(game, 0, 'Omniscience');
      const unicorn = add(game, 0, 'Prized Unicorn');
      const blocker = add(game, 1, bear);
      const wave = add(game, 0, 'Heat Wave', 'hand');
      const spell = add(game, 0, 'Clever Concealment', 'hand');
      finishPuzzlePregame(game);
      let state = castWithOmniscience(game, passToFirstMain(game), wave);
      for (let i = 0; i < 20 && state.stack_objects.length; i++) state = passPriority(game);
      const source = state.players[0].battlefield.find(card => card.name === 'Heat Wave');
      if (phased) state = phaseOut(game, state, spell, Number(source.id), 0);
      advance(game, state, 'attackers');
      advance(game, attack(game, [[unicorn, player(1)]]), 'blockers');
      if (phased) {
        assert.throws(() => block(game, []), /block/i);
        assert.equal(block(game, [[blocker, unicorn]]).players[1].life, 20);
      } else {
        assert.equal(block(game, []).players[1].life, 20);
      }
    }
  });
