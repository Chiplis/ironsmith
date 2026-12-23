import { isPregameDecision } from './opening-hand-actions.js';
import { normalizePhaseStep, normalizeStepKey, currentPriorityPhaseLabel, PHASE_TRACK } from './constants.js';

export const PRIORITY_HOLD_WINDOW_MS = 2000;
// Within the window the visible drain (button fill, stack card shrink) holds
// at its start for the first 10% and at its end for the last 5%. Expiry still
// lands at the full duration. priority-hold-drain in priority-stops.css
// repeats these offsets.
export const PRIORITY_DRAIN_START = 0.10;
export const PRIORITY_DRAIN_END = 0.95;
// Hovering the hold button plays the drain backwards to its start this fast.
export const PRIORITY_REWIND_MS = 300;
// The button and expiry check share the same clock, including time already
// spent responding before a newer action list temporarily blocks input.
export function priorityWindowElapsed(window, now) {
  if (window.startedAt === null) return window.elapsedMs ?? 0;
  return Math.max(0, (window.pausedAt ?? now) - window.startedAt);
}

export const COMBAT_STEPS = ['BeginCombat', 'DeclareAttackers', 'DeclareBlockers', 'FirstStrikeDamage', 'CombatDamage', 'EndCombat'];
export const priorityStepKey = state => state?.combat_damage_step === 'first_strike'
  && normalizeStepKey(state?.step) === 'CombatDamage' ? 'FirstStrikeDamage' : normalizeStepKey(state?.step);
const isLocalPriority = state => state?.decision?.kind === 'priority'
  && Number(state.decision.player) === Number(state.perspective);
const isLocalTurnDecision = state => ['priority', 'attackers', 'blockers'].includes(state?.decision?.kind)
  && Number(state.decision.player) === Number(state.perspective);
const stackKey = state => (state?.stack_objects || []).map(entry => String(entry.id)).join(',');
const priorityKey = state => [state?.turn_number, state?.active_player, state?.phase, state?.step, state?.combat_damage_step,
  state?.decision?.player, stackKey(state)].join('|');

// No one gets priority in the untap step, nor in cleanup unless state-based
// actions or triggers happen there (CR 502.4, 514.3). That one window has
// something on the stack or just resolved, which the stack settings already
// govern, so neither step takes a stop.
export const UNSTOPPABLE_PHASES = Object.freeze(['Untap', 'Cleanup']);
const TURN_STOPS = [
  ['Upkeep'], ['Draw'], ['Main'],
  ...COMBAT_STEPS.map(step => ['Combat', step]),
  ['Main2'], ['End'],
];

export const CAN_ACT_STOP = 'can_act';
const COMBAT_STOPS = { 'step:DeclareAttackers': CAN_ACT_STOP, 'step:DeclareBlockers': CAN_ACT_STOP };
const OWN_TURN_STOPS = { ...COMBAT_STOPS, 'phase:Main': 'always', 'phase:Main2': CAN_ACT_STOP };
const OPPONENT_TURN_STOPS = { ...COMBAT_STOPS, 'phase:Main': CAN_ACT_STOP, 'phase:End': CAN_ACT_STOP };
function defaultStopMode(key, player, perspective = 0) {
  const ownTurn = player == null || Number(player) === Number(perspective);
  return (ownTurn ? OWN_TURN_STOPS : OPPONENT_TURN_STOPS)[key] ?? 'off';
}
export const PRIORITY_STOP_MODES = Object.freeze([CAN_ACT_STOP, 'always', 'off']);
export const PRIORITY_STOP_KEYS = Object.freeze([
  ...PHASE_TRACK.filter(phase => !UNSTOPPABLE_PHASES.includes(phase)).map(phase => `phase:${phase}`),
  ...COMBAT_STEPS.map(step => `step:${step}`),
]);
export const CHECKING_PLAYABLE_ACTIONS = 'checking playable actions';

// Unscoped preferences apply to every turn; a seat override can explicitly be off.
export const playerPriorityStopKey = (key, player) => `player:${player}:${key}`;
export function priorityStopMode(stops, key, player, perspective) {
  const mode = stops[playerPriorityStopKey(key, player)] ?? stops[key] ?? defaultStopMode(key, player, perspective);
  return mode === 'off' ? undefined : mode;
}
export function priorityStopsForPlayer(stops, player, perspective) {
  return Object.fromEntries(PRIORITY_STOP_KEYS.flatMap(key => {
    const mode = priorityStopMode(stops, key, player, perspective);
    return mode ? [[key, mode]] : [];
  }));
}

// An untapped creature without summoning sickness means the advance will stop
// at your own attack declaration. Like the engine's decision, this is a hint
// for the label only: an "always" stop or the declaration itself ends the advance.
export function hasPotentialAttackers(state) {
  if (state?.active_player == null || Number(state.active_player) !== Number(state.perspective)) return false;
  const player = (state.players || []).find(entry => Number(entry?.id) === Number(state.active_player));
  // Battlefield groups split by tapped state; card types are lowercase.
  return (player?.battlefield || []).some(card => (card?.card_types || [])
    .some(type => String(type).toLowerCase() === 'creature') && !card.summoning_sick && !card.tapped);
}

function remainingPriorityStops(state) {
  const phase = normalizePhaseStep(state?.phase, state?.step);
  const step = priorityStepKey(state);
  // Untap comes before every stop and cleanup after them all.
  if (phase === 'Cleanup') return [];
  const current = TURN_STOPS.findIndex(([candidatePhase, candidateStep]) =>
    candidatePhase === phase && (!candidateStep || candidateStep === step));
  return TURN_STOPS.slice(current + 1);
}

// Conditional stops can interrupt before this destination; the button must
// account for those separately rather than promising to reach this stop.
export function nextSelectedPriorityStop(state, stops = {}) {
  stops = Object.fromEntries(Object.entries(priorityStopsForPlayer(stops, state?.active_player, state?.perspective))
    .filter(([, mode]) => mode === 'always'));
  if (hasPotentialAttackers(state)) stops['step:DeclareAttackers'] = 'always';
  const phase = normalizePhaseStep(state?.phase, state?.step);
  return remainingPriorityStops(state).find(([candidatePhase, candidateStep]) =>
    (candidatePhase !== phase && stops[`phase:${candidatePhase}`])
    || (candidateStep && stops[`step:${candidateStep}`])) || null;
}

export function selectedPriorityAdvanceLabel(state, stops, passing, t) {
  if (passing) return t('action.skippingPhase', {
    phase: currentPriorityPhaseLabel(state?.phase, priorityStepKey(state), t),
  });
  const target = nextSelectedPriorityStop(state, stops || {});
  stops = priorityStopsForPlayer(stops || {}, state?.active_player, state?.perspective);
  const phase = normalizePhaseStep(state?.phase, state?.step);
  const remaining = remainingPriorityStops(state);
  const targetIndex = target ? remaining.indexOf(target) : remaining.length;
  const mayStopEarlier = remaining.slice(0, targetIndex).some(([candidatePhase, candidateStep]) =>
    (candidatePhase !== phase && stops[`phase:${candidatePhase}`] === CAN_ACT_STOP)
    || (candidateStep && stops[`step:${candidateStep}`] === CAN_ACT_STOP));
  if (mayStopEarlier) return t('action.continueFromPhase', {
    phase: currentPriorityPhaseLabel(state?.phase, priorityStepKey(state), t),
  });
  stops = Object.fromEntries(Object.entries(stops).filter(([, mode]) => mode === 'always'));
  if (hasPotentialAttackers(state)) stops['step:DeclareAttackers'] = 'always';
  if (target && !stops?.[`phase:${target[0]}`]
    && ['DeclareAttackers', 'DeclareBlockers'].includes(target[1])) {
    return t(`game.step.${target[1]}`);
  }
  const destination = target
    ? target[1] && !stops?.[`phase:${target[0]}`]
      ? t(`game.step.${target[1]}`)
      : t(`game.track.${target[0]}`)
    : t('game.advance.nextTurn');
  return t('action.goToPhase', { phase: destination });
}

// Saved choices override the default modes above. They are remembered per browser.
export const DEFAULT_PRIORITY_STOPS = Object.freeze({});
// Version 2 had no "I can act" mode; its main-phase "always" stops were defaults.
const LEGACY_DEFAULT_STOPS = new Set(['phase:Main', 'phase:Main2']);
export const PRIORITY_STOPS_STORAGE_KEY = 'ironsmith.priorityStops';

export function readStoredPriorityStops(storage = globalThis.localStorage) {
  try {
    const raw = storage?.getItem(PRIORITY_STOPS_STORAGE_KEY);
    if (raw == null) return { ...DEFAULT_PRIORITY_STOPS };
    const saved = JSON.parse(raw);
    // Drops stops saved for steps that no longer take one (Cleanup).
    const validKey = key => /^(player:\d+:)?(phase|step):\w+$/.test(key)
      && PRIORITY_STOP_KEYS.includes(key.replace(/^player:\d+:/, ''));
    if (saved?.version === 3 && saved.stops && typeof saved.stops === 'object') {
      return Object.fromEntries(Object.entries(saved.stops).filter(([key, mode]) =>
        validKey(key) && PRIORITY_STOP_MODES.includes(mode)));
    }
    // Older saves only listed "always" stops; unspecified stops use the defaults.
    const legacy = saved?.version === 2 && saved.stops && typeof saved.stops === 'object'
      ? Object.entries(saved.stops).filter(([, mode]) => mode === 'always').map(([key]) => key)
      : (Array.isArray(saved) ? saved : []);
    return Object.fromEntries(legacy
      .filter(key => typeof key === 'string' && validKey(key) && !LEGACY_DEFAULT_STOPS.has(key))
      .map(key => [key, 'always']));
  } catch {
    return { ...DEFAULT_PRIORITY_STOPS };
  }
}

function storePriorityStops(storage, stops) {
  try {
    storage?.setItem(PRIORITY_STOPS_STORAGE_KEY,
      JSON.stringify({ version: 3, stops: Object.fromEntries(Object.entries(stops)
        .filter(([, mode]) => PRIORITY_STOP_MODES.includes(mode))) }));
  } catch { /* Stops still work for this session without storage. */ }
}

// Local preferences gate normal passes; they never change engine priority or
// submit another player's commands. All automation paths share this controller.
export function createPriorityStops({
  now = () => performance.now(),
  phaseStopsEnabled = false,
  resolveMode = "regular",
  storage = null,
  initialStops = storage ? readStoredPriorityStops(storage) : {},
} = {}) {
  const listeners = new Set();
  let stops = { ...initialStops };
  let window = null;
  let heldKey = null;
  let phaseVisit = '', stepVisit = '', phaseSerial = 0, stepSerial = 0;
  let consumed = new Set();
  // The seat whose pass consumed this visit's stops, and whether another
  // player has since put something on the stack. Once that response leaves
  // the stack, the board has changed and the step's stops apply again.
  let consumedBy = null, respondedTo = false;
  // An unconditional attack stop is satisfied by the declaration itself.
  let attackersDeclaredIn = null;
  let sequence = 0;
  let snapshot = { stops, window };
  const publish = () => {
    snapshot = { stops: { ...stops }, window };
    listeners.forEach(listener => listener());
  };
  const observe = state => {
    if (!state) return;
    const phase = [state.turn_number, state.active_player, normalizePhaseStep(state.phase, state.step)].join('|');
    const step = [phase, priorityStepKey(state)].join('|');
    const combatRestart = priorityStepKey(state) === 'BeginCombat' && phase === phaseVisit
      && stepVisit && !stepVisit.endsWith('|BeginCombat');
    if (phase !== phaseVisit || combatRestart) {
      phaseVisit = phase; phaseSerial++; consumed = new Set(); consumedBy = null; respondedTo = false;
    }
    const stackObjects = state.stack_objects || [];
    if (consumedBy != null && stackObjects.some(entry => entry?.controller != null
      && Number(entry.controller) !== Number(consumedBy))) respondedTo = true;
    if (respondedTo && Number(state.stack_size || 0) === 0 && !stackObjects.length) {
      consumed = new Set(); consumedBy = null; respondedTo = false;
    }
    if (step !== stepVisit) { stepVisit = step; stepSerial++; }
    let changed = false;
    if (window && (!isLocalPriority(state) || window.key !== priorityKey(state) || state.game_over)) {
      window = null; changed = true;
    }
    if (heldKey && (!isLocalPriority(state) || heldKey !== priorityKey(state) || state.game_over)) heldKey = null;
    const timedStop = phaseStopsEnabled && resolveMode !== "all" && !state.game_over && isLocalPriority(state)
      && Number(state.active_player) !== Number(state.perspective)
      && Number(state.stack_size || 0) === 0 && selectedStop(state, state.decision?.can_act ?? false);
    // White keeps spells manual even when abilities are above them.
    const hasSpell = (state.stack_objects || []).some(entry => !entry.ability_kind);
    const timedResolve = (resolveMode === 'off' || (resolveMode === 'safe' && !hasSpell))
      && !state.game_over && isLocalPriority(state) && !state.mana_payment
      && Number(state.stack_size || 0) > 0;
    if (window?.kind === 'stack-resolve' && !timedResolve) {
      window = null; changed = true;
    }
    if (timedResolve && !window && !heldKey) {
      window = { id: ++sequence, kind: 'stack-resolve', key: priorityKey(state), startedAt: null, duration: PRIORITY_HOLD_WINDOW_MS };
      changed = true;
    }
    if (window?.kind === 'phase-stop' && !timedStop) {
      window = null; changed = true;
    }
    if (timedStop && !window && !heldKey) {
      window = { id: ++sequence, kind: 'phase-stop', key: priorityKey(state), startedAt: null, duration: PRIORITY_HOLD_WINDOW_MS };
      changed = true;
    }
    if (changed) publish();
  };
  const candidates = state => [
    [`phase:${normalizePhaseStep(state?.phase, state?.step)}`, `phase:${phaseSerial}`],
    [`step:${priorityStepKey(state)}`, `step:${stepSerial}`],
  ];
  const stopKey = (key, state) => Object.hasOwn(stops, playerPriorityStopKey(key, state?.active_player))
    ? playerPriorityStopKey(key, state.active_player) : key;
  const modeOf = (base, state) => PRIORITY_STOP_KEYS.includes(base)
    && priorityStopMode(stops, base, state?.active_player, state?.perspective);
  // canAct: true/false once known, null while the payment analysis is running.
  // An unknown answer holds rather than risk skipping a response window. Other
  // decisions (attackers, blockers) are required anyway, so only "always" holds them.
  const selectedStop = (state, canAct) => candidates(state)
    .map(([base, visit]) => ({ base, visit, key: stopKey(base, state), mode: modeOf(base, state) }))
    .find(({ key, visit, base, mode }) => mode && !consumed.has(`${key}|${visit}`)
      && !(mode === 'always' && base === 'step:DeclareAttackers' && attackersDeclaredIn === phaseSerial)
      && (mode === 'always' || (state?.decision?.kind === 'priority' && canAct !== false)));
  const stopReason = (state, canAct = state?.decision?.can_act ?? null) => {
    observe(state);
    if (!isLocalTurnDecision(state)) return null;
    if (heldKey) return 'priority held';
    if (window?.kind === 'stack-resolve') return 'timed stack resolve';
    const stop = selectedStop(state, canAct);
    if (!stop) return null;
    return stop.mode === CAN_ACT_STOP && canAct == null
      ? CHECKING_PLAYABLE_ACTIONS : `stop at ${stop.base.split(':').at(-1)}`;
  };
  // Only an "I can act" stop needs the answer; "always" and no stop do not.
  const awaitsCanAct = (state, canAct = state?.decision?.can_act ?? null) =>
    canAct == null && stopReason(state, null) === CHECKING_PLAYABLE_ACTIONS;
  const releaseStops = state => {
    observe(state);
    if (state?.decision?.kind === 'attackers') attackersDeclaredIn = phaseSerial;
    for (const [base, visit] of candidates(state)) {
      const key = stopKey(base, state);
      const mode = modeOf(base, state);
      if (!mode) continue;
      // Conditional step stops apply to priority after the declaration.
      if (mode === CAN_ACT_STOP && (
        (state.decision?.kind === 'attackers' && base === 'step:DeclareAttackers')
        || (state.decision?.kind === 'blockers' && base === 'step:DeclareBlockers')
      )) continue;
      consumed.add(`${key}|${visit}`);
      consumedBy = state?.decision?.player ?? state?.perspective;
    }
  };
  return {
    setResolveMode(mode) {
      resolveMode = mode;
      if (window?.kind === "stack-resolve") { window = null; publish(); }
    },
    setPhaseStopsEnabled(enabled) {
      phaseStopsEnabled = Boolean(enabled);
      if (!phaseStopsEnabled) {
        if (window) { window = null; publish(); }
      }
    },
    subscribe(listener) { listeners.add(listener); return () => listeners.delete(listener); },
    getSnapshot: () => snapshot,
    observe,
    windowFor: state => Boolean(window && isLocalPriority(state) && window.key === priorityKey(state)),
    stopReason,
    awaitsCanAct,
    setStop(key, mode, state, player) {
      observe(state);
      if (!PRIORITY_STOP_MODES.includes(mode)) return;
      const scoped = player == null ? key : playerPriorityStopKey(key, player);
      stops = { ...stops, [scoped]: mode };
      for (const [candidate, visit] of candidates(state)) {
        if (candidate === key) consumed.delete(`${scoped}|${visit}`);
      }
      if (storage) storePriorityStops(storage, stops);
      publish();
    },
    cycleStop(key, state, player) {
      observe(state);
      stops = { ...stops };
      const mode = priorityStopMode(stops, key, player, state?.perspective) ?? 'off';
      const next = { [CAN_ACT_STOP]: 'always', always: 'off', off: CAN_ACT_STOP }[mode] ?? CAN_ACT_STOP;
      const fallback = defaultStopMode(key, player, state?.perspective);
      const inherited = player == null ? fallback : stops[key] ?? fallback;
      const base = key;
      if (player != null) key = playerPriorityStopKey(key, player);
      if (next === inherited) delete stops[key];
      else stops[key] = next;
      if (storage) storePriorityStops(storage, stops);
      // Setting a stop on the current step should take effect immediately.
      for (const [candidate, visit] of candidates(state)) {
        if (candidate === base) consumed.delete(`${key}|${visit}`);
      }
      observe(state);
      publish();
    },
    beforeCommand(command, state) {
      observe(state);
      const checkpoint = { stops: { ...stops }, consumed: new Set(consumed), attackersDeclaredIn, consumedBy, respondedTo };
      if (isLocalTurnDecision(state)) {
        const pass = state.decision?.actions?.find(action => action.kind === 'pass_priority');
        // Passing over a non-empty stack asks for the top object to resolve;
        // priority returns to this same step afterwards, where the stop must
        // still hold. Only an empty-stack pass moves on from the step.
        const stepPass = command.type === 'priority_action' && !isPregameDecision(state.decision)
          && Number(state.stack_size || 0) === 0 && !(state.stack_objects || []).length
          && (command.action_ref?.kind === 'pass_priority' || (pass && command.action_index === pass.index));
        if (command.type === 'declare_attackers' || command.type === 'declare_blockers' || stepPass) releaseStops(state);
        heldKey = null;
        if (window) { window = null; publish(); }
      }
      return checkpoint;
    },
    hold(state) {
      observe(state);
      if (!window || !isLocalPriority(state)) return false;
      heldKey = window.key;
      window = null;
      publish();
      return true;
    },
    holdCurrentPriority(state) {
      observe(state);
      window = null;
      heldKey = isLocalPriority(state) ? priorityKey(state) : null;
      publish();
    },
    resume(state) {
      observe(state);
      heldKey = null;
      if (window) { window = null; publish(); }
    },
    requestPriorityWindow(state) {
      observe(state);
      if (!isLocalPriority(state) || state.game_over || heldKey || window) return;
      window = { id: ++sequence, kind: 'policy-resolve', key: priorityKey(state), startedAt: null, duration: PRIORITY_HOLD_WINDOW_MS };
      publish();
    },
    cancelPriorityWindow() {
      if (window?.kind === 'policy-resolve') { window = null; publish(); }
    },
    deferWindow(id) {
      if (!window || window.id !== id || window.startedAt === null) return;
      window = { ...window, elapsedMs: priorityWindowElapsed(window, now()), startedAt: null };
      publish();
    },
    presentWindow(id) {
      if (!window || window.id !== id || window.presented) return;
      window = { ...window, presented: true };
      publish();
    },
    armWindow(id) {
      if (!window || window.id !== id || window.startedAt !== null || window.pausedAt != null) return;
      window = { ...window, startedAt: now() - (window.elapsedMs ?? 0) };
      publish();
    },
    pauseWindow(id) {
      if (!window || window.id !== id || window.pausedAt != null) return;
      window = { ...window, pausedAt: now() };
      publish();
    },
    // Pauses the window and restarts its clock from zero; the drain plays
    // back from `rewind.from` to the start over PRIORITY_REWIND_MS.
    rewindWindow(id) {
      if (!window || window.id !== id) return;
      const at = now();
      const from = Math.min(window.duration, priorityWindowElapsed(window, at));
      window = { ...window, elapsedMs: 0, startedAt: window.startedAt === null ? null : at, pausedAt: at,
        rewind: from > 0 ? { from, at } : window.rewind };
      publish();
    },
    resumeWindow(id) {
      if (!window || window.id !== id || window.pausedAt == null) return;
      // A rewind still playing finishes before the clock moves again.
      const rewindEnd = window.rewind ? window.rewind.at + PRIORITY_REWIND_MS : -Infinity;
      window = { ...window,
        startedAt: window.startedAt === null ? null : Math.max(window.startedAt + now() - window.pausedAt, rewindEnd),
        pausedAt: null,
      };
      publish();
    },
    expire(id, state) {
      observe(state);
      if (!window || window.id !== id || !isLocalPriority(state)
        || window.pausedAt != null || window.startedAt === null || priorityWindowElapsed(window, now()) < window.duration) return false;
      if (['stack-resolve', 'policy-resolve'].includes(window.kind) && state.viewed_cards
        && !state.viewed_cards.inspector_only && !state.viewed_cards.inspectorOnly) return false;
      heldKey = window.key;
      window = null;
      publish();
      return true;
    },
    rollbackAction(checkpoint, state) {
      if (checkpoint) {
        stops = checkpoint.stops; consumed = checkpoint.consumed; attackersDeclaredIn = checkpoint.attackersDeclaredIn;
        consumedBy = checkpoint.consumedBy ?? null; respondedTo = checkpoint.respondedTo ?? false;
      }
      window = null;
      heldKey = isLocalPriority(state) ? priorityKey(state) : null;
      publish();
    },
    cancelAction() { if (window) { window = null; publish(); } },
    reset() {
      window = null; heldKey = null; phaseVisit = ''; stepVisit = ''; consumed = new Set();
      consumedBy = null; respondedTo = false;
      attackersDeclaredIn = null; publish();
    },
  };
}

const SHORT_STEP_KEYS = Object.freeze({
  BeginCombat: 'game.track.Combat',
  DeclareAttackers: 'game.advance.attackers',
  DeclareBlockers: 'game.advance.blockers',
  FirstStrikeDamage: 'game.advance.damage',
  CombatDamage: 'game.advance.damage',
});
const SHORT_STEP_FALLBACKS = Object.freeze({
  'game.track.Combat': 'Combat', 'game.advance.attackers': 'Attackers',
  'game.advance.blockers': 'Blockers', 'game.advance.damage': 'Damage',
  'game.track.Upkeep': 'Upkeep', 'game.track.Draw': 'Draw', 'game.track.Main': 'Main I',
  'game.track.Main2': 'Main II', 'game.track.End': 'End', 'game.track.Cleanup': 'Cleanup',
});
function shortStepLabel(phase, step, t) {
  const key = (step && SHORT_STEP_KEYS[step]) || (step ? `game.step.${step}` : `game.track.${phase}`);
  const text = t ? t(key) : null;
  return text && text !== key ? text : (SHORT_STEP_FALLBACKS[key] || step || phase);
}

/**
 * The pass button's "current → next" caption: the step priority sits in now,
 * and the earliest later step this turn where it can come back to you (an
 * "always" or "I can act" stop, or your own attack declaration). Past the
 * last such stop a pass runs into the next turn.
 */
export function passPhaseFlow(state, stops = {}, t = null) {
  const phase = normalizePhaseStep(state?.phase, state?.step);
  if (!phase) return null;
  const step = priorityStepKey(state);
  const from = shortStepLabel(phase, phase === 'Combat' ? step : null, t);
  const selected = priorityStopsForPlayer(stops || {}, state?.active_player, state?.perspective);
  if (hasPotentialAttackers(state)) selected['step:DeclareAttackers'] ??= 'always';
  const target = remainingPriorityStops(state).find(([candidatePhase, candidateStep]) =>
    (candidatePhase !== phase && selected[`phase:${candidatePhase}`])
    || (candidateStep && selected[`step:${candidateStep}`]));
  if (!target) {
    const next = t ? t('game.advance.nextTurn') : null;
    return { from, to: next && next !== 'game.advance.nextTurn' ? next : 'Next Turn', nextTurn: true };
  }
  const [targetPhase, targetStep] = target;
  const byPhase = selected[`phase:${targetPhase}`] && targetPhase !== phase;
  return { from, to: shortStepLabel(targetPhase, byPhase ? null : targetStep, t), nextTurn: false };
}

/**
 * Every label passPhaseFlow can show, so the pass button can be as wide as
 * the widest one and keep its size from phase to phase.
 */
export function passPhaseFlowLabels(t = null) {
  const steps = [
    ...['Upkeep', 'Draw', 'Main'].map(phase => [phase, null]),
    ...COMBAT_STEPS.map(step => ['Combat', step]),
    ['Main2', null], ['End', null], ['Cleanup', null],
  ];
  const labels = [...new Set(steps.map(([phase, step]) => shortStepLabel(phase, step, t)))];
  const next = t ? t('game.advance.nextTurn') : null;
  return {
    from: labels,
    to: [...labels, next && next !== 'game.advance.nextTurn' ? next : 'Next Turn'],
  };
}
