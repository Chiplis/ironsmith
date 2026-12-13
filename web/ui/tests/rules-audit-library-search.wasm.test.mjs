import assert from 'node:assert/strict';
import {add, reset, scenario} from './fixtures/combat-rules.mjs';
import {castWithOmniscience, passPriority} from './fixtures/rules-audit-game.mjs';
import {finishPuzzlePregame, passToFirstMain} from './fixtures/native-game-setup.mjs';

const creatures = ['Grizzly Bears', 'Memnite'];
const artifacts = ['Memnite', 'Ornithopter'];
const instants = ['Opt', 'Counterspell'];
const enchantments = ['Fervor', 'Glorious Anthem'];
const auras = ['Pacifism', 'Rancor'];
const equipment = ['Bonesplitter', 'Short Sword'];
const basics = ['Forest', 'Plains'];

function cast(game, spell, {filler = 'Mountain', players = 2, before, after} = {}) {
  reset(game, {players});
  add(game, 0, 'Omniscience');
  const id = add(game, 0, spell, 'hand');
  before?.();
  finishPuzzlePregame(game, {filler, players});
  passToFirstMain(game);
  after?.();
  return castWithOmniscience(game, game.uiState(), id);
}

function searchDecision(game, state, targets = [], cardName) {
  for (let step = 0; step < 50; step++) {
    const d = state.decision;
    if (d.kind === 'select_objects') return state;
    if (d.kind === 'text_input' && cardName) {
      state = game.dispatch({type: 'text_choice', value: cardName});
    } else if (d.kind === 'targets') {
      state = game.dispatch({type: 'select_targets', targets});
    } else if (d.kind === 'select_options') {
      const options = /protect this battle/i.test(d.description)
        ? d.options.slice(0, 1)
        : d.options.filter(o => /^(yes|library|graveyard|hand|outside the game)$/i.test(o.description));
      assert.ok(options.length, d.description);
      state = game.dispatch({type: 'select_options', option_indices: options.slice(0, d.max).map(o => o.index)});
    } else {
      assert.equal(d.kind, 'priority');
      assert.ok(state.stack_objects.length, 'The search finished before the player could inspect the cards');
      state = passPriority(game);
    }
  }
  assert.fail('Search did not reach the card choice');
}

function submit(game, ids) {
  return game.dispatch({type: 'select_objects', object_ids: ids.map(Number)});
}

function observedSearch(game, viewer) {
  game.setPerspective(viewer);
  const {decision, viewed_cards: inspected} = game.uiState();
  assert.equal(decision.kind, 'select_objects');
  assert.ok(!inspected || inspected.visibility === 'public');
  return {
    candidates: decision.candidates, min: decision.min, max: decision.max,
    description: decision.description, reason: decision.reason,
    context: decision.context_text, consequence: decision.consequence_text,
    alternatives: decision.selection_alternatives,
  };
}

// The number of cards in the library stays constant while the number of matches changes.
for (const [spell, pair, filler = 'Mountain'] of [
  ['Worldly Tutor', creatures], ['Sylvan Tutor', creatures], ["Eladamri's Call", creatures],
  ['Mystical Tutor', instants], ['Merchant Scroll', instants], ['Solve the Equation', instants],
  ['Personal Tutor', ['Divination', 'Ponder']], ['Fabricate', artifacts],
  ['Enlightened Tutor', enchantments], ['Idyllic Tutor', enchantments],
  ["Steelshaper's Gift", equipment], ['Open the Armory', equipment],
  ['Buried Alive', creatures], ['Shared Summons', creatures], ["Jarad's Orders", creatures],
  ['Three Dreams', auras], ['Sylvan Scrying', basics, 'Grizzly Bears'],
  ['Farseek', ['Plains', 'Island'], 'Grizzly Bears'],
  ['Rampant Growth', basics, 'Grizzly Bears'], ['Explosive Vegetation', basics, 'Grizzly Bears'],
  ['Migration Path', basics, 'Grizzly Bears'], ['Skyshroud Claim', ['Forest', 'Savannah'], 'Grizzly Bears'],
  ["Ranger's Path", ['Forest', 'Savannah'], 'Grizzly Bears'],
  ["Nature's Lore", ['Forest', 'Savannah'], 'Grizzly Bears'], ['Three Visits', ['Forest', 'Savannah'], 'Grizzly Bears'],
]) {
  scenario(`${spell} keeps the number of legal finds private`, [spell, 'Omniscience', filler, ...pair], game => {
    const observations = [];
    for (const cards of [[filler, filler], pair]) {
      const state = searchDecision(game, cast(game, spell, {filler, after() {
        for (const name of cards) add(game, 0, name, 'library');
      }}));
      const names = state.decision.candidates.filter(o => o.legal).map(o => o.name);
      assert.deepEqual(names.sort(), cards.filter(name => name !== filler).sort());
      assert.ok(state.viewed_cards?.cards.some(card => card.name === filler), 'The searcher can inspect nonmatching cards');
      observations.push(observedSearch(game, 1));
      game.setPerspective(0);
      submit(game, []); // CR 701.23b allows the searcher to decline every hidden match.
    }
    assert.deepEqual(observations[0], observations[1], 'A bystander can distinguish libraries with different contents');
  });
}

for (const spell of ['Demonic Tutor', 'Diabolic Tutor', 'Grim Tutor', 'Dark Petition', 'Increasing Ambition',
  'Cruel Tutor', 'Imperial Seal', 'Vampiric Tutor', 'Long-Term Plans']) {
  scenario(`${spell} completes a mandatory search of an empty library`, [spell, 'Omniscience', 'Mountain', "Cosi's Trickster"], game => {
    reset(game);
    add(game, 0, 'Omniscience');
    const trickster = add(game, 1, "Cosi's Trickster");
    const id = add(game, 0, spell, 'hand');
    add(game, 1, 'Mountain', 'library');
    game.finishPuzzleSetup();
    for (let i = 0; i < 8; i++) {
      const action = game.uiState().decision?.actions?.find(a =>
        ['keep_opening_hand', 'continue_pregame', 'begin_game'].includes(a.action_ref?.kind));
      if (!action) break;
      game.dispatch({type: 'priority_action', action_ref: action.action_ref});
    }
    let state = castWithOmniscience(game, passToFirstMain(game), id);
    for (let i = 0; i < 25 && (state.decision.kind !== 'priority' || state.stack_objects.length); i++) {
      if (state.decision.kind === 'select_objects') state = submit(game, []);
      else if (state.decision.kind === 'select_options') {
        const yes = state.decision.options.find(o => /^yes$/i.test(o.description));
        assert.ok(yes);
        state = game.dispatch({type: 'select_options', option_indices: [yes.index]});
      } else state = passPriority(game);
    }
    assert.equal(state.decision.kind, 'priority');
    assert.equal(state.stack_objects.length, 0);
    assert.ok(state.players[0].graveyard_cards.some(c => c.name === spell));
    const body = state.players[1].battlefield.find(o => Number(o.id) === trickster);
    assert.deepEqual(body.counters, [{kind: '+1/+1', amount: 1}], 'Even an empty library was shuffled');
    if (spell === 'Grim Tutor') assert.equal(state.players[0].life, 17);
  });
}

for (const [spell, name, targetZone] of [
  ['Surgical Extraction', 'Grizzly Bears', 'graveyard'], ['Extirpate', 'Grizzly Bears', 'graveyard'],
  ['Eradicate', 'Grizzly Bears', 'battlefield'], ['Scour', 'Fervor', 'battlefield'],
  ['Splinter', 'Memnite', 'battlefield'],
]) {
  scenario(`${spell} lets only the searcher inspect the whole hand and library`, [spell, name, 'Omniscience', 'Divination'], game => {
    let target;
    const initial = cast(game, spell, {players: 3, before() { target = add(game, 1, name, targetZone); },
      after() { add(game, 1, name, 'hand'); add(game, 1, 'Divination', 'hand'); add(game, 1, name, 'library'); }});
    const state = searchDecision(game, initial, [{kind: 'object', object: target}]);
    const cards = state.viewed_cards?.cards ?? [];
    assert.ok(cards.some(c => c.name === 'Divination' && c.zone === 'hand'), 'Nonmatching hand card is inspected');
    assert.ok(cards.some(c => c.name === 'Mountain' && c.zone === 'library'), 'Nonmatching library card is inspected');
    assert.ok(!state.decision.candidates.some(c => c.legal && c.name === 'Divination'));
    const spectator = observedSearch(game, 2);
    assert.equal(spectator.candidates.length, 0);
    assert.ok(!/up to \d/i.test(spectator.description), 'The choice text must not disclose the number of matches');
    game.setPerspective(0);
    submit(game, state.decision.candidates.filter(o => o.legal).map(o => o.id));
  });
}

for (const [spell, name, targetKind] of [
  ["Domri's Nodorog", 'Domri, City Smasher'], ["Elspeth's Devotee", 'Elspeth, Undaunted Hero'],
  ['Ethereal Elk', "Vivien, Nature's Avenger"], ["Garruk's Warsteed", 'Garruk, Savage Herald'],
  ["Gideon's Resolve", 'Gideon, Martial Paragon'], ["Gideon's Battle Cry", 'Gideon, the Oathsworn'],
  ['Goldmane Griffin', 'Ajani, Inspiring Leader'], ["Liliana's Influence", 'Liliana, Death Wielder'],
  ['Niambi, Faithful Healer', 'Teferi, Timebender'], ["Oko's Hospitality", 'Oko, the Trickster'],
  ['Raven Clan War-Axe', 'Eivor, Battle-Ready'], ["Rowan's Stalwarts", 'Rowan, Fearless Sparkmage'],
  ['The First Doctor', 'TARDIS'], ['Tower Winder', 'Command Tower'],
  ['Visage of Bolas', 'Nicol Bolas, the Deceiver'], ["Yanling's Harbinger", 'Mu Yanling, Celestial Wind'],
  ["Basri's Aegis", 'Basri, Devoted Paladin'], ["Dovin's Dismissal", 'Dovin, Architect of Law'],
  ['Grasping Current', 'Jace, Ingenious Mind-Mage'], ["Jace's Ruse", 'Jace, Arcane Strategist'],
  ['Rhythmic Water Vortex', 'Mu Yanling'],
  ["Chandra's Flame Wave", "Chandra, Flame's Fury", 'player'], ["Chandra's Outburst", 'Chandra, Bold Pyromancer', 'player'],
  ["Vraska's Scorn", 'Vraska, Scheming Gorgon', 'player'], ['Liberating Combustion', 'Chandra, Pyrogenius', 'creature'],
  ["Ral's Dispersal", 'Ral, Caller of Storms', 'creature'], ["Tezzeret's Betrayal", 'Tezzeret, Master of Metal', 'creature'],
  ["Liliana's Scorn", 'Liliana, Death Mage', 'creature'], ["Vraska's Stoneglare", 'Vraska, Regal Gorgon', 'creature'],
  ["Ajani's Aid", 'Ajani, Valiant Protector'], ["Sorin's Guide", 'Sorin, Vampire Lord'],
  ["Ashiok's Forerunner", 'Ashiok, Sculptor of Fears'], ["Chandra's Firemaw", "Chandra, Flame's Catalyst"],
  ["Teferi's Wavecaster", 'Teferi, Timeless Voyager'], ['Sun-Blessed Mount', "Huatli, Dinosaur Knight"],
]) {
  scenario(`${spell} takes the named copy actually chosen`, [spell, name, 'Omniscience'], game => {
    for (const chosenZone of ['library', 'graveyard']) {
      let graveyard, library;
      const targets = [];
      const state = searchDecision(game, cast(game, spell, {before() {
        if (targetKind === 'player') targets.push({kind: 'player', player: 1});
        if (targetKind === 'creature') targets.push({kind: 'object', object: add(game, 1, 'Grizzly Bears')});
      }, after() {
        graveyard = add(game, 0, name, 'graveyard');
        library = add(game, 0, name, 'library');
      }}), targets);
      assert.deepEqual(new Set(state.decision.candidates.map(o => Number(o.id))), new Set([library, graveyard]));
      const next = submit(game, [chosenZone === 'library' ? library : graveyard]);
      assert.ok(next.players[0].hand_cards.some(o => o.name === name));
      assert.equal(next.players[0].graveyard_cards.some(o => Number(o.id) === graveyard), chosenZone === 'library');
    }
  });
}

for (const [spell, name] of [
  ['Cranial Extraction', 'Grizzly Bears'], ['Memoricide', 'Grizzly Bears'], ['Slaughter Games', 'Grizzly Bears'],
  ['Stain the Mind', 'Grizzly Bears'], ['Infinite Obliteration', 'Grizzly Bears'], ['Lost Legacy', 'Grizzly Bears'],
  ['Unmoored Ego', 'Grizzly Bears'], ['Necromentia', 'Grizzly Bears'], ['Dispossess', 'Memnite'],
]) {
  scenario(`${spell} permits inspecting nonmatches after choosing a name`, [spell, name, 'Omniscience', 'Divination'], game => {
    const initial = cast(game, spell, {players: 3, after() {
      add(game, 1, name, 'graveyard'); add(game, 1, name, 'hand'); add(game, 1, 'Divination', 'hand');
      add(game, 1, name, 'library');
    }});
    const state = searchDecision(game, initial, [{kind: 'player', player: 1}], name);
    const inspected = state.viewed_cards?.cards ?? [];
    assert.ok(inspected.some(c => c.name === 'Divination' && c.zone === 'hand'));
    assert.ok(inspected.some(c => c.name === 'Mountain' && c.zone === 'library'));
    assert.equal(observedSearch(game, 2).candidates.length, 0);
    game.setPerspective(0);
    submit(game, state.decision.candidates.filter(o => o.legal && o.name === name).map(o => o.id));
  });
}

scenario('Demonic Tutor must find a card in a nonempty library', ['Demonic Tutor', 'Omniscience'], game => {
  const state = searchDecision(game, cast(game, 'Demonic Tutor'));
  assert.equal(state.decision.min, 1);
  assert.throws(() => submit(game, []), /at least 1/i);
  const chosen = state.decision.candidates.find(o => o.name === 'Mountain');
  assert.ok(chosen);
  assert.ok(submit(game, [chosen.id]).players[0].hand_cards.some(o => o.name === 'Mountain'));
});

scenario('Aven Mindcensor restricts the inspected library while the hand search remains complete',
  ['Surgical Extraction', 'Aven Mindcensor', 'Omniscience', 'Divination', 'Forest'], game => {
    let target, deep;
    const initial = cast(game, 'Surgical Extraction', {players: 3, before() {
      add(game, 1, 'Aven Mindcensor');
      target = add(game, 1, 'Grizzly Bears', 'graveyard');
    }, after() {
      deep = add(game, 1, 'Grizzly Bears', 'library');
      for (const name of ['Forest', 'Forest', 'Grizzly Bears', 'Forest']) add(game, 1, name, 'library');
      add(game, 1, 'Grizzly Bears', 'hand'); add(game, 1, 'Divination', 'hand');
    }});
    const state = searchDecision(game, initial, [{kind: 'object', object: target}]);
    const looked = state.viewed_cards?.cards ?? [];
    assert.equal(looked.filter(c => c.zone === 'library').length, 4);
    assert.equal(looked.some(c => Number(c.id) === deep), false);
    assert.ok(looked.some(c => c.zone === 'hand' && c.name === 'Divination'));
    assert.equal(state.decision.candidates.some(c => Number(c.id) === deep), false);
    assert.equal(observedSearch(game, 2).candidates.length, 0);
    game.setPerspective(0);
    submit(game, []);
  });

scenario('Opposition Agent sees the controlled search and exiles the card its controller chose',
  ['Worldly Tutor', 'Omniscience', 'Opposition Agent', 'Memnite'], game => {
    const initial = cast(game, 'Worldly Tutor', {players: 3, before() { add(game, 1, 'Opposition Agent'); },
      after() { add(game, 0, 'Memnite', 'library'); }});
    searchDecision(game, initial);
    game.setPerspective(1);
    const controlled = game.uiState();
    assert.equal(controlled.decision.player, 1);
    assert.ok(controlled.viewed_cards?.cards.some(c => c.name === 'Mountain'));
    const found = controlled.decision.candidates.find(c => c.name === 'Memnite');
    assert.ok(found);
    assert.equal(observedSearch(game, 2).candidates.length, 0);
    game.setPerspective(1);
    const next = submit(game, [found.id]);
    assert.ok(next.players[0].exile_cards.some(c => c.name === 'Memnite'));
  });

for (const [spell, names] of [
  ['Shard Convergence', ['Plains', 'Island', 'Swamp', 'Mountain']],
  ["Nissa's Encouragement", ['Forest', 'Brambleweft Behemoth', 'Nissa, Genesis Mage']],
  ['Conflux', ['Savannah Lions', 'Counterspell', 'Dark Ritual', 'Lightning Bolt', 'Grizzly Bears']],
  ['Yasharn, Implacable Earth', ['Forest', 'Plains']], ['Journey for the Elixir', ['Forest', 'Jiang Yanggu']],
]) {
  scenario(`${spell} reveals the found cards together after the last selection`, [spell, 'Omniscience', 'Wastes', ...names], game => {
    const found = new Set();
    const initial = cast(game, spell, {filler: 'Wastes', after() {
      for (const name of names) found.add(add(game, 0, name, 'library'));
    }});
    let state = searchDecision(game, initial);
    for (const [index, name] of names.entries()) {
      const choice = state.decision.candidates.find(c => c.name === name && found.has(Number(c.id)));
      assert.ok(choice, name);
      state = submit(game, [choice.id]);
      if (index + 1 < names.length) {
        assert.equal(state.decision.kind, 'select_objects');
        game.setPerspective(1);
        const observer = game.uiState();
        assert.ok(!observer.crypto_requirements.some(r => r.visibility === 'public'
          && r.zone === 'library'), 'The search opened a card publicly before the other selections were made');
        game.setPerspective(0);
        state = game.uiState();
      }
    }
    assert.ok(names.every(name => state.players[0].hand_cards.some(card => card.name === name)));
  });
}

for (const controlled of [false, true]) {
  const title = controlled
    ? "Opposition Agent can inspect the searched library while the sideboard stays private to its owner"
    : "Invasion of Arcavios allows inspection of the searched library and sideboard together";
  scenario(title, ['Invasion of Arcavios', 'Divination', 'Opt', 'Memnite', 'Opposition Agent', 'Omniscience'], game => {
    const initial = cast(game, 'Invasion of Arcavios', {players: 3,
      before() { if (controlled) add(game, 1, 'Opposition Agent'); },
      after() {
        add(game, 0, 'Opt', 'library');
        add(game, 0, 'Divination', 'sideboard');
        add(game, 0, 'Memnite', 'sideboard');
      },
    });
    searchDecision(game, initial);
    game.setPerspective(0);
    const owner = game.uiState();
    assert.ok(owner.viewed_cards?.cards.some(c => c.name === 'Memnite' && c.zone === 'outside_game'));
    assert.ok(owner.viewed_cards.cards.some(c => c.name === 'Mountain' && c.zone === 'library'));
    assert.ok(!owner.decision.candidates.some(c => c.legal && c.name === 'Memnite'));
    assert.equal(observedSearch(game, 2).candidates.length, 0);
    game.setPerspective(controlled ? 1 : 0);
    const acting = game.uiState();
    if (controlled) {
      assert.ok(acting.viewed_cards?.cards.some(c => c.name === 'Mountain' && c.zone === 'library'));
      assert.ok(!acting.viewed_cards.cards.some(c => c.zone === 'outside_game'));
      assert.ok(!acting.decision.candidates.some(c => c.name === 'Divination'));
    }
    const found = acting.decision.candidates.find(c => c.name === 'Opt' && c.legal);
    assert.ok(found);
    const state = submit(game, [found.id]);
    const destination = controlled ? state.players[0].exile_cards : state.players[0].hand_cards;
    assert.ok(destination.some(c => c.name === 'Opt'));
  });
}

scenario("Opposition Agent cannot choose a matching sideboard card for Invasion of Arcavios",
  ['Invasion of Arcavios', 'Opposition Agent', 'Omniscience', 'Divination', 'Opt'], game => {
    const initial = cast(game, 'Invasion of Arcavios', {players: 3,
      before() { add(game, 1, 'Opposition Agent'); },
      after() {
        add(game, 0, 'Opt', 'library');
        add(game, 0, 'Divination', 'sideboard');
      },
    });
    searchDecision(game, initial);
    game.setPerspective(1);
    const {decision} = game.uiState();
    assert.equal(decision.player, 1);
    assert.ok(!decision.candidates.some(c => c.legal && c.hidden_ref?.zone === 'outside_game'),
      'The controller was offered a sideboard card as a legal choice');
    const inGameChoice = decision.candidates.find(c => c.legal && c.name === 'Opt');
    assert.ok(inGameChoice);
    const state = submit(game, [inGameChoice.id]);
    assert.ok(state.players[0].exile_cards.some(c => c.name === 'Opt'));
  });

function startControlledTurn(game) {
  reset(game);
  add(game, 0, 'Omniscience');
  add(game, 1, 'Omniscience');
  finishPuzzlePregame(game);
  passToFirstMain(game);
  const fears = add(game, 0, 'Worst Fears', 'hand');
  let state = castWithOmniscience(game, game.uiState(), fears);
  assert.equal(state.decision.kind, 'targets');
  state = game.dispatch({type: 'select_targets', targets: [{kind: 'player', player: 1}]});
  for (let i = 0; i < 10 && state.stack_objects.length; i++) state = passPriority(game);
  assert.ok(state.players[0].exile_cards.some(c => c.name === 'Worst Fears'));
  for (let i = 0; i < 60 && state.active_player === 0; i++) {
    if (state.decision.kind === 'attackers' || state.decision.kind === 'blockers') {
      state = game.dispatch({type: 'declare_' + state.decision.kind, declarations: []});
    } else {
      assert.equal(state.decision.kind, 'priority');
      state = passPriority(game);
    }
  }
  passToFirstMain(game, {seat: 1, turn: 2});
  game.setPerspective(0);
}

for (const [spell, sideboardCard] of [
  ['Burning Wish', 'Divination'], ['Cunning Wish', 'Opt'], ['Living Wish', 'Memnite'],
  ['Golden Wish', 'Bonesplitter'], ['Death Wish', 'Mountain'], ['Glittering Wish', 'Watchwolf'],
  ['North Wind Avatar', 'Divination'],
  ...[
    'Cram Session', 'First Day of Class', 'Gnarled Professor', 'Hunt for Specimens', "Poet's Quill",
    'Pop Quiz', 'Professor of Symbology', 'Retriever Phoenix', 'Sparring Regimen',
  ].map(spell => [spell, 'Environmental Sciences']),
  ['Legion Angel', 'Legion Angel'], ['Coax from the Blind Eternities', 'Eldrazi Mimic'],
]) {
  scenario(`Worst Fears cannot use ${spell} to choose a card from the controlled player's sideboard`,
    ['Worst Fears', 'Omniscience', spell, sideboardCard], game => {
      startControlledTurn(game);
      const id = add(game, 1, spell, 'hand');
      add(game, 1, sideboardCard, 'sideboard');
      let state = castWithOmniscience(game, game.uiState(), id);
      let declinedDiscard = false;
      for (let i = 0; i < 30; i++) {
        const d = state.decision;
        if (d.kind === 'priority') {
          if (!state.stack_objects.length) break;
          state = passPriority(game);
        } else if (d.kind === 'select_options') {
          const decline = sideboardCard === 'Environmental Sciences' && !declinedDiscard;
          declinedDiscard ||= decline;
          const option = d.options.find(o => o.legal && o.description === (decline ? 'No' : 'Yes'))
            ?? d.options.find(o => o.legal && o.description === 'No');
          assert.ok(option, d.description);
          state = game.dispatch({type: 'select_options', option_indices: [option.index]});
        } else {
          assert.equal(d.kind, 'select_objects');
          assert.equal(d.player, 0);
          assert.ok(!d.candidates.some(c => c.legal && c.hidden_ref?.zone === 'outside_game'),
            'The controller was offered a sideboard card as a legal choice');
          state = submit(game, []);
        }
      }
      assert.equal(state.stack_objects.length, 0);
      game.setPerspective(1);
      const owner = game.uiState().players[1];
      assert.ok(owner.sideboard_cards.some(c => c.name === sideboardCard));
      if (spell === 'Death Wish') {
        assert.equal(owner.life, 10);
        assert.ok(owner.exile_cards.some(c => c.name === spell));
      }
    });
}

scenario('Coax from the Blind Eternities can still recover a face-up Eldrazi from exile during a controlled turn',
  ['Worst Fears', 'Omniscience', 'Coax from the Blind Eternities', 'Eldrazi Mimic', 'Endbringer'], game => {
    startControlledTurn(game);
    const spell = add(game, 1, 'Coax from the Blind Eternities', 'hand');
    const exiled = add(game, 1, 'Eldrazi Mimic', 'exile');
    add(game, 1, 'Endbringer', 'sideboard');
    let state = castWithOmniscience(game, game.uiState(), spell);
    for (let i = 0; i < 30; i++) {
      const d = state.decision;
      if (d.kind === 'priority') {
        if (!state.stack_objects.length) break;
        state = passPriority(game);
      } else if (d.kind === 'select_options') {
        const yes = d.options.find(o => o.legal && o.description === 'Yes');
        assert.ok(yes, d.description);
        state = game.dispatch({type: 'select_options', option_indices: [yes.index]});
      } else {
        assert.equal(d.kind, 'select_objects');
        assert.ok(!d.candidates.some(c => c.legal && c.hidden_ref?.zone === 'outside_game'));
        state = submit(game, [exiled]);
      }
    }
    game.setPerspective(1);
    const owner = game.uiState().players[1];
    assert.ok(owner.hand_cards.some(c => c.name === 'Eldrazi Mimic'));
    assert.ok(owner.sideboard_cards.some(c => c.name === 'Endbringer'));
  });

for (const controlled of [false, true]) {
  scenario(`Wish ${controlled ? 'does not let a controller play' : 'lets its owner play'} a spell or land from the sideboard`,
    ['Wish', 'Worst Fears', 'Omniscience', 'Memnite', 'Island'], game => {
      const seat = controlled ? 1 : 0;
      if (controlled) {
        startControlledTurn(game);
      } else {
        reset(game);
        add(game, seat, 'Omniscience');
        finishPuzzlePregame(game);
        passToFirstMain(game);
      }
      const wish = add(game, seat, 'Wish', 'hand');
      const creature = add(game, seat, 'Memnite', 'sideboard');
      const land = add(game, seat, 'Island', 'sideboard');
      let state = castWithOmniscience(game, game.uiState(), wish);
      for (let i = 0; i < 10 && state.stack_objects.length; i++) state = passPriority(game);
      assert.ok(state.players[seat].graveyard_cards.some(c => c.name === 'Wish'));
      const options = state.decision.actions;
      assert.deepEqual({
        castCreature: options.some(a => a.action_ref?.kind === 'cast_spell' && Number(a.action_ref.spell_id) === creature),
        playLand: options.some(a => a.action_ref?.kind === 'play_land' && Number(a.action_ref.land_id) === land),
      }, {castCreature: !controlled, playLand: !controlled});
      const playLand = () => game.dispatch({
        type: 'priority_action', action_ref: {kind: 'play_land', land_id: land},
      });
      if (controlled) {
        assert.throws(playLand);
        game.setPerspective(seat);
        assert.ok(game.uiState().players[seat].sideboard_cards.some(c => c.name === 'Island'));
      } else {
        assert.ok(playLand().players[seat].battlefield.some(c => c.name === 'Island'));
      }
    });
}

const legends = ['Isamaru, Hound of Konda', 'Thalia, Guardian of Thraben', 'Squee, Goblin Nabob', 'Ashling the Pilgrim'];
for (const count of [0, 2, 4]) {
  scenario(`Turtles Forever can be cast and resolves when ${count} legendary creatures are found`,
    ['Turtles Forever', 'Omniscience', ...legends], game => {
      const found = [];
      const initial = cast(game, 'Turtles Forever', {players: 3, after() {
        for (const [i, name] of legends.slice(0, count).entries()) {
          found.push(add(game, 0, name, i % 2 ? 'sideboard' : 'library'));
        }
      }});
      let state = initial;
      let searched = false;
      for (let step = 0; step < 40; step++) {
        const d = state.decision;
        if (d.kind === 'priority') {
          if (!state.stack_objects.length) break;
          state = passPriority(game);
        } else if (d.kind === 'select_options') {
          const zones = d.options.filter(o => /^(library|outside the game)$/i.test(o.description));
          const options = zones.length ? zones : d.options.slice(0, 1);
          state = game.dispatch({type: 'select_options', option_indices: options.slice(0, d.max).map(o => o.index)});
        } else {
          assert.equal(d.kind, 'select_objects', 'Every choice is made during resolution');
          if (searched && count > 0) {
            for (const viewer of [0, 1, 2]) {
              game.setPerspective(viewer);
              const {decision, viewed_cards: view} = game.uiState();
              assert.equal(view?.visibility, 'public');
              assert.deepEqual(view.cards.map(c => c.name).sort(), legends.slice(0, count).sort(),
                `Seat ${viewer} can inspect the full revealed group`);
              assert.deepEqual(decision.candidates.filter(c => c.legal).map(c => c.name).sort(),
                legends.slice(0, count).sort());
            }
          }
          game.setPerspective(d.player);
          const ids = searched ? found.slice(0, 2) : found;
          const candidates = game.uiState().decision.candidates;
          assert.ok(ids.every(id => candidates.some(c => Number(c.id) === id && c.legal)));
          state = submit(game, ids);
          searched = true;
        }
      }
      game.setPerspective(0);
      state = game.uiState();
      assert.ok(searched);
      assert.equal(state.stack_objects.length, 0);
      assert.ok(state.players[0].graveyard_cards.some(c => c.name === 'Turtles Forever'));
      const inHand = state.players[0].hand_cards.map(c => c.name);
      assert.deepEqual(legends.filter(n => inHand.includes(n)), legends.slice(0, Math.min(count, 2)));
      assert.ok(!state.players[0].sideboard_cards.some(c => legends.includes(c.name)));
    });
}

for (const [spell, targetName] of [
  ['Polymorph', 'Grizzly Bears'], ['Shape Anew', 'Memnite'], ['Mass Polymorph'],
  ['Kindred Summons'], ["Selvala's Stampede"],
]) {
  scenario(`${spell} can be cast before the revealed cards exist`, [spell, 'Omniscience', 'Memnite'], game => {
    let creature, artifact;
    let state = cast(game, spell, {before() {
      creature = add(game, 0, 'Grizzly Bears');
      artifact = add(game, 0, 'Memnite');
    }});
    if (targetName) {
      assert.equal(state.decision.kind, 'targets');
      assert.equal(state.decision.requirements.length, 1);
      state = game.dispatch({type: 'select_targets', targets: [
        {kind: 'object', object: targetName === 'Memnite' ? artifact : creature},
      ]});
    }
    assert.equal(state.decision.kind, 'priority');
    assert.ok(state.stack_objects.some(o => o.name === spell));
  });
}

for (const controlled of [false, true]) {
  scenario(`The Holodeck allows graveyard plays ${controlled ? 'while player control prevents sideboard plays' : 'alongside ordinary sideboard plays'}`,
    ['The Holodeck', 'Worst Fears', 'Omniscience', 'Memnite', 'Ornithopter', 'Island'], game => {
      const seat = controlled ? 1 : 0;
      if (controlled) {
        startControlledTurn(game);
      } else {
        reset(game);
        finishPuzzlePregame(game);
        passToFirstMain(game);
      }
      add(game, seat, 'The Holodeck');
      const outside = add(game, seat, 'Memnite', 'sideboard');
      const grave = add(game, seat, 'Ornithopter', 'graveyard');
      const land = add(game, seat, 'Island', 'sideboard');
      const cast = (actions, id) => actions.find(a => a.action_ref?.kind === 'cast_spell' && Number(a.action_ref.spell_id) === id);
      const options = game.uiState().decision.actions;
      assert.equal(!!cast(options, outside), !controlled, 'Sideboard spell');
      assert.equal(options.some(a => a.action_ref?.kind === 'play_land' && Number(a.action_ref.land_id) === land), !controlled, 'Sideboard land');
      const fromGrave = cast(options, grave);
      assert.ok(fromGrave, 'Graveyard spell');
      let state = game.dispatch({type: 'priority_action', action_ref: fromGrave.action_ref});
      for (let i = 0; i < 12 && state.stack_objects.length; i++) state = passPriority(game);
      assert.ok(state.players[seat].battlefield.some(c => c.name === 'Ornithopter'));
      assert.ok(!cast(state.decision.actions, outside), 'The permission is used up this turn');
    });
}

for (const [label, cards, controlled, expected] of [
  ['with one sideboard card', ['Opt'], false, null],
  ['with two copies of one card', ['Opt', 'Opt'], false, null],
  ['with two differently named cards', ['Opt', 'Memnite'], false, 'Memnite'],
  ['during a controlled turn', ['Opt', 'Memnite'], true, null],
]) {
  scenario(`Extrapolate the Impossible ${label}`,
    ['Extrapolate the Impossible', 'Worst Fears', 'Omniscience', ...cards], game => {
      const seat = controlled ? 1 : 0;
      if (controlled) {
        startControlledTurn(game);
      } else {
        reset(game);
        add(game, seat, 'Omniscience');
        finishPuzzlePregame(game);
        passToFirstMain(game);
      }
      const spell = add(game, seat, 'Extrapolate the Impossible', 'hand');
      const ids = cards.map(name => add(game, seat, name, 'sideboard'));
      let state = castWithOmniscience(game, game.uiState(), spell);
      for (let i = 0; i < 30; i++) {
        const d = state.decision;
        if (d.kind === 'priority') {
          if (!state.stack_objects.length) break;
          state = passPriority(game);
        } else if (d.kind === 'select_options') {
          const yes = d.options.find(o => o.description === 'Yes');
          assert.ok(yes, d.description);
          if (!controlled) {
            game.setPerspective(1);
            assert.ok(game.uiState().decision.options.find(o => o.description === 'Yes').legal,
              'An observer cannot learn whether there are two different names');
            game.setPerspective(seat);
          }
          const answer = yes.legal ? yes : d.options.find(o => o.legal && o.description === 'No');
          assert.ok(answer);
          state = game.dispatch({type: 'select_options', option_indices: [answer.index]});
        } else {
          assert.equal(d.kind, 'select_objects');
          game.setPerspective(d.player);
          const choice = game.uiState().decision;
          const legal = choice.candidates.filter(c => c.legal);
          if (controlled) assert.equal(legal.length, 0, 'No choice from the controlled sideboard');
          if (!expected) {
            assert.ok(!legal.length || choice.min === 0, 'The impossible action cannot require sideboard cards');
            state = submit(game, []);
          } else {
            assert.deepEqual(legal.map(c => c.name).sort(), [...cards].sort());
            const picks = d.player === seat ? ids : [ids[1]];
            state = submit(game, picks);
          }
        }
      }
      assert.equal(state.stack_objects.length, 0);
      game.setPerspective(seat);
      const owner = game.uiState().players[seat];
      assert.deepEqual(owner.sideboard_cards.map(c => c.name).sort(), expected ? ['Opt'] : [...cards].sort());
      if (expected) assert.ok(owner.hand_cards.some(c => c.name === expected));
    });
}
