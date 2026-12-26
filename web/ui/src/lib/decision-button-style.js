import { getPlayerAccent, playerAccentVars } from "./player-colors.js";

export function decisionButtonPlayerId(state, decision = state?.decision) {
  return (
    state?.active_player
    ?? decision?.player
    ?? state?.priority_player
    ?? state?.perspective
    ?? null
  );
}

export function getDecisionButtonAccent(state, decision = state?.decision, playerAccentOverrides) {
  return getPlayerAccent(
    state?.players,
    decisionButtonPlayerId(state, decision),
    state?.perspective,
    playerAccentOverrides,
  );
}

export function decisionButtonAccentVars(state, decision = state?.decision, playerAccentOverrides) {
  const accent = getDecisionButtonAccent(state, decision, playerAccentOverrides);
  return {
    ...playerAccentVars(accent),
    "--decision-main-accent": accent.hex,
    "--decision-main-rgb": accent.rgb,
    "--panel-accent": accent.hex,
  };
}

export function useDecisionButtonAccent(state, decision = state?.decision, playerAccentOverrides) {
  return {
    style: decisionButtonAccentVars(state, decision, playerAccentOverrides),
    isLocal: isLocalDecisionButton(state, decision),
  };
}

export function isLocalDecisionButton(state, decision = state?.decision) {
  const perspective = Number(state?.perspective);
  if (!Number.isFinite(perspective)) return false;

  const decisionPlayer = Number(decision?.player);
  if (Number.isFinite(decisionPlayer) && decisionPlayer === perspective) return true;
  if (Number.isFinite(decisionPlayer)) return false;

  const priorityPlayer = Number(state?.priority_player);
  return Number.isFinite(priorityPlayer) && priorityPlayer === perspective;
}
