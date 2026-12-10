import assert from 'node:assert/strict';
import {add, reset, scenario} from './fixtures/combat-rules.mjs';
import {finishPuzzlePregame, passToFirstMain} from './fixtures/native-game-setup.mjs';
import {castWithOmniscience, passPriority} from './fixtures/rules-audit-game.mjs';

function main(game, players = 2) {
  finishPuzzlePregame(game, {players});
  return passToFirstMain(game);
}

function finishSpell(game, state, {target, triggerTargets, color, choice, reverseOrder = false} = {}) {
  for (let i = 0; i < 70; i++) {
    const decision = state.decision;
    if (decision.kind === 'priority') {
      if (!state.stack_objects.length) return state;
      state = passPriority(game);
    } else if (decision.kind === 'mana_payment') {
      const {plan_id, request_hash} = decision;
      state = game.dispatch({type: 'mana_payment', response: {action: 'confirm', plan_id, request_hash}});
    } else if (decision.kind === 'select_objects') {
      assert.match(decision.description, /attach Aura/i);
      assert.ok(target, 'Unexpected Aura host choice among ' + decision.candidates.map(o => o.name).join(', '));
      assert.ok(decision.candidates.some(candidate => Number(candidate.id) === target));
      state = game.dispatch({type: 'select_objects', object_ids: [target]});
    } else if (decision.kind === 'targets') {
      const selected = triggerTargets && /triggered ability/i.test(decision.context)
        ? triggerTargets : [target];
      assert.ok(selected.every(Boolean), decision.description);
      state = game.dispatch({type: 'select_targets', targets: selected.map(object => ({kind: 'object', object}))});
    } else {
      assert.equal(decision.kind, 'select_options', decision.description);
      const options = /order/i.test(decision.description) ? (reverseOrder ? [...decision.options].reverse() : decision.options) : decision.options.filter(option =>
        [color, choice].some(value => value && option.description.toLowerCase() === value.toLowerCase()));
      assert.ok(options.length, JSON.stringify(decision));
      state = game.dispatch({type: 'select_options', option_indices: options.map(o => o.index)});
    }
  }
  assert.fail('The spell or its triggers did not finish resolving.');
}

function cast(game, id, options) {
  return finishSpell(game, castWithOmniscience(game, game.uiState(), id), options);
}

function castFromHand(game, state, id) {
  const action = state.decision.actions.find(({action_ref}) =>
    action_ref.kind === 'cast_spell' && Number(action_ref.spell_id) === id);
  assert.ok(action);
  return finishSpell(game, game.dispatch({type: 'priority_action', action_ref: action.action_ref}));
}

function permanents(state, seat, name) {
  return state.players[seat].battlefield.filter(row => row.name === name)
    .reduce((sum, row) => sum + row.count, 0);
}

const blessing = 'Benevolent Blessing';
const brave = 'Brave the Elements';
const hostName = 'Benalish Hero';

function checkBlessing(game, attachment, spell, chosenColor, secondColor, keep) {
  reset(game);
  add(game, 0, 'Omniscience');
  const host = add(game, 0, hostName);
  const first = add(game, 0, attachment, 'hand');
  const second = add(game, 0, blessing, 'hand');
  const protection = add(game, 0, spell, 'hand');
  main(game);
  cast(game, first, {target: host});
  let state = cast(game, second, {target: host, color: chosenColor});
  assert.equal(permanents(state, 0, attachment), 1);
  assert.equal(permanents(state, 0, blessing), 1);
  state = cast(game, protection, {target: host, color: secondColor});
  const equipment = attachment === 'Maul of the Skyclaves';
  if (equipment) {
    const row = state.players[0].battlefield.find(row => row.name === hostName);
    assert.equal(row.power_toughness, keep ? '3/3' : '1/1', 'the Equipment bonus follows the attachment');
  }
  assert.equal(permanents(state, 0, attachment), keep || equipment ? 1 : 0);
  assert.equal(permanents(state, 0, blessing), secondColor === 'White' ? 0 : 1);
}

for (const attachment of ['Holy Strength', 'Lifelink', 'Hyena Umbra', 'Ethereal Armor', 'Spirit Link',
  'Armadillo Cloak', 'Maul of the Skyclaves']) {
  scenario(attachment + ' is retained only by the protection supplied by Benevolent Blessing',
    [attachment, blessing, brave, hostName, 'Omniscience'], game => {
      checkBlessing(game, attachment, brave, 'White', 'Blue', true);
      checkBlessing(game, attachment, brave, 'White', 'White', false);
    });
}

for (const attachment of ['Armadillo Cloak', 'Rancor', 'Spider Umbra', 'Boar Umbra', 'Elephant Guide']) {
  for (const spell of ['Stave Off', 'Blessed Breath', 'Shelter', 'Feat of Resistance']) {
    scenario(spell + ' removes ' + attachment + ' despite a matching Benevolent Blessing',
      [attachment, blessing, spell, hostName, 'Omniscience'], game => {
        checkBlessing(game, attachment, spell, 'Green', 'Green', false);
      });
  }
}

for (const secondColor of ['Green', 'White', 'Blue']) {
  scenario('Armadillo Cloak checks each protection quality separately (' + secondColor + ')',
    ['Armadillo Cloak', blessing, brave, hostName, 'Omniscience'], game => {
      checkBlessing(game, 'Armadillo Cloak', brave, 'White', secondColor, secondColor === 'Blue');
    });
}

for (const legend of ['Jace Beleren', 'Isamaru, Hound of Konda', 'Shadowspear', 'Flagstones of Trokair',
  'Mox Amber', 'Yargle, Glutton of Urborg', 'The Ozolith']) {
  scenario('Mirror Gallery exempts ' + legend + ' only within its controller’s range',
    ['Mirror Gallery', legend, 'Omniscience'], game => {
      for (const range of [2, 1]) {
        reset(game, {players: 4, range: [2, 1, range, 1]});
        add(game, 2, 'Mirror Gallery');
        add(game, 0, 'Omniscience');
        const first = add(game, 0, legend);
        const next = add(game, 0, legend, 'hand');
        let state = main(game, 4);
        if (legend === 'Flagstones of Trokair') {
          const action = state.decision.actions.find(o => o.action_ref?.kind === 'play_land' && Number(o.action_ref.land_id) === next);
          state = game.dispatch({type: 'priority_action', action_ref: action.action_ref});
        } else {
          state = castWithOmniscience(game, state, next);
          while (state.decision.kind === 'priority' && state.stack_objects.length) state = passPriority(game);
        }
        if (range === 1) {
          assert.equal(state.decision.kind, 'select_objects');
          assert.equal(state.decision.player, 0);
          assert.ok(state.decision.candidates.some(candidate => Number(candidate.id) === first));
          state = game.dispatch({type: 'select_objects', object_ids: [first]});
        }
        assert.equal(permanents(state, 0, legend), range === 1 ? 1 : 2);
      }
    });
}

const victims = [
  'Darksteel Myr', 'Darksteel Colossus', 'Stuffy Doll', 'Darksteel Sentinel', 'Blightsteel Colossus',
  'Predator Ooze', 'Progenitus', 'Darksteel Gargoyle', 'Spearbreaker Behemoth', 'Avacyn, Angel of Hope',
  'Konda, Lord of Eiganjo', 'Toski, Bearer of Secrets', 'Zetalpa, Primal Dawn', 'Ulamog, the Ceaseless Hunger',
  'Kefnet the Mindful', 'Rhonas the Indomitable', 'Oketra the True', 'Hazoret the Fervent', 'Bontu the Glorified',
  'Ulamog, the Infinite Gyre',
];
for (const suppressor of ['Humility', 'Dress Down']) {
  for (const victim of victims) {
    scenario(victim + ' dies with an animated ' + suppressor + ' in either entry order',
      [suppressor, victim, 'Opalescence', 'Blasphemous Act'], game => {
        for (const first of [false, true]) {
          reset(game);
          for (let i = 0; i < 9; i++) add(game, 0, 'Mountain');
          add(game, 0, 'Opalescence');
          if (first) add(game, 0, suppressor);
          add(game, 1, victim);
          if (!first) add(game, 0, suppressor);
          const spell = add(game, 0, 'Blasphemous Act', 'hand');
          const initial = main(game);
          const state = castFromHand(game, initial, spell);
          assert.equal(permanents(state, 0, suppressor), 0);
          assert.equal(permanents(state, 1, victim), 0, 'indestructible was absent at the time of destruction');
          // Ulamog triggers after reaching the graveyard. The Colossi and
          // Progenitus instead have replacements that must exist before death.
          assert.equal(state.players[1].graveyard_size, victim === 'Ulamog, the Infinite Gyre' ? 0 : 1);
        }
      });
  }
}

for (const [observer, expected] of [['Zulaport Cutthroat', 2], ['Cruel Celebrant', 2], ['Vindictive Vampire', 1],
  ['Poison-Tip Archer', 1], ['Midnight Reaper', 2], ['Syr Konrad, the Grim', 1], ['Pawn of Ulamog', 2]]) {
  scenario(observer + ' observes the same simultaneous deaths in either entry order',
    [observer, 'Grizzly Bears', 'Blasphemous Act', 'Omniscience'], game => {
      for (const first of [true, false]) {
        reset(game);
        add(game, 0, 'Omniscience');
        for (const name of first ? [observer, 'Grizzly Bears'] : ['Grizzly Bears', observer]) add(game, 0, name);
        const spell = add(game, 0, 'Blasphemous Act', 'hand');
        let state = castWithOmniscience(game, main(game), spell);
        for (let i = 0; i < 35; i++) {
          if (state.decision.kind === 'select_options' && /order/i.test(state.decision.description)) {
            state = game.dispatch({type: 'select_options', option_indices: state.decision.options.map(o => o.index)});
          } else if (state.decision.kind === 'priority' && state.stack_objects.some(o => o.name === 'Blasphemous Act')) {
            state = passPriority(game);
          } else break;
        }
        assert.equal(state.stack_objects.filter(o => o.name === observer).length, expected);
        assert.equal(state.players[0].graveyard_size, 3);
      }
    });
}

scenario('each Brothers Yamazaki counts only names visible to its controller',
  ['Brothers Yamazaki', 'Omniscience'], game => {
    for (const thirdSeat of [1, 2]) {
      reset(game, {players: 4, range: [1, 1, 1, 1]});
      add(game, 0, 'Omniscience');
      add(game, 0, 'Brothers Yamazaki');
      add(game, thirdSeat, 'Brothers Yamazaki');
      const third = add(game, 0, 'Brothers Yamazaki', 'hand');
      let state = castWithOmniscience(game, main(game, 4), third);
      while (state.decision.kind === 'priority' && state.stack_objects.length) state = passPriority(game);
      if (thirdSeat === 1) {
        assert.equal(state.decision.kind, 'select_objects');
        state = game.dispatch({type: 'select_objects', object_ids: [Number(state.decision.candidates[0].id)]});
      } else assert.equal(state.decision.kind, 'priority');
      assert.equal(permanents(state, 0, 'Brothers Yamazaki'), thirdSeat === 1 ? 1 : 2);
    }
  });

scenario('Leyline of Singularity makes only nonland permanents within its range legendary',
  ['Leyline of Singularity', 'Omniscience', 'Grizzly Bears'], game => {
    for (const range of [1, 2]) {
      reset(game, {players: 4, range: [1, 1, range, 1]});
      add(game, 2, 'Leyline of Singularity');
      add(game, 0, 'Omniscience');
      add(game, 0, 'Grizzly Bears');
      const duplicate = add(game, 0, 'Grizzly Bears', 'hand');
      let state = castWithOmniscience(game, main(game, 4), duplicate);
      while (state.decision.kind === 'priority' && state.stack_objects.length) state = passPriority(game);
      if (range === 2) {
        assert.equal(state.decision.kind, 'select_objects');
        state = game.dispatch({type: 'select_objects', object_ids: [Number(state.decision.candidates[0].id)]});
      } else assert.equal(state.decision.kind, 'priority');
      assert.equal(permanents(state, 0, 'Grizzly Bears'), range === 2 ? 1 : 2);
    }
  });

for (const creature of ['Young Wolf', 'Butcher Ghoul', 'Strangleroot Geist', 'Sightless Ghoul', 'Stormbound Geist']) {
  scenario(creature + ' checks undying before simultaneous counter removal and death',
    [creature, 'Battlegrowth', 'Skinrender', 'Omniscience'], game => {
      for (const hadPlus of [false, true]) {
        reset(game);
        add(game, 0, 'Omniscience');
        const host = add(game, 0, creature);
        const pump = add(game, 0, 'Battlegrowth', 'hand');
        const removal = add(game, 0, 'Skinrender', 'hand');
        main(game);
        if (hadPlus) cast(game, pump, {target: host});
        const state = cast(game, removal, {target: host});
        assert.equal(permanents(state, 0, creature), hadPlus ? 0 : 1);
        if (!hadPlus) {
          const returned = state.players[0].battlefield.find(o => o.name === creature);
          assert.notEqual(Number(returned.id), host);
          assert.equal(returned.counters.find(c => c.kind === '+1/+1')?.amount, 1);
        }
      }
    });
}

for (const [replacement, token] of [['Kalitas, Traitor of Ghet', 'Zombie Token'],
  ['Nemata, Primeval Warden', 'Saproling Token'], ['Dauthi Voidwalker'], ['Anafenza, the Foremost'], ['Samurai of the Pale Curtain']]) {
  scenario(replacement + ' still replaces a simultaneous death when it dies first',
    [replacement, 'Grizzly Bears', 'Blasphemous Act', 'Omniscience'], game => {
      for (const first of [true, false]) {
        reset(game);
        add(game, 0, 'Omniscience');
        if (first) add(game, 0, replacement);
        add(game, 1, 'Grizzly Bears');
        if (!first) add(game, 0, replacement);
        const spell = add(game, 0, 'Blasphemous Act', 'hand');
        main(game);
        const state = cast(game, spell);
        assert.equal(permanents(state, 0, replacement), 0);
        assert.equal(permanents(state, 1, 'Grizzly Bears'), 0);
        assert.equal(state.players[1].graveyard_size, 0);
        assert.ok(state.players[1].exile_cards.some(o => o.name === 'Grizzly Bears'));
        if (token) assert.equal(permanents(state, 0, token), 1);
      }
    });
}

for (const spell of ['Retether', 'Replenish']) {
  for (const aura of ['Holy Strength', 'Lifelink', 'Ethereal Armor']) {
    scenario(spell + ' returns ' + aura + ' and Benevolent Blessing attached at the same time',
      [spell, aura, blessing, hostName, 'Omniscience'], game => {
        for (const first of [false, true]) {
          for (const reverseOrder of [false, true]) {
            reset(game);
            add(game, 0, 'Omniscience');
            const host = add(game, 0, hostName);
            for (const name of first ? [blessing, aura] : [aura, blessing]) add(game, 0, name, 'graveyard');
            const recursion = add(game, 0, spell, 'hand');
            main(game);
            const state = cast(game, recursion, {target: host, color: 'White', reverseOrder});
            assert.equal(permanents(state, 0, aura), 1);
            assert.equal(permanents(state, 0, blessing), 1);
            assert.equal(state.players[0].graveyard_size, 1);
          }
        }
      });
  }
}

for (const [spell, creature] of [['Open the Vaults', 'Ornithopter'], ['Replenish', "Nylea's Forerunner"]]) {
  scenario(spell + ' cannot return Holy Strength attached to a creature entering alongside it',
    [spell, creature, 'Holy Strength', 'Omniscience'], game => {
      for (const first of [false, true]) {
        reset(game);
        add(game, 0, 'Omniscience');
        for (const name of first ? [creature, 'Holy Strength'] : ['Holy Strength', creature]) add(game, 0, name, 'graveyard');
        const recursion = add(game, 0, spell, 'hand');
        main(game);
        const state = cast(game, recursion);
        assert.equal(permanents(state, 0, creature), 1);
        assert.equal(permanents(state, 0, 'Holy Strength'), 0);
        assert.equal(state.players[0].graveyard_size, 2);
      }
    });
}

for (const spell of ['Wrath of God', 'Damnation', 'Day of Judgment', 'Supreme Verdict', 'Fumigate', 'Depopulate']) {
  for (const victim of ['Progenitus', 'Darksteel Myr', 'Grizzly Bears']) {
    scenario(spell + ' checks ' + victim + ' against the battlefield before simultaneous destruction',
      [spell, victim, 'Kalitas, Traitor of Ghet', 'Humility', 'Opalescence', 'Plains', 'Island', 'Swamp'], game => {
        for (const first of [true, false]) {
          reset(game);
          for (const land of ['Plains', 'Plains', 'Plains', 'Island', 'Swamp', 'Swamp']) add(game, 0, land);
          add(game, 0, 'Opalescence');
          if (first) add(game, 0, 'Humility');
          add(game, 1, victim);
          if (victim === 'Grizzly Bears') add(game, 0, 'Kalitas, Traitor of Ghet');
          if (!first) add(game, 0, 'Humility');
          const sweeper = add(game, 0, spell, 'hand');
          const state = castFromHand(game, main(game), sweeper);
          assert.equal(permanents(state, 1, victim), 0);
          assert.equal(state.players[1].graveyard_size, 1);
          assert.equal(state.players[1].exile_cards.length, 0);
          if (victim === 'Grizzly Bears') assert.equal(permanents(state, 0, 'Zombie Token'), 0);
        }
      });
  }
}

for (const spell of ['Show and Tell', 'Eureka']) {
  for (const aura of ['Holy Strength', 'Pacifism', 'Rancor']) {
    scenario(spell + ' checks when ' + aura + ' can attach to another player’s entering Ornithopter',
      [spell, aura, 'Ornithopter', 'Omniscience'], game => {
        reset(game);
        add(game, 0, 'Omniscience');
        const cards = [add(game, 0, 'Ornithopter', 'hand'), add(game, 1, aura, 'hand')];
        const put = add(game, 0, spell, 'hand');
        let state = castWithOmniscience(game, main(game), put);
        const accepted = new Set();
        for (let i = 0; i < 70; i++) {
          const decision = state.decision;
          if (decision.kind === 'priority') {
            if (!state.stack_objects.length) break;
            state = passPriority(game);
          } else if (decision.kind === 'select_options') {
            const wanted = accepted.has(decision.player) ? 'no' : 'yes';
            const option = decision.options.find(o => o.description.toLowerCase() === wanted);
            assert.ok(option, JSON.stringify(decision));
            accepted.add(decision.player);
            state = game.dispatch({type: 'select_options', option_indices: [option.index]});
          } else {
            assert.equal(decision.kind, 'select_objects', decision.description);
            const choosingHost = /attach Aura/i.test(decision.description);
            if (choosingHost) assert.equal(spell, 'Eureka', 'Show and Tell entrants cannot enchant one another');
            const choice = decision.candidates.find(o => choosingHost ? o.name === 'Ornithopter' : Number(o.id) === cards[decision.player]);
            assert.ok(choice, JSON.stringify(decision));
            state = game.dispatch({type: 'select_objects', object_ids: [Number(choice.id)]});
          }
        }
        assert.equal(state.stack_objects.length, 0);
        assert.equal(permanents(state, 0, 'Ornithopter'), 1);
        assert.equal(permanents(state, 1, aura), spell === 'Show and Tell' ? 0 : 1);
        assert.equal(state.players[1].graveyard_size, 0, 'an Aura with no host stays in hand');
      });
  }
}

const mantle = 'Mantle of the Ancients';
for (const companion of ['Holy Strength', 'Lifelink', 'Ethereal Armor', 'Maul of the Skyclaves', 'Rancor']) {
  scenario(mantle + ' checks ' + companion + ' before anything returns attached to its creature',
    [mantle, blessing, brave, companion, hostName, 'Omniscience'], game => {
      const independentProtection = companion === 'Rancor';
      for (const first of [true, false]) {
        reset(game);
        add(game, 0, 'Omniscience');
        const host = add(game, 0, hostName);
        const triggerTargets = (first ? [blessing, companion] : [companion, blessing])
          .map(name => add(game, 0, name, 'graveyard'));
        const spell = add(game, 0, mantle, 'hand');
        const independent = independentProtection && add(game, 0, brave, 'hand');
        main(game);
        if (independentProtection) cast(game, independent, {color: 'Green'});
        const state = cast(game, spell, {target: host, triggerTargets, color: 'White'});
        assert.equal(permanents(state, 0, blessing), 1);
        assert.equal(permanents(state, 0, companion), independentProtection ? 0 : 1);
        assert.equal(state.players[0].graveyard_size, independentProtection ? 2 : 0);
        if (companion === 'Maul of the Skyclaves') {
          assert.equal(state.players[0].battlefield.find(o => o.name === hostName).power_toughness, '6/6');
        }
      }
    });
}
