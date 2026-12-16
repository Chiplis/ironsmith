import { isObjectSelectionValid } from "./object-selection-validation.js";
import { isDistributionDecision } from './decision-semantics.js';
import { initialCounterDraft, parseCounterAllocationChoice } from './counter-choice.js';
import { improvePayment } from './payment-analysis.js';
import { priorityCommandForAction } from './sync-commands.js';

// Solve the option point budget rather than assuming every mode costs one.
// A greedy selection can strand a required choice even when a solution exists.
export function defaultOptionSelection(decision) {
  const options = (decision.options || []).filter(option => option.legal !== false);
  const distribution = isDistributionDecision(decision);
  if (distribution && options.length === 0) return [];
  const min = distribution ? decision.max : decision.min;
  const max = decision.max;
  if (min === 0) return [];
  const reachable = new Map([[0, []]]);
  for (const option of options) {
    const cost = option.point_cost ?? 1;
    if (cost <= 0) continue;
    const limit = option.repeatable ? Math.min(option.max_count ?? max, Math.floor(max / cost)) : Math.min(option.max_count ?? 1, 1);
    for (const [total, selected] of [...reachable]) {
      for (let count = 1; count <= limit && total + count * cost <= max; count++) {
        const next = total + count * cost;
        if (!reachable.has(next)) reachable.set(next, [...selected, ...Array(count).fill(option.index)]);
        if (next >= min) return reachable.get(next);
      }
    }
  }
  return null;
}

export async function buildOpponentDecisionCommand(state, game, { automated = false } = {}) {
  const decision = state?.decision;
  if (!decision || (!automated && Number(decision.player) === Number(state.perspective))) return null;
  if (state.duel_ai_seat != null) {
    if (Number(decision.player) !== Number(state.duel_ai_seat)) return null;
    try {
      const command = await game.getDuelAiCommand();
      if (command) return command;
    } catch (error) {
      // A model can decline an unsupported prompt. Use the same legal
      // selection helpers as a local automated seat for that choice only.
      console.warn("[IronSmith] Using a legal fallback", decision.kind, error);
    }
  }
  if (['select_objects', 'targets', 'attackers', 'blockers'].includes(decision.kind) && game?.getDefaultSelectionCommand) {
    return game.getDefaultSelectionCommand();
  }
  switch (decision.kind) {
    case 'priority': {
      const actions = (decision.actions || []).filter(action => action.legal !== false);
      const action = actions.find(action => ['keep_opening_hand', 'continue_pregame', 'begin_game'].includes(action.action_ref?.kind))
        || actions.find(action => action.kind === 'pass_priority' || action.action_ref?.kind === 'pass_priority')
        || actions[0];
      return action ? priorityCommandForAction(action) : null;
    }
    case 'select_options': {
      const indices = defaultOptionSelection(decision);
      return indices && { type: 'select_options', option_indices: indices };
    }
    case 'select_objects': {
      if (decision.selection_alternatives?.length) {
        for (const rule of decision.selection_alternatives) {
          const ids = rule.candidate_indices.map(index => decision.candidates[index])
            .filter(card => card && card.legal !== false).slice(0, rule.min).map(card => card.id);
          if (isObjectSelectionValid(decision, ids)) return { type: 'select_objects', object_ids: ids };
        }
        return null;
      }
      const legal = (decision.candidates || []).filter(card => card.legal !== false);
      const count = decision.allow_partial_completion ? Math.min(decision.min, legal.length) : decision.min;
      if (legal.length < count) return null;
      return { type: 'select_objects', object_ids: legal.slice(0, count).map(card => card.id) };
    }
    case 'select_counters':
      return parseCounterAllocationChoice(decision, initialCounterDraft(decision))?.command || null;
    case 'targets': {
      const targets = [];
      for (const requirement of decision.requirements || []) {
        if (requirement.legal_targets.length < requirement.min_targets) return null;
        targets.push(...requirement.legal_targets.slice(0, requirement.min_targets).map(target =>
          target.kind === 'player' ? { kind: 'player', player: target.player } : { kind: 'object', object: target.object }));
      }
      return { type: 'select_targets', targets };
    }
    case 'number': return { type: 'number_choice', value: decision.min };
    case 'text_input': {
      let value = String(decision.value || '').trim();
      if (decision.require_known_value) {
        if (!value || !await game.isLegalCardNameChoice(value)) {
          value = await game.getSuggestedCardNameChoice();
        }
      } else value ||= 'Creature';
      return value ? { type: 'text_choice', value } : null;
    }
    case 'mana_payment': {
      if (state.mana_payment?.can_confirm) return {
        type: 'mana_payment', response: { action: 'confirm', plan_id: decision.plan_id, request_hash: decision.request_hash },
      };
      const command = await improvePayment({ game, token: `opponent:${decision.request_hash}`, isCurrent: () => true });
      return command || { type: 'cancel_decision' };
    }
    default: return null;
  }
}
