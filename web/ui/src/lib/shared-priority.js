import { priorityStopMode } from './priority-stops.js';

// Protocol 35. Each bit authorizes one empty-stack window. A phase stop
// covers all its steps. The engine only sees "allowed" or "ask the seat".
export const SHARED_PRIORITY_WINDOWS = [
  ['Upkeep', 'Upkeep'], ['Draw', 'Draw'], ['Main'],
  ['Combat', 'BeginCombat'], ['Combat', 'DeclareAttackers'], ['Combat', 'DeclareBlockers'],
  ['Combat', 'FirstStrikeDamage'], ['Combat', 'CombatDamage'], ['Combat', 'EndCombat'],
  ['Main2'], ['End', 'End'],
];
const STACK_MODES = new Set(['hold', 'pass', 'own', 'current']);
const DECISIONS = new Set(['priority_action', 'select_options', 'select_objects', 'select_counters',
  'select_targets', 'number_choice', 'text_choice', 'mana_payment', 'declare_attackers', 'declare_blockers']);

export function validSharedPolicy(policy) {
  return !!policy && Object.keys(policy).every(key => ['windows', 'stack', 'turn'].includes(key))
    && Array.isArray(policy.windows) && policy.windows.length > 0 && policy.windows.length <= 256
    && policy.windows.every(mask => Number.isInteger(mask) && mask >= 0 && mask < 1 << SHARED_PRIORITY_WINDOWS.length)
    && STACK_MODES.has(policy.stack)
    && (policy.turn === undefined || (Number.isSafeInteger(policy.turn) && policy.turn >= 0 && policy.turn <= 0xffffffff));
}

export function acceptsSharedPolicy(command) {
  return DECISIONS.has(command?.type);
}

export function sharedPriorityPolicy(state, status, stops, enabled) {
  const policies = state?.priority_policies;
  if (!Array.isArray(policies) || !policies.length || state.game_over || state.loop_shortcut
    || !Number.isInteger(state.perspective) || state.perspective < 0 || state.perspective >= policies.length) return null;
  const windows = Array(policies.length).fill(0);
  const hold = { windows, stack: 'hold' };
  const intent = status.yield;
  if (!enabled || status.fullControl || status.maintain || status.resolveGroup || intent?.mode === 'no_play') return hold;
  // Next Turn must remain interruptible between any two empty-stack passes.
  if (intent?.mode === 'next_turn' || status.interruptedStack) return hold;
  // The owner is the only peer who can evaluate a card-specific rule.
  const rules = status.rules.some(rule => rule.yield != null);
  if (intent?.mode === 'stack') {
    return state.stack_objects?.length ? { windows, stack: 'current', turn: state.turn_number } : hold;
  }
  const throughTurn = intent?.mode === 'turn';
  const responses = intent?.mode === 'responses';
  const until = intent?.mode === 'until';
  for (let active = 0; active < windows.length; active++) {
    SHARED_PRIORITY_WINDOWS.forEach(([phase, step], bit) => {
      const keys = [`phase:${phase}`];
      if (step) keys.push(`step:${step}`);
      const pause = until
        ? (intent.anyPlayer || Number(intent.player) === active) && keys.includes(intent.key)
        : !throughTurn && !responses && keys.some(key => priorityStopMode(stops, key, active, state.perspective));
      if (!pause) windows[active] |= 1 << bit;
    });
  }
  // A selected future stop can be reached with something on the stack.
  // Hand that decision back to the client, which knows the target visit.
  const stack = throughTurn ? 'pass' : until || rules ? 'hold' : responses ? 'own'
    : status.stackMode === 'pass' ? 'pass' : 'hold';
  return { windows, stack, ...(intent ? { turn: state.turn_number } : {}) };
}

export function policyChanged(current, next) {
  if (!next) return false;
  if (!current) return next.stack !== 'hold' || next.windows.some(Boolean);
  return current.stack !== next.stack || current.turn !== next.turn
    || next.windows.length !== current.windows.length || next.windows.some((mask, i) => mask !== current.windows[i]);
}

// An attached change is signed with the action. No seat field is accepted:
// the engine derives the owner from the pending decision's controller.
export function withSharedPriority(command, state, policy) {
  if (!policy || !acceptsSharedPolicy(command) || state.decision?.player !== state.perspective
    || !policyChanged(state.priority_policies[state.perspective], policy)) return command;
  return { ...command, priority_policy: policy };
}

// Only send a separate signed control when existing permission needs changing.
// First grants and re-enabling a fully revoked seat ride its next decision.
export function sharedPriorityEdit(state, policy) {
  if (!policy || !state.decision || state.__handPayment) return null;
  const player = state.perspective;
  const current = state.priority_policies[player];
  if (!current || !policyChanged(current, policy)) return null;
  return { type: 'set_priority_policy', player, policy };
}
