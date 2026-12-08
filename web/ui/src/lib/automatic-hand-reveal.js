// Only the engine's forced whole-hand disclosure may bypass manual selection.
// Sending the ordinary command preserves multiplayer openings and verification.
export function automaticHandRevealCommand(state) {
  const decision = state?.decision;
  if (state?.game_over || decision?.kind !== 'select_objects'
      || decision.automatic_public_reveal !== true
      || decision.reveal_policy !== 'public'
      || state?.perspective == null || decision.player == null
      || String(decision.player) !== String(state.perspective)
      || decision.allow_partial_completion) return null;
  const candidates = decision.candidates || [];
  if (!candidates.length || decision.min !== candidates.length
      || decision.max !== candidates.length
      || candidates.some(card => card.legal === false
        || (card.reveal_policy != null && card.reveal_policy !== 'public'))) return null;
  const ids = candidates.map(card => Number(card.id));
  if (ids.some(id => !Number.isSafeInteger(id) || id <= 0)
      || new Set(ids).size !== ids.length) return null;
  return { type: 'select_objects', object_ids: ids };
}

// A batched Verified-mode consultation ("reveal cards until ..."): the
// library owner reveals the run its own engine suggests. The suggestion never
// passes the stopping point given what this client knows, and every peer
// re-checks the answer, so sending it unprompted is safe.
export function verifiedConsultRevealCommand(state) {
  const decision = state?.decision;
  const hint = state?.verified_consult;
  if (state?.game_over || decision?.kind !== 'select_objects'
      || hint?.step !== 'reveal_prefix'
      || decision.reveal_policy !== 'public'
      || state?.perspective == null || decision.player == null
      || String(decision.player) !== String(state.perspective)) return null;
  const candidates = decision.candidates || [];
  const count = Number(hint.suggested_count);
  if (!Number.isSafeInteger(count) || count < 1 || count > candidates.length
      || count < Number(decision.min ?? 1)
      || (decision.max != null && count > Number(decision.max))) return null;
  const ids = candidates.slice(0, count).map(card => Number(card.id));
  if (ids.some(id => !Number.isSafeInteger(id) || id <= 0)
      || new Set(ids).size !== ids.length) return null;
  return { type: 'select_objects', object_ids: ids };
}

// The peek offer of a batched Verified-mode consultation. Accepting costs at
// most a few hundred milliseconds on a short reveal and saves seconds on a
// long one, and the answer depends on nothing private, so the library owner's
// client always accepts without asking.
export function verifiedConsultPeekCommand(state) {
  const decision = state?.decision;
  if (state?.game_over || decision?.kind !== 'select_options'
      || state?.verified_consult?.step !== 'peek_offer'
      || state?.perspective == null || decision.player == null
      || String(decision.player) !== String(state.perspective)) return null;
  const yes = (decision.options || []).find(option => option.index === 1 && option.legal !== false);
  return yes ? { type: 'select_options', option_indices: [1] } : null;
}

// An optional owner reveal every peer asks only because the owner's cards are
// private (closed decklists: Miracle, hand-event casts, Splice). When the
// owner's engine knows no candidate could qualify, the only useful answer is
// "reveal nothing", so the owner client sends it without asking. Every peer
// asks the same question either way; only the owner's answer is quicker.
export function privateGateDeclineCommand(state) {
  const decision = state?.decision;
  if (state?.game_over || decision?.kind !== 'select_objects'
      || decision.reveal_policy !== 'public'
      || state?.perspective == null || decision.player == null
      || String(decision.player) !== String(state.perspective)
      || Number(decision.min ?? 0) !== 0) return null;
  const candidates = decision.candidates || [];
  const gated = decision.private_gate != null
    && Array.isArray(decision.private_gate_qualifying)
    && decision.private_gate_qualifying.length === 0;
  // A Splice offer whose owner holds no splice card lists nothing here.
  const empty = candidates.length === 0;
  return gated || empty ? { type: 'select_objects', object_ids: [] } : null;
}
