import assert from 'node:assert/strict';
import {finishPuzzlePregame, passToFirstMain} from './fixtures/native-game-setup.mjs';
import {passPriority} from './fixtures/rules-audit-game.mjs';
import {add, advance, attack, block, phaseOut, planeswalker, player, reset, scenario} from './fixtures/combat-rules.mjs';

const turtle = 'Horned Turtle';
const wall = 'Wall of Mist';
const orgg = 'Butcher Orgg';
const giant = 'Cunning Giant';
const phasing = ['Omniscience', 'Reality Ripple'];
const toughnessSources = [
  'Assault Formation', 'Belligerent Brontodon', 'High Alert', "Huatli, the Sun's Heart",
  'Felothar the Steadfast', 'Rasaad yn Bashir', 'Doran, the Siege Tower', 'Baldin, Century Herdmaster',
  'Ancient Lumberknot', 'Bedrock Tortoise', 'Tapestry Warden', 'Ghalta the Immovable',
];

function publicObject(game, id) {
  return game.exportPublicAuditCheckpoint().objects.find(object => Number(object.id) === id);
}

function damageStep(game, state) {
  for (let i = 0; i < 40 && !(state.combat_damage_step === 'regular' && state.decision?.kind === 'priority'); i++) {
    assert.equal(state.decision?.kind, 'priority', state.decision?.description);
    state = passPriority(game);
  }
  assert.equal(state.combat_damage_step, 'regular');
  return state;
}

function declare(game, state, attacker, target, blocker) {
  advance(game, state, 'attackers');
  advance(game, attack(game, [[attacker, target]]), 'blockers');
  return block(game, blocker == null ? [] : [[blocker, attacker]]);
}

function main(game, players = 2) {
  finishPuzzlePregame(game, {players});
  return passToFirstMain(game);
}

for (const name of toughnessSources) {
  for (const blocked of [false, true]) {
    scenario(name + ' applies its damage rule only while present (' + (blocked ? 'blocked' : 'unblocked') + ')',
      [name, turtle, wall, ...phasing, 'Clever Concealment'], game => {
        for (const phased of [false, true]) {
          reset(game);
          add(game, 0, 'Fervor');
          add(game, 0, 'Omniscience');
          const attacker = add(game, 0, turtle);
          const source = add(game, 0, name);
          const spell = add(game, 0, 'Clever Concealment', 'hand');
          const blocker = add(game, 1, wall);
          let state = main(game);
          if (phased) state = phaseOut(game, state, spell, source, 0);
          state = damageStep(game, declare(game, state, attacker, player(1), blocked ? blocker : null));
          assert.equal(blocked ? publicObject(game, blocker).damageMarked : 20 - state.players[1].life,
            phased ? 1 : 4, 'phased=' + phased);
        }
      });
  }
}

for (const blocked of [false, true]) {
  scenario('Doran respects its own range when assigning ' + (blocked ? 'blocked' : 'unblocked') + ' damage',
    ['Doran, the Siege Tower', turtle, wall], game => {
      for (const range of [2, 1]) {
        reset(game, {players: 4, range: [1, 1, range, 1]});
        add(game, 0, 'Fervor');
        const attacker = add(game, 0, turtle);
        add(game, 2, 'Doran, the Siege Tower');
        const blocker = add(game, 1, wall);
        const state = damageStep(game, declare(game, main(game, 4), attacker, player(1), blocked ? blocker : null));
        assert.equal(blocked ? publicObject(game, blocker).damageMarked : 20 - state.players[1].life,
          range === 1 ? 1 : 4, 'range=' + range);
      }
    });
}

function division(game, state) {
  state = advance(game, state, 'select_options');
  assert.equal(state.decision.choice_kind, 'distribution');
  return state.decision;
}

function allocate(game, decision, amounts) {
  const indices = [];
  for (const [name, amount] of amounts) {
    const option = decision.options.find(option => option.description === name);
    assert.ok(option, 'Missing ' + name + ' among ' + decision.options.map(o => o.description).join(', '));
    indices.push(...Array(amount).fill(option.index));
  }
  return game.dispatch({type: 'select_options', option_indices: indices});
}

for (const creature of [orgg, giant]) {
  scenario(creature + ' omits phased-out creatures from its damage recipients', [creature, turtle, wall, ...phasing], game => {
    reset(game);
    add(game, 0, 'Fervor');
    const attacker = add(game, 0, creature);
    add(game, 1, 'Omniscience');
    const hidden = add(game, 1, wall);
    const victim = add(game, 1, turtle);
    const spell = add(game, 1, 'Reality Ripple', 'hand');
    const state = phaseOut(game, main(game), spell, hidden);
    const decision = division(game, declare(game, state, attacker, player(1), null));
    assert.deepEqual(decision.options.map(o => o.description).sort(), ['Carol', turtle].sort());
    damageStep(game, allocate(game, decision, [[turtle, decision.max]]));
    assert.ok(!publicObject(game, victim), 'the chosen creature should die from lethal damage');
  });
}

for (const blocked of [false, true]) {
  for (const walker of [false, true]) {
    scenario('Butcher Orgg splits damage while attacking a ' + (walker ? 'planeswalker' : 'player')
      + (blocked ? ' with a blocker' : ' unblocked'), [orgg, wall, turtle, 'Jace Beleren'], game => {
      reset(game);
      add(game, 0, 'Fervor');
      const attacker = add(game, 0, orgg);
      const victim = add(game, 1, wall);
      const blocker = add(game, 1, turtle);
      const jace = add(game, 1, 'Jace Beleren');
      const decision = division(game, declare(game, main(game), attacker, walker ? planeswalker(jace) : player(1),
        blocked ? blocker : null));
      const state = damageStep(game, allocate(game, decision, [['Carol', 4], [wall, 2]]));
      assert.equal(state.players[1].life, 16);
      assert.equal(publicObject(game, victim).damageMarked, 2);
      assert.equal(publicObject(game, jace).loyalty, 3);
    });
  }
}

scenario('Butcher Orgg assigns no damage after its last blocker phases out', [orgg, turtle, wall, ...phasing], game => {
  reset(game);
  add(game, 0, 'Fervor');
  const attacker = add(game, 0, orgg);
  add(game, 1, 'Omniscience');
  const blocker = add(game, 1, turtle);
  const spare = add(game, 1, wall);
  const spell = add(game, 1, 'Reality Ripple', 'hand');
  const state = damageStep(game, phaseOut(game, declare(game, main(game), attacker, player(1), blocker), spell, blocker));
  assert.equal(state.players[1].life, 20);
  assert.equal(publicObject(game, spare).damageMarked, 0);
});

scenario('the reported damage chooser agrees with Defensive Formation', ['Defensive Formation', 'War Mammoth', wall], game => {
  reset(game);
  add(game, 0, 'Fervor');
  const mammoth = add(game, 0, 'War Mammoth');
  add(game, 1, 'Defensive Formation');
  const blocker = add(game, 1, wall);
  const decision = division(game, declare(game, main(game), mammoth, player(1), blocker));
  assert.equal(decision.player, 1);
  assert.equal(game.combatDamageAssignmentPlayer(BigInt(mammoth)), decision.player);
  assert.throws(() => game.setCombatDamageAssignmentForPlayer(0, BigInt(mammoth), BigInt(blocker), 3), /cannot assign/i);
  game.setCombatDamageAssignmentForPlayer(1, BigInt(mammoth), BigInt(blocker), 3);
});

function sharedBlocker(game, first = 'War Mammoth', second = 'Giant Warthog', support = []) {
  reset(game);
  add(game, 0, 'Fervor');
  for (const name of support) add(game, 0, name);
  const lead = add(game, 0, first);
  const other = add(game, 0, second);
  const guard = add(game, 1, 'Wall of Glare');
  advance(game, main(game), 'attackers');
  advance(game, attack(game, [[lead, player(1)], [other, player(1)]]), 'blockers');
  return {state: block(game, [[guard, lead], [guard, other]]), lead, other, guard};
}

const groupCards = ['War Mammoth', 'Giant Warthog', 'Wall of Glare'];
for (const firstAssigned of [0, 1, 2, 3]) {
  scenario('trample credits a later attacker for ' + (5 - firstAssigned) + ' damage to a shared blocker', groupCards,
    game => {
      const {state, guard} = sharedBlocker(game);
      const first = division(game, state);
      assert.equal(first.max, 3);
      const second = division(game, allocate(game, first, [['Carol', 3 - firstAssigned], ['Wall of Glare', firstAssigned]]));
      assert.equal(second.max, 5);
      const result = damageStep(game, allocate(game, second, [['Carol', firstAssigned], ['Wall of Glare', 5 - firstAssigned]]));
      assert.equal(result.players[1].life, 17);
      assert.ok(!publicObject(game, guard));
    });
}

const optionalUnblocked = new Map([
  ['Thorn Elemental', 7], ['Lone Wolf', 2], ['Pride of Lions', 4], ['Deathcoil Wurm', 7],
  ['Rhox', 5], ['Siege Behemoth', 7], ['Wolf Pack', 7], ['Imaryll, Elfhame Elite', 3], ['Wolverine, Claws Out', 4],
  ['Tornado Elemental', 6], ['Spinebiter', 3],
]);

function checkPlayerDamage(state, attacker, amount) {
  assert.equal(state.players[1].life, attacker === 'Spinebiter' ? 20 : 20 - amount);
  assert.equal(state.players[1].poison_counters, attacker === 'Spinebiter' ? amount : 0);
}

for (const [name, power] of optionalUnblocked) {
  scenario(name + ' can deal or decline damage after its last blocker phases out', [name, turtle, ...phasing], game => {
    for (const accept of [false, true]) {
      reset(game);
      add(game, 0, 'Fervor');
      const attacker = add(game, 0, name);
      add(game, 1, 'Omniscience');
      const blocker = add(game, 1, turtle);
      const spell = add(game, 1, 'Reality Ripple', 'hand');
      let state = phaseOut(game, declare(game, main(game), attacker, player(1), blocker), spell, blocker);
      state = advance(game, state, 'select_options');
      assert.match(state.decision.description, /unblocked|weren.t blocked/i);
      const answer = state.decision.options.find(option => new RegExp(accept ? '^yes' : '^no', 'i').test(option.description));
      assert.ok(answer);
      state = damageStep(game, game.dispatch({type:'select_options', option_indices:[answer.index]}));
      checkPlayerDamage(state, name, accept ? power : 0);
    }
  });
}

scenario('an illegal combined trample assignment restarts the player’s whole assignment', groupCards, game => {
  const {state, guard} = sharedBlocker(game);
  let prompt = division(game, state);
  prompt = division(game, allocate(game, prompt, [['Carol', 3]]));
  prompt = division(game, allocate(game, prompt, [['Carol', 5]]));
  assert.equal(prompt.max, 3);
  assert.equal(game.uiState().players[1].life, 20);
  assert.equal(publicObject(game, guard).damageMarked, 0);
  prompt = division(game, allocate(game, prompt, [['Carol', 3]]));
  const result = damageStep(game, allocate(game, prompt, [['Wall of Glare', 5]]));
  assert.equal(result.players[1].life, 17);
});

scenario('trample over planeswalkers credits damage a later attacker assigns to loyalty',
  ["Thrasta, Tempest's Roar", giant, 'Jace Beleren', wall], game => {
    reset(game);
    add(game, 0, 'Fervor');
    const thrasta = add(game, 0, "Thrasta, Tempest's Roar");
    const partner = add(game, 0, giant);
    const walker = add(game, 1, 'Jace Beleren');
    add(game, 1, wall);
    advance(game, main(game), 'attackers');
    advance(game, attack(game, [[thrasta, planeswalker(walker)], [partner, planeswalker(walker)]]), 'blockers');
    const first = division(game, block(game, []));
    assert.equal(first.max, 7);
    const next = division(game, allocate(game, first, [['Carol', 7]]));
    const state = damageStep(game, allocate(game, next, [['Jace Beleren', 4]]));
    assert.equal(state.players[1].life, 13);
    assert.ok(!publicObject(game, walker));
  });

for (const name of toughnessSources) {
  scenario(name + ' applies to a blocking creature only while active', [name, 'Ancient Crab', turtle, 'Omniscience', 'Clever Concealment'], game => {
    for (const phased of [false, true]) {
      reset(game);
      add(game, 0, 'Fervor');
      const crab = add(game, 0, 'Ancient Crab');
      const blocker = add(game, 1, turtle);
      const source = add(game, 1, name);
      add(game, 1, 'Omniscience');
      const spell = add(game, 1, 'Clever Concealment', 'hand');
      let state = main(game);
      if (phased) state = phaseOut(game, state, spell, source);
      damageStep(game, declare(game, state, crab, player(1), blocker));
      const expected = phased || name === 'Baldin, Century Herdmaster' ? 1 : 4;
      assert.equal(publicObject(game, crab)?.damageMarked, expected, 'phased=' + phased);
    }
  });
}

for (const name of [orgg, giant]) {
  scenario(name + ' assigns no combat damage after its attacked planeswalker phases out', [name, 'Jace Beleren', wall, 'Omniscience', 'Clever Concealment'], game => {
    reset(game);
    add(game, 0, 'Fervor');
    const attacker = add(game, 0, name);
    add(game, 1, 'Omniscience');
    const walker = add(game, 1, 'Jace Beleren');
    const creature = add(game, 1, wall);
    const spell = add(game, 1, 'Clever Concealment', 'hand');
    const state = damageStep(game, phaseOut(game, declare(game, main(game), attacker, planeswalker(walker), null), spell, walker));
    assert.equal(state.players[1].life, 20);
    assert.equal(publicObject(game, creature).damageMarked, 0);
  });
}

for (const walker of [false, true]) {
  scenario('Butcher Orgg can assign all six damage to a defender while attacking their ' + (walker ? 'planeswalker' : 'battle'),
    [orgg, 'Jace Beleren', 'Invasion of Zendikar', wall], game => {
      reset(game);
      add(game, 0, 'Fervor');
      const attacker = add(game, 0, orgg);
      add(game, 1, wall);
      const permanent = walker ? add(game, 1, 'Jace Beleren') : add(game, 0, 'Invasion of Zendikar');
      const target = walker ? planeswalker(permanent) : {kind: 'battle', object: permanent};
      const before = walker ? publicObject(game, permanent).loyalty : publicObject(game, permanent).defense;
      const choice = division(game, declare(game, main(game), attacker, target, null));
      const state = damageStep(game, allocate(game, choice, [['Carol', 6]]));
      assert.equal(state.players[1].life, 14);
      assert.equal(walker ? publicObject(game, permanent).loyalty : publicObject(game, permanent).defense, before);
    });
}

scenario('Butcher Orgg can use a defending teammate’s blocker only in its ordinary assignment',
  [orgg, wall, turtle], game => {
    for (const useFree of [true, false]) {
      reset(game, {players: 4, team: true});
      add(game, 0, 'Fervor');
      const attacker = add(game, 0, orgg);
      const ordinary = add(game, 3, wall);
      const free = add(game, 2, turtle);
      const start = finishPuzzlePregame(game, {players: 4});
      const initialLife = start.players[2].life;
      const choice = division(game, declare(game, start, attacker, player(2), ordinary));
      assert.throws(() => allocate(game, choice, [['Bob', 3], [wall, 3]]), /recipient|defending player/i);
      const state = damageStep(game, allocate(game, choice, useFree ? [['Bob', 4], [turtle, 2]] : [[wall, 6]]));
      assert.equal(state.players[2].life, initialLife - (useFree ? 4 : 0));
      assert.equal(publicObject(game, free).damageMarked, useFree ? 2 : 0);
      assert.equal(Boolean(publicObject(game, ordinary)), useFree);
    }
  });

scenario('a lone trampler must assign lethal before damage can reach the player', ['War Mammoth', wall], game => {
  reset(game);
  add(game, 0, 'Fervor');
  const mammoth = add(game, 0, 'War Mammoth');
  const guard = add(game, 1, wall);
  const decision = division(game, declare(game, main(game), mammoth, player(1), guard));
  assert.throws(() => allocate(game, decision, [['Carol', 1], [wall, 2]]), /lethal/i);
  const state = damageStep(game, allocate(game, decision, [[wall, 3]]));
  assert.equal(state.players[1].life, 20);
  assert.equal(publicObject(game, guard).damageMarked, 3);
});

scenario('a later deathtouch assignment satisfies a shared blocker’s lethal threshold',
  ['War Mammoth', 'Battering Sliver', 'Venom Sliver', 'Wall of Glare'], game => {
    const {state, guard} = sharedBlocker(game, 'War Mammoth', 'Battering Sliver', ['Venom Sliver']);
    const first = division(game, state);
    const second = division(game, allocate(game, first, [['Carol', 3]]));
    assert.equal(second.max, 4);
    const result = damageStep(game, allocate(game, second, [['Wall of Glare', 1], ['Carol', 3]]));
    assert.equal(result.players[1].life, 14);
    assert.ok(!publicObject(game, guard));
  });

scenario('a double-striking Lone Wolf may decide separately in each damage step',
  ['Lone Wolf', 'True Conviction', turtle, ...phasing], game => {
    for (const choices of [[true, false], [false, true], [false, false], [true, true]]) {
      reset(game);
      add(game, 0, 'Fervor');
      add(game, 0, 'True Conviction');
      const wolf = add(game, 0, 'Lone Wolf');
      add(game, 1, 'Omniscience');
      const blocker = add(game, 1, turtle);
      const spell = add(game, 1, 'Reality Ripple', 'hand');
      let state = phaseOut(game, declare(game, main(game), wolf, player(1), blocker), spell, blocker);
      let total = 0;
      for (const accept of choices) {
        state = advance(game, state, 'select_options');
        assert.match(state.decision.description, /unblocked|weren.t blocked/i);
        const option = state.decision.options.find(option => new RegExp(accept ? '^yes' : '^no', 'i').test(option.description));
        assert.ok(option);
        state = game.dispatch({type:'select_options', option_indices:[option.index]});
        total += accept ? 2 : 0;
        assert.equal(state.players[1].life, 20 - total);
        assert.equal(state.players[0].life, 20 + total);
      }
    }
  });

for (const players of [2, 4]) {
  scenario('a blocking Butcher Orgg can divide its damage among one defending player and their creatures at a table of ' + players,
    [orgg, turtle, wall], game => {
      reset(game, {players});
      add(game, 0, 'Fervor');
      const attacker = add(game, 0, turtle);
      const butcher = add(game, 1, orgg);
      const recipient = players === 2 ? 1 : 2;
      const victim = add(game, recipient, wall);
      const decision = division(game, declare(game, main(game, players), attacker, player(1), butcher));
      assert.equal(decision.player, 1);
      assert.ok(decision.options.some(o => o.description === orgg));
      assert.throws(() => allocate(game, decision, [[turtle, 2], [wall, 4]]), /recipient|defending player/i);
      if (players > 2) {
        assert.throws(() => allocate(game, decision, [['Carol', 2], [wall, 4]]), /recipient|defending player/i);
      }
      const result = damageStep(game, allocate(game, decision, [[players === 2 ? 'Carol' : 'Bob', 3], [wall, 3]]));
      assert.equal(result.players[recipient].life, 17);
      assert.equal(publicObject(game, victim).damageMarked, 3);
      assert.equal(publicObject(game, attacker).damageMarked, 0);
    });
}

scenario('a blocking Butcher Orgg uses its own range among the active player’s opponents',
  [orgg, turtle, wall], game => {
    reset(game, {players:4, range:[1,1,1,1]});
    add(game, 0, 'Fervor');
    const attacker = add(game, 0, turtle);
    const butcher = add(game, 1, orgg);
    const victim = add(game, 2, wall);
    add(game, 3, 'Grizzly Bears');
    const decision = division(game, declare(game, main(game, 4), attacker, player(1), butcher));
    assert.ok(decision.options.some(o => o.description === 'Bob'));
    assert.ok(decision.options.every(o => !['Dan', 'Grizzly Bears', 'Alice'].includes(o.description)));
    const state = damageStep(game, allocate(game, decision, [['Bob', 4], [wall, 2]]));
    assert.equal(state.players[2].life, 16);
    assert.equal(publicObject(game, victim).damageMarked, 2);
  });

for (const [name, power] of optionalUnblocked) {
  scenario(name + ' can use its optional assignment with its blocker still present', [name, wall], game => {
    reset(game);
    add(game, 0, 'Fervor');
    const attacker = add(game, 0, name);
    const blocker = add(game, 1, wall);
    const prompt = division(game, declare(game, main(game), attacker, player(1), blocker));
    assert.equal(prompt.max, power);
    assert.throws(() => allocate(game, prompt, [['Carol', 1], [wall, power - 1]]), /split|recipient/i);
    const result = damageStep(game, allocate(game, prompt, [['Carol', power]]));
    checkPlayerDamage(result, name, power);
    assert.equal(publicObject(game, blocker).damageMarked, 0);
  });
}

scenario('Proud Wildbonder still assigns trample damage when its last blocker phases out', ['Proud Wildbonder', turtle, ...phasing], game => {
  reset(game);
  add(game, 0, 'Fervor');
  const attacker = add(game, 0, 'Proud Wildbonder');
  add(game, 1, 'Omniscience');
  const blocker = add(game, 1, turtle);
  const spell = add(game, 1, 'Reality Ripple', 'hand');
  const state = damageStep(game, phaseOut(game, declare(game, main(game), attacker, player(1), blocker), spell, blocker));
  assert.equal(state.players[1].life, 16);
});

for (const walkerLeaves of [false, true]) {
  scenario("Proud Wildbonder lets Thrasta trample over a planeswalker as though unblocked, with the planeswalker " +
    (walkerLeaves ? 'gone' : 'present'), ["Thrasta, Tempest's Roar", 'Proud Wildbonder', 'Jace Beleren', wall, 'Omniscience', 'Clever Concealment'], game => {
    reset(game);
    const attacker = add(game, 0, "Thrasta, Tempest's Roar");
    add(game, 0, 'Proud Wildbonder');
    const blocker = add(game, 1, wall);
    const walker = add(game, 1, 'Jace Beleren');
    add(game, 1, 'Omniscience');
    const spell = add(game, 1, 'Clever Concealment', 'hand');
    let state = declare(game, main(game), attacker, planeswalker(walker), blocker);
    if (walkerLeaves) state = phaseOut(game, state, spell, walker);
    const choice = division(game, state);
    assert.throws(() => allocate(game, choice, [[wall, 1], ['Carol', 6]]), /lethal|loyalty/i);
    if (!walkerLeaves) {
      assert.throws(() => allocate(game, choice, [['Jace Beleren', 2], ['Carol', 5]]), /lethal|loyalty/i);
    }
    const amounts = walkerLeaves ? [['Carol', 7]] : [['Jace Beleren', 3], ['Carol', 4]];
    state = damageStep(game, allocate(game, choice, amounts));
    assert.equal(state.players[1].life, walkerLeaves ? 13 : 16);
    assert.equal(publicObject(game, blocker).damageMarked, 0);
    if (!walkerLeaves) assert.ok(!publicObject(game, walker));
  });
}

scenario('Manabrew can submit a blocking Butcher Orgg’s division to another defending player',
  [orgg, turtle, wall], game => {
    reset(game, {players:4});
    add(game, 0, 'Fervor');
    const attacker = add(game, 0, turtle);
    const butcher = add(game, 1, orgg);
    const victim = add(game, 2, wall);
    division(game, declare(game, main(game, 4), attacker, player(1), butcher));
    game.manabrewAttach('damage-assignment', new Uint8Array([0, 1, 2, 3]), false);
    let view = game.manabrewView(1);
    const visited = new Set();
    while (view.prompt?.input?.type === 'chooseNumber') {
      const input = view.prompt.input;
      const title = input.presentation.title;
      assert.ok(!visited.has(title), 'repeated distribution prompt: ' + title);
      visited.add(title);
      const chosenNumber = title === 'Amount for Bob' ? 4 : title === 'Amount for ' + wall ? 2 : 0;
      view = game.manabrewRespond(1, view.prompt.promptId, {type:'chooseNumber', output:{type:'numberDecision', chosenNumber}});
      assert.ok(!view.error, view.error?.message);
    }
    assert.ok(visited.has('Amount for Bob'));
    assert.ok(visited.has('Amount for ' + wall));
    const state = damageStep(game, game.uiState());
    assert.equal(state.players[2].life, 16);
    assert.equal(publicObject(game, victim).damageMarked, 2);
  });

scenario('an illegal assignment restores the player’s earlier division against a different blocker',
  ['Lone Wolf', 'Thorn Elemental', wall, turtle], game => {
    reset(game);
    add(game, 0, 'Fervor');
    const wolf = add(game, 0, 'Lone Wolf');
    const elemental = add(game, 0, 'Thorn Elemental');
    const left = add(game, 1, wall);
    const right = add(game, 1, turtle);
    advance(game, main(game), 'attackers');
    advance(game, attack(game, [[wolf, player(1)], [elemental, player(1)]]), 'blockers');
    let prompt = division(game, block(game, [[left, wolf], [right, elemental]]));
    prompt = division(game, allocate(game, prompt, [['Carol', 2]]));
    prompt = division(game, allocate(game, prompt, [['Carol', 1], [turtle, 6]]));
    assert.equal(prompt.max, 2);
    assert.match(prompt.description, /reassign/i);
    prompt = division(game, allocate(game, prompt, [[wall, 2]]));
    const state = damageStep(game, allocate(game, prompt, [['Carol', 7]]));
    assert.equal(state.players[1].life, 13);
    assert.equal(publicObject(game, left).damageMarked, 2);
  });
