import assert from 'node:assert/strict';
import {add, attack, block, player, reset, scenario} from './fixtures/combat-rules.mjs';
import {finishPuzzlePregame, passToFirstMain} from './fixtures/native-game-setup.mjs';
import {castWithOmniscience, passPriority} from './fixtures/rules-audit-game.mjs';

const members = ['Plains', 'Island', 'Swamp', 'Forest', 'Wastes', 'Memnite', 'Ornithopter'];
const sources = [['Parallel Thoughts', 7], ["Mangara's Tome", 5]];
const drawSpell = 'Reach Through Mists';

function settle(game, initial, {targets, selected, optionText, decline = false} = {}) {
  let state = initial;
  for (let step = 0; step < 40; step++) {
    const d = state.decision;
    if (d.kind === 'priority') {
      if (!state.stack_objects.length) return state;
      state = passPriority(game);
    } else if (d.kind === 'select_objects') {
      const legal = d.candidates.filter(c => c.legal !== false);
      const choices = selected ? legal.filter(c => selected.includes(Number(c.id)))
        : legal.filter(c => members.includes(c.name)).slice(0, d.max);
      assert.equal(choices.length, selected ? selected.length : d.min);
      state = game.dispatch({type: 'select_objects', object_ids: choices.map(c => Number(c.id))});
    } else if (d.kind === 'targets') {
      state = game.dispatch({type: 'select_targets', targets});
    } else if (optionText && ['select_options', 'modes'].includes(d.kind)) {
      const mode = d.options.find(o => o.legal !== false && optionText.test(o.description));
      assert.ok(mode, d.description);
      state = game.dispatch({type: 'select_options', option_indices: [mode.index]});
    } else if (d.kind === 'select_options') {
      const legal = d.options.filter(o => o.legal !== false);
      const choices = d.min > 1 ? legal.slice(0, d.min)
        : legal.filter(o => /^Do not apply /.test(o.description) === decline).slice(0, 1);
      assert.equal(choices.length, d.min, d.description);
      state = game.dispatch({type: 'select_options', option_indices: choices.map(o => o.index)});
    } else if (d.kind === 'mana_payment') {
      assert.ok(state.mana_payment.can_confirm);
      state = game.dispatch({type: 'mana_payment', response: {
        action: 'confirm', plan_id: state.mana_payment.plan_id, request_hash: state.mana_payment.request_hash,
      }});
    } else {
      assert.fail(JSON.stringify(d));
    }
  }
  assert.fail('Pile scenario did not resolve');
}

function setup(game, source, {empty = false, transfer = false, doubled = false, copy = false} = {}) {
  reset(game);
  for (const seat of [0, 1]) {
    add(game, seat, 'Omniscience');
    add(game, seat, 'Island');
    add(game, seat, 'Island');
  }
  if (doubled) add(game, 0, 'Virtue of Knowledge');
  const donor = copy && add(game, 1, source);
  const polymorph = copy && add(game, 0, 'True Polymorph', 'hand');
  if (copy && source === 'Parallel Thoughts') add(game, 0, 'Mycosynth Lattice');
  const spell = add(game, 0, source, empty ? 'battlefield' : 'hand');
  const chooser = transfer ? 1 : 0;
  const draw = add(game, chooser, drawSpell, 'hand');
  const donate = transfer && add(game, 0, 'Donate', 'hand');
  finishPuzzlePregame(game);
  let state = passToFirstMain(game);
  for (const card of members) {
    add(game, 0, card, 'library');
    if (doubled) add(game, 0, card, 'library');
  }
  if (!empty) state = settle(game, castWithOmniscience(game, game.uiState(), spell));
  const permanent = Number(state.players[0].battlefield.find(c => c.name === source).id);
  if (transfer) {
    state = settle(game, castWithOmniscience(game, game.uiState(), donate), {
      targets: [{kind: 'player', player: 1}, {kind: 'object', object: permanent}],
    });
    assert.ok(state.players[1].battlefield.some(card => Number(card.id) === permanent));
    while (state.decision.player !== chooser) state = passPriority(game);
    game.setPerspective(chooser);
  }
  return {chooser, draw, permanent, donor, polymorph};
}

function activateTome(game, permanent) {
  const action = game.uiState().decision.actions.find(a =>
    a.action_ref.kind === 'activate_ability' && Number(a.action_ref.source) === permanent);
  assert.ok(action, 'The current controller can activate the Tome');
  settle(game, game.dispatch({type: 'priority_action', action_ref: action.action_ref}));
}

function useDraw(game, source, {chooser, draw, permanent}, decline = false, alreadyActivated = false) {
  if (source === "Mangara's Tome" && !alreadyActivated) activateTome(game, permanent);
  let state = game.uiState();
  while (state.decision.player !== chooser) state = passPriority(game);
  return settle(game, castWithOmniscience(game, state, draw), {decline});
}

for (const [source, count] of sources) {
  const cards = [source, drawSpell, 'Omniscience', 'Donate', ...members];
  scenario(`${source} hides the shuffled pile from the searcher and the opponent`, cards, game => {
    setup(game, source);
    for (const viewer of [0, 1]) {
      game.setPerspective(viewer);
      const state = game.uiState();
      const pile = state.players[0].exile_cards;
      assert.equal(pile.length, count);
      assert.ok(pile.every(c => c.name === 'Hidden card'), `Seat ${viewer} could identify a shuffled card`);
      assert.ok(pile.every(c => c.stable_id === c.id), 'the search cannot be linked to the pile by physical card ID');
      for (const card of pile) assert.throws(() => game.objectDetails(BigInt(card.id)), /cannot be inspected/);
      for (const card of [...(state.viewed_cards?.cards ?? []), ...state.players[0].persistent_look_cards]) {
        assert.notEqual(card.zone, 'exile', 'the search window cannot track cards through the shuffle');
      }
      for (const move of state.zone_transitions.filter(move => move.to_zone === 'exile')) {
        assert.equal(move.identity_hidden, true, 'movement history cannot identify a shuffled card');
      }
    }
  });
  scenario(`${source} puts the top card of each separately shuffled pile into hand`, [...cards, 'Virtue of Knowledge'], game => {
    const fixture = setup(game, source, {doubled: true});
    const before = game.uiState();
    assert.equal(before.players[0].exile_cards.length, 2 * count, 'each trigger created its own pile');
    const state = useDraw(game, source, fixture);
    assert.equal(state.players[0].exile_cards.length, 2 * count - 2);
    assert.equal(state.players[0].hand_cards.filter(c => members.includes(c.name)).length, 2);
    assert.equal(state.players[0].library_size, before.players[0].library_size);
  });
  for (const activateFirst of source === "Mangara's Tome" ? [true, false] : [false]) {
    const when = activateFirst ? 'an earlier activation' : 'its newly copied ability';
    scenario(`${source} uses the linked pile for ${when} after True Polymorph`,
      [...cards, 'True Polymorph', 'Mycosynth Lattice'], game => {
        const fixture = setup(game, source, {copy: true});
        if (activateFirst) activateTome(game, fixture.permanent);
        settle(game, castWithOmniscience(game, game.uiState(), fixture.polymorph), {
          targets: [fixture.permanent, fixture.donor].map(object => ({kind: 'object', object})),
        });
        const before = game.uiState().players[0].library_size;
        const state = useDraw(game, source, fixture, false, activateFirst);
        assert.equal(state.players[0].library_size, before);
        assert.equal(state.players[0].exile_cards.length, count - Number(activateFirst));
        assert.equal(state.players[0].hand_cards.filter(c => members.includes(c.name)).length, Number(activateFirst));
      });
  }
  for (const mode of ['replace', 'empty', 'transfer', ...(source === 'Parallel Thoughts' ? ['decline'] : [])]) {
    scenario(`${source} applies its draw text with ${mode}`, cards, game => {
      const fixture = setup(game, source, {empty: mode === 'empty', transfer: mode === 'transfer'});
      const {chooser} = fixture;
      const before = game.uiState().players[chooser].library_size;
      const state = useDraw(game, source, fixture, mode === 'decline');
      const movesFromPile = mode === 'replace' || (mode === 'transfer' && source === "Mangara's Tome");
      assert.equal(state.players[0].exile_cards.length, (mode === 'empty' ? 0 : count) - Number(movesFromPile));
      assert.equal(state.players[chooser].library_size, before - Number(mode === 'decline'));
      game.setPerspective(0);
      assert.equal(game.uiState().players[0].hand_cards.filter(c => members.includes(c.name)).length, Number(movesFromPile));
    });
  }
}

// Printed cards with a Foretell cost in the December 10 catalog.
const foretellCards = [
  "Alrund's Epiphany", "Augury Raven", "Battle Mammoth",
  "Behold the Multiverse", "Cosmic Intervention", "Cosmos Charger",
  "Crush the Weak", "Delayed Blast Fireball", "Demon Bolt",
  "Depart the Realm", "Doomskar", "Doomskar Oracle",
  "Doomskar Titan", "Dual Strike", "Dwarven Reinforcements",
  "Frost Fair Lure Fish", "Glorious Protector", "Gods' Hall Guardian",
  "Green Slime", "Haunting Voyage", "Impending Flux",
  "Iron Verdict", "Jarl of the Forsaken", "Kaya's Onslaught",
  "Lifestream's Blessing", "Mammoth Growth", "Mystic Reflection",
  "Poison the Cup", "Quakebringer", "Ravenform",
  "Return Upon the Tide", "Rise of the Dread Marn", "Sage of the Beyond",
  "Sarulf's Packmate", "Saw It Coming", "Scorn Effigy",
  "Shepherd of the Cosmos", "Skull Raid", "Sozin's Comet",
  "Spectral Deluge", "Starnheim Unleashed", "Stoic Farmer",
  "Struggle for Skemfar", "Surge of Brilliance", "Tales of the Ancestors",
  "Tergrid's Shadow", "The Foretold Soldier", "Ultimate Magic: Holy",
  "Ultimate Magic: Meteor", "Vengeful Reaper", "Warhorn Blast",
];
for (const spell of foretellCards) {
  scenario(`only the player who foretold ${spell} can inspect the exiled card`, ['Island', spell], game => {
    reset(game);
    add(game, 0, 'Island');
    add(game, 0, 'Island');
    const card = add(game, 0, spell, 'hand');
    finishPuzzlePregame(game);
    const main = passToFirstMain(game);
    const action = main.decision.actions.find(({action_ref: ref}) =>
      ref.kind === 'special_action' && ref.action?.kind === 'foretell' && Number(ref.action.card_id) === card);
    assert.ok(action, 'foretell is available');
    settle(game, game.dispatch({type: 'priority_action', action_ref: action.action_ref}));
    for (const seat of [0, 1]) {
      game.setPerspective(seat);
      const [exiled] = game.uiState().players[0].exile_cards;
      assert.ok(exiled);
      if (seat === 0) {
        assert.equal(exiled.name, spell);
        assert.ok(game.objectDetails(BigInt(exiled.id)).raw_compilation.includes(spell));
      } else {
        assert.equal(exiled.name, 'Hidden card');
        assert.throws(() => game.objectDetails(BigInt(exiled.id)), /cannot be inspected/);
      }
    }
  });
}

const saint = 'Triumph of Saint Katherine';
for (const size of [0, 1, 5, 6, 9]) {
  for (const removeSaint of [false, true]) {
    const response = removeSaint ? 'exiled in response' : 'still in the graveyard';
    scenario(`${saint} restacks only a complete pile with ${size} library cards and Triumph ${response}`,
      [saint, 'Murder', 'Coffin Purge', 'Omniscience'], game => {
        reset(game);
        const creature = add(game, 0, saint);
        add(game, 0, 'Omniscience');
        const murder = add(game, 0, 'Murder', 'hand');
        const purge = add(game, 0, 'Coffin Purge', 'hand');
        finishPuzzlePregame(game, {librarySize: size});
        let state = castWithOmniscience(game, passToFirstMain(game), murder);
        state = game.dispatch({type: 'select_targets', targets: [{kind: 'object', object: creature}]});
        if (removeSaint) {
          for (let i = 0; i < 12 && !(state.decision?.player === 0
            && state.players[0].graveyard_cards.some(c => c.name === saint)); i++) state = passPriority(game);
          const grave = state.players[0].graveyard_cards.find(c => c.name === saint);
          assert.ok(grave && state.stack_objects.length, 'the trigger is on the stack');
          state = castWithOmniscience(game, state, purge);
          state = game.dispatch({type: 'select_targets', targets: [{kind: 'object', object: Number(grave.id)}]});
        }
        state = settle(game, state);
        const complete = size >= 6 && !removeSaint;
        // Without the creature and six library cards, nothing is exiled and the
        // library stays as it is.
        assert.equal(state.players[0].library_size, complete ? size + 1 : size);
        for (const viewer of [0, 1]) {
          game.setPerspective(viewer);
          const exile = game.uiState().players[0].exile_cards;
          assert.equal(exile.filter(c => c.name === 'Hidden card').length, 0);
          assert.equal(exile.filter(c => c.name === saint).length, Number(removeSaint));
        }
      });
  }
}

function checkFaceDownBattlefield(game, count, tapped) {
  for (const seat of [0, 1]) {
    game.setPerspective(seat);
    const state = game.uiState();
    const creatures = state.players[0].battlefield.filter(c => c.face_down);
    assert.equal(creatures.reduce((total, c) => total + c.count, 0), count);
    assert.ok(creatures.every(c => c.tapped === tapped));
    assert.equal(state.players[0].exile_cards.length + state.players[1].exile_cards.length, 0);
  }
}

for (const librarySize of [1, 2]) {
  scenario(`Become Anonymous cloaks the target and ${librarySize} available library cards tapped`,
    ['Omniscience', 'Become Anonymous'], game => {
      reset(game);
      add(game, 0, 'Omniscience');
      const creature = add(game, 0, 'Grizzly Bears');
      const spell = add(game, 0, 'Become Anonymous', 'hand');
      finishPuzzlePregame(game, {librarySize});
      const state = settle(game, castWithOmniscience(game, passToFirstMain(game), spell),
        {targets: [{kind: 'object', object: creature}]});
      assert.equal(state.players[0].library_size, 0);
      checkFaceDownBattlefield(game, librarySize + 1, true);
    });
}

for (const count of [0, 3]) {
  const creatures = ['Memnite', 'Grizzly Bears', 'Ornithopter'].slice(0, count);
  scenario(`Ghastly Conscription manifests ${count} creatures from the opponent's graveyard`,
    ['Omniscience', 'Ghastly Conscription', ...creatures], game => {
      reset(game);
      add(game, 0, 'Omniscience');
      const spell = add(game, 0, 'Ghastly Conscription', 'hand');
      for (const name of creatures) add(game, 1, name, 'graveyard');
      finishPuzzlePregame(game);
      const state = settle(game, castWithOmniscience(game, passToFirstMain(game), spell),
        {targets: [player(1)]});
      assert.equal(state.players[1].graveyard_size, 0);
      checkFaceDownBattlefield(game, count, false);
    });
}

scenario('Expose the Culprit cloaks both selected face-up disguise creatures',
  ['Omniscience', 'Expose the Culprit', 'Dog Walker'], game => {
    reset(game);
    add(game, 0, 'Omniscience');
    const selected = [add(game, 0, 'Dog Walker'), add(game, 0, 'Dog Walker')];
    const spell = add(game, 0, 'Expose the Culprit', 'hand');
    finishPuzzlePregame(game);
    settle(game, castWithOmniscience(game, passToFirstMain(game), spell),
      {selected, optionText: /exile any number/i});
    checkFaceDownBattlefield(game, 2, false);
  });

scenario('Jeskai Infiltrator manifests itself and the top card after dealing combat damage',
  ['Jeskai Infiltrator'], game => {
    reset(game);
    add(game, 0, 'Fervor');
    const creature = add(game, 0, 'Jeskai Infiltrator');
    finishPuzzlePregame(game, {librarySize: 1});
    let state = passToFirstMain(game);
    for (let steps = 0; steps < 50; steps++) {
      if (state.players[0].battlefield.some(card => card.face_down)) break;
      switch (state.decision.kind) {
        case 'attackers': state = attack(game, [[creature, player(1)]]); break;
        case 'blockers': state = block(game, []); break;
        case 'priority': state = passPriority(game); break;
        default: assert.fail(JSON.stringify(state.decision));
      }
    }
    assert.equal(state.players[0].library_size, 0);
    checkFaceDownBattlefield(game, 2, false);
  });

for (const [processor, count, activated] of [
  ['Ruin Processor', 1], ['Mind Raker', 1], ['Murk Strider', 1], ['Wasteland Strangler', 1],
  ["Ulamog's Reclaimer", 1], ['Blight Herder', 2], ["Ulamog's Despoiler", 2], ["Ulamog's Nullifier", 2],
  ['Processor Assault', 1], ['Cryptic Cruiser', 1, true], ['Oracle of Dust', 1, true], ['Void Attendant', 1, true],
]) {
  scenario(`${processor} chooses randomly from an opponent's face-down exile pile`,
    ["Mangara's Tome", processor, drawSpell, 'Omniscience', ...members], game => {
      const {draw} = setup(game, "Mangara's Tome");
      const body = add(game, 0, 'Grizzly Bears');
      const instant = add(game, 1, drawSpell, 'graveyard');
      add(game, 1, 'Forest');
      if (processor === 'Processor Assault') add(game, 1, 'Mountain');
      const spell = add(game, 1, processor, activated ? 'battlefield' : 'hand');
      let state = game.uiState();
      const responds = processor === "Ulamog's Nullifier";
      if (responds) {
        state = castWithOmniscience(game, state, draw);
        while (state.decision.player !== 1) state = passPriority(game);
      } else {
        for (let step = 0; step < 80 && !(state.active_player === 1 && /first.main/i.test(state.phase)); step++) {
          if (state.decision.kind === 'attackers') state = attack(game, []);
          else if (state.decision.kind === 'blockers') state = block(game, []);
          else state = passPriority(game);
        }
        assert.equal(state.active_player, 1);
      }
      game.setPerspective(1);
      if (activated) {
        const action = game.uiState().decision.actions.find(a =>
          a.action_ref.kind === 'activate_ability' && Number(a.action_ref.source) === spell);
        assert.ok(action, processor);
        state = game.dispatch({type: 'priority_action', action_ref: action.action_ref});
      } else if (processor === 'Processor Assault') {
        const casts = game.uiState().decision.actions.filter(a =>
          a.action_ref.kind === 'cast_spell' && Number(a.action_ref.spell_id) === spell);
        assert.ok(casts.some(a => a.action_ref.casting_method.kind === 'play_from'));
        const paid = casts.find(a => a.action_ref.casting_method.kind === 'normal');
        assert.ok(paid);
        state = game.dispatch({type: 'priority_action', action_ref: paid.action_ref});
      } else {
        state = castWithOmniscience(game, game.uiState(), spell);
      }
      let sawBlindChoice = false;
      let random = false;
      for (let step = 0; step < 50; step++) {
        const d = state.decision;
        let command;
        if (d.kind === 'priority') {
          if (!state.stack_objects.length) break;
          command = {type: 'priority_action', action_ref: {kind: 'pass_priority'}};
        } else if (d.kind === 'select_objects') {
          const exile = new Set(state.players[0].exile_cards.map(c => Number(c.id)));
          const blind = d.candidates.filter(c => c.legal !== false && exile.has(Number(c.id)));
          if (blind.length) {
            assert.equal(blind.length, 5);
            sawBlindChoice = true;
            command = {type: 'select_objects', object_ids: blind.slice(0, count).map(c => Number(c.id))};
          } else {
            command = {type: 'select_objects', object_ids: d.candidates.filter(c => c.legal !== false).slice(0, d.min).map(c => Number(c.id))};
          }
        } else if (d.kind === 'targets') {
          const respondingTo = responds && state.stack_objects.find(c => c.name === drawSpell);
          const target = responds ? respondingTo?.target_object_id ?? respondingTo?.id
            : processor === "Ulamog's Reclaimer" ? instant : body;
          assert.ok(target, d.description);
          command = {type: 'select_targets', targets: [{kind: 'object', object: Number(target)}]};
        } else if (d.kind === 'select_options') {
          const legal = d.options.filter(o => o.legal !== false);
          command = {type: 'select_options', option_indices: legal.slice(0, Math.max(1, d.min)).map(o => o.index)};
        } else if (d.kind === 'mana_payment') {
          const {plan_id, request_hash, can_confirm} = state.mana_payment;
          assert.ok(can_confirm);
          command = {type: 'mana_payment', response: {action: 'confirm', plan_id, request_hash}};
        } else {
          assert.fail(JSON.stringify(d));
        }
        state = game.dispatch(command);
        if (sawBlindChoice && state.crypto_requirements.some(r => r.type === 'fair_random')) random = true;
      }
      assert.ok(sawBlindChoice, 'the resolving ability selected from the pile');
      assert.equal(state.players[0].exile_cards.length, 5 - count);
      assert.equal(state.players[0].graveyard_cards.filter(c => members.includes(c.name)).length, count);
      if (processor === 'Processor Assault') {
        assert.ok(state.players[0].graveyard_cards.some(c => c.name === 'Grizzly Bears'));
        assert.ok(state.players[1].graveyard_cards.some(c => c.name === processor));
      }
      assert.ok(random, 'choosing an uninspected pile consumes fresh randomness');
    });
}

scenario("Processor Assault requires an exiled card owned by an opponent",
  ['Omniscience', 'Processor Assault', 'Forest'], game => {
    reset(game);
    add(game, 0, 'Omniscience');
    add(game, 0, 'Mountain');
    add(game, 0, 'Forest');
    add(game, 1, 'Grizzly Bears');
    add(game, 0, 'Forest', 'exile');
    const spell = add(game, 0, 'Processor Assault', 'hand');
    finishPuzzlePregame(game);
    const state = passToFirstMain(game);
    assert.ok(!state.decision.actions.some(a => a.action_ref.kind === 'cast_spell' && Number(a.action_ref.spell_id) === spell));
  });
