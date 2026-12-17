import { samePlayerId } from "./player-display.js";
import { priorityCommandForAction } from "./sync-commands.js";

export const FOLLOW_ACTIVE_PLAYER_STORAGE_KEY = "ironsmith.followActivePlayer";

export function readFollowActivePlayer(storage = globalThis.localStorage) {
  try { return storage?.getItem(FOLLOW_ACTIVE_PLAYER_STORAGE_KEY) !== "false"; }
  catch { return true; }
}

export function storeFollowActivePlayer(enabled, storage = globalThis.localStorage) {
  try { storage?.setItem(FOLLOW_ACTIVE_PLAYER_STORAGE_KEY, String(Boolean(enabled))); }
  catch { /* The toggle still works for this session. */ }
}

const PREGAME_ACTION_KINDS = new Set([
  "keep_opening_hand", "take_mulligan", "use_pregame_action", "continue_pregame", "begin_game",
]);

function isPregameDecision(decision) {
  return (decision?.actions || []).some(action =>
    PREGAME_ACTION_KINDS.has(action?.kind) || PREGAME_ACTION_KINDS.has(action?.action_ref?.kind));
}

// An opening-action step with only Continue/Begin has no choice to make.
// Mulligans and card actions must still be presented to their owner.
export function emptyPregameAction(state) {
  if (state?.game_over || state?.decision?.kind !== "priority") return null;
  const actions = (state.decision.actions || []).filter(action => action.legal !== false);
  if (actions.length !== 1) return null;
  const action = actions[0];
  const kind = action.action_ref?.kind ?? action.kind;
  return kind === "continue_pregame" || kind === "begin_game" ? action : null;
}

// Multiplayer may only advance the local seat. Local hotseat callers supply
// the deciding player's perspective so every empty opening step can settle.
export function emptyPregameCommand(state) {
  if (state?.loop_shortcut || state?.decision?.player == null
    || !samePlayerId(state.decision.player, state.perspective)) return null;
  const action = emptyPregameAction(state);
  return action ? priorityCommandForAction(action) : null;
}

// Pregame belongs to each deciding seat even when turn-following is disabled.
// Keep following its nested choices until normal priority starts, then restore
// the starting seat once and leave subsequent seat selection alone.
export function createPregameFollower() {
  let pending = false;
  return state => {
    if (!state || state.game_over) { pending = false; return null; }
    const decision = state.decision;
    if (isPregameDecision(decision)) pending = true;
    if (!pending || !decision || emptyPregameAction(state)) return null;
    let player = decision.player;
    if (decision.kind === "priority" && !isPregameDecision(decision)) {
      player = state.active_player;
      pending = false;
    }
    if (player == null || samePlayerId(player, state.perspective)) return null;
    const target = Number(player);
    return Number.isInteger(target) && target >= 0 ? target : null;
  };
}

// Hotseat play for local games: the human sits in whichever seat has to act.
// The view follows the active player's priority (so ending a turn hands the
// table to the next player) and any non-priority choice of another seat, such
// as declaring blockers. The non-active player's plain priority passes stay
// automatic, otherwise every step would bounce the view between seats.
// Goldfished seats (`automated`) answer for themselves, and a blocker
// declaration with no legal blocker has no choice to hand over.
export function hotseatFollowTarget(state, automated = null) {
  const decision = state?.decision;
  if (!decision || state.game_over || decision.player == null) return null;
  if (samePlayerId(decision.player, state.perspective)) return null;
  if (isAutomatedSeat(automated, decision.player, state.duel_ai_seat)) return null;
  if (decision.kind === "blockers" && hasNoLegalBlockers(decision)) return null;
  if (decision.kind === "priority") {
    if (!samePlayerId(decision.player, state.active_player) || isPregameDecision(decision)) return null;
  } else if (decision.kind === "mana_payment") {
    return null;
  }
  const player = Number(decision.player);
  return Number.isInteger(player) && player >= 0 ? player : null;
}

export function isAutomatedSeat(automated, player, duelAiSeat = null) {
  // A local duel overrides saved Goldfish preferences for this game alone.
  if (duelAiSeat != null) return player != null && samePlayerId(duelAiSeat, player);
  return Boolean(automated && player != null && [...automated].some(seat => samePlayerId(seat, player)));
}

export function hasNoLegalBlockers(decision) {
  return Array.isArray(decision?.blocker_options)
    && decision.blocker_options.every(option => Array.isArray(option.valid_blockers) && option.valid_blockers.length === 0);
}

// "off": the seat passes and answers its own choices (blue).
// "on": the human plays it too; stops and priority hand the table over (orange).
// "ai": a local duel AI takes over the seat (robot).
export function seatControlMode(state, automatedSeats, playerId) {
  if (state?.duel_ai_seat != null && samePlayerId(state.duel_ai_seat, playerId)) return "ai";
  return automatedSeats?.has(Number(playerId)) ? "off" : "on";
}
