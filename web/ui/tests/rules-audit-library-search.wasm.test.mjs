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

const legends = ['Isamaru, Hound of Konda', 'Thalia, Guardian of Thraben', 'Squee, Goblin Nabob', 'Ashling the Pilgrim'];
for (const count of [0, 2, 4]) {
  scenario(`Turtles Forever can be cast and resolves when ${count} legendary creatures are found`,
    ['Turtles Forever', 'Omniscience', ...legends], game => {
      const found = [];
      const initial = cast(game, 'Turtles Forever', {after() {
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
          const ids = searched ? found.slice(0, 2) : found;
          assert.ok(ids.every(id => d.candidates.some(c => Number(c.id) === id && c.legal)));
          state = submit(game, ids);
          searched = true;
        }
      }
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
