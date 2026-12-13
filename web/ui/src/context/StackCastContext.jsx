import { createContext, useCallback, useContext, useMemo, useState } from "react";
import { createPortal } from "react-dom";
import { GameContext } from "./GameContext.shared";
import { castMayNeedTargets } from "@/lib/hand-drag-intent";
import { getVisibleStackObjects } from "@/lib/stack-targets";

const StackCastContext = createContext({});

function pendingSpell(state, actions) {
  const decision = state?.decision;
  if (decision?.source_id == null || decision.kind === "priority") return null;
  const spell = state.stack_objects?.[0];
  if (!spell || spell.ability_kind || state.resolving_stack_object?.id === spell.id
    || ![spell.id, spell.inspect_object_id, spell.target_object_id].some(id =>
      id != null && String(id) === String(decision.source_id))) return null;

  if (decision.kind === "targets") {
    return decision.requirements?.some(req => (req.min_targets ?? 1) > 0) ? spell : null;
  }

  // A spell can already be on the stack while the caster chooses modes, X
  // or optional costs. Keep it pending until the actual requirements are known.
  if (decision.kind !== "number" && decision.kind !== "select_options" && decision.kind !== "modes") return null;
  if (decision.choice_kind === "modes" || decision.kind === "modes") return spell;
  const move = state.zone_transitions?.findLast(event =>
    event.to_zone === "stack" && String(event.new_object_id) === String(spell.inspect_object_id ?? spell.id));
  return move && actions?.some(action => castMayNeedTargets(action)
    && String(action.object_id) === String(move.old_object_id)) ? spell : null;
}

// The engine owns the stack immediately. Only its visual arrival waits for
// the local selections, which may be complete well before the player submits.
export function StackCastProvider({ children }) {
  const state = useContext(GameContext)?.state;
  const decision = state?.decision;
  const [actions, setActions] = useState(null);
  if (decision?.kind === "priority" && actions !== decision.actions) setActions(decision.actions);
  // Preserve both ends of the hand gesture across pointerup. The engine may
  // still be processing the priority action when the button comes up.
  const [released, setReleased] = useState(null);
  if (released && decision !== released.decision && decision?.kind !== "targets") setReleased(null);
  const handAim = released && (decision === released.decision
    || String(decision?.source_id) === String(released.objectId)
    || String(state?.stack_objects?.[0]?.stable_id) === String(released.stableId))
    ? released : null;
  const [ready, setReady] = useState(null);
  const pending = pendingSpell(state, actions);
  // Cost prompts can follow targeting. Keep the entrance for this occurrence
  // through those prompts, even when quick-submit also advances the engine.
  if (ready && ready.id !== state?.stack_objects?.[0]?.id) setReady(null);
  const waiting = pending && ready?.id !== pending.id ? pending : null;
  const completeTargets = useCallback(point => {
    if (waiting) setReady({ id: waiting.id, point });
  }, [waiting]);
  const value = useMemo(() => ({ waiting, ready, completeTargets, handAim, setHandAim: setReleased }),
    [waiting, ready, completeTargets, handAim]);

  return (
    <StackCastContext.Provider value={value}>
      {children}
      {waiting && decision.kind === "targets" && createPortal(
        // Keep the live and committed aiming arrows anchored at the hand
        // without reserving a slot or intercepting clicks over older spells.
        <span aria-hidden="true" data-arrow-anchor="stack" data-object-id={waiting.id}
          style={{ position: "fixed", pointerEvents: "none", left: handAim?.sourcePoint.x ?? "50%",
            top: handAim?.sourcePoint.y ?? "94%" }} />,
        document.body
      )}
    </StackCastContext.Provider>
  );
}

// eslint-disable-next-line react-refresh/only-export-components
export function useStackCast() {
  return useContext(StackCastContext);
}

// eslint-disable-next-line react-refresh/only-export-components
export function usePresentedStackObjects(state) {
  const { waiting } = useStackCast();
  return useMemo(() => {
    const objects = getVisibleStackObjects(state);
    return waiting ? objects.filter(entry => entry !== waiting) : objects;
  }, [state, waiting]);
}
