import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import initEngine, { WasmGame } from '../../wasm_demo/pkg/engine.js';
import { buildOpponentDecisionCommand } from '../src/lib/opponent-decision.js';
import { verifyDuelWeights } from '../scripts/duel-ai-weights.mjs';

const { memory } = await initEngine({ module_or_path: await readFile(new URL('../../wasm_demo/pkg/engine_bg.wasm', import.meta.url)) });

test('IronSmith embeds the tuned six-format checkpoint', () => verifyDuelWeights(memory));

test('IronSmith searches, plays both seats and resets between games', async () => {
  assert.equal(WasmGame.prototype.enableDuelAi.length, 1);
  const game = new WasmGame();
  try {
    const routes = ['forest', 'mountain', 'monastery-swiftspear', 'raging-goblin', 'lightning-bolt', 'shock', 'goblin-guide', 'jackal-pup'];
    const greenSpells = ['Grizzly Bears', 'Centaur Courser', 'Leatherback Baloth', 'Runeclaw Bear', 'Elvish Warrior', 'Trained Armodon', 'Kalonian Tusker', 'Giant Spider'];
    routes.push(...greenSpells.map(name => name.toLowerCase().replaceAll(' ', '-')));
    const sources = await Promise.all(routes.map(async route =>
      JSON.parse(await readFile(new URL(`../public/cards/${route}.json`, import.meta.url)))));
    assert.deepEqual(JSON.parse(game.registerExternalCardSourcesJson(JSON.stringify(sources))).failed, []);
    game.setDeferredPriorityAnalysis(true);
    game.setDeferredManaOptions(true);
    const spells = ['Monastery Swiftspear', 'Raging Goblin', 'Lightning Bolt', 'Shock', 'Goblin Guide', 'Jackal Pup'];
    const red = [...Array(36).fill('Mountain'), ...spells.flatMap(name => Array(4).fill(name))];
    // This curve keeps multiple legal spells available past turn three,
    // when IronSmith can compare precombat continuations.
    const green = [...Array(28).fill('Forest'), ...greenSpells.flatMap(name => Array(4).fill(name))];
    for (const [seat, deck] of [[0, green], [1, red]]) {
      const decks = [Array(60).fill('Forest'), Array(60).fill('Forest')];
      decks[seat] = deck;
      game.startMatch({ playerNames: ['Alice', 'Bob'], startingLife: 20, seed: 31337, format: 'normal', decks, startingPlayer: seat });
      game.setPerspective(1 - seat);
      assert.throws(() => game.enableDuelAi(1 - seat), /human perspective/);
      game.enableDuelAi(seat);
      assert.deepEqual([...game.duelAiSearchCounts()], [0, 0, 0]);
      let state = game.uiState();
      const actions = new Set();
      for (let step = 0; step < 300 && !state.game_over && state.turn_number < 10; step++) {
        assert.equal(state.duel_ai_seat, seat);
        assert.equal(state.perspective, 1 - seat);
        const ai = state.decision.player === seat;
        let command;
        if (ai) {
          command = game.getDuelAiCommand();
          actions.add(command.action_ref?.kind ?? command.type);
        } else {
          assert.throws(() => game.getDuelAiCommand(), /Not the AI/);
          // A passive test opponent. The actual UI must leave this choice to the user.
          assert.equal(await buildOpponentDecisionCommand(state, game, { automated: true }), null);
          command = await buildOpponentDecisionCommand({ ...state, duel_ai_seat: null }, game, { automated: true });
        }
        assert.ok(command, state.decision.kind);
        state = game.dispatchForAutomation(command);
        if (actions.has('declare_attackers') && state.players[1 - seat].life < 20 && state.turn_number >= (deck === green ? 8 : 5)) break;
      }
      for (const kind of ['play_land', 'cast_spell', 'mana_payment', 'declare_attackers']) {
        assert.ok(actions.has(kind), `missing ${kind} for seat ${seat}`);
      }
      assert.ok(state.players[1 - seat].life < 20);
      const [probes, scores, changes] = game.duelAiSearchCounts();
      assert.ok(probes > 0 && probes <= 192 && scores >= 2 && changes <= scores,
        `unexpected search counts: ${probes}, ${scores}, ${changes}`);
      game.resetEmpty(['Alice', 'Bob'], 20);
      assert.deepEqual([...game.duelAiSearchCounts()], [0, 0, 0]);
      assert.equal(game.uiState().duel_ai_seat, undefined);
      assert.throws(() => game.getDuelAiCommand(), /No local AI/);
    }
  } finally {
    game.setDeferredPriorityAnalysis(false);
    game.setDeferredManaOptions(false);
    game.free();
  }
});

test('IronSmith still plays a land if the all-land simulation cannot finish', async () => {
  const { counts: [probes, , changes] } = await allForestOpening();
  assert.ok(probes > 0 && probes <= 32);
  assert.equal(changes, 0);
});

test('IronSmith scores alternatives in a supported Pauper opening', async () => {
  const game = new WasmGame();
  try {
    const names = ['Goblin Bushwhacker', 'Goblin Tomb Raider', 'Voldaren Epicure',
      'Rally at the Hornburg', 'Lightning Bolt', 'Chain Lightning', 'Lava Dart'];
    const sources = await Promise.all(['Mountain', 'Forest', ...names].map(async name =>
      JSON.parse(await readFile(new URL(`../public/cards/${name.toLowerCase().replaceAll(' ', '-')}.json`, import.meta.url)))));
    assert.deepEqual(JSON.parse(game.registerExternalCardSourcesJson(JSON.stringify(sources))).failed, []);
    game.setDeferredPriorityAnalysis(true);
    game.setDeferredManaOptions(true);
    const decks = [Array(60).fill('Forest'), [...Array(32).fill('Mountain'), ...names.flatMap(name => Array(4).fill(name))]];
    game.startMatch({ playerNames: ['Human', 'IronSmith'], startingLife: 20, seed: 36, format: 'normal', decks, startingPlayer: 1 });
    game.setPerspective(0);
    game.enableDuelAi(1);
    let state = game.uiState();
    const actions = new Set();
    for (let step = 0; step < 40 && !actions.has('cast_spell'); step++) {
      const ai = state.decision.player === 1;
      const command = ai ? game.getDuelAiCommand() :
        await buildOpponentDecisionCommand({ ...state, duel_ai_seat: null }, game, { automated: true });
      assert.ok(command, state.decision.kind);
      if (ai) actions.add(command.action_ref?.kind ?? command.type);
      state = game.dispatchForAutomation(command);
    }
    assert.ok(actions.has('play_land') && actions.has('cast_spell'));
    const [probes, scores] = game.duelAiSearchCounts();
    assert.ok(probes > 0 && probes <= 32 && scores >= 2);
  } finally {
    game.free();
  }
});

async function allForestOpening() {
  const game = new WasmGame();
  try {
    const forest = JSON.parse(await readFile(new URL('../public/cards/forest.json', import.meta.url)));
    assert.deepEqual(JSON.parse(game.registerExternalCardSourcesJson(JSON.stringify([forest]))).failed, []);
    const decks = [Array(60).fill('Forest'), Array(60).fill('Forest')];
    game.startMatch({ playerNames: ['Human', 'IronSmith'], startingLife: 20, seed: 36, format: 'normal', decks, startingPlayer: 1 });
    game.setPerspective(0);
    game.enableDuelAi(1);
    let state = game.uiState();
    const events = [];
    for (let step = 0; step < 40; step++) {
      const ai = state.decision.player === 1;
      const command = ai ? game.getDuelAiCommand() :
        await buildOpponentDecisionCommand({ ...state, duel_ai_seat: null }, game, { automated: true });
      assert.ok(command, state.decision.kind);
      if (ai) events.push(command.action_ref?.kind ?? command.type);
      state = game.dispatchForAutomation(command);
      if (events.includes('play_land')) break;
    }
    assert.ok(events.includes('keep_opening_hand'));
    assert.ok(events.includes('play_land'));
    return { events, counts: [...game.duelAiSearchCounts()] };
  } finally {
    game.free();
  }
}

test('IronSmith keeps and redraws consistently across fresh matches', async () => {
  const game = new WasmGame();
  try {
    const spells = ['Alpha Tyrranax', 'Ancient Brontodon', 'Axebane Stag', 'Canopy Gorger', 'Cowl Prowler',
      'Craw Wurm', 'Enormous Baloth', 'Primordial Wurm', 'Scaled Wurm', 'Vastwood Gorger'];
    const routes = ['forest', ...spells.map(name => name.toLowerCase().replaceAll(' ', '-'))];
    const sources = await Promise.all(routes.map(async route =>
      JSON.parse(await readFile(new URL(`../public/cards/${route}.json`, import.meta.url)))));
    assert.deepEqual(JSON.parse(game.registerExternalCardSourcesJson(JSON.stringify(sources))).failed, []);
    // These artificial hands isolate the choice between lands and expensive spells.
    const decks = [Array(60).fill('Forest'), [...Array(20).fill('Forest'), ...spells.flatMap(name => Array(4).fill(name))]];
    const firstAction = async seed => {
      game.startMatch({ playerNames: ['Human', 'AI'], startingLife: 20, seed, format: 'normal', decks, startingPlayer: 1 });
      game.setPerspective(0);
      game.enableDuelAi(1);
      let state = game.uiState();
      for (let i = 0; i < 12; i++) {
        const ai = state.decision.player === 1;
        const action = ai ? game.getDuelAiCommand() :
          await buildOpponentDecisionCommand({ ...state, duel_ai_seat: null }, game, { automated: true });
        assert.ok(action);
        const kind = action.action_ref?.kind ?? action.type;
        if (ai && ['keep_opening_hand', 'take_mulligan'].includes(kind)) return kind;
        state = game.dispatchForAutomation(action);
      }
      assert.fail('Missing opening decision');
    };
    assert.equal(await firstAction(2), 'take_mulligan');
    assert.equal(await firstAction(12), 'keep_opening_hand');
    assert.equal(await firstAction(2), 'take_mulligan');
  } finally {
    game.free();
  }
});

test('IronSmith targets itself with a draw spell', async () => {
  const game = new WasmGame();
  try {
    const sources = await Promise.all(['island', 'ancestral-recall'].map(async route =>
      JSON.parse(await readFile(new URL(`../public/cards/${route}.json`, import.meta.url)))));
    assert.deepEqual(JSON.parse(game.registerExternalCardSourcesJson(JSON.stringify(sources))).failed, []);
    game.setDeferredPriorityAnalysis(true);
    game.setDeferredManaOptions(true);
    const decks = [Array(60).fill('Island'), [...Array(56).fill('Island'), ...Array(4).fill('Ancestral Recall')]];
    game.startMatch({ playerNames: ['You', 'AI'], startingLife: 20, seed: 1, format: 'normal', decks, startingPlayer: 1 });
    game.setPerspective(0);
    game.enableDuelAi(1);
    let state = game.uiState();
    let targets;
    for (let i = 0; i < 80 && state.turn_number < 4; i++) {
      const ai = state.decision.player === 1;
      const command = ai ? game.getDuelAiCommand() :
        await buildOpponentDecisionCommand({ ...state, duel_ai_seat: null }, game, { automated: true });
      assert.ok(command);
      if (ai && command.type === 'select_targets') {
        targets = command.targets;
        break;
      }
      state = game.dispatchForAutomation(command);
    }
    assert.deepEqual(targets, [{ kind: 'player', player: 1 }]);
  } finally {
    game.setDeferredPriorityAnalysis(false);
    game.setDeferredManaOptions(false);
    game.free();
  }
});

test('IronSmith can take over a seat at a delve payment', async () => {
  const game = new WasmGame();
  try {
    const routes = ['gurmag-angler', 'grizzly-bears', 'colossal-dreadmaw', 'swamp'];
    const sources = await Promise.all(routes.map(async route =>
      JSON.parse(await readFile(new URL(`../public/cards/${route}.json`, import.meta.url)))));
    assert.deepEqual(JSON.parse(game.registerExternalCardSourcesJson(JSON.stringify(sources))).failed, []);
    const decks = [Array(60).fill('Swamp'), Array(60).fill('Swamp')];
    game.startMatch({ playerNames: ['AI', 'You'], startingLife: 20, seed: 87, format: 'normal', decks, startingPlayer: 0 });
    for (let i = 0; i < 7; i++) game.addCardToZone(0, 'Swamp', 'battlefield', true);
    const graveyard = ['Colossal Dreadmaw', 'Grizzly Bears', ...Array(5).fill('Swamp')];
    for (const name of graveyard) game.addCardToZone(0, name, 'graveyard', true);
    const spell = game.addCardToZone(0, 'Gurmag Angler', 'hand', true);
    let state = game.uiState();
    for (let i = 0; i < 60 && state.decision.kind !== 'mana_payment'; ++i) {
      const actions = state.decision.actions ?? [];
      const next = actions.find(a => a.kind === 'cast_spell' && Number(a.object_id) === Number(spell))
        ?? actions.find(a => ['keep_opening_hand', 'continue_pregame', 'begin_game', 'pass_priority'].includes(a.kind));
      assert.ok(next, state.decision.kind);
      state = game.dispatch({ type: 'priority_action', action_ref: next.action_ref });
    }
    assert.equal(state.decision.kind, 'mana_payment');
    game.setPerspective(1);
    game.enableDuelAi(0);
    const confirm = game.getDuelAiCommand();
    assert.equal(confirm.response.action, 'confirm');
    state = game.dispatchForAutomation(confirm);
    assert.notEqual(state.decision.kind, 'mana_payment');
  } finally {
    game.free();
  }
});

test('IronSmith verifies sacrifice chains before committing the board', async () => {
  const names = ['Swamp', 'Susurian Voidborn', 'Carrion Feeder', 'Ornithopter', 'Goblin Bombardment', 'Viscera Seer'];
  const sources = await Promise.all(names.map(async name =>
    JSON.parse(await readFile(new URL(`../public/cards/${name.toLowerCase().replaceAll(' ', '-')}.json`, import.meta.url)))));
  const game = new WasmGame();
  try {
    assert.deepEqual(JSON.parse(game.registerExternalCardSourcesJson(JSON.stringify(sources))).failed, []);
    game.setDeferredPriorityAnalysis(true);
    game.setDeferredManaOptions(true);
    for (const [outlet, fodder, expectedActivations] of [
      ['Carrion Feeder', 5, 6],
      ['Viscera Seer', 5, 6],
      ['Goblin Bombardment', 3, 3],
      ['Carrion Feeder', 4, 0],
    ]) {
      const decks = [Array(60).fill('Swamp'), Array(60).fill('Swamp')];
      game.startMatch({ playerNames: ['AI', 'You'], startingLife: 20, seed: 87, format: 'normal', decks, startingPlayer: 0 });
      for (const name of ['Susurian Voidborn', outlet, ...Array(fodder).fill('Ornithopter')]) {
        game.addCardToZone(0, name, 'battlefield', true);
      }
      game.setLife(1, 6);
      game.setPerspective(1);
      game.enableDuelAi(0);
      let activations = 0;
      let state = game.uiState();
      for (let step = 0; step < 150 && !state.game_over; step++) {
        const command = state.decision.player === 0
          ? game.getDuelAiCommand()
          : await buildOpponentDecisionCommand({ ...state, duel_ai_seat: null }, game, { automated: true });
        assert.ok(command, state.decision.kind);
        if (command.type === 'declare_attackers' || state.turn_number > 1) break;
        if (command.action_ref?.kind === 'activate_ability') activations++;
        state = game.dispatchForAutomation(command);
      }
      assert.equal(activations, expectedActivations, outlet);
      const wins = expectedActivations > 0;
      assert.equal(state.players[1].life, wins ? 0 : 6, outlet);
      assert.equal(Boolean(state.game_over), wins, outlet);
      game.disableDuelAi();
    }
  } finally {
    game.free();
  }
});

test('IronSmith puts creature buffs on allies and disabling Auras on enemies', async () => {
  const game = new WasmGame();
  try {
    const routes = ['plains', 'grizzly-bears', 'colossal-dreadmaw', 'holy-strength', 'pacifism'];
    const sources = await Promise.all(routes.map(async route =>
      JSON.parse(await readFile(new URL(`../public/cards/${route}.json`, import.meta.url)))));
    assert.deepEqual(JSON.parse(game.registerExternalCardSourcesJson(JSON.stringify(sources))).failed, []);
    for (const aura of ['Holy Strength', 'Pacifism']) {
      const decks = [Array(60).fill('Plains'), Array(60).fill('Plains')];
      game.startMatch({ playerNames: ['AI', 'You'], startingLife: 20, seed: 87, format: 'normal', decks, startingPlayer: 0 });
      const ally = game.addCardToZone(0, 'Grizzly Bears', 'battlefield', true);
      const foe = game.addCardToZone(1, 'Colossal Dreadmaw', 'battlefield', true);
      game.addCardToZone(0, 'Plains', 'battlefield', true);
      game.addCardToZone(0, 'Plains', 'battlefield', true);
      game.addCardToZone(0, aura, 'hand', true);
      game.setPerspective(1);
      game.enableDuelAi(0);
      let state = game.uiState();
      let command;
      for (let step = 0; step < 30 && state.turn_number <= 1; step++) {
        command = state.decision.player === 0
          ? game.getDuelAiCommand()
          : await buildOpponentDecisionCommand({ ...state, duel_ai_seat: null }, game, { automated: true });
        if (command.type === 'select_targets') break;
        state = game.dispatchForAutomation(command);
      }
      assert.equal(command?.type, 'select_targets', aura);
      assert.deepEqual(command.targets, [{ kind: 'object', object: Number(aura === 'Holy Strength' ? ally : foe) }], aura);
    }
  } finally {
    game.free();
  }
});
