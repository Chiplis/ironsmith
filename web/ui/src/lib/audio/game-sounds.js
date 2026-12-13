import { buildPlayerVitals, collectGameEffectEvents } from '../game-effect-events.js';
import { battlefieldKeywords, keywordGainEvents } from '../effect-palette.js';
import { getVisibleStackObjects } from '../stack-targets.js';

const effects = {
  coin_flip: 'tap_gold', die_roll: 'amb_lgs_dice', control_change: 'card_region_change_fly_uncolor_fly',
  transform: 'ability_transform', turned_face_up: 'basicloc_flip_a', phase_out: 'basicloc_place_whoosh',
  phase_in: 'basicloc_place_flying', level_up: 'generic_buff', emblem: 'walker_generic_emblem',
  monarch: 'tap_gold', initiative: 'combat_attacker_rise', day_night: 'generic_transformation',
  extra_turn: 'ui_phasebutton_startturn', life_exchange: 'walker_generic_life_drain_fly',
  damage: 'combat_attacker_hit', mana_added: 'mana_hit',
};
const flights = {
  mill: 'spec_mill_start', discard: 'basicloc_return_card', reanimate: 'walker_generic_creaturespawn',
  regrowth: 'basicloc_pull_card', recycle: 'basicloc_shuff', tuck: 'basicloc_return_card',
  'battlefield-to-hand': 'instant_return_creature_to_hand',
};
const keywordCues = { hexproof: 'ability_hexproof', haste: 'combat_buff_haste', flying: 'basicloc_place_flying' };
const normalize = s => String(s ?? '').normalize('NFD').toLowerCase().replace(/[^a-z0-9]/g, '');
const visible = card => card && !card.face_down && !card.is_face_down && !card.identity_hidden;
const nameOf = card => visible(card) ? normalize(card.name?.split(' // ')[0]) : '';

function arrival(card, typeLine) {
  const name = nameOf(card);
  const cues = [];
  if (name) {
    const types = new Set((card.card_types || []).map(normalize));
    const basic = ['forest', 'island', 'swamp', 'mountain', 'plains'].includes(name);
    if (basic) cues.push('land_basic_' + (name === 'plains' ? 'plane' : name));
    cues.push('land_' + name, 'artifact_etb_' + name, 'spec_creature_' + name + '_etb',
      'spec_artifact_' + name + '_etb', 'spec_enchantment_' + name + '_etb',
      'walker_' + name + '_etb', 'spec_walker_' + name + '_etb', 'spec_' + name + '_etb',
      'spec_creature_' + name, 'artifact_' + name, 'spec_' + name);
    cues.push('spec_spell_' + name + '_etb');
    // Some groups include a specific card name after their sound family.
    // Match the whole name even when the current creature types have changed.
    for (const family of ['beast', 'elemental', 'vehicle']) cues.push('c_type_etb_' + family + '_' + name);
    if (types.has('planeswalker')) cues.push('walker_generic_etb_new');
    if (types.has('creature') || types.has('artifact')) {
      const line = card.type_line || typeLine(card.name);
      const subtypes = card.subtypes || line?.split('—')[1]?.trim().split(/\s+/) || [];
      for (const type of subtypes) {
        if (types.has('artifact')) cues.push('artifact_etb_' + type);
        cues.push('c_type_etb_' + type);
      }
    }
    if (types.has('creature')) {
      if (card.token) cues.push('walker_generic_creaturespawn');
      if (/^flying\b/im.test(card.oracle_text || '')) cues.push('basicloc_place_impact_flying');
    }
    if (types.has('artifact')) cues.push('tap_metal');
    if (types.has('land')) cues.push('tap_dirt');
  }
  return [...cues, 'basicloc_place_impact'];
}

function stackCue(entry, field) {
  const name = nameOf(entry);
  if (entry.ability_kind) {
    const text = visible(entry) ? [entry.source_ability_text, entry.ability_text].join(' ') : '';
    if (/[a-z]*cycling\b/i.test(text)) return ['ability_cycling'];
    if (/^triggered$/i.test(entry.ability_kind)) return ['spec_' + name + '_trigger', 'flash_effect'];
    const source = field.get(String(entry.source_stable_id));
    if (visible(source) && source.card_types?.includes('planeswalker')) {
      const lines = (source.oracle_text || '').split('\n').filter(line => /^[+−-]?\d+:/.test(line));
      const ordinal = lines.findIndex(line => normalize(line) === normalize(entry.source_ability_text)) + 1;
      const walker = nameOf(source);
      const color = source.colors?.length === 1 ? normalize(source.colors[0]) : 'colorless';
      return ['walker_' + walker + '_ability' + ordinal, 'spec_walker_' + walker + '_ability' + ordinal,
        'walker_generic_stack_abil_' + color, 'walker_prep_ability_gotostack'];
    }
    return ['spec_artifact_' + name + '_ability', 'spec_creature_' + name + '_ability',
      'spec_' + name + '_ability', 'walker_prep_ability_gotostack'];
  }
  return ['spec_spell_' + name, 'spec_spell_' + name + '_stackeffect', 'spec_' + name + '_stack',
    'spec_walker_' + name + '_stack_start', 'from_table_to_stack'];
}

// Count from the bottom. Two triggers may share the same source and ability.
function stackEntries(state) {
  const result = new Map();
  const counts = new Map();
  for (const entry of getVisibleStackObjects(state).slice().reverse()) {
    // Choosing targets or paying can reissue the same spell under a new ID.
    const id = entry.ability_kind
      ? entry.target_object_id ?? [entry.source_stable_id ?? entry.id, entry.ability_kind, entry.source_ability_text ?? entry.ability_text].join(':')
      : 'spell:' + (entry.stable_id ?? entry.target_object_id ?? entry.id);
    const order = counts.get(id) || 0;
    result.set(id + ':' + order, entry);
    counts.set(id, order + 1);
  }
  return result;
}

function permanents(state) {
  const result = new Map();
  for (const player of state.players) {
    for (const card of player.battlefield || []) {
      const members = card.member_stable_ids?.length ? card.member_stable_ids : [card.stable_id ?? card.id];
      for (const member of members) result.set(String(member), card);
    }
  }
  return result;
}

// The UI owns the snapshot stream. This collector has its own cursor so
// enabling sound does not consume an animation, and vice versa.
export function createSoundTracker(typeLine = () => '') {
  let prev;
  const seen = new Set();
  return function advance(state, suspended = false, describe = candidates => candidates) {
    if (!state?.players?.length || suspended) {
      prev = undefined;
      seen.clear();
      return [];
    }
    const players = state.players.map(p => p.id).join(',');
    if (prev && (players !== prev.players || state.turn_number < prev.turn || (prev.over && !state.game_over))) {
      prev = undefined;
      seen.clear();
    }
    const vitals = buildPlayerVitals(state.players);
    const raw = (state.effect_events || []).filter(e => e.id != null && !seen.has('engine:' + e.id));
    const moves = (state.zone_transitions || []).filter(e => e.id != null && !seen.has(String(e.id)));
    const { events, viewedSignature } = collectGameEffectEvents({
      state, vitals, previousVitals: prev?.vitals, previousViewedSignature: prev?.viewedSignature,
      processedTransitionIds: seen, frameToken: state.snapshot_id,
    });
    // Snapshot histories are bounded, as is this deduplication window.
    while (seen.size > 4096) seen.delete(seen.values().next().value);
    const current = {
      players, vitals, viewedSignature, turn: state.turn_number, phase: state.phase, over: state.game_over,
      targets: state.decision?.kind === 'targets', combat: state.combat, field: permanents(state),
      paying: state.decision?.kind === 'mana_payment',
      stack: stackEntries(state), keywords: battlefieldKeywords(state),
    };
    const last = prev;
    prev = current;
    if (!last) return [];

    const cues = new Map();
    const cue = (candidates, impact) => cues.set(candidates[0], { candidates, impact });
    const add = (...candidates) => cue(candidates);
    if (current.over?.kind === 'winner' && !last.over) {
      add(String(current.over.player) === String(state.perspective) ? 'eom_victory_start' : 'eom_defeat_start');
    }
    const counters = raw.filter(e => e.kind === 'spell_countered');
    const countered = counters.length > 0;
    const isCountered = id => counters.some(e => !e.stable_ids?.length || id == null
      || e.stable_ids.some(stable => String(stable) === String(id)));
    if (countered) add('instant_counter');
    let spellPushed = false;
    for (const [id, entry] of current.stack) {
      if (last.stack.has(id)) continue;
      cue(stackCue(entry, current.field), entry.ability_kind ? undefined : `stack:${entry.stable_id ?? entry.id}`);
      if (!entry.ability_kind) spellPushed = true;
    }
    if (!spellPushed && moves.some(m => m.to_zone === 'stack' &&
      !current.stack.has('spell:' + m.stable_id + ':0'))) add('from_table_to_stack');
    // On resolution use the final public stack colors, including color changes.
    for (const [id, entry] of last.stack) {
      if (current.stack.has(id) || entry.ability_kind || isCountered(entry.stable_id) || !visible(entry)) continue;
      const color = entry.colors?.length === 1 ? normalize(entry.colors[0]) : 'uncolor';
      const exit = moves.find(m => m.from_zone === 'stack' && m.to_zone !== 'battlefield'
        && m.stable_id != null && String(m.stable_id) === String(entry.stable_id));
      cue(['spec_spell_' + nameOf(entry) + '_resolve', 'card_region_change_fly_' + color + '_settle',
        'card_region_change_fly_uncolor_settle'], exit && `flight:${exit.id}`);
    }
    const entered = new Set();
    const deaths = [];
    for (const m of moves) {
      const id = String(m.stable_id ?? m.card?.stable_id);
      if (m.to_zone === 'battlefield') {
        entered.add(id);
        cue(arrival(m.identity_hidden || !visible(m.card) ? null : current.field.get(id) || m.card, typeLine), `flight:${m.id}`);
      }
      if (m.from_zone === 'battlefield' && m.to_zone === 'graveyard') deaths.push(m.identity_hidden ? null : last.field.get(id));
      if (m.to_zone === 'exile' && !(m.from_zone === 'stack' && isCountered(m.stable_id))) add('instant_exile_a_card');
    }
    for (const [id, card] of current.field) {
      const before = last.field.get(id);
      if (!before) {
        if (!entered.has(id)) add(...arrival(card, typeLine));
      } else {
        if (before.tapped !== card.tapped) add(card.tapped ? 'combat_tap' : 'combat_untap');
        if (visible(card) && visible(before) && before.counter_signature !== card.counter_signature) {
          for (const counter of card.counters || []) {
            const prior = before.counters?.find(c => c.kind === counter.kind)?.amount ?? 0;
            if (counter.amount <= prior) continue;
            if (/loyalty/i.test(counter.kind)) add('walker_generic_counter_add');
            if (/shield/i.test(counter.kind)) add('shield_etb');
            if (counter.kind === '+1/+1') add('generic_buff');
            if (counter.kind === '-1/-1') add('combat_debuff_generic');
          }
        }
      }
    }
    if (deaths.length >= 3) add('combat_boardclear_fumigate');
    else if (deaths.length) {
      const source = deaths[0];
      if (visible(source) && source.card_types?.includes('artifact')) add('artifact_destroy_artifact');
      else add('spec_creature_' + nameOf(source) + '_death', 'combat_creature_deth_gen');
    }
    const draws = events.reduce((n, e) => n + (e.kind === 'draw' ? 1 : e.type === 'draw-burst' ? e.count : 0), 0);
    if (draws) add(draws > 1 ? 'basicloc_draw_card_multi' : 'basicloc_draw_card_1st');
    const lifeLoss = events.some(e => e.type === 'life' && e.delta < 0);
    for (const e of events) {
      if (e.type === 'life') add(e.delta < 0 ? 'combat_player_hit' : 'instant_heal');
      if (e.type === 'shuffle') add('basicloc_shuff');
      if (e.type === 'library-peek') add('basicloc_single_card_examine_in');
      if (e.type === 'engine-effect' && !(lifeLoss && e.kind === 'damage') && effects[e.kind]) add(effects[e.kind]);
      if (e.type === 'zone-flight' && flights[e.kind]) add(flights[e.kind]);
    }
    for (const e of keywordGainEvents(last.keywords, current.keywords)) add(keywordCues[e.label] || 'generic_buff');
    if (current.combat?.attackers?.length && !last.combat?.attackers?.length) add('combat_declareattackers');
    if (!current.combat?.attackers?.length && last.combat?.attackers?.length) add('combat_attacker_return');
    if (current.combat?.blockers?.length && !last.combat?.blockers?.length) add('combat_declare_defenders');
    if (current.targets !== last.targets) add(current.targets ? 'combat_target_draw_start' : 'combat_target_draw_stop');
    if (current.paying !== last.paying) add(current.paying ? 'combat_manawheel_open' : 'combat_manawheel_close');
    if (!viewedSignature && last.viewedSignature) add('basicloc_card_browser_closeout');
    if (current.turn !== last.turn) add(state.active_player === state.perspective
      ? 'ui_phasebutton_startturn' : 'combat_phasechange_opponent');
    else if (current.phase !== last.phase) {
      add(normalize(current.phase) === 'combat' ? 'ui_phasebutton_begincombat' : 'combat_phasechange');
    }
    return [...cues.values()].map(({ candidates, impact }) => describe(candidates, impact));
  };
}
