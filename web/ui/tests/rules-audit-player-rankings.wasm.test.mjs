import assert from 'node:assert/strict';
import test from 'node:test';
import {finishPuzzlePregame, passToFirstMain} from './fixtures/native-game-setup.mjs';
import {WasmGame, castWithOmniscience, passPriority, registerCatalogCards} from './fixtures/rules-audit-game.mjs';

const dethrone = [
  'Enraged Revolutionary', "Grenzo's Cutthroat", "Marchesa's Emissary",
  "Marchesa's Infiltrator", "Marchesa's Smuggler", 'Marchesa, the Black Rose',
  'Park Heights Maverick', 'Treasonous Ogre', 'Scourge of the Throne',
];
const preacher = 'Preacher of the Schism';
const breena = 'Breena, the Demagogue';

function attack(game, name, {life = [20, 25, 30, 20], limited = true,
  teams = false, permanents = [], hand = [], prepare} = {}) {
  game.resetEmpty(['Alice', 'Bob', 'Carol', 'Dan'], 20, 4);
  if (teams) game.setTeams([[0, 2], [1, 3]]);
  if (limited) game.setLimitedRangeOfInfluence([1, 1, 1, 1]);
  life.forEach((total, seat) => game.addLifeDelta(seat, total - 20));
  game.addCardToZone(0, 'Fervor', 'battlefield', true);
  for (const permanent of permanents) game.addCardToZone(0, permanent, 'battlefield', true);
  const creature = Number(game.addCardToZone(0, name, 'battlefield', true));
  const cards = hand.map(card => game.addCardToZone(0, card, 'hand', true));
  prepare?.(game);
  finishPuzzlePregame(game, {players: 4});
  let state = passToFirstMain(game);
  for (let i = 0; i < 25 && state.decision.kind === 'priority'; i++) state = passPriority(game);
  assert.equal(state.decision.kind, 'attackers');
  const initialHand = state.players[0].hand_size;
  state = game.dispatch({type: 'declare_attackers', declarations: [
    {creature, target: {kind: 'player', player: 1}},
  ]});
  if (state.decision.choice_kind === 'trigger_order') {
    state = game.dispatch({type: 'select_options', option_indices: state.decision.options.map(o => o.index)});
  }
  return {state, creature, cards, initialHand};
}

function resolveStack(game, state) {
  for (let i = 0; state.stack_objects.length && i < 45; i++) {
    assert.equal(state.decision.kind, 'priority');
    state = passPriority(game);
  }
  assert.equal(state.stack_objects.length, 0);
  return state;
}

function powerCounters(state, id) {
  const card = state.players[0].battlefield.find(card => Number(card.id) === id);
  return card.counters.find(counter => counter.kind === '+1/+1')?.amount ?? 0;
}

for (const name of [...dethrone, 'Undercover Butler', preacher]) {
  test(name + ' ranks the attacked player within its controller’s range', () => {
    const game = new WasmGame();
    try {
      registerCatalogCards(game, [name, 'Fervor', 'Mountain']);
      for (const [options, count] of [
        [{}, name === 'Scourge of the Throne' ? 2 : 1],
        [{limited: false}, 0],
        [{life: [20, 20, 30, 20]}, ['Scourge of the Throne', preacher].includes(name) ? 2 : 1],
      ]) {
        const {state, creature, initialHand} = attack(game, name, options);
        assert.equal(state.stack_objects.length, count);
        const resolved = resolveStack(game, state);
        if (dethrone.includes(name)) assert.equal(powerCounters(resolved, creature), Number(count > 0));
        if (name === preacher) {
          assert.equal(resolved.players[0].hand_size - initialHand, Number(count === 2));
          assert.equal(resolved.players[0].life, 20 - Number(count === 2));
          assert.equal(resolved.players[0].battlefield.filter(c => c.name === 'Vampire Token').length, Number(count > 0));
        }
      }
    } finally {
      game.free();
    }
  });
}

test('two instances of dethrone put two counters on the attacker', () => {
  const game = new WasmGame();
  try {
    const name = 'Enraged Revolutionary';
    registerCatalogCards(game, [name, 'Marchesa, the Black Rose', 'Fervor', 'Mountain']);
    const {state, creature} = attack(game, name, {permanents: ['Marchesa, the Black Rose']});
    assert.equal(state.stack_objects.length, 2);
    assert.equal(powerCounters(resolveStack(game, state), creature), 2);
  } finally {
    game.free();
  }
});

test('a teammate can outrank Preacher’s controller or tie with them', () => {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, [preacher, 'Fervor', 'Mountain']);
    for (const [teammateLife, count] of [[30, 0], [25, 1], [19, 1]]) {
      const {state, initialHand} = attack(game, preacher, {teams: true, limited: false, life: [25, 20, teammateLife, 19]});
      assert.equal(state.stack_objects.length, count);
      assert.equal(resolveStack(game, state).players[0].hand_size - initialHand, count);
    }
  } finally {
    game.free();
  }
});

test('Breena needs another visible opponent with strictly less life', () => {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, [breena, 'Fervor', 'Mountain']);
    for (const [limited, danLife, count] of [[true, 25, 0], [true, 24, 1], [false, 25, 1]]) {
      const {state} = attack(game, breena, {limited, life: [20, 25, 5, danLife]});
      assert.equal(state.stack_objects.length, count);
    }
  } finally {
    game.free();
  }
});

test('after Lightning Bolt changes the ranking, Scourge rechecks its extra combat and dethrone still resolves', () => {
  const game = new WasmGame();
  try {
    const name = 'Scourge of the Throne';
    registerCatalogCards(game, [name, 'Fervor', 'Mountain', 'Omniscience', 'Lightning Bolt']);
    let {state, creature, cards} = attack(game, name, {
      life: [20, 22, 30, 20], permanents: ['Omniscience'], hand: ['Lightning Bolt'],
    });
    assert.equal(state.stack_objects.length, 2);
    state = castWithOmniscience(game, state, cards[0]);
    const bob = state.decision.requirements[0].legal_targets.find(t => t.kind === 'player' && t.player === 1);
    assert.ok(bob);
    state = game.dispatch({type: 'select_targets', targets: [bob]});
    state = resolveStack(game, state);
    assert.equal(state.players[1].life, 19);
    assert.equal(powerCounters(state, creature), 1);
    assert.equal(state.players[0].battlefield.find(c => Number(c.id) === creature).tapped, true);
  } finally {
    game.free();
  }
});


test('Battle Angels independently compares the damaged player’s hand, lands, and life', () => {
  const game = new WasmGame();
  try {
    const name = 'Battle Angels of Tyr';
    registerCatalogCards(game, [name, 'Fervor', 'Mountain']);
    for (const [limited, danHand, danLands, danLife, draw, treasure, lifeGain] of [
      [true, 0, 0, 20, 1, 1, 3],
      [false, 0, 0, 20, 0, 0, 0],
      [true, 3, 0, 20, 0, 1, 3],
      [true, 0, 3, 20, 1, 0, 3],
      [true, 0, 0, 26, 1, 1, 0],
    ]) {
      let {state, initialHand} = attack(game, name, {
        limited, life: [20, 30, 38, danLife],
        prepare(game) {
          for (const [seat, hand, lands] of [[1, 3, 3], [2, 5, 5], [3, danHand, danLands]]) {
            for (let i = 0; i < hand; i++) game.addCardToZone(seat, 'Mountain', 'hand', true);
            for (let i = 0; i < lands; i++) game.addCardToZone(seat, 'Mountain', 'battlefield', true);
          }
        },
      });
      for (let i = 0; i < 80 && !/main/i.test(state.phase); i++) {
        if (state.decision.kind === 'priority') state = passPriority(game);
        else if (state.decision.kind === 'blockers') state = game.dispatch({type: 'declare_blockers', declarations: []});
        else {
          assert.equal(state.decision.source_name, name);
          const declineMyriad = state.decision.options.find(option => option.description === 'No');
          assert.ok(declineMyriad);
          state = game.dispatch({type: 'select_options', option_indices: [declineMyriad.index]});
        }
      }
      assert.match(state.phase, /main/i);
      assert.equal(state.players[1].life, 26);
      assert.equal(state.players[0].hand_size - initialHand, draw);
      assert.equal(state.players[0].battlefield.filter(c => c.name === 'Treasure Token').length, treasure);
      assert.equal(state.players[0].life, 20 + lifeGain);
    }
  } finally {
    game.free();
  }
});

test('Preacher checks its while clause when it attacks', () => {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, [preacher, 'Fervor', 'Mountain', 'Omniscience', 'Lightning Bolt']);
    let {state, cards, initialHand} = attack(game, preacher, {
      life: [22, 22, 30, 20], permanents: ['Omniscience'], hand: ['Lightning Bolt'],
    });
    assert.equal(state.stack_objects.length, 2);
    state = castWithOmniscience(game, state, cards[0]);
    const alice = state.decision.requirements[0].legal_targets.find(t => t.kind === 'player' && t.player === 0);
    assert.ok(alice);
    state = game.dispatch({type: 'select_targets', targets: [alice]});
    state = resolveStack(game, state);
    assert.equal(state.players[0].hand_size, initialHand);
    assert.equal(state.players[0].life, 18);
    assert.equal(state.players[0].battlefield.filter(c => c.name === 'Vampire Token').length, 1);
  } finally {
    game.free();
  }
});

test('Norn’s Decree reads poisoned defenders from the enchantment controller’s seat', () => {
  const game = new WasmGame();
  try {
    const decree = "Norn's Decree";
    registerCatalogCards(game, [decree, 'Caress of Phyrexia', 'Grizzly Bears', 'Fervor', 'Omniscience', 'Mountain']);
    for (const [limited, poisoned, expected] of [[true, 1, 0], [true, 3, 1], [false, 1, 1]]) {
      game.resetEmpty(['Bob', 'Carol', 'Dan', 'Alice'], 20, 4);
      if (limited) game.setLimitedRangeOfInfluence([1, 1, 1, 1]);
      game.addCardToZone(3, decree, 'battlefield', true);
      game.addCardToZone(0, 'Omniscience', 'battlefield', true);
      game.addCardToZone(0, 'Fervor', 'battlefield', true);
      const bears = [1, 3].map(() => Number(game.addCardToZone(0, 'Grizzly Bears', 'battlefield', true)));
      const caress = game.addCardToZone(0, 'Caress of Phyrexia', 'hand', true);
      finishPuzzlePregame(game, {players: 4});
      let state = castWithOmniscience(game, passToFirstMain(game), caress);
      const target = state.decision.requirements[0].legal_targets.find(t => t.kind === 'player' && t.player === poisoned);
      assert.ok(target);
      state = game.dispatch({type: 'select_targets', targets: [target]});
      state = resolveStack(game, state);
      assert.equal(state.players[poisoned].life, 17);
      for (let i = 0; i < 25 && state.decision.kind === 'priority'; i++) state = passPriority(game);
      assert.equal(state.decision.kind, 'attackers');
      state = game.dispatch({type: 'declare_attackers', declarations:
        [1, 3].map((player, i) => ({creature: bears[i], target: {kind: 'player', player}})),
      });
      assert.equal(state.stack_objects.filter(card => card.name === decree).length, expected);
    }
  } finally {
    game.free();
  }
});

test('Dack’s Duplicate keeps dethrone when copying a creature without it', () => {
  const game = new WasmGame();
  try {
    const name = "Dack's Duplicate";
    registerCatalogCards(game, [name, 'Grizzly Bears', 'Omniscience', 'Mountain']);
    game.resetEmpty(['Alice', 'Bob', 'Carol', 'Dan'], 20, 4);
    game.setLimitedRangeOfInfluence([1, 1, 1, 1]);
    game.addLifeDelta(1, 5);
    game.addLifeDelta(2, 10);
    game.addCardToZone(0, 'Omniscience', 'battlefield', true);
    game.addCardToZone(1, 'Grizzly Bears', 'battlefield', true);
    const spell = game.addCardToZone(0, name, 'hand', true);
    finishPuzzlePregame(game, {players: 4});
    let state = castWithOmniscience(game, passToFirstMain(game), spell);
    for (let i = 0; i < 10 && state.decision.kind === 'priority'; i++) state = passPriority(game);
    const choice = state.decision.options.find(o => o.description === 'Enter as a copy of Grizzly Bears');
    assert.ok(choice);
    state = game.dispatch({type: 'select_options', option_indices: [choice.index]});
    for (let i = 0; i < 30 && state.decision.kind === 'priority'; i++) state = passPriority(game);
    assert.equal(state.decision.kind, 'attackers');
    const copy = Number(state.players[0].battlefield.find(c => c.name === 'Grizzly Bears').id);
    state = game.dispatch({type: 'declare_attackers', declarations: [
      {creature: copy, target: {kind: 'player', player: 1}},
    ]});
    assert.equal(state.stack_objects.length, 1);
    assert.equal(powerCounters(resolveStack(game, state), copy), 1);
  } finally {
    game.free();
  }
});

for (const [name, rankedResource] of [
  ['Ghazbán Ogre', 'life'], ['Wild Dogs', 'life'], ['Sokenzan Renegade', 'hand'],
  ['Wild Mammoth', 'creatures'], ['Thoughtbound Primoc', 'Wizards'],
]) {
  test(name + ' changes control at upkeep when only the visible leader qualifies', () => {
    const game = new WasmGame();
    try {
      const filler = rankedResource === 'Wizards' ? 'Prodigal Sorcerer' : 'Grizzly Bears';
      registerCatalogCards(game, [name, filler, 'Mountain']);
      for (const [limited, controller] of [[true, 1], [false, 0]]) {
        game.resetEmpty(['Alice', 'Bob', 'Carol', 'Dan'], 20, 4);
        if (limited) game.setLimitedRangeOfInfluence([1, 1, 1, 1]);
        game.addCardToZone(0, name, 'battlefield', true);
        for (const seat of [1, 2]) {
          if (rankedResource === 'life') game.addLifeDelta(seat, 5);
          else for (let i = 0; i < 2; i++) {
            const inHand = rankedResource === 'hand';
            game.addCardToZone(seat, inHand ? 'Mountain' : filler, inHand ? 'hand' : 'battlefield', true);
          }
        }
        finishPuzzlePregame(game, {players: 4});
        const state = passToFirstMain(game);
        assert.ok(state.players[controller].battlefield.some(card => card.name === name));
      }
    } finally {
      game.free();
    }
  });
}

for (const name of ['Greener Pastures', 'Rivalry']) {
  test(name + ' compares the active player’s lands from the enchantment controller’s seat', () => {
    const game = new WasmGame();
    try {
      registerCatalogCards(game, [name, 'Mountain']);
      for (const [controller, limited, triggers] of [[0, true, true], [1, true, false], [0, false, false]]) {
        game.resetEmpty(['Alice', 'Bob', 'Carol', 'Dan'], 20, 4);
        if (limited) game.setLimitedRangeOfInfluence([1, 1, 1, 1]);
        game.addCardToZone(controller, name, 'battlefield', true);
        for (const [seat, lands] of [[0, 3], [1, 1], [2, 5], [3, 1]]) {
          for (let i = 0; i < lands; i++) game.addCardToZone(seat, 'Mountain', 'battlefield', true);
        }
        finishPuzzlePregame(game, {players: 4});
        const {players: [alice]} = passToFirstMain(game);
        if (name === 'Rivalry') assert.equal(alice.life, triggers ? 18 : 20);
        else assert.equal(alice.battlefield.filter(card => card.name === 'Saproling Token').length, Number(triggers));
      }
    } finally {
      game.free();
    }
  });
}

const skyguard = 'Suppressor Skyguard';
const najeela = 'Najeela, the Blade-Blossom';

function skyguardGame(run, {seats = ['Alice', 'Bob', 'Carol'], teams, limited, shieldSeat = 1, withNajeela = false} = {}) {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, [skyguard, najeela, 'Jace Beleren', 'Elvish Warrior', 'Grizzly Bears', 'Fervor', 'Mountain']);
    game.resetEmpty(seats, 20, 4);
    if (teams) game.setTeams(teams);
    if (limited) game.setLimitedRangeOfInfluence(seats.map(() => 1));
    const bob = shieldSeat;
    game.addCardToZone(bob, skyguard, 'battlefield', true);
    if (withNajeela) game.addCardToZone(bob, najeela, 'battlefield', true);
    game.addCardToZone(0, 'Fervor', 'battlefield', true);
    const walker = Number(game.addCardToZone(2, 'Jace Beleren', 'battlefield', true));
    const warrior = Number(game.addCardToZone(0, 'Elvish Warrior', 'battlefield', true));
    const bears = Number(game.addCardToZone(0, 'Grizzly Bears', 'battlefield', true));
    finishPuzzlePregame(game, {players: seats.length});
    let state = passToFirstMain(game);
    for (let i = 0; i < 30 && state.decision.kind === 'priority'; i++) state = passPriority(game);
    assert.equal(state.decision.kind, 'attackers');
    run(game, {warrior, bears, walker});
  } finally {
    game.free();
  }
}

function finishCombat(game, state, {choose, blockers} = {}) {
  for (let i = 0; i < 80 && !/main/i.test(state.phase); i++) {
    if (state.decision.kind === 'priority') state = passPriority(game);
    else if (state.decision.kind === 'blockers') {
      state = game.dispatch({type: 'declare_blockers', declarations: blockers?.(state.decision) ?? []});
    } else {
      assert.ok(choose, JSON.stringify(state.decision));
      state = choose(state.decision);
    }
  }
  assert.match(state.phase, /second main/i);
  return state;
}

function blockIfLegal(game, state, attacker, blocker) {
  let blocked = false;
  const result = finishCombat(game, state, {
    blockers(decision) {
      const options = decision.blocker_options.find(option => Number(option.attacker) === attacker);
      if (!options?.valid_blockers.some(card => Number(card.id) === blocker)) return [];
      blocked = true;
      return [{blocker, blocking: attacker}];
    },
  });
  return {players: result.players, blocked};
}

test('Suppressor Skyguard distinguishes attacking a player from attacking their planeswalker', () => {
  for (const attacksWalker of [true, false]) {
    skyguardGame((game, {warrior, bears, walker}) => {
      let state = game.dispatch({type: 'declare_attackers', declarations: [
        {creature: warrior, target: {kind: 'player', player: 1}},
        {creature: bears, target: attacksWalker ? {kind: 'planeswalker', object: walker} : {kind: 'player', player: 2}},
      ]});
      assert.equal(state.stack_objects.filter(c => c.name === skyguard).length, Number(attacksWalker));
      state = finishCombat(game, state);
      assert.equal(state.players[1].life, attacksWalker ? 20 : 18);
    });
  }
});

test('Suppressor Skyguard rechecks direct attacks when an attacking token enters', () => {
  for (const [first, tokenTarget, bobLife, carolLife] of [
    [najeela, 'Carol', 18, 19],
    [skyguard, 'Carol', 20, 19],
    [najeela, 'Jace Beleren', 20, 20],
  ]) {
    skyguardGame((game, {warrior}) => {
      const declared = game.dispatch({type: 'declare_attackers', declarations: [
        {creature: warrior, target: {kind: 'player', player: 1}},
      ]});
      assert.equal(declared.decision.choice_kind, 'trigger_order');
      const order = declared.decision.options;
      const top = order.find(o => o.description.startsWith(first));
      assert.ok(top);
      const state = game.dispatch({type: 'select_options', option_indices: [
        top.index, ...order.filter(o => o.index !== top.index).map(o => o.index),
      ]});
      const result = finishCombat(game, state, {choose(decision) {
        assert.equal(decision.kind, 'select_options');
        const choice = decision.options.find(o => o.description === (decision.choice_kind === 'boolean' ? 'Yes' : tokenTarget));
        assert.ok(choice);
        return game.dispatch({type: 'select_options', option_indices: [choice.index]});
      }});
      assert.ok(result.players[0].battlefield.some(c => c.name === 'Warrior Token'));
      assert.deepEqual(result.players.map(p => p.life), [20, bobLife, carolLife]);
    }, {withNajeela: true});
  }
});

test('Suppressor Skyguard requires a visible unattacked opponent of the attacking player', () => {
  for (const limited of [true, false]) {
    skyguardGame((game, {warrior}) => {
      const state = game.dispatch({type: 'declare_attackers', declarations: [
        {creature: warrior, target: {kind: 'player', player: 3}},
      ]});
      assert.equal(state.stack_objects.filter(c => c.name === skyguard).length, Number(!limited));
      assert.equal(finishCombat(game, state).players[3].life, limited ? 18 : 20);
    }, {seats: ['Alice', 'Carol', 'Dan', 'Bob'], teams: [[0, 2], [1, 3]], limited, shieldSeat: 3});
  }
});

test('Undercover Butler keeps its evasion after the defending player loses the lead', () => {
  const game = new WasmGame();
  const name = 'Undercover Butler';
  try {
    registerCatalogCards(game, [name, 'Mountain', 'Fervor', 'Omniscience', 'Lightning Bolt', 'Grizzly Bears']);
    for (const limited of [true, false]) {
      let blocker;
      let {state, creature, cards} = attack(game, name, {
        limited, life: [20, 22, 30, 20], permanents: ['Omniscience'], hand: ['Lightning Bolt'],
        prepare(game) { blocker = Number(game.addCardToZone(1, 'Grizzly Bears', 'battlefield', true)); },
      });
      assert.equal(state.stack_objects.length, Number(limited));
      state = castWithOmniscience(game, state, cards[0]);
      const bob = state.decision.requirements[0].legal_targets.find(t => t.kind === 'player' && t.player === 1);
      assert.ok(bob);
      state = game.dispatch({type: 'select_targets', targets: [bob]});
      state = resolveStack(game, state);
      const {players, blocked} = blockIfLegal(game, state, creature, blocker);
      assert.equal(blocked, !limited);
      assert.equal(players[1].life, limited ? 17 : 19);
    }
  } finally {
    game.free();
  }
});

test('Seraphic Greatsword creates an attacking Angel when the defender leads within range', () => {
  const game = new WasmGame();
  const name = 'Seraphic Greatsword';
  try {
    registerCatalogCards(game, [name, 'Grizzly Bears', 'Fervor', 'Mountain']);
    for (const [limited, bobLife, carolLife, expected] of [[false, 30, 25, true], [true, 25, 30, true], [false, 25, 30, false]]) {
      game.resetEmpty(['Alice', 'Bob', 'Carol', 'Dan'], 20, 4);
      if (limited) game.setLimitedRangeOfInfluence([1, 1, 1, 1]);
      game.addLifeDelta(1, bobLife - 20);
      game.addLifeDelta(2, carolLife - 20);
      game.addCardToZone(0, 'Fervor', 'battlefield', true);
      const sword = game.addCardToZone(0, name, 'battlefield', true);
      const bears = Number(game.addCardToZone(0, 'Grizzly Bears', 'battlefield', true));
      for (let i = 0; i < 4; i++) game.addCardToZone(0, 'Mountain', 'battlefield', true);
      finishPuzzlePregame(game, {players: 4});
      passToFirstMain(game);
      const equip = game.inspectorActions(BigInt(sword)).find(action => action.kind === 'activate_ability');
      assert.ok(equip);
      game.dispatch({type: 'priority_action', action_ref: equip.action_ref});
      let state = game.dispatch({type: 'select_targets', targets: [{kind: 'object', object: bears}]});
      assert.equal(state.decision.kind, 'mana_payment');
      state = game.dispatch({type: 'mana_payment', response: {
        action: 'confirm', plan_id: state.decision.plan_id, request_hash: state.decision.request_hash,
      }});
      state = resolveStack(game, state);
      assert.equal(state.players[0].battlefield.find(card => Number(card.id) === bears).power_toughness, '4/4');
      for (let i = 0; i < 30 && state.decision.kind === 'priority'; i++) state = passPriority(game);
      assert.equal(state.decision.kind, 'attackers');
      state = game.dispatch({type: 'declare_attackers', declarations: [
        {creature: bears, target: {kind: 'player', player: 1}},
      ]});
      assert.equal(state.stack_objects.length, Number(expected), JSON.stringify({limited, bobLife, carolLife}));
      state = finishCombat(game, state);
      assert.equal(state.players[0].battlefield.filter(card => card.name === 'Angel Token').length, Number(expected));
      assert.equal(state.players[1].life, bobLife - 4 - (expected ? 4 : 0));
    }
  } finally {
    game.free();
  }
});

test('Celestial Convergence draws for a visible tie even if a remote player has more life', () => {
  const game = new WasmGame();
  const name = 'Celestial Convergence';
  try {
    registerCatalogCards(game, [name, 'Solemnity', 'Mountain']);
    for (const [limited, remoteLife, outcome] of [
      [false, 20, 'draw'], [true, 20, 'partial draw'], [false, 30, 'win'], [true, 30, 'partial draw'],
    ]) {
      game.resetEmpty(['Alice', 'Bob', 'Carol', 'Dan'], 20, 4);
      if (limited) game.setLimitedRangeOfInfluence([1, 1, 1, 1]);
      [20, 25, remoteLife, 25].forEach((life, seat) => game.addLifeDelta(seat, life - 20));
      game.addCardToZone(0, 'Solemnity', 'battlefield', true);
      game.addCardToZone(0, name, 'battlefield', true);
      let state = finishPuzzlePregame(game, {players: 4});
      assert.deepEqual(state.players[0].battlefield.find(c => c.name === name).counters, []);
      for (let i = 0; i < 35 && !state.game_over && !/main/i.test(state.phase); i++) state = passPriority(game);
      const position = JSON.stringify({limited, remoteLife});
      assert.equal(state.game_over?.kind, outcome === 'draw' ? 'draw' : 'winner', position);
      if (outcome !== 'draw') assert.equal(state.game_over.player, 2, position);
      if (outcome === 'partial draw') {
        const {players} = game.exportPublicAuditCheckpoint();
        for (const seat of [0, 1, 3]) {
          assert.equal(players[seat].hasLeftGame, true, position);
          assert.equal(players[seat].hasLost, false, position);
        }
      }
    }
  } finally {
    game.free();
  }
});

test('Loxodon Peacekeeper lets its controller choose any tied visible low-life player', () => {
  const game = new WasmGame();
  const name = 'Loxodon Peacekeeper';
  try {
    registerCatalogCards(game, [name, 'Mountain']);
    for (const [limited, remoteLife, choice] of [[false, 8, null], [true, 15, 'Bob'], [true, 8, 'Dan']]) {
      game.resetEmpty(['Alice', 'Bob', 'Carol', 'Dan'], 20, 4);
      if (limited) game.setLimitedRangeOfInfluence([1, 1, 1, 1]);
      [20, 10, remoteLife, 10].forEach((life, seat) => game.addLifeDelta(seat, life - 20));
      game.addCardToZone(0, name, 'battlefield', true);
      let state = finishPuzzlePregame(game, {players: 4});
      for (let i = 0; i < 35 && !/main/i.test(state.phase) && state.decision.kind === 'priority'; i++) state = passPriority(game);
      if (choice) {
        assert.equal(state.decision.kind, 'select_options', JSON.stringify({limited, remoteLife}));
        assert.equal(state.decision.player, 0);
        assert.deepEqual(state.decision.options.map(o => o.description).sort(), ['Bob', 'Dan']);
        const selected = state.decision.options.find(o => o.description === choice);
        game.dispatch({type: 'select_options', option_indices: [selected.index]});
      }
      const {players} = passToFirstMain(game);
      const owner = players.find(p => p.battlefield.some(c => c.name === name));
      assert.equal(owner.name, choice ?? 'Carol');
    }
  } finally {
    game.free();
  }
});

for (const name of ['Advice from the Fae', 'Peer Pressure']) {
  test(name + ' compares creature counts within the caster’s range', () => {
    const game = new WasmGame();
    try {
      registerCatalogCards(game, [name, 'Omniscience', 'Grizzly Bears', 'Mountain']);
      for (const [limited, remoteBears, leads] of [[false, 1, true], [false, 3, false], [true, 3, true]]) {
        game.resetEmpty(['Alice', 'Bob', 'Carol', 'Dan'], 20, 4);
        if (limited) game.setLimitedRangeOfInfluence([1, 1, 1, 1]);
        const bears = [];
        for (const [seat, count] of [[0, 2], [1, 1], [2, remoteBears], [3, 1]]) {
          for (let i = 0; i < count; i++) {
            bears.push([seat, Number(game.addCardToZone(seat, 'Grizzly Bears', 'battlefield', true))]);
          }
        }
        game.addCardToZone(0, 'Omniscience', 'battlefield', true);
        const spell = game.addCardToZone(0, name, 'hand', true);
        finishPuzzlePregame(game, {players: 4});
        const main = passToFirstMain(game);
        let state = castWithOmniscience(game, main, spell);
        const position = JSON.stringify({name, limited, remoteBears});
        let selected = false;
        for (let i = 0; i < 60 && (state.stack_objects.length || state.decision.kind !== 'priority'); i++) {
          const d = state.decision;
          if (d.kind === 'priority') state = passPriority(game);
          else if (d.choice_kind === 'order') {
            state = game.dispatch({type: 'select_options', option_indices: d.options.map(o => o.index)});
          } else if (name === 'Advice from the Fae') {
            assert.equal(d.kind, 'select_objects', position);
            assert.deepEqual([d.min, d.max], [leads ? 2 : 1, leads ? 2 : 1], position);
            const candidates = d.candidates.filter(card => card.legal);
            assert.equal(candidates.length, 5);
            state = game.dispatch({type: 'select_objects', object_ids: candidates.slice(0, d.min).map(card => Number(card.id))});
            selected = true;
          } else {
            assert.equal(d.kind, 'select_options', position);
            const type = d.options.find(o => o.description === 'Bear');
            assert.ok(type);
            state = game.dispatch({type: 'select_options', option_indices: [type.index]});
            selected = true;
          }
        }
        assert.ok(selected, position);
        assert.equal(state.stack_objects.length, 0);
        if (name === 'Advice from the Fae') {
          assert.equal(state.players[0].hand_size, main.players[0].hand_size - 1 + (leads ? 2 : 1), position);
        } else {
          const {objects} = game.exportPublicAuditCheckpoint();
          for (const [seat, bear] of bears) {
            const expected = leads && !(limited && seat === 2) ? 0 : seat;
            assert.equal(objects.find(card => Number(card.id) === bear).controller, expected, position);
          }
        }
      }
    } finally {
      game.free();
    }
  });
}

test('Damping Engine restricts land plays and spells for the unique visible permanent leader', () => {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, ['Damping Engine', 'Memnite', 'Mountain']);
    for (const [limited, remoteLands, permitted] of [[false, 1, false], [false, 4, true], [true, 4, false], [true, 2, false]]) {
      game.resetEmpty(['Alice', 'Bob', 'Carol', 'Dan'], 20, 4);
      if (limited) game.setLimitedRangeOfInfluence([1, 1, 1, 1]);
      game.addCardToZone(0, 'Damping Engine', 'battlefield', true);
      for (const [seat, count] of [[0, 1], [1, 1], [2, remoteLands], [3, 1]]) {
        for (let i = 0; i < count; i++) game.addCardToZone(seat, 'Mountain', 'battlefield', true);
      }
      const land = Number(game.addCardToZone(0, 'Mountain', 'hand', true));
      const creature = Number(game.addCardToZone(0, 'Memnite', 'hand', true));
      finishPuzzlePregame(game, {players: 4});
      const {decision} = passToFirstMain(game);
      const legal = (kind, object) => decision.actions.some(a => a.kind === kind && Number(a.object_id) === object);
      assert.deepEqual([legal('play_land', land), legal('cast_spell', creature)], [permitted, permitted], JSON.stringify({limited, remoteLands}));
    }
  } finally {
    game.free();
  }
});

test('Hooded Horror cannot be blocked when the defending player ties for the visible creature lead', () => {
  const game = new WasmGame();
  const name = 'Hooded Horror';
  try {
    registerCatalogCards(game, [name, 'Fervor', 'Grizzly Bears', 'Mountain']);
    for (const [limited, bobCreatures, danCreatures, canBlock] of [
      [false, 2, 2, true], [true, 1, 2, true], [true, 2, 2, false], [true, 2, 1, false],
    ]) {
      let blocker;
      const {state: declared, creature} = attack(game, name, {
        limited, life: [20, 20, 20, 20],
        prepare(game) {
          for (const [seat, count] of [[1, bobCreatures], [2, 3], [3, danCreatures]]) {
            for (let i = 0; i < count; i++) {
              const id = Number(game.addCardToZone(seat, 'Grizzly Bears', 'battlefield', true));
              if (seat === 1) blocker = id;
            }
          }
        },
      });
      const {players, blocked} = blockIfLegal(game, declared, creature, blocker);
      const position = JSON.stringify({limited, bobCreatures, danCreatures});
      assert.equal(blocked, canBlock, position);
      assert.equal(players[1].life, canBlock ? 20 : 16, position);
    }
  } finally {
    game.free();
  }
});
