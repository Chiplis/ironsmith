import assert from 'node:assert/strict';
import test from 'node:test';
import {finishPuzzlePregame, passToFirstMain} from './fixtures/native-game-setup.mjs';
import {cardNameKey, cardRouteKey} from '../src/lib/card-asset-cache.js';
import {WasmGame, readPackage, register, castWithOmniscience, passPriority} from './fixtures/rules-audit-game.mjs';

test('the derived route for Index retrieves and registers its canonical card package', async () => {
  const manifest = await readPackage('index');
  const route = manifest.cards.find(card => card.name === 'Index').route;
  assert.equal(cardRouteKey('Index'), route);
  assert.equal(cardNameKey('Index'), 'index');
  const card = await readPackage(route);
  assert.equal(card.canonicalName, 'Index');
  const game = new WasmGame();
  try {
    assert.deepEqual(JSON.parse(game.registerExternalCardSourcesJson(JSON.stringify([card]))), {loaded:1, failed:[]});
    assert.ok(game.isKnownCardName('Index'));
    const embeddedIndex = game.getEmbeddedCardCatalogIndexJson();
    assert.ok(embeddedIndex, 'the packaged engine contains the card catalog');
    const embeddedRoute = JSON.parse(embeddedIndex).cards.find(c => c.name === 'Index').route;
    assert.equal(embeddedRoute, route);
    assert.equal(JSON.parse(game.getEmbeddedCardSourceJson(embeddedRoute)).canonicalName, 'Index');
  } finally { game.free(); }
});

test('the catalog offers one current name for each renamed printing', async () => {
  const renamed = [
    ['"ALL YOUR BASE ARE BELONG TO US"', 'Command Subadjunct'],
    ['"Coastal Ren Faire"', 'Anthropological Mission'],
    ['"Tinkerer (Not the Urza\'s Saga-er one)"', 'Jett Reno, Problem Solver'],
    ['________ Goblin', '_____ Goblin'],
  ];
  const game = new WasmGame();
  try {
    const disk = await readPackage('index');
    const embedded = JSON.parse(game.getEmbeddedCardCatalogIndexJson());
    for (const manifest of [disk, embedded]) {
      const byName = new Map(manifest.cards.map(({name, route}) => [name, route]));
      for (const [previous, current] of renamed) {
        assert.equal(byName.has(previous), false, previous);
        assert.equal(byName.get(current), cardRouteKey(current), current);
      }
    }
    for (const [previous, current] of renamed) {
      await assert.rejects(readPackage(cardRouteKey(previous)), {code: 'ENOENT'});
      assert.equal(game.getEmbeddedCardSourceJson(cardRouteKey(previous)), undefined);
      const source = JSON.parse(game.getEmbeddedCardSourceJson(cardRouteKey(current)));
      assert.equal(source.canonicalName, current);
      assert.equal((await readPackage(cardRouteKey(current))).canonicalName, current);
    }
  } finally { game.free(); }
});

test('a companion accepts a Time Lord Doctor and rejects a Time Lord with a different creature type', async () => {
  const game = new WasmGame();
  try {
    await register(game, ['The Fourth Doctor', 'Sarah Jane Smith', 'The Master, Multiplied', 'Wastes', 'Plains', 'Isamaru, Hound of Konda']);
    const start = doctor => game.startMatch({
      playerNames:['Alice','Bob'], startingLife:40, seed:1, format:'commander',
      decks:[Array(98).fill('Wastes'), Array(99).fill('Plains')],
      commanders:[[doctor, 'Sarah Jane Smith'], ['Isamaru, Hound of Konda']],
    });
    assert.throws(() => start('The Master, Multiplied'), /partner/i);
    assert.doesNotThrow(() => start('The Fourth Doctor'));
  } finally { game.free(); }
});

test('Meddling Mage requires a legal individual name and accepts a corrected answer to the same prompt', async () => {
  const game = new WasmGame();
  try {
    game.resetEmpty(['Alice','Bob'],20);
    await register(game, ['Meddling Mage','Omniscience','Fire','Forest','Mountain']);
    game.addCardToZone(0,'Omniscience','battlefield',true);
    const mage = game.addCardToZone(0,'Meddling Mage','hand',true);
    const split = game.addCardToZone(0,'Fire','hand',true);
    finishPuzzlePregame(game);
    let s = passToFirstMain(game);
    const action = s.decision.actions.find(a => a.kind === 'cast_spell' && Number(a.object_id) === Number(mage));
    s = game.dispatch({type:'priority_action',action_ref:action.action_ref});
    while (s.decision.kind === 'priority') {
      s = game.dispatch({type:'priority_action',action_ref:{kind:'pass_priority'}});
    }
    for (const invalid of ['Forest', 'Fire // Ice']) {
      assert.equal(game.uiState().decision.kind, 'text_input');
      assert.equal(game.isLegalCardNameChoice(invalid), false);
      assert.throws(() => game.dispatch({type:'text_choice',value:invalid}), /card name/);
      assert.ok(!game.uiState().players[0].battlefield.some(c => c.name === 'Meddling Mage'));
    }
    assert.equal(game.isLegalCardNameChoice('Ice'), true);
    s = game.dispatch({type:'text_choice',value:'Ice'});
    assert.ok(s.players[0].battlefield.some(c => c.name === 'Meddling Mage'));
    const castable = s.decision.actions.filter(a => a.kind === 'cast_spell' && Number(a.object_id) === Number(split));
    assert.ok(castable.some(a => a.label.startsWith('Cast Fire')));
    assert.ok(!castable.some(a => a.label.startsWith('Cast Ice')));
  } finally { game.free(); }
});

test('a terminal concession shows both players every face-down card beyond the animation feed', async () => {
  const game = new WasmGame();
  try {
    const names = ['Grizzly Bears', 'Walking Ballista'];
    await register(game, names);
    game.resetEmpty(['Alice', 'Bob'], 20, 5);
    for (let i = 0; i < 72; i++) {
      const player = i % 2;
      const card = game.addCardToHand(player, names[player]);
      game.moveHandCardToBattlefieldFaceDown(player, card, 0);
    }
    assert.deepEqual(game.uiState().public_card_reveals, []);
    game.forfeitPlayer(0);
    for (const viewer of [0, 1]) {
      game.setPerspective(viewer);
      const state = game.uiState();
      assert.equal(state.game_over.player, 1);
      const reveals = state.public_card_reveals;
      assert.equal(new Set(reveals.map(r => String(r.stable_id))).size, 72);
      assert.equal(reveals.length, 72);
      for (const [player, name] of names.entries()) {
        assert.equal(reveals.filter(r => r.player === player && r.name === name).length, 36);
      }
    }
  } finally { game.free(); }
});

test('Commander and Brawl apply printed copy limits when validating complete decks', async () => {
  const game = new WasmGame();
  try {
    await register(game, ['Marina Vendrell', 'Plains', 'Seven Dwarves', 'Nazgûl', 'Hare Apparent', 'Sol Ring']);
    const validate = (format, card, count) => {
      const size = format === 'commander' ? 99 : 59;
      return game.validateMatchConfig({
        format, playerNames: ['Alice', 'Bob'], startingLife: 40, seed: 7,
        commanders: [['Marina Vendrell'], ['Marina Vendrell']],
        decks: [[...Array(count).fill(card), ...Array(size - count).fill('Plains')], Array(size).fill('Plains')],
      });
    };
    for (const [name, max] of [['Seven Dwarves', 7], ['Nazgûl', 9]]) {
      assert.doesNotThrow(() => validate('commander', name, max));
      assert.throws(() => validate('commander', name, max + 1), /no more than/);
    }
    assert.doesNotThrow(() => validate('commander', 'Hare Apparent', 99));
    assert.doesNotThrow(() => validate('brawl', 'Hare Apparent', 59));
    assert.throws(() => validate('commander', 'Sol Ring', 2), /only one/);
  } finally { game.free(); }
});

test('only the controller can look at a face-down spell before it resolves', async () => {
  const game = new WasmGame();
  try {
    const cards = ['Hooded Hydra', 'Den Protector', "Aurelia's Vindicator"];
    await register(game, ['Mountain', ...cards]);
    for (const name of cards) {
      game.resetEmpty(['Alice', 'Bob'], 20, 5);
      for (let i = 0; i < 3; i++) game.addCardToZone(0, 'Mountain', 'battlefield', true);
      const id = game.addCardToZone(0, name, 'hand', true);
      finishPuzzlePregame(game);
      const main = passToFirstMain(game);
      const cast = main.decision.actions.find(action =>
        Number(action.object_id) === Number(id) && /face.down|morph|disguise/i.test(action.label));
      assert.ok(cast, name);
      let state = game.dispatch({type: 'priority_action', action_ref: cast.action_ref});
      const checkVisibility = snapshot => {
        const [spell] = snapshot.stack_objects;
        assert.equal(spell?.name, 'Face-down creature', name);
        const cardId = BigInt(spell.inspect_object_id);
        assert.equal(game.hiddenObjectViewableBy(cardId, 0), true, name);
        assert.equal(game.hiddenObjectViewableBy(cardId, 1), false, name);
      };
      assert.equal(state.decision.kind, 'mana_payment', name);
      checkVisibility(state);
      const {plan_id, request_hash} = state.decision;
      state = game.dispatch({type: 'mana_payment', response: {action: 'confirm', plan_id, request_hash}});
      assert.equal(state.decision.kind, 'priority', name);
      checkVisibility(state);
    }
  } finally { game.free(); }
});

test('Grand Melee publishes its turn markers through the ordinary game view', async () => {
  const game = new WasmGame();
  try {
    await register(game, ['Plains']);
    const seats = Array.from({length: 10}, (_,i) => `Player ${i + 1}`);
    game.startMatch({
      format: 'grand_melee', playerNames: seats, seed: 3, startingLife: 20,
      decks: seats.map(() => Array(60).fill('Plains')),
    });
    const melee = game.uiState().grand_melee;
    assert.equal(melee.seats.length, seats.length);
    assert.deepEqual(melee.markers, JSON.parse(game.snapshotJson()).grand_melee.markers);
  } finally { game.free(); }
});

test('Aethersnatch and Commandeer publish the new controller while the stolen spell is still pending', async () => {
  const game = new WasmGame();
  try {
    await register(game, ['Aethersnatch', 'Commandeer', 'Sol Ring', 'Omniscience', 'Forest']);
    for (const control of ['Aethersnatch', 'Commandeer']) {
      game.resetEmpty(['Alice', 'Bob', 'Cara'], 20, 5);
      for (const seat of [0, 1]) game.addCardToZone(seat, 'Omniscience', 'battlefield', true);
      const ring = game.addCardToZone(0, 'Sol Ring', 'hand', true);
      const steal = game.addCardToZone(1, control, 'hand', true);
      finishPuzzlePregame(game, {filler:'Forest', players:3});
      let state = passToFirstMain(game);
      state = castWithOmniscience(game, state, ring);
      for (let i = 0; i < 3 && state.decision.player !== 1; i++) state = passPriority(game);
      state = castWithOmniscience(game, state, steal);
      assert.equal(state.decision.kind, 'targets');
      state = game.dispatch({type:'select_targets', targets:state.decision.requirements[0].legal_targets.slice(0, 1)});
      for (let i = 0; i < 6 && state.stack_objects.some(obj => obj.name === control); i++) state = passPriority(game);
      assert.deepEqual(state.stack_objects.map(({name, owner, controller}) => [name, owner, controller]),
        [['Sol Ring', 0, 1]], control);
      if (state.decision.choice_kind === 'boolean') {
        assert.equal(state.decision.player, 1);
        const decline = state.decision.options.find(option => option.description === 'No');
        state = game.dispatch({type:'select_options', option_indices:[decline.index]});
      }
      for (let i = 0; i < 6 && state.stack_objects.length; i++) state = passPriority(game);
      assert.ok(state.players[1].battlefield.some(obj => obj.name === 'Sol Ring'));
    }
  } finally { game.free(); }
});

test('Hallowed Moonlight exiles the Double Major copy while the original creature spell resolves', async () => {
  const game = new WasmGame();
  try {
    const names = ['Hallowed Moonlight', 'Double Major', 'Grizzly Bears', 'Omniscience', 'Forest'];
    await register(game, names);
    game.resetEmpty(['Alice', 'Bob'], 20, 5);
    game.addCardToZone(0, 'Omniscience', 'battlefield', true);
    const [moonlight, double, bears] = names.slice(0, 3).map(name => game.addCardToZone(0, name, 'hand', true));
    finishPuzzlePregame(game, {filler:'Forest'});
    let state = passToFirstMain(game);
    function resolveAll() {
      for (let i = 0; i < 12 && state.stack_objects.length; i++) state = passPriority(game);
      assert.equal(state.stack_objects.length, 0);
    }
    state = castWithOmniscience(game, state, moonlight);
    resolveAll();
    state = castWithOmniscience(game, state, bears);
    state = castWithOmniscience(game, state, double);
    assert.equal(state.decision.kind, 'targets');
    state = game.dispatch({type:'select_targets', targets:state.decision.requirements[0].legal_targets.slice(0, 1)});
    for (let i = 0; i < 4 && state.stack_objects.some(obj => obj.name === 'Double Major'); i++) state = passPriority(game);
    assert.deepEqual(state.stack_objects.map(obj => obj.name), ['Grizzly Bears', 'Grizzly Bears']);
    resolveAll();
    assert.equal(state.players[0].battlefield.filter(obj => obj.name === 'Grizzly Bears').length, 1);
  } finally { game.free(); }
});


test("Errant can copy the spell Twincast made, and cannot copy the spell cast through Mizzix's Mastery", async () => {
  const game = new WasmGame();
  try {
    await register(game, ["Mizzix's Mastery", 'Twincast', 'Divination', 'Errant, Street Artist', 'Omniscience', 'Island']);
    for (const castCopy of [true, false]) {
      game.resetEmpty(['Alice', 'Bob'], 20, 5);
      for (const name of ['Omniscience', 'Errant, Street Artist', 'Island', 'Island']) {
        game.addCardToZone(0, name, 'battlefield', true);
      }
      const producer = castCopy ? "Mizzix's Mastery" : 'Twincast';
      const source = game.addCardToZone(0, producer, 'hand', true);
      const divination = game.addCardToZone(0, 'Divination', castCopy ? 'graveyard' : 'hand', true);
      finishPuzzlePregame(game, {filler:'Island'});
      let state = passToFirstMain(game);
      if (!castCopy) state = castWithOmniscience(game, state, divination);
      state = castWithOmniscience(game, state, source);
      state = game.dispatch({type:'select_targets', targets:[state.decision.requirements[0].legal_targets[0]]});
      for (let i = 0; i < 8 && state.decision.kind === 'priority'; i++) state = passPriority(game);
      assert.equal(state.decision.choice_kind, 'boolean');
      const answer = state.decision.options.find(opt => opt.description === (castCopy ? 'Yes' : 'No'));
      state = game.dispatch({type:'select_options', option_indices:[answer.index]});
      for (let i = 0; i < 4 && state.decision.player !== 0; i++) state = passPriority(game);
      assert.deepEqual(state.stack_objects.map(obj => obj.name), Array(castCopy ? 1 : 2).fill('Divination'));
      const activate = state.decision.actions.find(action => action.kind === 'activate_ability' && action.label.includes('Errant'));
      assert.equal(Boolean(activate), !castCopy, producer);
      if (activate) {
        state = game.dispatch({type:'priority_action', action_ref:activate.action_ref});
        assert.equal(state.decision.kind, 'targets');
        assert.deepEqual(state.decision.requirements[0].legal_targets.map(target => target.object),
          [state.stack_objects[0].inspect_object_id]);
      }
    }
  } finally { game.free(); }
});
