import assert from 'node:assert/strict';
import test from 'node:test';
import {finishPuzzlePregame, passToFirstMain} from './fixtures/native-game-setup.mjs';
import {WasmGame, register, castWithOmniscience, passPriority} from './fixtures/rules-audit-game.mjs';

function chooseBoolean(game, decision, yes) {
  const choice = decision.options.find(option => option.description === (yes ? 'Yes' : 'No'));
  assert.ok(choice, decision.description);
  return game.dispatch({type: 'select_options', option_indices: [choice.index]});
}

function resolveCastFromHand(game, name, steal, {observer, setup, afterPregame, beforeCast, chooseTarget} = {}) {
  game.resetEmpty(['Alice', 'Bob'], 20, 5);
  for (const seat of [0, 1]) game.addCardToZone(seat, 'Omniscience', 'battlefield', true);
  game.addCardToZone(0, 'Grizzly Bears', 'battlefield', true);
  const controller = Number(steal);
  if (observer) game.addCardToZone(controller, observer, 'battlefield', true);
  setup?.(game);
  const card = game.addCardToZone(0, name, 'hand', true);
  const snatch = game.addCardToZone(1, 'Aethersnatch', 'hand', true);
  finishPuzzlePregame(game, {filler: 'Forest'});
  afterPregame?.(game, controller);
  let state = passToFirstMain(game);
  if (beforeCast) state = beforeCast(game, state);
  state = castWithOmniscience(game, state, card);
  if (steal) {
    for (let i = 0; i < 4 && state.decision.player !== 1; i++) state = passPriority(game);
    state = castWithOmniscience(game, state, snatch);
    const target = state.decision.requirements[0].legal_targets.find(target => target.name === name);
    assert.ok(target, name);
    state = game.dispatch({type: 'select_targets', targets: [target]});
  }
  const initialHand = state.players[controller].hand_size;
  const optionsOfferedBy = [];
  const triggered = new Set();
  for (let i = 0; i < 40 && !state.game_over; i++) {
    for (const item of state.stack_objects) {
      if (item.ability_kind === 'Triggered') triggered.add(item.name);
    }
    if (state.decision.kind === 'priority') {
      if (!state.stack_objects.length) break;
      state = passPriority(game);
    } else if (state.decision.kind === 'targets') {
      const legal = state.decision.requirements[0].legal_targets;
      state = game.dispatch({type: 'select_targets', targets: chooseTarget ? [chooseTarget(legal)] : legal.slice(0, 1)});
    } else if (state.decision.choice_kind === 'order') {
      state = game.dispatch({type: 'select_options', option_indices: state.decision.options.map(choice => choice.index)});
    } else if (state.decision.choice_kind === 'colors') {
      const white = state.decision.options.find(choice => choice.description === 'White');
      state = game.dispatch({type: 'select_options', option_indices: [white.index]});
    } else if (state.decision.kind === 'select_objects') {
      const decision = state.decision;
      const selected = decision.candidates.filter(card => card.legal).slice(0, Math.max(decision.min, 1));
      state = game.dispatch({type: 'select_objects', object_ids: selected.map(card => Number(card.id))});
    } else {
      assert.equal(state.decision.choice_kind, 'boolean', name);
      optionsOfferedBy.push(state.decision.source_name);
      state = chooseBoolean(game, state.decision, false);
    }
  }
  assert.ok(state.game_over || !state.stack_objects.length, name);
  const player = state.players[controller];
  const permanent = player.battlefield.find(card => card.name === name);
  return {state, player, permanent, optionsOfferedBy, triggered, drawn: player.hand_size - initialHand};
}

test('stolen spells resolve using their controller’s hand and their original caster', async () => {
  const game = new WasmGame();
  try {
    const myojins = [
      'Myojin of Blooming Dawn', 'Myojin of Cleansing Fire', 'Myojin of Cryptic Dreams',
      'Myojin of Grim Betrayal', 'Myojin of Infinite Rage', "Myojin of Life's Web",
      "Myojin of Night's Reach", 'Myojin of Roaring Blades', 'Myojin of Seeing Winds',
      'Myojin of Towering Might',
    ];
    const spells = ["Ojutai's Summons", 'Twinned Vision', 'Feasting Troll King', 'Patched Plaything',
      "Wakening Sun's Avatar", 'Breaching Leviathan', 'Epochrasite', 'Phage the Untouchable', ...myojins];
    await register(game, ['Omniscience', 'Forest', 'Aethersnatch', 'Grizzly Bears', ...spells]);
    for (const name of spells) {
      for (const steal of [false, true]) {
        const label = name + (steal ? ' under Bob’s control' : ' under Alice’s control');
        const {state, player, permanent, drawn} = resolveCastFromHand(game, name, steal);
        const bears = state.players[0].battlefield.find(card => card.name === 'Grizzly Bears');
        switch (name) {
          case "Ojutai's Summons":
            assert.equal(state.players[0].graveyard_cards.some(card => card.name === name), steal, label);
            assert.equal(state.players[0].exile_cards.some(card => card.name === name), !steal, label);
            assert.ok(player.battlefield.some(card => card.name === 'Djinn Monk Token'), label);
            break;
          case 'Twinned Vision':
            assert.equal(drawn, steal ? 2 : 1, label);
            break;
          case 'Feasting Troll King':
            assert.equal(player.battlefield.find(card => card.name === 'Food Token')?.count ?? 0,
              steal ? 0 : 3, label);
            break;
          case "Wakening Sun's Avatar":
            assert.equal(Boolean(bears), steal, label);
            break;
          case 'Breaching Leviathan':
            assert.equal(bears.tapped, !steal, label);
            break;
          case 'Phage the Untouchable':
            if (steal) assert.equal(state.game_over?.player, 0, label);
            else assert.ok(!state.game_over, label);
            break;
          case 'Patched Plaything':
            assert.deepEqual(permanent.counters, steal ? [] : [{kind: '-1/-1', amount: 2}], label);
            break;
          case 'Epochrasite':
            assert.deepEqual(permanent.counters, steal ? [{kind: '+1/+1', amount: 3}] : [], label);
            break;
          default:
            assert.ok(permanent, label);
            assert.equal(permanent.counters.length, steal ? 0 : 1, label);
            if (!steal) {
              assert.equal(permanent.counters[0].amount, 1, label);
              assert.ok(['divinity', 'indestructible'].includes(permanent.counters[0].kind), label);
            }
        }
      }
    }
  } finally { game.free(); }
});

test('Wild Pair, Venser, and Chainer read the cast of the creature that actually entered', async () => {
  const game = new WasmGame();
  try {
    const observers = ['Wild Pair', 'Venser, Visionary Traveler', 'Chainer, Nightmare Adept'];
    await register(game, ['Omniscience', 'Forest', 'Aethersnatch', 'Grizzly Bears', 'Llanowar Elves', ...observers]);
    for (const observer of observers) {
      for (const steal of [false, true]) {
        const {optionsOfferedBy, permanent, triggered} = resolveCastFromHand(game, 'Llanowar Elves', steal, {observer});
        assert.ok(permanent);
        if (observer === 'Wild Pair') assert.equal(optionsOfferedBy.includes(observer), !steal);
        else if (observer === 'Chainer, Nightmare Adept') assert.equal(triggered.has(observer), steal);
        else assert.deepEqual(permanent.counters, steal ? [{kind: '+1/+1', amount: 2}] : []);
      }
    }
  } finally { game.free(); }
});

test('Bribery puts Fblthp onto the battlefield from an opponent’s library and draws one', async () => {
  const game = new WasmGame();
  try {
    await register(game, ['Omniscience', 'Island', 'Fblthp, the Lost', 'Bribery']);
    game.resetEmpty(['Alice', 'Bob'], 20, 5);
    game.addCardToZone(0, 'Omniscience', 'battlefield', true);
    const bribe = game.addCardToZone(0, 'Bribery', 'hand', true);
    finishPuzzlePregame(game, {filler: 'Island'});
    game.addCardToZone(1, 'Fblthp, the Lost', 'library', true);
    let state = castWithOmniscience(game, passToFirstMain(game), bribe);
    state = game.dispatch({type: 'select_targets', targets: state.decision.requirements[0].legal_targets});
    const initial = state.players[0].hand_size;
    for (let i = 0; i < 12 && state.decision.kind === 'priority'; i++) state = passPriority(game);
    assert.equal(state.decision.kind, 'select_objects');
    const selected = state.decision.candidates.find(card => card.name === 'Fblthp, the Lost');
    assert.ok(selected);
    state = game.dispatch({type: 'select_objects', object_ids: [Number(selected.id)]});
    for (let i = 0; i < 15 && state.stack_objects.length; i++) state = passPriority(game);
    assert.equal(state.stack_objects.length, 0);
    assert.ok(state.players[0].battlefield.some(card => card.name === 'Fblthp, the Lost' && card.owner === 1));
    assert.equal(state.players[0].hand_size - initial, 1);
  } finally { game.free(); }
});

test('Twinned Vision draws two for a stack copy, a copy cast from exile, and flashback', async () => {
  const game = new WasmGame();
  try {
    await register(game, ['Island', 'Grizzly Bears', 'Omniscience', 'Twinned Vision', 'Twincast', "Mizzix's Mastery"]);
    for (const method of ['Twincast', "Mizzix's Mastery", 'flashback']) {
      game.resetEmpty(['Alice', 'Bob'], 20, 5);
      game.addCardToZone(0, 'Omniscience', 'battlefield', true);
      for (let i = 0; i < 3; i++) game.addCardToZone(0, 'Island', 'battlefield', true);
      const spell = game.addCardToZone(0, 'Twinned Vision', method === 'Twincast' ? 'hand' : 'graveyard', true);
      game.addCardToZone(0, 'Grizzly Bears', 'hand', true);
      const producer = method === 'flashback' ? undefined : game.addCardToZone(0, method, 'hand', true);
      finishPuzzlePregame(game, {filler: 'Island'});
      let state = passToFirstMain(game);
      const librarySize = state.players[0].library_size;
      if (method === 'flashback') {
        const flashback = state.decision.actions.find(action =>
          Number(action.object_id) === Number(spell) && /flashback/i.test(action.label));
        assert.ok(flashback);
        state = game.dispatch({type: 'priority_action', action_ref: flashback.action_ref});
        for (let i = 0; i < 12 && state.decision.kind !== 'priority'; i++) {
          const d = state.decision;
          if (d.kind === 'mana_payment') {
            state = game.dispatch({type: 'mana_payment', response: {
              action: 'confirm', plan_id: d.plan_id, request_hash: d.request_hash,
            }});
          } else if (d.kind === 'select_objects') {
            assert.equal(d.reason, 'Discard');
            const bear = d.candidates.find(card => card.name === 'Grizzly Bears');
            state = game.dispatch({type: 'select_objects', object_ids: [Number(bear.id)]});
          } else {
            assert.equal(d.kind, 'select_options');
            const option = d.choice_kind === 'hybrid_payment'
              ? d.options.find(option => option.description.includes('Blue'))
              : d.options.find(option => option.legal && option.description.includes('Discard')) ?? d.options.find(option => option.legal);
            state = game.dispatch({type: 'select_options', option_indices: [option.index]});
          }
        }
      } else {
        if (method === 'Twincast') state = castWithOmniscience(game, state, spell);
        state = castWithOmniscience(game, state, producer);
        state = game.dispatch({type: 'select_targets', targets: state.decision.requirements[0].legal_targets});
      }
      assert.ok(state.stack_objects.length, method);
      for (let i = 0; i < 30 && (state.stack_objects.length || state.decision.kind !== 'priority'); i++) {
        if (state.decision.kind === 'priority') state = passPriority(game);
        else {
          assert.equal(state.decision.choice_kind, 'boolean', method);
          state = chooseBoolean(game, state.decision, method === "Mizzix's Mastery");
        }
      }
      const player = state.players[0];
      assert.equal(state.stack_objects.length, 0, method);
      assert.equal(librarySize - player.library_size, method === 'Twincast' ? 3 : 2, method);
      if (method === 'flashback') {
        assert.ok(player.graveyard_cards.some(card => card.name === 'Grizzly Bears'));
        assert.ok(player.exile_cards.some(card => card.name === 'Twinned Vision'));
      }
    }
  } finally { game.free(); }
});

test('Sen Triplets casting or playing from Bob’s hand uses Bob’s hand for restrictions and triggers', async () => {
  const game = new WasmGame();
  try {
    const observers = ['Vega, the Watcher', 'Drannith Magistrate', 'The Twelfth Doctor', 'Shadow of the Goblin', 'Possibility Storm'];
    await register(game, ['Island', 'Forest', 'Sen Triplets', 'Twinned Vision', ...observers]);
    for (const observer of observers) {
      game.resetEmpty(['Alice', 'Bob'], 20, 5);
      game.addCardToZone(0, 'Sen Triplets', 'battlefield', true);
      game.addCardToZone(observer === 'Drannith Magistrate' ? 1 : 0, observer, 'battlefield', true);
      const doctor = observer === 'The Twelfth Doctor';
      for (let i = 0; i < (doctor ? 6 : 3); i++) game.addCardToZone(0, 'Island', 'battlefield', true);
      game.addCardToZone(0, 'Forest', 'hand', true);
      const ours = game.addCardToZone(0, 'Twinned Vision', 'hand', true);
      const theirs = game.addCardToZone(1, 'Twinned Vision', 'hand', true);
      const secondForeignSpell = doctor && game.addCardToZone(1, 'Twinned Vision', 'hand', true);
      const land = game.addCardToZone(1, 'Forest', 'hand', true);
      let state = finishPuzzlePregame(game, {filler: 'Island'});
      const offered = [];
      function advance() {
        const d = state.decision;
        if (d.kind === 'priority') return passPriority(game);
        if (d.kind === 'targets') return game.dispatch({type: 'select_targets', targets: d.requirements[0].legal_targets.slice(0, 1)});
        if (d.choice_kind === 'boolean') {
          offered.push(d.source_name);
          return chooseBoolean(game, d, doctor && d.source_name === 'Twinned Vision');
        }
        if (d.kind === 'select_objects') {
          const forest = d.candidates.find(card => card.name === 'Forest' && card.legal);
          assert.ok(forest, d.description);
          return game.dispatch({type: 'select_objects', object_ids: [Number(forest.id)]});
        }
        if (d.kind === 'mana_payment') {
          return game.dispatch({type: 'mana_payment', response: {action: 'confirm', plan_id: d.plan_id, request_hash: d.request_hash}});
        }
        assert.equal(d.choice_kind, 'hybrid_payment', observer);
        return game.dispatch({type: 'select_options', option_indices: [d.options.find(o => o.description.includes('Blue')).index]});
      }
      for (let i = 0; i < 35; i++) {
        if (state.decision.kind === 'priority' && /first.main/i.test(state.phase) && !state.stack_objects.length) break;
        state = advance();
      }
      const cast = id => state.decision.actions.find(action => action.kind === 'cast_spell' && Number(action.object_id) === Number(id));
      function resolveSpell(id) {
        state = game.dispatch({type: 'priority_action', action_ref: cast(id).action_ref});
        for (let i = 0; i < 30 && (state.stack_objects.length || state.decision.kind !== 'priority'); i++) state = advance();
        assert.equal(state.stack_objects.length, 0, observer);
      }
      assert.ok(cast(ours), observer);
      assert.equal(Boolean(cast(theirs)), observer !== 'Drannith Magistrate', observer);
      if (observer === 'Drannith Magistrate') continue;
      if (doctor) {
        resolveSpell(ours);
        assert.equal(offered.length, 0, 'Casting from your own hand does not use demonstrate');
      }
      const before = state.players[0].library_size;
      const opponentBefore = state.players[1].library_size;
      const life = state.players[1].life;
      resolveSpell(theirs);
      if (doctor) {
        assert.deepEqual(offered, ['Twinned Vision'], observer);
        assert.equal(before - state.players[0].library_size, 4, 'Alice resolves the spell and her copy');
        assert.equal(opponentBefore - state.players[1].library_size, 2, 'Bob resolves his copy');
        offered.length = 0;
        resolveSpell(secondForeignSpell);
        assert.equal(offered.length, 0, 'Only the first spell cast outside your hand gains demonstrate');
      } else {
        assert.equal(before - state.players[0].library_size, observer === 'Vega, the Watcher' ? 3 : 2, observer);
      }
      if (observer === 'Shadow of the Goblin') {
        assert.equal(state.players[1].life, life - 1);
        const play = state.decision.actions.find(action => action.kind === 'play_land' && Number(action.object_id) === Number(land));
        assert.ok(play);
        state = game.dispatch({type: 'priority_action', action_ref: play.action_ref});
        assert.equal(state.decision.kind, 'priority', 'Sen Triplets supplies the only permission to play Bob’s Forest');
        assert.ok(state.stack_objects.length, 'Playing the land triggers Shadow');
        for (let i = 0; i < 12 && state.stack_objects.length; i++) state = advance();
        assert.equal(state.players[1].life, life - 2);
      }
    }
  } finally { game.free(); }
});

test('entry conditions on stolen creatures check the original cast, including within the resolving trigger', async () => {
  const game = new WasmGame();
  try {
    const names = ['Coal Stoker', 'Cyclone Summoner', 'Dread Cacodemon', 'Reiver Demon', 'Furnace Dragon',
      'Deathbringer Regent', 'Scion of Vitu-Ghazi', 'Amped Raptor', 'Hypnox', 'Blossoming Calm',
      'Angel of the Dire Hour', 'Iname as One', 'Apex of Power'];
    await register(game, ['Omniscience', 'Forest', 'Sol Ring', 'Aethersnatch', 'Grizzly Bears', ...names]);
    for (const name of names) {
      for (const steal of [false, true]) {
        const seat = Number(steal);
        const {state, player, triggered, optionsOfferedBy} = resolveCastFromHand(game, name, steal, {
          setup(game) {
            game.addCardToZone(0, 'Sol Ring', 'battlefield', true);
            game.addCardToZone(1, 'Grizzly Bears', 'battlefield', true);
            for (const player of [0, 1]) game.addCardToZone(player, 'Forest', 'hand', true);
            if (name === 'Deathbringer Regent') {
              for (let i = 0; i < 3; i++) game.addCardToZone(0, 'Grizzly Bears', 'battlefield', true);
            }
          },
          afterPregame(game) {
            if (name === 'Amped Raptor') game.addCardToZone(seat, 'Grizzly Bears', 'library', true);
          },
        });
        const present = (player, object) => state.players[player].battlefield.some(card => card.name === object);
        const exiled = (player, object) => state.players[player].exile_cards.some(card => card.name === object);
        const label = name + (steal ? ' under Bob’s control' : ' under Alice’s control');
        switch (name) {
          case 'Coal Stoker': assert.equal(player.mana_pool.red, steal ? 0 : 3, label); break;
          case 'Cyclone Summoner':
          case 'Deathbringer Regent':
          case 'Reiver Demon': assert.equal(present(0, 'Grizzly Bears'), steal, label); break;
          case 'Dread Cacodemon':
            assert.equal(present(1 - seat, 'Grizzly Bears'), steal, label);
            assert.equal(player.battlefield.find(card => card.name === 'Grizzly Bears')?.tapped, !steal, label);
            break;
          case 'Furnace Dragon': assert.equal(present(0, 'Sol Ring'), steal, label); break;
          case 'Scion of Vitu-Ghazi':
            assert.equal(player.battlefield.find(card => card.name === 'Bird Token')?.count ?? 0, steal ? 0 : 2, label);
            break;
          case 'Amped Raptor': assert.equal(exiled(seat, 'Grizzly Bears'), !steal, label); break;
          case 'Hypnox': assert.equal(exiled(1 - seat, 'Forest'), !steal, label); break;
          case 'Blossoming Calm': assert.equal(exiled(0, name), !steal, label); break;
          case 'Angel of the Dire Hour': assert.equal(triggered.has(name), !steal, label); break;
          case 'Iname as One': assert.equal(optionsOfferedBy.includes(name), !steal, label); break;
          case 'Apex of Power': assert.equal(player.mana_pool.white, steal ? 0 : 10, label); break;
        }
      }
    }
  } finally { game.free(); }
});

test('each printed rebound spell checks whose hand it came from', async () => {
  const spells = [
    'Artful Maneuver', 'Blessed Reincarnation', 'Blossoming Calm', 'Center Soul',
    'Consuming Vapors', 'Distortion Strike', 'Emerge Unscathed', 'Ephemerate',
    'Faithless Salvaging', 'Fantastic Elasticity', 'Fevered Suspicion', 'Flame On!',
    "Great Teacher's Decree", 'Into the Time Vortex', 'Invisible Force Field',
    "It's Clobberin' Time!", "Nomads' Assembly", "Ojutai's Breath", "Ojutai's Summons",
    "Prey's Vengeance", 'Profound Journey', 'Quantum Misalignment', 'Recurring Insight',
    'Sight Beyond Sight', 'Staggershock', 'Surreal Memoir', 'Survival Cache', "Taigam's Strike",
    'Terramorph', 'Transpose', 'Trumpeting Herd', 'Virulent Swipe', 'Void Squall', 'World at War',
  ];
  const basics = ['Plains', 'Island', 'Swamp', 'Mountain', 'Forest'];
  const game = new WasmGame();
  try {
    await register(game, [...spells, ...basics, 'Sen Triplets', 'Grizzly Bears', 'Sol Ring', 'Lightning Bolt']);
    for (const name of spells) {
      for (const hand of [0, 1]) {
        game.resetEmpty(['Alice', 'Bob'], 20, 5);
        game.addCardToZone(0, 'Sen Triplets', 'battlefield', true);
        for (const basic of basics) {
          for (let i = 0; i < 2; i++) game.addCardToZone(0, basic, 'battlefield', true);
        }
        for (const seat of [0, 1]) {
          game.addCardToZone(seat, 'Grizzly Bears', 'battlefield', true);
          game.addCardToZone(seat, 'Sol Ring', 'battlefield', true);
          game.addCardToZone(seat, 'Sol Ring', 'graveyard', true);
          game.addCardToZone(seat, 'Lightning Bolt', 'graveyard', true);
          game.addCardToZone(seat, 'Forest', 'hand', true);
        }
        const spell = game.addCardToZone(hand, name, 'hand', true);
        let state = finishPuzzlePregame(game, {filler: 'Forest'});
        for (const seat of [0, 1]) game.addCardToZone(seat, 'Grizzly Bears', 'library', true);
        const label = name + (hand === 0 ? ' from Alice’s hand' : ' from Bob’s hand');
        function advance() {
          const d = state.decision;
          if (d.kind === 'priority') return passPriority(game);
          if (d.kind === 'targets') {
            const targets = d.requirements.flatMap(r => {
              if (name === 'Invisible Force Field' && d.source_name === name) return [];
              const target = r.legal_targets.find(c => c.name === 'Grizzly Bears')
                ?? r.legal_targets.find(c => c.name === 'Sol Ring') ?? r.legal_targets[0];
              return target ? [target] : [];
            });
            return game.dispatch({type: 'select_targets', targets});
          }
          if (d.kind === 'select_objects') {
            const choices = d.candidates.filter(c => c.legal !== false).slice(0, Math.max(d.min, 1));
            return game.dispatch({type: 'select_objects', object_ids: choices.map(c => Number(c.id))});
          }
          if (d.kind === 'mana_payment') {
            return game.dispatch({type: 'mana_payment', response: {action: 'confirm', plan_id: d.plan_id, request_hash: d.request_hash}});
          }
          assert.equal(d.kind, 'select_options', label);
          const options = d.options.filter(o => o.legal !== false);
          const choice = d.choice_kind === 'boolean' ? options.find(o => o.description === 'No') : options[0];
          return game.dispatch({type: 'select_options', option_indices:
            d.choice_kind === 'order' ? options.map(o => o.index) : [choice.index]});
        }
        for (let i = 0; i < 40; i++) {
          if (state.decision.kind === 'priority' && /first.main/i.test(state.phase) && !state.stack_objects.length) break;
          state = advance();
        }
        const cast = state.decision.actions.find(a => a.kind === 'cast_spell' && Number(a.object_id) === Number(spell));
        assert.ok(cast, label);
        state = game.dispatch({type: 'priority_action', action_ref: cast.action_ref});
        for (let i = 0; i < 70 && (state.stack_objects.length || state.decision.kind !== 'priority'); i++) state = advance();
        assert.equal(state.stack_objects.length, 0, label);
        assert.equal(state.players[hand].exile_cards.some(c => c.name === name), hand === 0, label);
        assert.equal(state.players[hand].graveyard_cards.some(c => c.name === name), hand === 1, label);
        if (name === 'Transpose') {
          assert.equal(state.players[0].battlefield.some(c => c.name === 'Wizard Token'), hand === 0, label);
        }
      }
    }
  } finally { game.free(); }
});

test('cast triggers distinguish the player casting a spell from the owner of the hand', async () => {
  const otherHand = ['Ghostly Pilferer', 'Kellan, the Kid', 'Mizzix, Replica Rider',
    'Spider-Verse', 'Unstable Amulet', 'Nico Minoru, Runaway'];
  const casterHand = ['Cryptic Pursuit', 'Gale, Waterdeep Prodigy', 'Goliath Daydreamer',
    'Harness the Storm', 'Knowledge Pool', 'Lilah, Undefeated Slickshot', 'Myra the Magnificent',
    'Ojer Pakpatiq, Deepest Epoch // Temple of Cyclical Time', "Sunbird's Invocation", "Swindler's Scheme"];
  const game = new WasmGame();
  try {
    await register(game, ['Twinned Vision', 'Sen Triplets', 'Forest', 'Island', 'Ponder', 'Grizzly Bears', ...otherHand, ...casterHand]);
    for (const card of [...otherHand, ...casterHand]) {
      const observer = card.split(' // ')[0];
      for (const hand of [0, 1]) {
        game.resetEmpty(['Alice', 'Bob'], 20, 5);
        game.addCardToZone(0, 'Sen Triplets', 'battlefield', true);
        const opponentTrigger = ['Ghostly Pilferer', "Swindler's Scheme"].includes(observer);
        game.addCardToZone(Number(opponentTrigger), observer, 'battlefield', true);
        for (let i = 0; i < 4; i++) game.addCardToZone(0, 'Island', 'battlefield', true);
        game.addCardToZone(0, 'Ponder', 'graveyard', true);
        game.addCardToZone(0, 'Twinned Vision', 'graveyard', true);
        game.addCardToZone(0, 'Grizzly Bears', 'hand', true);
        const spell = game.addCardToZone(hand, 'Twinned Vision', 'hand', true);
        let state = finishPuzzlePregame(game, {filler: 'Forest'});
        const label = observer + (hand ? ' observing Bob’s hand' : ' observing Alice’s hand');
        function advance() {
          const d = state.decision;
          if (d.kind === 'priority') return passPriority(game);
          if (d.kind === 'targets') return game.dispatch({type: 'select_targets', targets: d.requirements[0].legal_targets.slice(0, 1)});
          if (d.kind === 'mana_payment') {
            return game.dispatch({type: 'mana_payment', response: {action: 'confirm', plan_id: d.plan_id, request_hash: d.request_hash}});
          }
          assert.equal(d.kind, 'select_options', label);
          const options = d.options.filter(o => o.legal !== false);
          const selected = d.choice_kind === 'hybrid_payment' ? [options.find(o => o.description.includes('Blue'))] : options;
          return game.dispatch({type: 'select_options', option_indices: selected.map(o => o.index)});
        }
        for (let i = 0; i < 40; i++) {
          if (state.decision.kind === 'priority' && /first.main/i.test(state.phase) && !state.stack_objects.length) break;
          state = advance();
        }
        const cast = state.decision.actions.find(a => a.kind === 'cast_spell' && Number(a.object_id) === Number(spell));
        assert.ok(cast, label);
        state = game.dispatch({type: 'priority_action', action_ref: cast.action_ref});
        for (let i = 0; i < 16 && state.decision.kind !== 'priority'; i++) state = advance();
        assert.ok(state.stack_objects.some(s => s.name === 'Twinned Vision'), label);
        const triggered = state.stack_objects.some(s => s.name === observer && s.ability_text !== 'Prowess');
        assert.equal(triggered, otherHand.includes(card) ? hand === 1 : hand === 0, label);
      }
    }
  } finally { game.free(); }
});

test('Radiant Performer checks its caster before copying the spell still on the stack', async () => {
  const game = new WasmGame();
  try {
    const name = 'Radiant Performer';
    await register(game, ['Omniscience', 'Forest', 'Grizzly Bears', 'Aethersnatch', 'Lightning Bolt', name]);
    for (const steal of [false, true]) {
      let bolt;
      const {triggered} = resolveCastFromHand(game, name, steal, {
        setup(game) { bolt = game.addCardToZone(0, 'Lightning Bolt', 'hand', true); },
        beforeCast(game, state) {
          state = castWithOmniscience(game, state, bolt);
          const bears = state.decision.requirements[0].legal_targets.find(t => t.name === 'Grizzly Bears');
          return game.dispatch({type: 'select_targets', targets: [bears]});
        },
        chooseTarget(legal) { return legal.find(t => t.name === 'Lightning Bolt'); },
      });
      assert.equal(triggered.has(name), !steal);
    }
  } finally { game.free(); }
});

test('Banish into Fable and Approach of the Second Sun check whose hand the spell came from', async () => {
  const game = new WasmGame();
  try {
    const names = ['Banish into Fable', 'Approach of the Second Sun'];
    await register(game, [...names, 'Sen Triplets', 'Plains', 'Island', 'Forest', 'Grizzly Bears']);
    for (const name of names) {
      for (const hand of [0, 1]) {
        game.resetEmpty(['Alice', 'Bob'], 20, 5);
        game.addCardToZone(0, 'Sen Triplets', 'battlefield', true);
        for (let i = 0; i < 12; i++) game.addCardToZone(0, 'Plains', 'battlefield', true);
        for (let i = 0; i < 2; i++) game.addCardToZone(0, 'Island', 'battlefield', true);
        game.addCardToZone(1, 'Grizzly Bears', 'battlefield', true);
        const approach = name === 'Approach of the Second Sun';
        const first = approach && game.addCardToZone(0, name, 'hand', true);
        const last = game.addCardToZone(hand, name, 'hand', true);
        let state = finishPuzzlePregame(game, {filler: 'Forest'});
        const label = name + (hand ? ' from Bob’s hand' : ' from Alice’s hand');
        function advance() {
          const d = state.decision;
          if (d.kind === 'priority') return passPriority(game);
          if (d.kind === 'targets') {
            const legal = d.requirements[0].legal_targets;
            return game.dispatch({type: 'select_targets', targets: [legal.find(t => t.name === 'Grizzly Bears') ?? legal[0]]});
          }
          if (d.kind === 'mana_payment') {
            return game.dispatch({type: 'mana_payment', response: {action: 'confirm', plan_id: d.plan_id, request_hash: d.request_hash}});
          }
          assert.equal(d.kind, 'select_options', label);
          const option = d.options.find(o => o.description === 'No') ?? d.options[0];
          return game.dispatch({type: 'select_options', option_indices: [option.index]});
        }
        function cast(id) {
          const action = state.decision.actions.find(a => a.kind === 'cast_spell' && Number(a.object_id) === Number(id));
          assert.ok(action, label);
          state = game.dispatch({type: 'priority_action', action_ref: action.action_ref});
          for (let i = 0; i < 30 && state.decision.kind !== 'priority'; i++) state = advance();
        }
        function resolve() {
          for (let i = 0; i < 50 && !state.game_over && (state.stack_objects.length || state.decision.kind !== 'priority'); i++) state = advance();
          assert.ok(state.game_over || !state.stack_objects.length, label);
        }
        for (let i = 0; i < 35; i++) {
          if (state.decision.kind === 'priority' && /first.main/i.test(state.phase) && !state.stack_objects.length) break;
          state = advance();
        }
        if (approach) {
          cast(first);
          resolve();
          assert.equal(state.players[0].life, 27, label);
        }
        cast(last);
        if (!approach) {
          const copiesTrigger = state.stack_objects.some(s => s.name === name && s.ability_kind === 'Triggered');
          assert.equal(copiesTrigger, hand === 0, label);
        }
        resolve();
        if (approach) {
          if (hand === 0) assert.equal(state.game_over?.player, 0, label);
          else {
            assert.ok(!state.game_over, label);
            assert.equal(state.players[0].life, 34, label);
          }
        }
      }
    }
  } finally { game.free(); }
});
