import { findPriorityActionForCommand } from './sync-commands.js';
import { improvePayment } from './payment-analysis.js';

// Announcing an ability from hand opens its source to every peer. Keep the
// actual match at priority until the player accepts the mana proposal.
export function handActivation(state, command) {
  if (command?.type !== 'priority_action' || state?.decision?.kind !== 'priority'
      || state.decision.player !== state.perspective) return null;
  const ref = command.action_ref ?? findPriorityActionForCommand(state.decision, command)?.action_ref;
  if (ref?.kind !== 'activate_ability') return null;
  const hand = state.players.find(player => player.id === state.perspective)?.hand_cards;
  return hand?.some(card => String(card.id) === String(ref.source))
    ? { type: 'priority_action', action_ref: ref } : null;
}

function matchesActivation(state, activation) {
  return state?.decision?.kind === 'mana_payment' && !state.__handPayment && state.mana_payment
    && state.decision.player === state.perspective
    && String(state.decision.source_id) === String(activation.action_ref.source);
}

// Rebuild from priority for each edit. Replan replaces the full preferences,
// so no long-lived branch or speculative game state survives a resync.
async function withProposal(game, activation, replan, read) {
  const branch = await game.forkRuntimeBranch();
  try {
    let next = await branch.dispatch(activation);
    if (!matchesActivation(next, activation)) return null;
    if (replan) next = await branch.dispatch(replan);
    if (!matchesActivation(next, activation)) throw new Error('Hand payment changed');
    return await read(branch, next);
  } finally {
    await branch.release();
  }
}

export function previewHandPayment(game, base, activation, replan = null) {
  return withProposal(game, activation, replan, async (branch, { decision, mana_payment: payment }) => {
    if (payment.activation_options_complete === false) {
      try {
        const request = await branch.exportManaPaymentOptionsRequest(payment.request_hash, payment.plan_id);
        const options = await branch.getPaymentActivationOptions(request);
        payment = { ...payment, ...options, activation_options_complete: true };
      } catch {
        payment = { ...payment, activation_options_complete: true, activation_options_error: true };
      }
    }
    // Never project the speculative disclosure, events or zone changes.
    return { ...base, decision, mana_payment: { ...payment, private_hand_activation: true },
      cancelable: true, __handPayment: { base, activation, replan } };
  });
}

export function rankHandPayment(game, { activation, replan }, token, isCurrent) {
  return withProposal(game, activation, replan, branch => improvePayment({
    // The main worker's ranking replica is still at priority.
    game: { beginPaymentAnalysis: branch.beginPaymentAnalysis, stepPaymentAnalysis: branch.stepPaymentAnalysis },
    token, isCurrent,
  }));
}

export function reviewedPayment(state, command) {
  return state?.mana_payment?.can_confirm === true
    && String(state.mana_payment.plan_id) === String(command.response.plan_id)
    && String(state.mana_payment.request_hash) === String(command.response.request_hash);
}

// Once Pay is clicked the activation follows the normal signed protocol.
// Stop at the real prompt if replay did not reproduce the reviewed plan.
export async function finishHandPayment(state, { activation, replan }, confirm, send) {
  if (!matchesActivation(state, activation)) return state;
  if (replan) state = await send(replan, state);
  if (!matchesActivation(state, activation) || !reviewedPayment(state, confirm)) return state;
  return send(confirm, state);
}
