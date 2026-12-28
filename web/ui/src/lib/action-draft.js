// Announcing an action is private until it is complete, payment included.
// Its steps run on the visible engine only; the match, its clocks and every
// peer stay at the priority decision it started from. Completing the action
// takes the draft back and hands its steps over to be submitted for real.
const DRAFTED_ACTIONS = new Set(['cast_spell', 'cast_exiled_card_face_down', 'activate_ability',
  'activate_mana_ability', 'turn_face_up', 'special_action']);

export const isDraftedAction = command => command?.type === 'priority_action'
  && DRAFTED_ACTIONS.has(command.action_ref?.kind);

export function startsActionDraft(state, command) {
  return isDraftedAction(command) && state?.decision?.kind === 'priority'
    && Number(state.decision.player) === Number(state.perspective);
}

// The engine stops offering cancellation once a step has shown the player
// something new (a drawn card, a coin flip). Such a step has to be final.
export function actionDraftIsOpen(state) {
  return Boolean(state?.decision) && !state.game_over && state.cancelable === true
    && state.decision.kind !== 'priority'
    && Number(state.decision.player) === Number(state.perspective);
}

const isReplan = command => command?.type === 'mana_payment' && command.response?.action === 'replan';

/**
 * game()               the visible engine
 * apply(command, pre)  dispatches on it without publishing, returning the state
 * needsPeers(command, state)  whether a command about to run, or the state it
 *                      produced, depends on material only other seats can supply
 * Callers serialize every method with the visible engine's other writers.
 */
export function createActionDraft({ game, apply, needsPeers }) {
  let draft = null;
  const tag = state => {
    const next = { ...state, __actionDraft: { base: draft.base } };
    game().adoptSnapshotVersion?.(next, state);
    return next;
  };
  const open = async () => {
    draft.handle = await game().createRuntimeSavepoint();
    await game().setActionDraftMode('active');
  };
  // Restoring also returns the engine to its undrafted mode.
  const lift = async () => {
    if (draft?.handle == null) return null;
    const { handle } = draft;
    draft.handle = null;
    return game().restoreRuntimeSavepoint(handle);
  };
  const run = async (command, before) => {
    if (await needsPeers(command, null)) return { final: true };
    const state = await apply(command, before);
    return { state, final: !actionDraftIsOpen(state) || await needsPeers(null, state) };
  };
  const replay = async base => {
    if (!startsActionDraft(base, draft.steps[0]?.command)) return null;
    draft.base = base;
    await open();
    let state = base;
    for (const step of draft.steps) {
      const result = await run(step.command, state);
      if (result.final) return null;
      state = result.state;
    }
    return tag(state);
  };
  const resume = async base => {
    if (!draft) return { state: base };
    let state = null;
    try { state = await replay(base); } catch { /* The draft no longer applies. */ }
    if (state) return { state };
    const restored = await lift();
    draft = null;
    return { state: restored ?? base, dropped: true };
  };
  return {
    active: () => draft !== null,
    lift,
    // After lift(), or after the visible engine was replaced, run the steps
    // again on what is there now. A draft that no longer applies is dropped.
    resume,
    async replaced() {
      if (draft?.handle == null) return;
      const { handle } = draft;
      draft.handle = null;
      await game().releaseRuntimeSavepoint(handle);
    },
    async cancel() {
      const restored = await lift();
      const base = draft?.base;
      draft = null;
      return restored ?? base;
    },
    // null: not an action to draft. { state }: still open. { steps }: complete,
    // taken back, and ready to submit in this order.
    async take(command, label) {
      const game_ = game();
      const before = await game_.uiState();
      const starting = !draft;
      if (starting) {
        if (!startsActionDraft(before, command)) return null;
        draft = { base: before, handle: null, steps: [] };
      }
      try {
        if (starting) await open();
        const { state, final } = await run(command, before);
        // A replan carries the full preferences, so only the last one matters.
        const steps = isReplan(command) && isReplan(draft.steps.at(-1)?.command)
          ? draft.steps.slice(0, -1) : draft.steps.slice();
        steps.push({ command, label });
        draft.steps = steps;
        if (!final) return { state: tag(state) };
        await lift();
        draft = null;
        return { steps };
      } catch (error) {
        // Return to the last good step, or to priority if the first one failed.
        const base = await lift();
        if (starting) draft = null;
        else if (base) await resume(base);
        throw error;
      }
    },
  };
}
