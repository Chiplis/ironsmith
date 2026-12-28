import { isPregameDecision } from './opening-hand-actions.js';

export const HAND_ACTIVATE_SELECTED_EVENT = 'ironsmith:activate-selected-hand-card';
const playKinds = new Set(['cast_spell', 'play_land', 'special_action']);
const activateKinds = new Set(['activate_ability', 'activate_mana_ability']);

// A spell the finished analysis found no payment for leaves the hand's menu. A
// special action (suspend, foretell, plot) stays: it can be started without the
// mana, and its payment prompt cancelled. An abandoned search is unknown, not
// unaffordable, so its card stays too.
export function isOfferedHandAction(decision, action) {
  return decision?.analysis_complete !== true || action.payment_proven !== false
    || action.payment_unknown === true || action.kind === 'special_action';
}

export function handCardPriorityActions(decision, objectId) {
  if (decision?.kind !== 'priority' || objectId == null) return [];
  return (decision.actions || []).filter(action => String(action.object_id) === String(objectId)
    && (playKinds.has(action.kind) || activateKinds.has(action.kind))
    && isOfferedHandAction(decision, action));
}

const pseudoHandZones = ['library_cards', 'graveyard_cards', 'exile_cards', 'command_cards', 'ante_cards'];

// The hand also shows cards that can be played from another zone, from any
// player's zone; one of those is selectable exactly like a hand card.
function pseudoHandCard(state, selectedId) {
  if (selectedId == null || !handCardPriorityActions(state?.decision, selectedId).length) return null;
  for (const player of state?.players || []) {
    for (const zone of pseudoHandZones) {
      const card = (player?.[zone] || []).find(card => String(card.id) === String(selectedId));
      if (card) return card;
    }
  }
  return null;
}

export function handPriorityAction(state, open, selectedId) {
  const decision = state?.decision;
  const active = open && decision?.kind === 'priority' && !isPregameDecision(decision)
    && Number(decision.player) === Number(state.perspective);
  const player = state?.players?.find(player => Number(player.id) === Number(state.perspective));
  const card = player?.hand_cards?.find(card => String(card.id) === String(selectedId))
    || (active ? pseudoHandCard(state, selectedId) : null);
  const actions = active && card ? handCardPriorityActions(decision, card.id) : [];
  const play = actions.some(action => playKinds.has(action.kind));
  const activate = actions.some(action => activateKinds.has(action.kind));
  return { active, card, actions, label: play && activate ? 'Play/Activate' : play ? 'Play' : activate ? 'Activate'
    : !card ? 'Select a hand card' : decision?.analysis_complete === false ? 'Checking actions…' : 'No available action' };
}

export function activateSelectedHandCard(objectId) {
  window.dispatchEvent(new CustomEvent(HAND_ACTIVATE_SELECTED_EVENT, { detail: { objectId } }));
}
