/* eslint-disable react-refresh/only-export-components */
import { startTransition, createContext, useLayoutEffect, useContext, useEffect, useState, useCallback, useMemo, useRef, useSyncExternalStore } from "react";
import { castHoverTargetAtPoint } from "@/lib/hand-drag-intent";

import { StackCastProvider } from "./StackCastContext";
import { createFrameStore } from "@/lib/frame-store";
import { castNavigationKeyAllowed, nextPlacementCell } from "@/lib/cast-keyboard-navigation";
import { HAND_KEYBOARD_CAST_EVENT } from "@/lib/hand-cast-keyboard";
import { battlefieldPlacementCard, battlefieldPlacementForDrag } from "@/lib/battlefield-layout";
import { primeBackFace } from "@/lib/card-back-faces";
import { arenaBattlefieldRegion } from "@/lib/battlefield-scene-layout";

const DragFrameContext = createContext(null);
const PublishDragFrameContext = createContext(null);

// Only the active source publishes its prepared face. Keep pointer motion
// independent of card preparation and scope the face to this table.
function DragFrameProvider({ children }) {
  const [frame, setFrame] = useState(null);
  return <PublishDragFrameContext.Provider value={setFrame}>
    <DragFrameContext.Provider value={frame}>{children}</DragFrameContext.Provider>
  </PublishDragFrameContext.Provider>;
}

export function useDragFrameSource(objectId, { card, imageUrl, pending, faceIndex }) {
  const publish = useContext(PublishDragFrameContext);
  useLayoutEffect(() => {
    if (!publish || objectId == null) return;
    const frame = { objectId, props: { card, imageUrl, pending, faceIndex } };
    publish(frame);
    return () => publish(current => current === frame ? null : current);
  }, [publish, objectId, card, imageUrl, pending, faceIndex]);
}

export function useDragFrame(objectId) {
  const frame = useContext(DragFrameContext);
  return frame && String(frame.objectId) === String(objectId) ? frame.props : null;
}

const DragMotionContext = createContext(null);
const CastHoverContext = createContext(null);
const CastTargetContext = createContext(null);
const DragStateContext = createContext(undefined);
const DragActionsContext = createContext(undefined);
const PlacementSlotsContext = createContext(undefined);
const PlacementActionsContext = createContext(undefined);
const ReservedPlacementsContext = createContext(null);
const PendingPlacementContext = createContext(undefined);

function placementKeys(card) {
  const keys = [];
  for (const stableId of card?.member_stable_ids || []) {
    if (stableId != null) keys.push(`stable:${stableId}`);
  }
  if (card?.stable_id != null) keys.push(`stable:${card.stable_id}`);
  if (card?.id != null) keys.push(`object:${card.id}`);
  if (keys.length === 0 && card?.name) keys.push(`name:${card.name}`);
  return Array.from(new Set(keys));
}

export function DragProvider({ children }) {
  const [dragState, setSession] = useState(null);
  const [motion] = useState(() => createFrameStore());
  const setDragState = useCallback((update) => {
    const next = typeof update === "function" ? update(motion.getSnapshot()) : update;
    motion.set(next);
    setSession(next);
  }, [motion]);
  useEffect(() => () => motion.dispose(), [motion]);
  const [placementSlots, setPlacementSlots] = useState(() => new Map());
  const [pendingPlacement, setPendingPlacement] = useState(null);
  const dragStateRef = useRef(null);
  // dragState shape: {
  //   objectId, cardName, card, actions, glowKind, startX, startY, currentX, currentY,
  //   sourceRect, sourceContainerRect, hiddenSourcePoint, castIntent, keyboard,
  //   held
  // }
  // `keyboard` marks a card held by the activation key rather than a pointer:
  // no button is down, so the mouse is tracked for as long as it is held, and
  // the hold starts aimed at dead space instead of wherever the mouse rests.

  const startDrag = useCallback((
    objectId,
    cardName,
    actions,
    glowKind,
    x,
    y,
    sourceRect = null,
    card = null,
    sourceContainerRect = null,
    hiddenSourcePoint = null,
    { keyboard = false, aim = null } = {},
  ) => {
    if ((actions || []).some((action) => action?.action_ref?.back_face)) primeBackFace(card?.name || cardName);
    const next = {
      objectId,
      cardName,
      card,
      actions,
      glowKind,
      startX: x,
      startY: y,
      // A key press aims at nothing yet, so the hold can start pointing
      // somewhere inert rather than at the resting pointer.
      currentX: aim?.x ?? x,
      currentY: aim?.y ?? y,
      sourceRect,
      sourceContainerRect,
      hiddenSourcePoint,
      keyboard,
      castIntent: null,
    };
    dragStateRef.current = next;
    setDragState(next);
  }, [setDragState]);

  const updateDrag = useCallback((x, y) => {
    const prev = dragStateRef.current;
    if (!prev || (prev.currentX === x && prev.currentY === y)) return;
    const hit = prev.castIntent ? castHoverTargetAtPoint(x, y) : null;
    const hoverChanged = JSON.stringify(prev.hoverCandidate ?? null) !== JSON.stringify(hit);
    const next = { ...prev, currentX: x, currentY: y,
      hoverCandidate: hoverChanged ? hit : prev.hoverCandidate };
    dragStateRef.current = next;
    // Pointer and hover changes belong to frame subscribers. Publishing a new
    // session here rerenders every battlefield card when the target changes.
    motion.set(next);
  }, [motion]);

  const markCastIntent = useCallback((sourcePoint) => {
    setDragState((prev) => {
      if (!prev || prev.castIntent) return prev;
      const next = {
        ...prev,
        hoverCandidate: castHoverTargetAtPoint(prev.currentX, prev.currentY),
        castIntent: {
          sourcePoint,
          startedAt: Date.now(),
        },
      };
      dragStateRef.current = next;
      return next;
    });
  }, [setDragState]);

  const setCastTargetPreview = useCallback((objectId, startedAt, targetDecision) => {
    setDragState((prev) => {
      if (!prev?.castIntent || prev.objectId !== objectId || prev.castIntent.startedAt !== startedAt) return prev;
      const next = { ...prev, castIntent: { ...prev.castIntent, targetDecision } };
      dragStateRef.current = next;
      return next;
    });
  }, [setDragState]);

  /**
   * Put a released gesture back in the player's hands without the button.
   *
   * A card with more than one way to be cast has not entered the engine yet,
   * so letting go over dead space leaves nothing to keep aiming at. Rather
   * than throw the cast away, the gesture itself carries on: the aim follows
   * the bare pointer until a click picks a target or drops it.
   */
  const resumeDrag = useCallback((snapshot) => {
    if (!snapshot) return null;
    const next = { ...snapshot, keyboard: true, held: true };
    dragStateRef.current = next;
    setDragState(next);
    return next;
  }, [setDragState]);

  const endDrag = useCallback(() => {
    const state = dragStateRef.current;
    dragStateRef.current = null;
    setDragState(null);
    return state;
  }, [setDragState]);

  const actions = useMemo(
    () => ({ startDrag, updateDrag, markCastIntent, setCastTargetPreview, resumeDrag, endDrag }),
    [startDrag, updateDrag, markCastIntent, setCastTargetPreview, resumeDrag, endDrag]
  );

  const commitPlacementSlot = useCallback((card, slot) => {
    const row = Math.max(1, Math.floor(Number(slot?.row) || 0));
    const column = Math.max(1, Math.floor(Number(slot?.column) || 0));
    const keys = placementKeys(card);
    if (keys.length === 0 || row <= 0 || column <= 0) return;
    setPlacementSlots((current) => {
      const next = new Map(current);
      const value = { row, column, committedAt: Date.now() };
      for (const key of keys) next.set(key, value);
      return next;
    });
  }, []);

  const stagePlacement = useCallback((card, actions, slot) => {
    const row = Math.max(1, Math.floor(Number(slot?.row) || 0));
    const column = Math.max(1, Math.floor(Number(slot?.column) || 0));
    if (!card || row <= 0 || column <= 0) return;
    setPendingPlacement({
      card,
      actions: Array.isArray(actions) ? actions : [],
      slot: { ...slot, row, column },
    });
  }, []);

  const clearPendingPlacement = useCallback(() => {
    setPendingPlacement(null);
  }, []);

  // A released permanent keeps its space while payment or other spells
  // resolve. Each play owns its reservation independently of the next drag.
  const [reservations, setReservations] = useState([]);
  const reservePlacement = useCallback((card, action, slot, submitted) => {
    const placement = battlefieldPlacementForDrag({ card, actions: [action] });
    if (!placement) return;
    const id = String(card.stable_id ?? card.id);
    const placed = battlefieldPlacementCard(card, placement);
    // An automatic cell was picked for the face previewed while dragging. If
    // the face chosen afterwards belongs elsewhere, let the layout place it.
    const keepSlot = !slot?.automatic || !slot.region || slot.region === arenaBattlefieldRegion(placed);
    const entry = { id, slot: keepSlot ? slot : null, card: placed, submitting: true };
    setReservations(list => [...list.filter(item => item.id !== id), entry]);
    // Game snapshots render in a transition. Do not interpret the previous
    // priority prompt as a cancellation while that render is outstanding.
    Promise.resolve(submitted).then(
      () => startTransition(() => setReservations(list => list.map(item =>
        item === entry ? { ...entry, submitting: false } : item))),
      () => setReservations(list => list.filter(item => item !== entry))
    );
  }, []);
  const reservationContext = useMemo(() => ({ reservations, setReservations }), [reservations]);

  const placementActions = useMemo(
    () => ({ commitPlacementSlot, stagePlacement, clearPendingPlacement, reservePlacement }),
    [clearPendingPlacement, commitPlacementSlot, stagePlacement, reservePlacement]
  );

  // A card held by the activation key has no button holding it down, so the
  // hold follows the bare pointer for as long as it lasts and a click releases
  // it through the same handler a drag uses. Escape puts the card back: with no
  // button to lift, nothing else would end the hold.
  useEffect(() => {
    if (!dragState?.keyboard) return undefined;
    const onPointerMove = (event) => updateDrag(event.clientX, event.clientY);
    const onKeyDown = (event) => {
      if (!castNavigationKeyAllowed(event)) return;
      const held = dragStateRef.current;
      const placement = battlefieldPlacementForDrag(held);
      if (held && placement && placement.kind !== "move_battlefield"
        && ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", " ", "Enter"].includes(event.key)) {
        event.preventDefault();
        event.stopPropagation();
        const cells = [...document.querySelectorAll('[data-battlefield-drop-grid="true"] [data-battlefield-drop-slot]')]
          .filter(node => node.dataset.occupied !== "true" && node.getBoundingClientRect().width > 0)
          .map(node => ({ node, row: Number(node.dataset.row), column: Number(node.dataset.column) }));
        const current = cells.find(cell => cell.node.dataset.active === "true");
        if (event.key.startsWith("Arrow")) {
          const next = nextPlacementCell(cells, current, event.key);
          if (!next) return;
          next.node.scrollIntoView({ block: "nearest", inline: "nearest" });
          const rect = next.node.getBoundingClientRect();
          updateDrag(rect.left + rect.width / 2, rect.top + rect.height / 2);
        } else if (current && !event.repeat) {
          const anchorRect = current.node.getBoundingClientRect();
          endDrag();
          window.dispatchEvent(new CustomEvent("ironsmith:hand-card-dropped"));
          window.dispatchEvent(new CustomEvent(HAND_KEYBOARD_CAST_EVENT, { detail: {
            ...held,
            anchorRect,
            placementSlot: { row: current.row, column: current.column, anchorRect, automatic: current.node.hasAttribute("data-placement-id") },
          } }));
        }
        return;
      }
      if (event.key !== "Escape" || event.defaultPrevented) return;
      event.preventDefault();
      endDrag();
      clearPendingPlacement();
    };
    document.addEventListener("pointermove", onPointerMove, { passive: true });
    document.addEventListener("keydown", onKeyDown, true);
    return () => {
      document.removeEventListener("pointermove", onPointerMove);
      document.removeEventListener("keydown", onKeyDown, true);
    };
  }, [clearPendingPlacement, dragState?.keyboard, endDrag, updateDrag]);

  return (
    <DragMotionContext.Provider value={motion}>
    <CastHoverContext.Provider value={motion}>
      <CastTargetContext.Provider value={dragState?.castIntent || null}>
        <DragStateContext.Provider value={dragState}>
          <DragActionsContext.Provider value={actions}>
            <PlacementSlotsContext.Provider value={placementSlots}>
              <PlacementActionsContext.Provider value={placementActions}>
                <PendingPlacementContext.Provider value={pendingPlacement}>
                  <ReservedPlacementsContext.Provider value={reservationContext}>
                    <StackCastProvider><DragFrameProvider>{children}</DragFrameProvider></StackCastProvider>
                  </ReservedPlacementsContext.Provider>
                </PendingPlacementContext.Provider>
              </PlacementActionsContext.Provider>
            </PlacementSlotsContext.Provider>
          </DragActionsContext.Provider>
        </DragStateContext.Provider>
      </CastTargetContext.Provider>
    </CastHoverContext.Provider>
    </DragMotionContext.Provider>
  );
}

export function useDragMotionStore() {
  return useContext(DragMotionContext);
}

export function useDragSession() {
  const dragState = useContext(DragStateContext);
  if (dragState === undefined) throw new Error("useDragState must be inside DragProvider");
  return dragState;
}

export function useDragState({ trackPointer = true } = {}) {
  const motion = useContext(DragMotionContext);
  const session = useContext(DragStateContext);
  if (!motion) throw new Error("useDragState must be inside DragProvider");
  const getSnapshot = useCallback(() => trackPointer ? motion.getSnapshot() : session, [motion, session, trackPointer]);
  return useSyncExternalStore(motion.subscribe, getSnapshot, getSnapshot);
}

export function useDragActions() {
  const ctx = useContext(DragActionsContext);
  if (!ctx) throw new Error("useDragActions must be inside DragProvider");
  return ctx;
}

export function useDrag() {
  const dragState = useDragState();
  const { startDrag, updateDrag, markCastIntent, endDrag } = useDragActions();
  return { dragState, startDrag, updateDrag, markCastIntent, endDrag };
}

export function usePlacementSlots() {
  const slots = useContext(PlacementSlotsContext);
  if (slots === undefined) throw new Error("usePlacementSlots must be inside DragProvider");
  return slots;
}

export function usePlacementActions() {
  const actions = useContext(PlacementActionsContext);
  if (!actions) throw new Error("usePlacementActions must be inside DragProvider");
  return actions;
}

export function usePendingPlacement() {
  const pending = useContext(PendingPlacementContext);
  if (pending === undefined) throw new Error("usePendingPlacement must be inside DragProvider");
  return pending;
}

export function useReservedPlacements(state, enabled) {
  const { reservations, setReservations } = useContext(ReservedPlacementsContext);
  useLayoutEffect(() => {
    if (!enabled || !reservations.length) return;
    const onField = new Set((state?.players || []).flatMap(player => (player.battlefield || [])
      .flatMap(card => card.member_stable_ids?.length ? card.member_stable_ids : [card.stable_id ?? card.id])).map(String));
    const onStack = new Set((state?.stack_objects || []).filter(item => !item.ability_kind)
      .map(item => String(item.stable_id ?? item.source_stable_id ?? item.id)));
    const finished = reservations.filter(item => onField.has(item.id) || state?.game_over
      || (!item.submitting && !onStack.has(item.id) && (!state?.decision || state.decision.kind === "priority")));
    if (!finished.length) return;
    const release = () => setReservations(list => list.filter(item => !finished.includes(item)));
    // The arriving permanent already replaced its outline in this render.
    // Let React retire its reservation without synchronously laying out both
    // rows again during the stack exit. Cancelled outlines need to go now.
    if (finished.every(item => onField.has(item.id))) startTransition(release);
    else release();
  }, [enabled, reservations, setReservations, state]);
  return reservations;
}

export function placementSlotForCard(placementSlots, card) {
  for (const key of placementKeys(card)) {
    const slot = placementSlots?.get?.(key);
    if (slot) return slot;
  }
  return null;
}

export function useCastTargeting() {
  return useContext(CastTargetContext);
}

const subscribeNoHover = () => () => {};
const identity = value => value;

function useCastHoverSelection(select) {
  const motion = useContext(CastHoverContext);
  const getSnapshot = useCallback(() => {
    const drag = motion?.getSnapshot();
    return select(drag?.castIntent ? drag.hoverCandidate ?? null : null);
  }, [motion, select]);
  return useSyncExternalStore(motion?.subscribe || subscribeNoHover, getSnapshot, getSnapshot);
}

export function useCastTargetHover() {
  return useCastHoverSelection(identity);
}

export function useCastObjectHovered(objectIds) {
  return useCastHoverSelection(useCallback(candidate => Boolean(candidate?.kind === "object"
    && candidate.objectIds.some(id => objectIds.includes(Number(id)))), [objectIds]));
}

export function useCastPlayerHovered(playerId) {
  return useCastHoverSelection(useCallback(candidate => Boolean(candidate?.kind === "player"
    && candidate.playerIds.some(id => Number(id) === Number(playerId))), [playerId]));
}

export function useCastZoneHovered(playerId, zone) {
  return useCastHoverSelection(useCallback(candidate => Boolean(candidate?.kind === "zone"
    && candidate.zone === zone && String(candidate.playerId) === String(playerId)), [playerId, zone]));
}
