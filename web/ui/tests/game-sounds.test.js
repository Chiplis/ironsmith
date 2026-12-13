import test from 'node:test';
import assert from 'node:assert/strict';
import { createSoundTracker } from '../src/lib/audio/game-sounds.js';
import { chooseSound, sounds, previewEvent, searchSounds, variants } from '../src/lib/audio/library.js';
import { render } from '../scripts/render-sound.mjs';

const frame = (battlefield = [], patch = {}) => ({
  turn_number: 1, phase: 'Main', perspective: 0, players: [{ id: 0, battlefield, life: 20 }], ...patch,
});
const island = { name: 'Island', stable_id: 1, tapped: false, card_types: ['land'] };
function resolve(cues) {
  return cues.map(c => {
    const chosen = chooseSound(c, new Map(), () => 0);
    assert.ok(chosen, 'no variant for ' + c);
    return chosen.event.replace(/^sfx_/, '');
  });
}

test('all references are addressable, including duplicate media IDs across banks', () => {
  assert.equal(sounds.length, 7671);
  assert.equal(new Set(sounds.map(s => s.bank + ':' + s.media)).size, 7671);
  assert.equal(new Set(sounds.flatMap(s => s.events)).size, 5290);
  assert.equal(sounds.filter(s => !s.events.length).length, 121);
  for (const sound of sounds) {
    for (const key of sound.events) assert(variants(key).includes(sound), key);
  }
  assert.equal(searchSounds('4059181786').length, 5);
  assert.deepEqual(variants('4059181786'), variants('ui_hovercard'));
  assert.equal(searchSounds('global_ui hovercard').length, 5);
  const shared = variants('combat_tap')[0];
  assert.equal(previewEvent(shared, 'combat tap'), 'sfx_combat_tap');
  assert.notDeepEqual(render(shared, 'combat_tap'), render(shared, 'combat_untap'));
  const last = new Map();
  const pick = () => chooseSound(['ui_hovercard'], last, () => 0).sound.index;
  assert.notEqual(pick(), pick());
});

test('a split and regroup of a land pile fires once per changed direction', () => {
  const track = createSoundTracker();
  const grouped = frame([{ ...island, member_stable_ids: [1,2] }]);
  const split = frame([island, { ...island, stable_id: 2, tapped: true }]);
  assert.deepEqual(track(grouped), []);
  assert.deepEqual(resolve(track(split)), ['combat_tap']);
  assert.deepEqual(track(split), []);
  assert.deepEqual(resolve(track(grouped)), ['combat_untap']);
  assert.deepEqual(track(split, true), []);
  assert.deepEqual(track(grouped), []);
});

test('hidden cards cannot select a signature cue, visible cards match by name or subtype', () => {
  const track = createSoundTracker(() => 'Creature — Elf');
  track(frame());
  const creature = {name: 'Llanowar Elves',stable_id: 2, card_types: ['creature']};
  const secret = { ...island, name: 'Command Tower', face_down: true };
  assert.deepEqual(resolve(track(frame([secret]))), ['basicloc_place_impact']);
  assert.deepEqual(resolve(track(frame([secret, creature]))), ['c_type_etb_elf']);
  const land = { ...island, name: 'Command Tower', stable_id: 3 };
  assert.deepEqual(resolve(track(frame([secret, creature, land]))), ['land_commandtower']);
  const grazer = { name: 'Arboreal Grazer', stable_id:4, card_types:['creature'] };
  assert.deepEqual(resolve(track(frame([secret, creature, land, grazer]))), ['c_type_etb_beast_arborealgrazer']);
  const hidden = {id:11, from_zone:'hand', to_zone:'battlefield', identity_hidden:true, card:land};
  assert.deepEqual(resolve(track(frame([secret, creature, land], {zone_transitions:[hidden]}))), ['basicloc_place_impact']);
});

test('trigger siblings, resolving views, recoloring and countered spells preserve stack identity', () => {
  const track = createSoundTracker();
  const spell = {id: 7, name:'Lórien Revealed', colors:['blue'], target_object_id:9};
  const trigger = {id: 8, ability_kind:'Triggered', source_stable_id: 5};
  const stack = (...entries) => frame([], {stack_objects: entries});
  track(stack());
  assert.deepEqual(resolve(track(stack(spell))), ['from_table_to_stack']);
  assert.deepEqual(resolve(track(stack(trigger, spell))), ['flash_effect']);
  assert.deepEqual(resolve(track(stack(trigger, trigger, spell))), ['flash_effect']);
  const red = {...spell, colors:['red']};
  assert.deepEqual(track(stack(red)), []);
  assert.deepEqual(track(frame([], {resolving_stack_object:red, decision:{kind:'targets'}})), [['combat_target_draw_start']]);
  assert.deepEqual(resolve(track(stack())), ['card_region_change_fly_red_settle','combat_target_draw_stop']);
  track(stack(spell));
  const counter = frame([], {effect_events:[{kind:'spell_countered',id:12}]});
  assert.deepEqual(resolve(track(counter)), ['instant_counter']);
  assert.deepEqual(track(counter), []);
});

test('spell reissues and payment confirmations keep one cast, then a distinct battlefield impact', () => {
  const track = createSoundTracker();
  const spell = {id: 12, stable_id: 4, target_object_id: 9, name: 'Ornithopter'};
  const cast = {id: 7, stable_id: 4, from_zone: 'hand', to_zone: 'stack', card: spell};
  const timing = (_, key) => key;
  track(frame());
  assert.deepEqual(track(frame([], { stack_objects: [spell] }), false, timing), ['stack:4']);
  assert.deepEqual(track(frame([], {
    stack_objects: [{...spell, id: 14, target_object_id: 15}], zone_transitions: [cast],
  })), []);
  const enter = {...cast, id: 8, from_zone: 'stack', to_zone: 'battlefield'};
  assert.deepEqual(track(frame([spell], {zone_transitions: [cast, enter]}), false, timing), [undefined, 'flight:8']);
});

test('coalesces bursts, shared damage/life and repeated event ids', () => {
  const track = createSoundTracker();
  track(frame());
  const state = frame([], {
    players:[{id:0,life:18}], effect_events:[{id:1,kind:'damage'}, {id:2,kind:'mana_added'}],
    zone_transitions:[1,2,3].map(id => ({id, identity_hidden:true, from_zone:'library', to_zone:'hand'})),
    combat:{attackers:[{creature:1}]},
  });
  assert.deepEqual(resolve(track(state)).sort(), ['basicloc_draw_card_multi','combat_declareattackers','combat_player_hit','mana_hit']);
  assert.deepEqual(track(state), []);
});

test('real WASM cast and Islandcycling route to different cues', async () => {
  const { WasmGame, register } = await import('./fixtures/rules-audit-game.mjs');
  const { finishPuzzlePregame, passToFirstMain } = await import('./fixtures/native-game-setup.mjs');
  for (const kind of ['activate_ability','cast_spell']) {
    const game = new WasmGame();
    try {
      await register(game, ['Island','Lórien Revealed']);
      game.resetEmpty(['Alice','Bob'],20,2);
      for (let i=0;i<6;i++) game.addCardToZone(0,'Island','battlefield',true);
      finishPuzzlePregame(game,{filler:'Island'});
      passToFirstMain(game);
      const id = game.addCardToHand(0,'Lórien Revealed');
      const track = createSoundTracker();
      let state = game.uiState();
      assert.deepEqual(track(state), []);
      const action = state.decision.actions.find(a => a.kind === kind && a.object_id === Number(id));
      state = game.dispatch({type:'priority_action',action_ref:action.action_ref});
      const played = resolve(track(state));
      const {plan_id,request_hash} = state.decision;
      state = game.dispatch({type:'mana_payment',response:{action:'confirm',plan_id,request_hash}});
      played.push(...resolve(track(state)));
      assert.deepEqual(played.filter(s => s.startsWith('combat_manawheel_')),
        ['combat_manawheel_open','combat_manawheel_close']);
      assert.deepEqual(played.filter(s => !s.startsWith('combat_manawheel_')), kind === 'activate_ability'
        ? ['ability_cycling','combat_tap','basicloc_return_card'] : ['from_table_to_stack','combat_tap']);
      assert.deepEqual(track(state), []);
    } finally { game.free(); }
  }
});

test('moving a held card triggers directional audio without repeating on jitter or a stationary hold', async () => {
  const { followCard } = await import('../src/lib/audio/drag-sounds.js');
  let listener, card, time = 0;
  const calls = [];
  const disconnect = followCard({
    getSnapshot: () => card,
    subscribe: fn => { listener = fn; return () => { listener = null; }; },
  }, cue => calls.push(cue), motion => calls.push(motion), () => time);
  const move = (x, elapsed) => {
    time += elapsed;
    card = x == null ? null : { objectId: 12, currentX: x, currentY: 0 };
    listener();
  };
  move(0, 0);
  move(2, 30);
  move(0, 100);
  move(0, 300);
  assert.deepEqual(calls, ['ui_deckbuilding_card_pickup']);
  move(92, 32);
  move(200, 23);
  move(200, 420);
  assert.equal(calls.length, 2);
  assert(calls[1].pan > 0);
  move(128, 50);
  assert(calls[2].pan < 0 && calls[2].speed < calls[1].speed);
  move(null, 20);
  assert.equal(calls[3], 'ui_deckbuilding_card_place');
  disconnect();
  assert.equal(listener, null);
});

test('eight gestures render stereo and keep their main accent within the animation window', () => {
  const timing = {
    ui_hovercard: [15,90], ui_deckbuilding_card_pickup: [125,215],
    basicloc_place_whoosh: [125,225], ui_deckbuilding_card_place: [30,100],
    combat_tap: [95,211], combat_untap: [105,224],
    basicloc_draw_card_1st: [42,125], from_table_to_stack: [140,300],
  };
  for (const [event, [min,max]] of Object.entries(timing)) {
    const peaks = variants(event).map(sound => {
      const [left,right] = render(sound,event);
      assert(left.some((x,i) => x !== right[i]),event);
      let at = 0, strongest = 0;
      for (let i=0;i<left.length - 240;i+=240) {
        let power = 0;
        for (let j=i;j<i+240;j++) power += left[j]**2 + right[j]**2;
        if (power > strongest) { strongest = power; at = i / 24; }
      }
      return at;
    }).sort((a,b) => a-b);
    const median = peaks[Math.floor(peaks.length / 2)];
    assert(median >= min && median <= max, event+' '+median+' ms');
  }
});

test('paying has its own low impact and mana gain has an earlier, shorter accent', () => {
  const payouts = variants('mana_payout');
  assert.equal(payouts.length, 4);
  for (const event of ['mana_payout', 'mana_hit']) {
    const paying = event === 'mana_payout';
    for (const sound of variants(event)) {
      const channels = render(sound, event);
      const energy = channels[0].map((sample, i) => sample ** 2 + channels[1][i] ** 2);
      const total = energy.reduce((sum, e) => sum + e, 0);
      const fraction = ms => energy.subarray(0, ms * 24).reduce((sum, e) => sum + e, 0) / total;
      assert.ok(total > 0);
      if (paying) {
        assert.ok(fraction(80) < .15 && fraction(250) > .63);
        assert.ok(fraction(500) > .96, 'no lingering ring');
        // Large adjacent differences would indicate a bright edge or metallic ring.
        const edge = channels.reduce((sum, channel) => sum + channel.reduce((acc, x, i) =>
          acc + (i ? (x - channel[i - 1]) ** 2 : 0), 0), 0);
        assert.ok(edge / total < .06, 'keep the payout weighted toward bass');
      } else {
        assert.ok(fraction(90) > .65 && fraction(180) > .96);
      }
    }
  }
});

test('spells, activations, planeswalkers and triggers have distinct stack accents', () => {
  const track = createSoundTracker();
  const walker = { stable_id: 4, name: 'Test Walker', card_types: ['planeswalker'], colors: ['green'] };
  const stack = [];
  const push = entry => {
    stack.unshift({ id: stack.length + 1, ...entry });
    return resolve(track(frame([walker], { stack_objects: [...stack] })));
  };
  track(frame([walker]));
  assert.deepEqual(push({ name: 'Grizzly Bears' }), ['from_table_to_stack']);
  assert.deepEqual(push({ ability_kind: 'Activated' }), ['walker_prep_ability_gotostack']);
  assert.deepEqual(push({ ability_kind: 'Activated', source_stable_id: 4 }), ['walker_generic_stack_abil_green']);
  assert.deepEqual(push({ ability_kind: 'Triggered' }), ['flash_effect']);

  // The catalog assigns these three actions the same media ID. Keep their
  // performances separate even in previews of the same source entry.
  const shared = variants('flash_effect')[0];
  const events = ['flash_effect', 'generic_buff', 'ability_hexproof'];
  const clips = events.map(event => render(shared, event)[0]);
  for (let i = 0; i < clips.length; i++) {
    assert.ok(variants(events[i]).includes(shared));
    assert.ok(clips[i].every(Number.isFinite));
    for (let j = 0; j < i; j++) assert.notDeepEqual(clips[i], clips[j]);
  }
});
