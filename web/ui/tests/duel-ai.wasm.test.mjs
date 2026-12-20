import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import initEngine, { WasmGame } from '../../wasm_demo/pkg/engine.js';
import { buildOpponentDecisionCommand } from '../src/lib/opponent-decision.js';

await initEngine({ module_or_path: await readFile(new URL('../../wasm_demo/pkg/engine_bg.wasm', import.meta.url)) });

test('default and explicit guide-long search, play, and reset independently of v115', () =>
  playDuels((red, green) => [
    [1, undefined, red], [0, 'guide-long', green], [0, 'v115', green], [1, 'v115', red],
  ]));

test('Ace searches both seats and releases its per-game budget on reset', () =>
  playDuels((red, green) => [[0, 'ace', green], [1, 'ace', red]]));

test('Basilisk plays both seats using the native fallback for unknown cards', () =>
  playDuels((red, green) => [[0, 'basilisk', green], [1, 'basilisk', red]]));

test('Forge opponents pay, attack, and release the AI seat on reset', () =>
  playDuels((red, green) => [
    [1, 'forge', red], [0, 'forge', green], [1, 'forge-reckless', red],
    [0, 'forge-cautious', green], [1, 'forge-experimental', green], [0, 'forge-simulation', green],
  ]));

test('previous levels pay, attack, and release the AI seat on reset', () =>
  playDuels((red, green) => [
    [0, 'classic', red], [1, 'fast', green], [0, 'strong', green], [1, 'expert', green],
    [1, 'pilot', green], [1, 'study73', green], [0, 'study74', green], [1, 'study84', green],
    [1, 'search95', green], [0, 'search95', red], [0, 'study84', red], [0, 'fast', green],
  ]));

async function playDuels(matchups) {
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
    // when the search levels can first compare precombat continuations.
    const green = [...Array(28).fill('Forest'), ...greenSpells.flatMap(name => Array(4).fill(name))];
    for (const [seat, level, deck] of matchups(red, green)) {
      const decks = [Array(60).fill('Forest'), Array(60).fill('Forest')];
      decks[seat] = deck;
      game.startMatch({ playerNames: ['Alice', 'Bob'], startingLife: 20, seed: 31337, format: 'normal', decks, startingPlayer: seat });
      game.setPerspective(1 - seat);
      assert.throws(() => game.enableDuelAi(seat, 'unsupported'), /difficulty/);
      game.enableDuelAi(seat, level);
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
      if (level === undefined || level === 'guide-long' || level === 'ace') {
        assert.ok(probes > 0 && scores >= 2, `expected scored alternatives, got ${probes} probes and ${scores} scores`);
        assert.ok(probes <= 144 && changes <= scores);
      } else if (level === 'basilisk') {
        assert.ok(probes <= 32 && changes <= scores);
      } else if (level === 'forge-simulation') {
        assert.ok(probes > 0 && scores > 0 && changes <= scores,
          `Forge simulation reported ${probes} probes, ${scores} scores and ${changes} changes`);
      } else {
        assert.deepEqual([probes, scores, changes], [0, 0, 0]);
      }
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
}

test('experimental pilot redraws an all-land seven twice and finishes bottoming', async () => {
  const { events } = await allForestOpening('pilot');
  assert.equal(events.filter(kind => kind === 'take_mulligan').length, 2, JSON.stringify(events));
});

test('Basilisk still plays a land if the all-land simulation cannot finish', async () => {
  const { counts: [probes, , changes] } = await allForestOpening('basilisk');
  assert.ok(probes > 0 && probes <= 32);
  assert.equal(changes, 0);
});

test('Basilisk scores alternatives in a supported Pauper opening', async () => {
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
    game.startMatch({ playerNames: ['Human', 'Basilisk'], startingLife: 20, seed: 36, format: 'normal', decks, startingPlayer: 1 });
    game.setPerspective(0);
    game.enableDuelAi(1, 'basilisk');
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

async function allForestOpening(difficulty) {
  const game = new WasmGame();
  try {
    const forest = JSON.parse(await readFile(new URL('../public/cards/forest.json', import.meta.url)));
    assert.deepEqual(JSON.parse(game.registerExternalCardSourcesJson(JSON.stringify([forest]))).failed, []);
    const decks = [Array(60).fill('Forest'), Array(60).fill('Forest')];
    game.startMatch({ playerNames: ['Human', 'Pilot'], startingLife: 20, seed: 36, format: 'normal', decks, startingPlayer: 1 });
    game.setPerspective(0);
    game.enableDuelAi(1, difficulty);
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

test('switching study checkpoints preserves the distinct first-seven decisions', async () => {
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
    const firstAction = async (seed, level) => {
      game.startMatch({ playerNames: ['Human', 'AI'], startingLife: 20, seed, format: 'normal', decks, startingPlayer: 1 });
      game.setPerspective(0);
      game.enableDuelAi(1, level);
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
    let contrast = false;
    for (let seed = 1; seed <= 24; seed++) {
      const learned = await firstAction(seed, 'study74');
      const reference = await firstAction(seed, 'study73');
      if (reference === learned) continue;
      assert.equal(reference, 'keep_opening_hand');
      assert.equal(learned, 'take_mulligan');
      assert.equal(await firstAction(seed, 'study74'), learned);
      assert.equal(await firstAction(seed, 'study73'), reference);
      contrast = true;
      break;
    }
    assert.ok(contrast, 'the two study models must disagree on a fixed shuffle');
    // v84 redraws the slow seven on deal 2 but keeps deal 12. Both older
    // checkpoints disagree with it on one of these deals, regardless of cache order.
    for (const [seed, expected] of [[2, 'take_mulligan'], [12, 'keep_opening_hand']]) {
      assert.equal(await firstAction(seed, 'study84'), expected);
      assert.equal(await firstAction(seed, 'study73'), 'keep_opening_hand');
      assert.equal(await firstAction(seed, 'study74'), 'take_mulligan');
      assert.equal(await firstAction(seed, 'study84'), expected);
      assert.equal(await firstAction(seed, 'v115'), expected);
      assert.equal(await firstAction(seed, undefined), expected);
    }
  } finally {
    game.free();
  }
});

test('Forge and guide-long target themselves for draw spells across AI changes', async () => {
  const game = new WasmGame();
  try {
    const sources = await Promise.all(['island', 'ancestral-recall'].map(async route =>
      JSON.parse(await readFile(new URL(`../public/cards/${route}.json`, import.meta.url)))));
    assert.deepEqual(JSON.parse(game.registerExternalCardSourcesJson(JSON.stringify(sources))).failed, []);
    game.setDeferredPriorityAnalysis(true);
    game.setDeferredManaOptions(true);
    const decks = [Array(60).fill('Island'), [...Array(56).fill('Island'), ...Array(4).fill('Ancestral Recall')]];
    // The only targeted spell in either deck is Recall. On this shuffle v84
    // gives the opponent the cards, while v115 recognizes the draw recipient.
    for (const [level, recipient] of [['forge', 1], ['study84', 0], [undefined, 1], ['guide-long', 1], ['v115', 1]]) {
      game.startMatch({ playerNames: ['You', 'AI'], startingLife: 20, seed: 1, format: 'normal', decks, startingPlayer: 1 });
      game.setPerspective(0);
      if (level === undefined) game.enableDuelAi(1);
      else game.enableDuelAi(1, level);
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
      assert.deepEqual(targets, [{ kind: 'player', player: recipient }], level ?? 'default');
    }
  } finally {
    game.setDeferredPriorityAnalysis(false);
    game.setDeferredManaOptions(false);
    game.free();
  }
});

test('Forge replans a delve payment once and confirms the revised sources', async () => {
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
    const ids = graveyard.map(name => String(game.addCardToZone(0, name, 'graveyard', true)));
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
    game.enableDuelAi(0, 'forge');
    const replan = game.getDuelAiCommand();
    assert.equal(replan.response.action, 'replan');
    const costs = replan.response.required_alternatives;
    assert.ok(costs.every(x => x.payment_kind === 'delve'));
    assert.deepEqual(costs.map(x => x.source_id).sort(), ids.slice(1).sort());
    game.dispatchForAutomation(replan);
    const confirm = game.getDuelAiCommand();
    assert.equal(confirm.response.action, 'confirm');
    state = game.dispatchForAutomation(confirm);
    assert.notEqual(state.decision.kind, 'mana_payment');
  } finally {
    game.free();
  }
});
