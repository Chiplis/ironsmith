import { playPreferenceStorage, readPlayPreference, writePlayPreference } from './play-preferences.js';
import { createResolveGroup, observeResolveGroup, rememberGroupChoice, replayGroupChoice } from './resolve-group.js';
import { priorityCommandForAction } from './sync-commands.js';
import { normalizePhaseStep } from './constants.js';
import { COMBAT_STEPS, playerPriorityStopKey, priorityStopMode, priorityStepKey } from './priority-stops.js';

export const DEFAULT_STACK_PRIORITY_MODE = 'countdown';
export const STACK_PRIORITY_MODES = ['hold', 'countdown', 'pass'];
export const STACK_PRIORITY_LABELS = {hold: 'Hold', countdown: 'Countdown', pass: 'Pass'};

export const YIELD_LABELS = {
  next_turn: 'Pass until the turn ends or something enters the stack',
  responses: 'Pass until a response is needed this turn',
  turn: 'Yield through this turn',
  no_play: 'Yield when no play is possible',
  until: 'Yield until selected stop',
  stack: 'Yield through this stack',
};
const id = value => value == null ? null : String(value);
const same = (a, b) => a != null && b != null && id(a) === id(b);
const stackIds = state => (state.stack_objects || []).map(entry => id(entry.id));
const windowKey = state => JSON.stringify([state.turn_number, state.active_player, state.phase,
  state.step, state.combat_damage_step, state.decision?.player, stackIds(state)]);

// Native structural identity, never a rendered or translated label. The name
// scope also pins the controller and ability, so other abilities on that card
// cannot inherit an unrelated answer.
export function abilityKey(entry, scope = 'source') {
  if (!entry?.ability_kind || !entry.automation_identity) return null;
  const source = scope === 'name' ? entry.name : entry.source_stable_id;
  if (source == null) return null;
  return JSON.stringify([entry.controller, scope, source, entry.automation_identity]);
}
export function booleanChoice(decision, yes) {
  if (decision?.kind !== 'select_options' || decision.choice_kind !== 'boolean') return null;
  const index = yes ? 1 : 0; // Native Boolean decision contract.
  const option = decision.options?.find(option => option.index === index && option.legal !== false);
  return option ? { type: 'select_options', option_indices: [index] } : null;
}

export function isCoinCallDecision(decision) {
  const options = decision?.options || [];
  return decision?.kind === 'select_options'
    && (decision.min ?? 1) === 1 && (decision.max ?? 1) === 1
    && !decision.repeatable && options.length === 2
    && options.every(option => !option.repeatable)
    && options.some(option => option.description === 'Heads')
    && options.some(option => option.description === 'Tails');
}

export function createPriorityPolicy({ stops, storage = playPreferenceStorage() } = {}) {
  const modesKey = 'ironsmith.stackPriorityModes';
  const coinKey = 'ironsmith.coinCallChoices';
  const savedCoins = readPlayPreference(coinKey, storage);
  const coinChoices = new Map(savedCoins && typeof savedCoins === 'object' && !Array.isArray(savedCoins)
    ? Object.entries(savedCoins).filter(([, face]) => ['Heads', 'Tails'].includes(face)) : []);
  const combatKey = 'ironsmith.combatParticipationStops';
  const savedCombat = readPlayPreference(combatKey, storage) || {};
  const saved = readPlayPreference(modesKey, storage);
  const savedModes = new Map(saved && typeof saved === 'object' && !Array.isArray(saved)
    ? Object.entries(saved).filter(([, mode]) => STACK_PRIORITY_MODES.includes(mode)) : []);
  const listeners = new Set();
  const seats = new Map();
  let revision = 0;
  let lastTurn = null;
  const publish = () => { revision++; listeners.forEach(listener => listener()); };
  const seat = player => {
    const key = id(player);
    if (!seats.has(key)) seats.set(key, { yield: null, fullControl: false, held: null,
      stopWithAttackers: savedCombat[key]?.attackers !== false, stopWithBlockers: savedCombat[key]?.blockers !== false,
      coinChoice: coinChoices.get(key) || null, stackMode: savedModes.get(key) || DEFAULT_STACK_PRIORITY_MODE, maintain: false, holdNextAction: false, rules: [], groupTriggers: false, resolveGroup: null });
    return seats.get(key);
  };
  const observe = state => {
    if (!state) return;
    if (state.game_over || (lastTurn != null && state.turn_number < lastTurn)) seats.clear();
    lastTurn = state.turn_number ?? lastTurn;
    for (const current of seats.values()) {
      if (current.resolveGroup) {
        current.resolveGroup = observeResolveGroup(current.resolveGroup, state);
        if (!current.resolveGroup) current.held = windowKey(state);
      }
      if (state.game_over) { current.yield = null; current.maintain = false; }
      current.rules = current.rules.filter(rule => rule.turn == null || rule.turn === state.turn_number);
      if (current.interruptedStack && !state.stack_objects?.length && !state.stack_size) current.interruptedStack = false;
      const intent = current.yield;
      if (!intent) continue;
      if (intent.mode === 'next_turn') {
        // Observe every seat so a trigger during the opponent's priority also ends the yield.
        if (intent.turn !== state.turn_number || !same(intent.active, state.active_player)) {
          current.yield = null;
        } else if (state.stack_size > 0 || state.stack_objects?.length) {
          current.yield = null;
          current.interruptedStack = true;
        }
      }
      if (['responses', 'turn', 'stack'].includes(intent.mode) && intent.turn !== state.turn_number) current.yield = null;
      if (intent.mode === 'until') {
        const here = intent.key.startsWith('step:') ? `step:${priorityStepKey(state)}` : `phase:${normalizePhaseStep(state.phase, state.step)}`;
        const atTarget = (intent.anyPlayer || same(intent.player, state.active_player)) && intent.key === here;
        // A shared advance can skip every visible snapshot between visits.
        if (!atTarget || intent.turn !== state.turn_number) intent.left = true;
        if (atTarget && intent.left && same(state.decision?.player, intent.actor)) {
          current.yield = null;
          // A future stop wins even if its persistent preference is off.
          current.held = windowKey(state);
        }
      }
      if (intent.mode === 'stack' && (!(state.stack_objects || []).length
        || stackIds(state).some(key => !intent.stack.includes(key)))) {
        current.yield = null;
        current.held = windowKey(state);
      }
    }
  };
  const ruleFor = (state, entry, field) => {
    const matches = seat(state.perspective).rules.filter(rule =>
      rule.key === abilityKey(entry, rule.scope) && rule[field] != null);
    return matches.find(rule => rule.scope === 'source') || matches[0];
  };
  const evaluate = (state, canAct = state?.decision?.can_act ?? null) => {
    observe(state);
    const decision = state?.decision;
    if (!decision || state.game_over || !same(decision.player, state.perspective) || state.loop_shortcut) return null;
    const current = seat(state.perspective);
    if (current.fullControl && !current.resolveGroup) return null;
    if (current.resolveGroup && decision.kind !== 'priority') return replayGroupChoice(current.resolveGroup, state);
    const view = state.viewed_cards;
    // Completed searches can remain visible after the player has acknowledged them.
    if (!current.resolveGroup && view && !view.inspector_only && !view.inspectorOnly
      && !(current.yield?.mode === 'turn' && view.acknowledged === true)) return null;
    if (decision.kind !== 'priority') {
      if (decision.kind === 'attackers' && same(state.active_player, state.perspective)
        && Array.isArray(decision.attacker_options)) {
        const options = decision.attacker_options;
        // The engine supplies legal attack targets: creature presence alone
        // cannot account for summoning sickness, defender or attack restrictions.
        const hasAttackers = options.some(option => option.valid_targets?.length > 0);
        if (options.some(option => option.must_attack)) return null;
        const configured = stops?.getSnapshot().stops;
        const hasCombatStop = !configured || ['phase:Combat', ...COMBAT_STEPS.map(step => `step:${step}`)]
          // Only explicitly configured stops override automatic attack skipping.
          .some(key => (Object.hasOwn(configured, key) || Object.hasOwn(configured, playerPriorityStopKey(key, state.active_player)))
            && priorityStopMode(configured, key, state.active_player, state.perspective));
        const complete = options.every(option => Array.isArray(option.valid_targets));
        if (current.yield?.mode === 'turn' || (complete && !hasCombatStop
          && (!current.stopWithAttackers || !hasAttackers))) {
          return { type: 'declare_attackers', declarations: [] };
        }
      }
      if (decision.kind === 'blockers' && !same(state.active_player, state.perspective)
        && current.stopWithBlockers
        && decision.blocker_options?.some(option => option.valid_blockers?.length > 0)) return null;
      if (isCoinCallDecision(decision) && current.coinChoice) {
        const option = decision.options.find(option => option.description === current.coinChoice && option.legal !== false);
        if (option) return { type: 'select_options', option_indices: [option.index] };
      }
      // Explicit ability preferences can answer Boolean resolutions.
      const resolving = state.resolving_stack_object;
      if (resolving && same(decision.source_id, resolving.inspect_object_id)) {
        const rule = ruleFor(state, resolving, 'answer');
        if (rule) return booleanChoice(decision, rule.answer === 'yes');
      }
      if (current.groupTriggers && decision.choice_kind === 'trigger_order') {
        const options = decision.options || [];
        if (options.length > 1 && options.every(option => option.automation_identity
          && option.automation_identity === options[0].automation_identity && option.legal !== false)) {
          return { type: 'select_options', option_indices: options.map(option => option.index) };
        }
      }
      return null;
    }
    if (current.maintain) { current.held = windowKey(state); current.maintain = false; }
    if (current.held === windowKey(state)) return null;
    const pass = decision.actions?.find(action => action.kind === 'pass_priority'
      && action.legal !== false && (!action.label || action.label === 'Pass priority'));
    if (!pass) return null;
    const command = priorityCommandForAction(pass);
    if (current.resolveGroup) return command;
    const intent = current.yield;
    if (intent?.mode === 'no_play') {
      // Native analysis excludes mana abilities themselves, but includes
      // spells and non-mana abilities payable using available mana sources.
      return canAct === false && decision.analysis_complete !== false ? command : null;
    }
    if (intent && ['turn', 'until', 'stack', 'next_turn'].includes(intent.mode)) return command;
    const top = state.stack_objects?.[0];
    if (Number(state.stack_size || 0) > 0) {
      if (!top) return null;
      const rule = ruleFor(state, top, 'yield');
      if (current.interruptedStack) {
        // A stack addition ends Next Turn even with immediate passing enabled.
        const manual = rule ? rule.yield === false : current.stackMode === 'hold';
        if (canAct === false && !manual) stops?.requestPriorityWindow(state, false);
        else stops?.cancelPriorityWindow();
        return null;
      }
      const mode = rule ? (rule.yield === 'countdown' ? 'countdown' : rule.yield ? 'pass' : 'hold') : intent?.mode === 'responses' ? (same(top.controller, state.perspective) ? 'pass' : 'hold') : current.stackMode;
      if (mode === 'countdown') { stops?.requestPriorityWindow(state, canAct); return null; }
      stops?.cancelPriorityWindow();
      return mode === 'pass' ? command : null;
    }
    if (intent?.mode === 'responses') return command;
    return stops?.stopReason(state, canAct) ? null : command;
  };
  return {
    subscribe(listener) { listeners.add(listener); return () => listeners.delete(listener); },
    getSnapshot: () => revision,
    status(state) { observe(state); return seat(state?.perspective); },
    observe,
    evaluate,
    setCoinChoice(face, state) {
      if (face !== null && !['Heads', 'Tails'].includes(face)) return;
      seat(state?.perspective).coinChoice = face;
      coinChoices.set(id(state?.perspective), face);
      writePlayPreference(coinKey, Object.fromEntries(coinChoices), storage);
      publish();
    },
    setCombatParticipationStop(kind, enabled, state) {
      if (!['attackers', 'blockers'].includes(kind)) return;
      const current = seat(state?.perspective);
      current[kind === 'attackers' ? 'stopWithAttackers' : 'stopWithBlockers'] = Boolean(enabled);
      savedCombat[id(state?.perspective)] = { attackers: current.stopWithAttackers, blockers: current.stopWithBlockers };
      writePlayPreference(combatKey, savedCombat, storage);
      publish();
    },
    needsAnalysis(state) {
      const current = seat(state?.perspective);
      if (current.yield?.mode === 'no_play') return true;
      if (state?.decision?.kind !== 'priority') return false;
      if (state?.stack_size > 0) return current.stackMode === 'countdown' || !!current.interruptedStack;
      return current.yield?.mode !== 'next_turn' && stops?.awaitsCanAct(state);
    },
    startGroup(state) {
      const group = createResolveGroup(state);
      if (!group || state.game_over || !same(state.decision?.player, state.perspective)) return false;
      const current = seat(state.perspective);
      current.resolveGroup = group; current.yield = null; current.held = null; current.maintain = false;
      stops?.resume(state); publish(); return true;
    },
    beforeAutomaticCommand(command, state) {
      observe(state);
      const current = seat(state.perspective);
      const checkpoint = { ...current, rules: [...current.rules], resolveGroup: structuredClone(current.resolveGroup) };
      if (current.resolveGroup) rememberGroupChoice(current.resolveGroup, state, command);
      return checkpoint;
    },
    start(mode, state, target = {}) {
      if (!state || state.game_over) return;
      const current = seat(state.perspective);
      if (mode === 'next_turn' && (same(state.perspective, state.active_player) || state.stack_size > 0
        || state.stack_objects?.length || current.fullControl)) return;
      current.interruptedStack = false;
      current.held = null; current.maintain = false; current.resolveGroup = null;
      const here = target.key?.startsWith('step:') ? `step:${priorityStepKey(state)}` : `phase:${normalizePhaseStep(state.phase, state.step)}`;
      current.yield = { mode, turn: state.turn_number, active: state.active_player, actor: state.perspective,
        left: (!target.anyPlayer && !same(target.player, state.active_player)) || target.key !== here,
        start: windowKey(state), stack: stackIds(state), ...target };
      stops?.resume(state);
      publish();
    },
    cancelNextTurn(state) {
      const current = seat(state.perspective);
      if (current.yield?.mode !== 'next_turn') return;
      current.yield = null;
      current.maintain = true;
      publish();
    },
    beforeCommand(command, state, { maintain = false } = {}) {
      observe(state);
      const current = seat(state.perspective);
      const checkpoint = { ...current, rules: [...current.rules], resolveGroup: structuredClone(current.resolveGroup) };
      if (current.resolveGroup) rememberGroupChoice(current.resolveGroup, state, command);
      current.held = null;
      current.interruptedStack = false;
      const actionKind = command.action_ref?.kind
        || state.decision?.actions?.find(action => action.index === command.action_index)?.kind;
      if (command.type === 'cancel_decision' || (command.type === 'priority_action' && actionKind !== 'pass_priority')) current.resolveGroup = null;
      if (command.type === 'priority_action' && (actionKind === 'activate_ability'
        || actionKind === 'cast_spell' || actionKind?.startsWith('cast_'))) {
        current.maintain ||= maintain || current.holdNextAction;
        current.holdNextAction = false;
      }
      if (current.yield?.mode === 'responses' && !(command.type === 'priority_action'
        && (command.action_ref?.kind === 'pass_priority' || decisionPassIndex(state) === command.action_index))) current.yield = null;
      publish();
      return checkpoint;
    },
    rollback(checkpoint, state) { if (checkpoint) seats.set(id(state.perspective), checkpoint); publish(); },
    clear(state) {
      const current = seat(state?.perspective);
      current.interruptedStack = false;
      current.coinChoice = null;
      coinChoices.delete(id(state?.perspective));
      writePlayPreference(coinKey, Object.fromEntries(coinChoices), storage);
      current.resolveGroup = null; current.yield = null; current.rules = []; current.groupTriggers = false; current.maintain = false; current.holdNextAction = false;
      current.held = state ? windowKey(state) : null;
      stops?.holdCurrentPriority(state);
      publish();
    },
    holdNextAction(enabled, state) { seat(state?.perspective).holdNextAction = enabled; publish(); },
    // Keeps the next priority window this seat gets, e.g. after paying for a
    // spell with "Pay & hold", so it is not passed over automatically.
    holdNextPriority(state) { seat(state?.perspective).maintain = true; publish(); },
    setStackMode(mode, state) {
      if (!STACK_PRIORITY_MODES.includes(mode)) return;
      const current = seat(state?.perspective);
      current.interruptedStack = false;
      current.stackMode = mode;
      savedModes.set(id(state?.perspective), mode);
      writePlayPreference(modesKey, Object.fromEntries(savedModes), storage);
      current.held = null;
      current.yield = null;
      current.resolveGroup = null;
      stops?.resume(state);
      publish();
    },
    setFullControl(enabled, state) {
      seat(state?.perspective).fullControl = enabled;
      if (enabled) stops?.cancelPriorityWindow();
      publish();
    },
    setGroupTriggers(enabled, state) { seat(state?.perspective).groupTriggers = enabled; publish(); },
    setRule(entry, scope, values, state, untilEndOfTurn = false) {
      const key = abilityKey(entry, scope);
      if (!key) return;
      const current = seat(state.perspective);
      current.held = null;
      stops?.resume(state);
      for (const [field, value] of Object.entries(values)) {
        if (!['yield', 'answer'].includes(field)) continue;
        current.rules = current.rules.filter(rule => rule.key !== key || rule[field] == null);
        current.rules.push({ key, scope, name: entry.name, [field]: value,
          turn: untilEndOfTurn ? state.turn_number : null });
      }
      publish();
    },
    reset() { seats.clear(); lastTurn = null; publish(); },
  };
}
const decisionPassIndex = state => state.decision?.actions?.find(action => action.kind === 'pass_priority')?.index;

// Keep groups adjacent without deciding the relative order of different
// triggers. Unclassified/targeted entries remain independent singleton groups.
export function groupedTriggerOrder(decision, order) {
  if (decision?.choice_kind !== 'trigger_order') return order;
  const options = new Map((decision.options || []).map(option => [option.index, option]));
  const groups = new Map();
  for (const index of order) {
    const key = options.get(index)?.automation_identity || `single:${index}`;
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(index);
  }
  return [...groups.values()].flat();
}
export function moveTriggerGroup(decision, order, position, direction) {
  const grouped = groupedTriggerOrder(decision, order);
  const identities = new Map((decision.options || []).map(option => [option.index, option.automation_identity || `single:${option.index}`]));
  const groups = [];
  for (const index of grouped) {
    if (!groups.length || identities.get(groups.at(-1)[0]) !== identities.get(index)) groups.push([]);
    groups.at(-1).push(index);
  }
  const from = groups.findIndex(group => group.includes(order[position]));
  const to = from + direction;
  if (from < 0 || to < 0 || to >= groups.length) return grouped;
  [groups[from], groups[to]] = [groups[to], groups[from]];
  return groups.flat();
}
// English stop name for a priority-stop key; callers localize it with ui().
export function stopLabel(key) {
  const name = String(key || '').split(':')[1] || '';
  return { Main: 'Main 1', Main2: 'Main 2' }[name] || name.replace(/([a-z])([A-Z])/g, '$1 $2');
}
export function yieldDescription(intent, state, ui = text => text) {
  if (!intent) return '';
  if (intent.mode !== 'until') return ui(YIELD_LABELS[intent.mode]);
  if (intent.anyPlayer) return ui('Yielding until the next end step');
  const player = state?.players?.find(player => same(player.id, intent.player));
  const phase = stopLabel(intent.key);
  return ui('Yielding until {0}’s {1}', { 0: player?.name || ui('the selected player'), 1: ui(phase || 'selected stop') });
}
