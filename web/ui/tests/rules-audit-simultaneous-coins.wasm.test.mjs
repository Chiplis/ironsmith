import test from 'node:test';
import assert from 'node:assert/strict';
import {WasmGame, registerCatalogCards, castWithOmniscience, passPriority} from './fixtures/rules-audit-game.mjs';
import {add, advance, attack, beginCombat, block, player} from './fixtures/combat-rules.mjs';
import {finishPuzzlePregame, passToFirstMain} from './fixtures/native-game-setup.mjs';

const thumb = "Krark's Thumb";

function setup(extraCards, run, {withThumb = true, seats = ['Alice', 'Bob']} = {}) {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, ['Mountain', 'Omniscience', thumb, ...extraCards]);
    game.resetEmpty(seats, 20, 5);
    game.addCardToZone(0, 'Omniscience', 'battlefield', true);
    if (withThumb) game.addCardToZone(0, thumb, 'battlefield', true);
    run(game);
  } finally { game.free(); }
}

function reachChoice(game, state) {
  for (let i = 0; i < 20 && state.decision.kind === 'priority' && state.stack_objects.length; i++) {
    state = passPriority(game);
  }
  return state;
}

function keep(game, state, player, physical, face) {
  const d = state.decision;
  assert.equal(d.kind, 'select_options');
  assert.equal(d.player, player);
  assert.equal(d.description, 'Choose a result to keep. Simultaneous flips: ' + physical);
  const result = d.options.find(o => o.description.startsWith('Keep ' + face));
  assert.ok(result);
  return game.dispatch({type: 'select_options', option_indices: [result.index]});
}

function start(game) {
  finishPuzzlePregame(game);
  return passToFirstMain(game);
}

for (const secondThumb of [false, true]) {
  test('Mana Clash reveals both players’ flips before choosing, with ' + (secondThumb ? 'two Thumbs' : 'one Thumb'), () => setup(['Mana Clash'], game => {
    if (secondThumb) game.addCardToZone(1, thumb, 'battlefield', true);
    const spell = game.addCardToZone(0, 'Mana Clash', 'hand', true);
    const flips = secondThumb ? [true, false, false, true, true, false, true, false] : [true, false, false, true, false, true];
    for (const heads of flips) game.forceNextCoinFlip(heads);
    let state = castWithOmniscience(game, start(game), spell);
    const opponent = state.decision.requirements[0].legal_targets.find(t => t.player === 1);
    state = game.dispatch({type: 'select_targets', targets: [opponent]});
    const first = 'Alice: Heads, Tails. Bob: ' + (secondThumb ? 'Tails, Heads.' : 'Tails.');
    state = keep(game, reachChoice(game, state), 0, first, 'Heads');
    if (secondThumb) state = keep(game, state, 1, first + ' Alice kept Heads.', 'Tails');
    const second = 'Alice: Heads, Tails. Bob: ' + (secondThumb ? 'Heads, Tails.' : 'Heads.');
    state = keep(game, reachChoice(game, state), 0, second, 'Heads');
    if (secondThumb) state = keep(game, state, 1, second + ' Alice kept Heads.', 'Heads');
    state = reachChoice(game, state);
    assert.equal(state.stack_objects.length, 0);
    assert.deepEqual(state.players.map(p => p.life), [20, 19]);
  }));
}

test('Goblin Assassin shows the other player’s coin before the sacrifice is determined', () => setup(['Goblin Assassin', 'Grizzly Bears'], game => {
  game.addCardToZone(1, 'Grizzly Bears', 'battlefield', true);
  const goblin = game.addCardToZone(0, 'Goblin Assassin', 'hand', true);
  for (const heads of [true, false, false]) game.forceNextCoinFlip(heads);
  let state = reachChoice(game, castWithOmniscience(game, start(game), goblin));
  state = keep(game, state, 0, 'Alice: Heads, Tails. Bob: Tails.', 'Heads');
  state = reachChoice(game, state);
  if (state.decision.kind === 'select_objects') {
    assert.equal(state.decision.player, 1);
    state = game.dispatch({type: 'select_objects', object_ids: [state.decision.candidates[0].id]});
  }
  assert.ok(state.players[0].battlefield.some(c => c.name === 'Goblin Assassin'));
  assert.ok(!state.players[1].battlefield.some(c => c.name === 'Grizzly Bears'));
}));

test('Ral Zarek shows all five pairs before the first keep choice', () => setup(['Ral Zarek'], game => {
  const ral = game.addCardToZone(0, 'Ral Zarek', 'battlefield', true);
  game.addObjectCountersForSetup(ral, 'loyalty', 7);
  for (const heads of [true, false, false, false, false, true, true, true, false, true]) game.forceNextCoinFlip(heads);
  let state = start(game);
  const ultimate = state.decision.actions.find(a => a.action_ref.kind === 'activate_ability' &&
    Number(a.action_ref.source) === Number(ral) && /five coins/i.test(a.label ?? a.description));
  assert.ok(ultimate, JSON.stringify(state.decision.actions));
  state = game.dispatch({type: 'priority_action', action_ref: ultimate.action_ref});
  const full = 'Alice: Heads, Tails / Tails, Tails / Tails, Heads / Heads, Heads / Tails, Heads.';
  for (const face of ['Heads', 'Tails', 'Heads', 'Heads', 'Heads']) state = keep(game, reachChoice(game, state), 0, full, face);
  assert.equal(reachChoice(game, state).stack_objects.length, 0);
}));

const rakdos = 'Rakdos, the Showstopper';

for (const observer of ['Edgar, King of Figaro', 'Chira, All In', 'Blood Artist']) {
  test('Rakdos flips once for all creatures and destroys them simultaneously with ' + observer, () =>
    setup([rakdos, observer, 'Grizzly Bears', 'Llanowar Elves'], game => {
      add(game, 0, observer);
      add(game, 1, 'Grizzly Bears');
      add(game, 1, 'Llanowar Elves');
      const spell = add(game, 0, rakdos, 'hand');
      for (let i = 0; i < 3; i++) game.forceNextCoinFlip(observer === 'Chira, All In');
      let state = castWithOmniscience(game, start(game), spell);
      for (let i = 0; i < 45; i++) {
        state = reachChoice(game, state);
        const d = state.decision;
        if (d.kind === 'priority' && !state.stack_objects.length) break;
        if (d.choice_kind === 'trigger_order' || d.choice_kind === 'order') {
          state = game.dispatch({type: 'select_options', option_indices: d.options.map(o => o.index)});
        } else if (d.kind === 'targets') {
          const bob = d.requirements[0].legal_targets.find(t => t.player === 1);
          state = game.dispatch({type: 'select_targets', targets: [bob]});
        } else assert.fail(JSON.stringify(d));
      }
      assert.equal(state.stack_objects.length, 0);
      if (observer === 'Blood Artist') {
        assert.deepEqual(state.players.map(p => p.life), [23, 17], 'the Artist sees all three deaths');
        assert.equal(state.players[1].battlefield.length, 0);
      } else {
        assert.deepEqual(state.players[1].battlefield.map(c => c.name).sort(), ['Grizzly Bears', 'Llanowar Elves']);
        if (observer === 'Chira, All In') {
          assert.equal(state.players[0].battlefield.find(c => c.name === observer).power_toughness, '4/4');
          assert.equal(state.players[0].battlefield.find(c => c.name === 'Treasure Token').count, 1);
        }
      }
    }, {withThumb: false}));
}

test('Rakdos identifies each creature and all of the physical coins before either keep choice', () =>
  setup([rakdos, 'Grizzly Bears', 'Llanowar Elves'], game => {
    const bear = add(game, 1, 'Grizzly Bears');
    const elf = add(game, 1, 'Llanowar Elves');
    const spell = add(game, 0, rakdos, 'hand');
    for (const head of [true, false, true, false]) game.forceNextCoinFlip(head);
    let state = reachChoice(game, castWithOmniscience(game, start(game), spell));
    const bears = 'Grizzly Bears (#' + bear + ')';
    const elves = 'Llanowar Elves (#' + elf + ')';
    const both = 'Alice: ' + bears + ': Heads, Tails / ' + elves + ': Heads, Tails.';
    state = keep(game, state, 0, both + ' Choose for ' + bears + '.', 'Tails');
    state = keep(game, state, 0, both + ' Choose for ' + elves + '.', 'Heads');
    state = reachChoice(game, state);
    assert.deepEqual(state.players[1].battlefield.map(c => c.name), ['Llanowar Elves']);
  }));

test('Rakdos distinguishes identical creatures and reveals only the public identity of a face-down permanent', () =>
  setup([rakdos, 'Grizzly Bears', 'Grinning Demon'], game => {
    const first = add(game, 1, 'Grizzly Bears');
    const second = add(game, 1, 'Grizzly Bears');
    const hidden = game.moveHandCardToBattlefieldFaceDown(1, BigInt(add(game, 1, 'Grinning Demon', 'hand')), 0);
    const spell = add(game, 0, rakdos, 'hand');
    for (const face of [true, false, true, false, true, false]) game.forceNextCoinFlip(face);
    let state = reachChoice(game, castWithOmniscience(game, start(game), spell));
    const names = [`Grizzly Bears (#${first})`, `Grizzly Bears (#${second})`, `Face-down permanent (#${hidden})`];
    const batch = 'Alice: ' + names.map(name => name + ': Heads, Tails').join(' / ') + '.';
    for (const [index, name] of names.entries()) {
      state = keep(game, state, 0, batch + ' Choose for ' + name + '.', index === 1 ? 'Tails' : 'Heads');
    }
    state = reachChoice(game, state);
    const survivors = state.players[1].battlefield.map(card => card.id);
    assert.ok(survivors.includes(first) && survivors.includes(Number(hidden)));
    assert.ok(!survivors.includes(second));
  }));

test('Fighting Chance associates both called flips with their blockers and prevents only the winner’s damage', () =>
  setup(['Fighting Chance', 'Fervor', 'Grizzly Bears', 'Runeclaw Bear'], game => {
    add(game, 0, 'Fervor');
    const attackers = [add(game, 0, 'Grizzly Bears'), add(game, 0, 'Runeclaw Bear')];
    const blockers = [add(game, 1, 'Grizzly Bears'), add(game, 1, 'Runeclaw Bear')];
    const spell = add(game, 0, 'Fighting Chance', 'hand');
    for (const head of [true, false, false, false]) game.forceNextCoinFlip(head);
    beginCombat(game);
    advance(game, attack(game, attackers.map(id => [id, player(1)])), 'blockers');
    let state = block(game, blockers.map((id, i) => [id, attackers[i]]));
    state = reachChoice(game, castWithOmniscience(game, state, spell));
    const names = blockers.map((id, i) => (i ? 'Runeclaw Bear' : 'Grizzly Bears') + ' (#' + id + ')');
    for (const name of [names[0], names[0], names[1], names[1]]) {
      const d = state.decision;
      assert.equal(d.description, 'Call the coin for ' + name);
      state = game.dispatch({type: 'select_options', option_indices: [d.options.find(o => o.description === 'Heads').index]});
    }
    const batch = 'Alice: ' + names[0] + ': Heads (win), Tails (loss) / ' + names[1] + ': Tails (loss), Tails (loss).';
    state = keep(game, state, 0, batch + ' Choose for ' + names[0] + '.', 'Heads');
    state = keep(game, state, 0, batch + ' Choose for ' + names[1] + '.', 'Tails');
    for (let i = 0; i < 20 && state.players[1].battlefield.length; i++) {
      const d = state.decision;
      if (d.choice_kind === 'order') {
        assert.equal(d.player, 1, 'the blockers’ owner orders them in the graveyard');
        state = game.dispatch({type: 'select_options', option_indices: d.options.map(o => o.index)});
      } else {
        assert.equal(d.kind, 'priority', JSON.stringify(d));
        state = passPriority(game);
      }
    }
    assert.equal(state.players[1].battlefield.length, 0);
    assert.ok(state.players[0].battlefield.some(c => c.id === attackers[0]));
    assert.ok(!state.players[0].battlefield.some(c => c.id === attackers[1]));
  }));

test('Mutalith Vortex Beast identifies each opponent’s coin before calls and keep choices', () => {
  const beast = 'Mutalith Vortex Beast';
  setup([beast], game => {
    const spell = add(game, 0, beast, 'hand');
    for (const heads of [true, false, false, false]) game.forceNextCoinFlip(heads);
    finishPuzzlePregame(game, {players: 3});
    let state = reachChoice(game, castWithOmniscience(game, passToFirstMain(game), spell));
    for (const opponent of ['Bob', 'Bob', 'Carol', 'Carol']) {
      const d = state.decision;
      assert.equal(d.description, 'Call the coin for ' + opponent);
      state = game.dispatch({type: 'select_options', option_indices: [d.options.find(o => o.description === 'Heads').index]});
    }
    const both = 'Alice: Bob: Heads (win), Tails (loss) / Carol: Tails (loss), Tails (loss).';
    state = keep(game, state, 0, both + ' Choose for Bob.', 'Heads');
    state = keep(game, state, 0, both + ' Choose for Carol.', 'Tails');
    state = reachChoice(game, state);
    assert.deepEqual(state.players.map(p => p.life), [20, 20, 17]);
  }, {seats: ['Alice', 'Bob', 'Carol']});
});

test('a nonactive Thumb chooser sees the active player’s unmodified Mana Clash coin', () => setup(['Mana Clash'], game => {
  add(game, 1, thumb);
  const spell = add(game, 0, 'Mana Clash', 'hand');
  for (const head of [true, false, true]) game.forceNextCoinFlip(head);
  let state = castWithOmniscience(game, start(game), spell);
  state = game.dispatch({type: 'select_targets', targets: [state.decision.requirements[0].legal_targets.find(t => t.player === 1)]});
  state = keep(game, reachChoice(game, state), 1, 'Alice: Heads. Bob: Tails, Heads.', 'Heads');
  state = reachChoice(game, state);
  assert.deepEqual(state.players.map(p => p.life), [20, 20]);
}, {withThumb: false}));

for (const card of ['Two-Headed Giant', 'Goblin Traprunner', "Yusri, Fortune's Flame"]) {
  test(card + ' shows all attack-trigger coins and applies only the retained results', () => setup([card, 'Fervor'], game => {
    add(game, 0, 'Fervor');
    const attacker = add(game, 0, card);
    const faceOnly = card === 'Two-Headed Giant';
    const physical = [true, false, false, false, true, true].slice(0, faceOnly ? 4 : 6);
    for (const heads of physical) game.forceNextCoinFlip(heads);
    beginCombat(game);
    let state = reachChoice(game, attack(game, [[attacker, player(1)]]));
    if (card.startsWith('Yusri')) {
      assert.equal(state.decision.kind, 'number');
      state = game.dispatch({type: 'number_choice', value: 3});
    }
    if (!faceOnly) {
      for (const _ of physical) {
        const d = state.decision;
        assert.deepEqual(d.options.map(o => o.description), ['Heads', 'Tails']);
        state = game.dispatch({type: 'select_options', option_indices: [d.options[0].index]});
      }
    }
    const batch = faceOnly ? 'Alice: Heads, Tails / Tails, Tails.' :
      'Alice: Heads (win), Tails (loss) / Tails (loss), Tails (loss) / Heads (win), Heads (win).';
    for (const face of faceOnly ? ['Tails', 'Tails'] : ['Heads', 'Tails', 'Heads']) {
      state = keep(game, state, 0, batch, face);
    }
    state = reachChoice(game, state);
    if (faceOnly) assert.ok(state.players[0].battlefield.find(c => c.id === attacker).abilities.includes('Menace'));
    else if (card.startsWith('Goblin')) assert.equal(state.players[0].battlefield.find(c => c.name === 'Goblin Token').count, 2);
    else assert.equal(state.players[0].life, 18);
  }));
}
