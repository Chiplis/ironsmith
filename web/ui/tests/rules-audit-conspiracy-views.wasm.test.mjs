import test from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {WasmGame, registerCatalogCards, castWithOmniscience, passPriority} from './fixtures/rules-audit-game.mjs';

const engine = new URL(process.env.IRONSMITH_TEST_ENGINE || '../../wasm_demo/pkg/engine.js', import.meta.url);
const {default: initCompiler, compileCardArtifact} = await import(new URL('compiler.js', engine));
await initCompiler({module_or_path: await readFile(new URL('compiler_bg.wasm', engine))});

// These draft-only cards are outside the constructed-format catalog. Use the
// shipped compiler and their Oracle text, then put them in the command zone
// using the normal draft sideboard and secret-name selection.
const oracle = new Map([
  ["Brago's Favor", 'Hidden agenda\nSpells with the chosen name you cast cost {1} less to cast.'],
  ['Echoing Boon', 'Hidden agenda\nWhenever you cast an instant or sorcery spell, if it targets a creature you control with the chosen name, you may copy that spell and may choose new targets for the copy.'],
  ["Summoner's Bond", 'Double agenda\nWhenever you cast a creature spell with one of the chosen names, you may search your library for a creature card with the other chosen name, reveal it, put it into your hand, then shuffle.'],
]);
const bears = ['Grizzly Bears', 'Runeclaw Bear'];
const other = 'Savannah Lions';

function draft(source, agendaNames, play) {
  const game = new WasmGame();
  try {
    registerCatalogCards(game, ['Plains', 'Omniscience', ...bears, other, 'Giant Growth', 'Unsummon']);
    game.registerCompiledCardArtifact(compileCardArtifact({name: source, text: 'Type: Conspiracy\n' + oracle.get(source)}));
    // Conspiracy Draft randomizes seating. This seed gives seat 0 the first turn.
    let state = game.startMatch({playerNames: ['Alice', 'Bob', 'Cara'], startingLife: 20, seed: 904,
      format: 'conspiracy_draft', decks: [0, 1, 2].map(() => Array(40).fill('Plains')),
      sideboards: [[source], [], []], conspiracies: [[{name: source, agendaNames}], [], []]});
    for (let i = 0; i < 35 && (state.phase !== 'first main phase' || state.decision.player !== 0); i++) {
      const action = state.decision.actions.find(a =>
        ['keep_opening_hand', 'continue_pregame', 'begin_game', 'pass_priority'].includes(a.action_ref.kind));
      assert.ok(action);
      state = game.dispatch({type: 'priority_action', action_ref: action.action_ref});
    }
    assert.equal(state.phase, 'first main phase');
    assert.equal(state.active_player, 0);
    assert.equal(state.decision.player, 0);
    play(game, state);
  } finally { game.free(); }
}

function turnUp(game) {
  const action = game.uiState().decision.actions.find(a => a.action_ref.action?.kind === 'turn_conspiracy_face_up');
  assert.ok(action, 'controller may turn the agenda up as a special action');
  return game.dispatch({type: 'priority_action', action_ref: action.action_ref});
}

function passUntil(game, state, condition) {
  for (let i = 0; i < 18 && !condition(state); i++) {
    assert.equal(state.decision.kind, 'priority');
    state = passPriority(game);
  }
  assert.ok(condition(state), 'reached the expected priority or decision');
  return state;
}

function option(game, state, description) {
  assert.equal(state.decision.kind, 'select_options');
  const opt = state.decision.options.find(o => o.description === description);
  assert.ok(opt, JSON.stringify(state.decision.options));
  return game.dispatch({type: 'select_options', option_indices: [opt.index]});
}

function chooseTarget(game, state, id) {
  assert.equal(state.decision.kind, 'targets');
  const target = state.decision.requirements[0].legal_targets.find(t => t.object === Number(id));
  assert.ok(target);
  return game.dispatch({type: 'select_targets', targets: [target]});
}

for (const [source, names] of [["Brago's Favor", [bears[0]]], ["Summoner's Bond", bears]]) {
  test(source + ' exposes the draft selection only to entitled viewers until turned face up', () =>
    draft(source, names, game => {
      function check(faceDown) {
        for (const seat of [0, 1, 2, null]) {
          const entitled = !faceDown || seat === 0;
          const view = game.manabrewView(seat).state.gameView;
          const cards = view.zones.find(z => z.zone === 'command' && z.ownerId === 'player-0').cards;
          assert.equal(cards.length, 1);
          assert.equal(cards[0].isFaceDown, faceDown);
          assert.equal(cards[0].identity.name, entitled ? source : '');
          assert.deepEqual(cards[0].choices, entitled ? [{kind: 'namedCard', names}] : []);
          if (seat !== null) {
            game.setPerspective(seat);
            const ui = game.uiState();
            const [card] = ui.conspiracy.cards;
            assert.equal(card.name ?? null, entitled ? source : null);
            assert.deepEqual(card.agenda_names ?? null, entitled ? names : null);
            const [row] = ui.players[0].command_cards;
            assert.equal(row.face_down, faceDown);
            assert.equal(row.name, entitled ? source : 'Hidden card');
            assert.deepEqual(row.card_types, entitled ? ['conspiracy'] : []);
            if (entitled) {
              assert.match(row.oracle_text, /agenda/i);
              const details = game.objectDetails(BigInt(row.id));
              assert.equal(details.name, source);
              assert.match(details.type_line, /conspiracy/i);
              assert.match(details.oracle_text, /agenda/i);
            } else {
              assert.equal(row.oracle_text, '');
              assert.throws(() => game.objectDetails(BigInt(row.id)), /face-down conspiracy/);
            }
          }
        }
        game.setPerspective(0);
      }
      check(true);
      turnUp(game);
      check(false);
    }));
}

for (const [cast, countered] of [[bears[0], false], [bears[1], false], [other, false], [bears[0], true]]) {
  test(`Summoner's Bond checks ${cast} and searches for the other name${countered ? ' after Counterspell resolves' : ''}`, () =>
    draft("Summoner's Bond", bears, game => {
      turnUp(game);
      game.addCardToZone(0, 'Omniscience', 'battlefield', true);
      let counterspell;
      if (countered) {
        registerCatalogCards(game, ['Counterspell']);
        game.addCardToZone(1, 'Omniscience', 'battlefield', true);
        counterspell = game.addCardToZone(1, 'Counterspell', 'hand', true);
      }
      const library = new Map([...bears, other].map(name => [name, Number(game.addCardToZone(0, name, 'library', true))]));
      const hand = game.addCardToZone(0, cast, 'hand', true);
      let state = castWithOmniscience(game, game.uiState(), hand);
      const i = bears.indexOf(cast);
      assert.equal(state.stack_objects.some(c => c.name === "Summoner's Bond"), i >= 0);
      if (i < 0) return;
      if (countered) {
        const spell = state.stack_objects.find(c => c.name === cast);
        state = passUntil(game, state, s => s.decision.player === 1);
        state = chooseTarget(game, castWithOmniscience(game, state, counterspell), spell.inspect_object_id);
      }
      state = passUntil(game, state, s => s.decision.kind !== 'priority');
      if (countered) assert.ok(!state.stack_objects.some(c => c.name === cast));
      if (state.decision.kind === 'select_options') state = option(game, state, 'Yes');
      assert.equal(state.decision.kind, 'select_objects');
      const eligible = state.decision.candidates.filter(c => c.legal !== false).map(c => Number(c.id));
      const wanted = library.get(bears[1 - i]);
      assert.deepEqual(eligible, [wanted]);
      state = game.dispatch({type: 'select_objects', object_ids: [wanted]});
      assert.ok(state.players[0].hand_cards.some(c => c.name === bears[1 - i]));
    }));
}

for (const [name, owner, bounce] of [[bears[0], 0, false], [bears[1], 0, false], [bears[0], 1, false], [bears[0], 0, true]]) {
  test(`Echoing Boon checks ${name} controlled by seat ${owner}${bounce ? ' again after it leaves' : ' when cast'}`, () =>
    draft('Echoing Boon', [bears[0]], game => {
      turnUp(game);
      game.addCardToZone(0, 'Omniscience', 'battlefield', true);
      game.addCardToZone(1, 'Omniscience', 'battlefield', true);
      const subject = game.addCardToZone(owner, name, 'battlefield', true);
      const growth = game.addCardToZone(0, 'Giant Growth', 'hand', true);
      const unsummon = game.addCardToZone(1, 'Unsummon', 'hand', true);
      let state = chooseTarget(game, castWithOmniscience(game, game.uiState(), growth), subject);
      const shouldTrigger = name === bears[0] && owner === 0;
      assert.equal(state.stack_objects.some(c => c.name === 'Echoing Boon'), shouldTrigger);
      if (!shouldTrigger) return;
      if (bounce) {
        state = passUntil(game, state, s => s.decision.player === 1);
        state = chooseTarget(game, castWithOmniscience(game, state, unsummon), subject);
        state = passUntil(game, state, s => !s.stack_objects.some(c => c.name === 'Echoing Boon'));
        assert.deepEqual(state.stack_objects.map(c => c.name), ['Giant Growth']);
      } else {
        state = passUntil(game, state, s => s.decision.kind !== 'priority');
        state = option(game, state, 'Yes');
        state = passUntil(game, state, s => s.decision.kind === 'select_options' || s.stack_objects.filter(c => c.name === 'Giant Growth').length === 2);
        if (state.decision.kind === 'select_options') state = option(game, state, 'No');
        assert.equal(state.stack_objects.filter(c => c.name === 'Giant Growth').length, 2);
      }
    }));
}

test('Echoing Boon triggers when only the second target of Martial Glory matches', () =>
  draft('Echoing Boon', [bears[0]], game => {
    turnUp(game);
    registerCatalogCards(game, ['Martial Glory']);
    game.addCardToZone(0, 'Omniscience', 'battlefield', true);
    const unrelated = game.addCardToZone(1, other, 'battlefield', true);
    const named = game.addCardToZone(0, bears[0], 'battlefield', true);
    const spell = game.addCardToZone(0, 'Martial Glory', 'hand', true);
    let state = castWithOmniscience(game, game.uiState(), spell);
    assert.equal(state.decision.kind, 'targets');
    const targets = [unrelated, named].map((id, i) =>
      state.decision.requirements[i].legal_targets.find(target => target.object === Number(id)));
    assert.ok(targets.every(Boolean));
    state = game.dispatch({type: 'select_targets', targets});
    assert.ok(state.stack_objects.some(card => card.name === 'Echoing Boon'));
  }));
