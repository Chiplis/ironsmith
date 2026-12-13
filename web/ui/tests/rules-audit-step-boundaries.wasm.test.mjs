import assert from 'node:assert/strict';
import test from 'node:test';
import {applyPuzzleToGame} from '../src/lib/puzzles.js';
import {WasmGame, castWithOmniscience, passPriority, registerCatalogCards} from './fixtures/rules-audit-game.mjs';

function scenario(title, cards, run) {
  test(title, async () => {
    const game = new WasmGame();
    try {
      registerCatalogCards(game, [...new Set(['Mountain', ...cards])]);
      await run(game);
    } finally {
      game.free();
    }
  });
}

const seats = ['Alice', 'Bob', 'Carol'];

for (const [seat, life, protectedByAngel] of [[0, 0, false], [1, 0, false], [0, 0, true], [1, -3, true]]) {
  scenario(`puzzle import checks seat ${seat} at ${life} life with ${protectedByAngel ? 'a' : 'no'} Platinum Angel`,
    ['Platinum Angel'], async game => {
      const players = seats.slice(0, 2).map((name, i) => ({
        name, life: i === seat ? life : 20,
        zones: {library: ['Mountain'], battlefield: i === seat && protectedByAngel ? ['Platinum Angel'] : []},
      }));
      const loaded = await applyPuzzleToGame(game, {players});
      const state = game.uiState();
      assert.deepEqual(loaded.skippedCardNames, []);
      assert.equal(loaded.defaultStartingLife, players[0].life);
      assert.equal(state.players[seat].life, life);
      if (protectedByAngel) {
        assert.ok(!state.game_over);
        assert.equal(state.decision.kind, 'priority');
      } else {
        assert.equal(state.game_over?.kind, 'winner');
        assert.equal(state.game_over.player, 1 - seat);
      }
    });
}

function stage(game, players, entries, librarySize = 12) {
  const cards = entries.map(([cardName, zoneName]) => ({playerIndex: 0, cardName, zoneName, skipTriggers: true}));
  for (let playerIndex = 0; playerIndex < players; playerIndex++) {
    for (let i = 0; i < librarySize; i++) cards.push({playerIndex, cardName: 'Mountain', zoneName: 'library', skipTriggers: true});
  }
  const ids = game.stagePuzzleCardsToZones(cards);
  game.finishPuzzleSetup();
  return {ids, state: game.uiState()};
}
const battlefield = name => [name, 'battlefield'];
const hand = name => [name, 'hand'];
const isSkipOffer = state => state.decision?.description === 'skip your draw step';
function choose(game, state, label) {
  const option = state.decision.options.find(o => o.legal && o.description === label);
  assert.ok(option, label);
  return game.dispatch({type: 'select_options', option_indices: [option.index]});
}

function passUntil(game, state, stop) {
  for (let i = 0; i < 120; i++) {
    if (stop(state)) return state;
    const d = state.decision;
    if (d.kind === 'priority') state = passPriority(game);
    else if (['attackers', 'blockers'].includes(d.kind)) {
      state = game.dispatch({type: 'declare_' + d.kind, declarations: []});
    } else assert.fail('Unexpected decision: ' + JSON.stringify(d));
  }
  assert.fail('Expected turn boundary was not reached');
}

const forecastCards = ['Plains', 'Island', 'Pride of the Clouds', 'Omniscience', 'Time Stop', 'Fasting'];
function forecastUpkeep(game, players, fasting) {
  game.resetEmpty(seats.slice(0, players), 20, 19);
  const permanents = ['Omniscience', 'Island', 'Plains', 'Plains', 'Plains'];
  if (fasting) permanents.push('Fasting');
  const setup = stage(game, players, [
    hand('Pride of the Clouds'), hand('Time Stop'), ...Array(8).fill(hand('Mountain')), ...permanents.map(battlefield),
  ]);
  const [pride, stop] = setup.ids.map(BigInt);
  let state = setup.state;
  const ability = state.decision.actions.find(a => a.action_ref.kind === 'activate_ability' && BigInt(a.object_id) === pride);
  assert.ok(ability);
  state = game.dispatch({type: 'priority_action', action_ref: ability.action_ref});
  const {plan_id, request_hash} = state.decision;
  state = game.dispatch({type: 'mana_payment', response: {action: 'confirm', plan_id, request_hash}});
  assert.equal(game.hiddenObjectViewableBy(pride, 1), true);
  state = passUntil(game, state, s => s.decision.kind === 'priority' && !s.stack_objects.length && s.decision.player === 0);
  return {pride, stop, state};
}

scenario('Forecast ends when Time Stop goes directly from upkeep to cleanup', forecastCards, game => {
  const {pride, stop, state} = forecastUpkeep(game, 3, false);
  const cleanup = passUntil(game, castWithOmniscience(game, state, stop), s => s.step === 'cleanup step');
  assert.equal(cleanup.decision.reason, 'Discard');
  assert.equal(game.hiddenObjectViewableBy(pride, 1), false);
});

for (const choice of ['Yes', 'No']) {
  scenario('Forecast stays revealed until the draw-step replacement is decided: ' + choice, forecastCards, game => {
    const {pride, state} = forecastUpkeep(game, 3, true);
    const offer = passUntil(game, state, isSkipOffer);
    assert.equal(offer.step, 'upkeep step');
    assert.equal(game.hiddenObjectViewableBy(pride, 1), true);
    const next = choose(game, offer, choice);
    if (choice === 'Yes') {
      assert.equal(next.phase, 'first main phase');
      assert.equal(next.players[0].life, 22);
    } else {
      assert.equal(next.step, 'draw step');
      assert.equal(next.players[0].life, 20);
    }
    assert.equal(game.hiddenObjectViewableBy(pride, 1), false);
  });
}

scenario('the two-player first-turn skip leaves no draw step for Fasting to replace', forecastCards, game => {
  const {pride, state} = forecastUpkeep(game, 2, true);
  const next = passUntil(game, state, s => s.phase === 'first main phase' || isSkipOffer(s));
  assert.equal(next.phase, 'first main phase');
  assert.equal(next.players[0].life, 20);
  assert.equal(game.hiddenObjectViewableBy(pride, 1), false);
});

scenario("Nefarious Lich and Teferi's Ageless Insight apply to both of Fasting's draws in main",
  ['Fasting', 'Nefarious Lich', "Teferi's Ageless Insight"], game => {
    game.resetEmpty(seats, 20, 7);
    const cards = ['Fasting', 'Nefarious Lich', "Teferi's Ageless Insight"];
    const {state} = stage(game, 3, cards.map(battlefield), 16);
    const offer = passUntil(game, state, isSkipOffer);
    const main = choose(game, offer, 'Yes');
    assert.equal(main.phase, 'first main phase');
    assert.equal(main.players[0].hand_size, 4);
    assert.equal(main.players[0].life, 20);
  });

for (const format of ['normal', 'archenemy', 'archenemy_commander']) {
  for (const startingSeat of [0, 1]) {
    scenario(format + ' skips the first draw in a duel with seat ' + startingSeat + ' starting',
      ['Plains', 'Isamaru, Hound of Konda'], game => {
        const commander = 'Isamaru, Hound of Konda';
        const config = {
          format, playerNames: seats.slice(0, 2), startingLife: 20, seed: 13, openingHandSize: 7,
          startingPlayer: startingSeat,
          decks: Array.from({length: 2}, () => Array(format === 'archenemy_commander' ? 99 : 60).fill('Plains')),
        };
        if (format !== 'normal') {
          const schemes = Array.from({length: 10}, (_, index) => {
            const name = 'Boundary Scheme ' + index;
            game.createCustomCard({draft: {faces: [{name, cardTypes: ['Scheme'], oracleText: ''}]},
              playerIndex: startingSeat, zoneName: 'hand', skipTriggers: true});
            return name;
          });
          config.schemeDecks = [[], []];
          config.schemeDecks[startingSeat] = format === 'archenemy_commander' ? schemes : schemes.flatMap(n => [n, n]);
          if (format === 'archenemy_commander') config.commanders = [[commander], [commander]];
        }
        game.startMatch(config);
        let state = game.uiState();
        for (let i = 0; i < 20; i++) {
          const action = state.decision.actions?.find(a =>
            ['keep_opening_hand', 'continue_pregame', 'begin_game'].includes(a.action_ref.kind));
          if (!action) break;
          state = game.dispatch({type: 'priority_action', action_ref: action.action_ref});
        }
        state = passUntil(game, state, s => s.phase === 'first main phase' || s.step === 'draw step');
        assert.equal(state.active_player, startingSeat);
        assert.equal(state.phase, 'first main phase');
        assert.deepEqual(state.players.map(p => p.hand_size), [7, 7]);
      });
  }
}

scenario('a staged puzzle applies its starting life totals before the first upkeep happens once',
  ['Fasting'], game => {
    game.resetEmpty(seats, 20, 17);
    game.setLife(0, 14);
    game.setLife(1, 11);
    const {state} = stage(game, 3, [battlefield('Fasting')]);
    assert.deepEqual(state.players.map(p => p.life), [14, 11, 20]);
    assert.deepEqual(state.stack_objects.map(o => o.name), ['Fasting']);
    const after = passUntil(game, state, s => !s.stack_objects.length);
    assert.deepEqual(after.players[0].battlefield[0].counters, [{kind: 'hunger', amount: 1}]);
  });

for (const firstDecision of ['explicit finish', 'read first decision']) {
  scenario('live zone imports start the first upkeep once via ' + firstDecision, ['Fasting'], game => {
    game.resetEmpty(seats, 20, 17);
    for (const cardName of ['Fasting', 'Mountain']) {
      game.addCardToZone(0, cardName, cardName === 'Fasting' ? 'battlefield' : 'library', true);
    }
    if (firstDecision === 'explicit finish') game.finishPuzzleSetup();
    const start = game.uiState();
    assert.deepEqual(start.stack_objects.map(o => o.name), ['Fasting']);
    game.finishPuzzleSetup();
    const same = game.uiState();
    assert.deepEqual(same.stack_objects.map(o => o.id), start.stack_objects.map(o => o.id));
    const resolved = passUntil(game, same, s => !s.stack_objects.length);
    assert.deepEqual(resolved.players[0].battlefield[0].counters, [{kind: 'hunger', amount: 1}]);
  });
}

scenario("ending the turn in Halfdane's next upkeep expires the old effect and exiles the new trigger",
  ['Halfdane', 'Colossal Dreadmaw', 'Omniscience', 'Time Stop'], game => {
    game.resetEmpty(seats.slice(0, 2), 20, 5);
    const {ids, state} = stage(game, 2, [
      battlefield('Colossal Dreadmaw'), battlefield('Halfdane'), battlefield('Omniscience'), hand('Time Stop'),
    ]);
    const size = s => s.players[0].battlefield.find(card => card.name === 'Halfdane').power_toughness;
    const target = () => game.dispatch({type: 'select_targets', targets: [{kind: 'object', object: Number(ids[0])}]});
    assert.equal(state.decision.kind, 'targets');
    assert.equal(size(state), '3/3');
    const next = passUntil(game, target(), s => s.turn_number === 3 && s.decision.kind === 'targets');
    assert.equal(size(next), '6/6');
    target();
    for (let i = 0; i < 8; i++) game.addCardToHand(0, 'Mountain');
    const stopped = castWithOmniscience(game, game.uiState(), ids[3]);
    const cleanup = passUntil(game, stopped, s => s.step === 'cleanup step');
    assert.equal(cleanup.decision.reason, 'Discard');
    assert.equal(size(cleanup), '3/3');
  });

scenario('Abundance can replace each of the two Nefarious Lich draws after Fasting',
  ['Fasting', 'Nefarious Lich', 'Abundance'], game => {
    game.resetEmpty(seats, 20, 7);
    const {state} = stage(game, 3, ['Fasting', 'Nefarious Lich', 'Abundance'].map(battlefield));
    const offer = passUntil(game, state, isSkipOffer);
    let next = choose(game, offer, 'Yes');
    assert.equal(next.phase, 'first main phase');
    let choices = 0;
    for (let i = 0; i < 8 && next.decision.kind === 'select_options'; i++) {
      const options = next.decision.options;
      const land = options.find(o => o.description.toLowerCase() === 'land');
      const use = options.find(o => o.description === 'Abundance');
      assert.ok(land || use, JSON.stringify(options));
      if (land) choices++;
      next = choose(game, next, (land || use).description);
    }
    assert.equal(choices, 2);
    assert.equal(next.players[0].life, 20);
    assert.equal(next.players[0].hand_size, 2);
    assert.equal(next.stack_objects.length, 0, "Abundance put both lands in hand without triggering Fasting");
  });

scenario('Stasis also skips the untap step of the beginning phase added by Sphinx of the Second Sun',
  ['Island', 'Stasis', 'Sphinx of the Second Sun'], game => {
    game.resetEmpty(seats.slice(0, 2), 20, 11);
    const {ids, state} = stage(game, 2, ['Island', 'Sphinx of the Second Sun'].map(battlefield));
    const island = s => s.players[0].battlefield.find(c => Number(c.id) === Number(ids[0]));
    passUntil(game, state, s => s.phase === 'first main phase');
    game.addCardToZone(0, 'Stasis', 'battlefield', true);
    const main = game.uiState();
    const tap = main.decision.actions.find(a =>
      a.kind === 'activate_mana_ability' && Number(a.object_id) === Number(ids[0]));
    assert.ok(tap);
    const tapped = game.dispatch({type: 'priority_action', action_ref: tap.action_ref});
    assert.equal(island(tapped).tapped, true);
    const extra = passUntil(game, tapped, s => s.step === 'upkeep step');
    assert.equal(extra.turn_number, 1);
    assert.equal(island(extra).tapped, true, 'the additional untap step was skipped');
  });
