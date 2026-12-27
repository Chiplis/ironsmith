import { useCallback, useLayoutEffect, useRef, useState } from "react";
import { copyPaintedFace } from "@/lib/motion/held-card";
import { beginStackArrival } from "@/lib/stack-arrival-activity";

function matchesSource(entry, drop, state) {
  if (entry.ability_kind && String(entry.ability_kind).toLowerCase() !== "activated") return false;
  const stableId = entry.ability_kind ? entry.source_stable_id : entry.stable_id;
  if (drop.stableId != null && String(stableId) === String(drop.stableId)) return true;
  const id = String(entry.inspect_object_id ?? entry.id);
  if (id === drop.objectId) return true;
  return state.zone_transitions?.some(move => move.to_zone === "stack"
    && String(move.old_object_id) === drop.objectId && String(move.new_object_id) === id);
}

// Capture the actual painted face before React unmounts the drag overlay.
// Keep it separate from the engine snapshot and from any other copy of the card.
export default function useHandStackFlight(state) {
  const [drop, setDrop] = useState(null);
  const dropPointer = useRef(null);
  const beginDrop = useCallback((session, event) => {
    dropPointer.current = { x: event.clientX, y: event.clientY };
    const objectId = String(session.objectId);
    const held = document.querySelector(`[data-held-card="${CSS.escape(objectId)}"]`);
    const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
    const face = held && !reduced ? copyPaintedFace(held) : null;
    if (face) {
      const anchor = held.parentElement.getBoundingClientRect();
      const pose = getComputedStyle(held);
      face.removeAttribute("data-held-card");
      face.dataset.stackFlight = objectId;
      face.inert = true;
      face.setAttribute("aria-hidden", "true");
      Object.assign(face.style, {
        position: "fixed", pointerEvents: "none", zIndex: 30110, animation: "none",
        left: `${anchor.left}px`, top: `${anchor.top}px`,
        transform: pose.transform, translate: pose.translate, scale: pose.scale,
      });
    }
    setDrop({ objectId, stableId: session.card?.stable_id, face,
      decision: state.decision, previous: state.stack_objects ?? [] });
  }, [state]);

  const stack = state?.stack_objects ?? [];
  const entry = drop && stack.find(item => matchesSource(item, drop, state)
    && !drop.previous.some(old => (old.target_object_id ?? old.id) === (item.target_object_id ?? item.id)));
  // Keep the exemption from the normal target-first entrance through payment
  // prompts and reissued presentation IDs. Never replay a completed flight.
  const travelling = Boolean(entry && drop.face);
  const pending = drop && !entry && state?.decision !== drop.decision;
  if (pending && (drop.landed || state?.decision?.kind === "priority")) setDrop(null);
  useLayoutEffect(() => {
    if (!drop || entry) return;
    const timeout = setTimeout(() => setDrop(null), 15000);
    return () => clearTimeout(timeout);
  }, [drop, entry]);

  // Keep the tip on the pointer even when it moves during the flight.
  useLayoutEffect(() => {
    if (!drop || drop.landed) return;
    const move = e => { dropPointer.current = { x: e.clientX, y: e.clientY }; };
    document.addEventListener("pointermove", move);
    return () => document.removeEventListener("pointermove", move);
  }, [drop]);

  const entryId = entry?.id;
  useLayoutEffect(() => {
    if (!drop?.face) return;
    const face = drop.face;
    if (entryId == null) {
      if (pending) return;
      document.body.append(face);
      const timeout = setTimeout(() => face.remove(), 500);
      return () => { clearTimeout(timeout); face.remove(); };
    }
    const release = beginStackArrival();
    let frame, animation;
    const finish = () => {
      clearTimeout(watchdog);
      // The layout cleanup removes the face in the same paint that reveals
      // the real slot and its arrows.
      setDrop(current => current === drop ? { ...drop, face: null, landed: true } : current);
    };
    document.body.append(face);
    // A suspended tab or missing rail must never leave priority on hold.
    const watchdog = setTimeout(finish, 1600);
    const start = performance.now();
    const fly = () => {
      const id = CSS.escape(String(entryId));
      const anchor = document.querySelector(`[data-arrow-anchor="stack"][data-object-id="${id}"]:not([data-leaving])`)
        ?? document.querySelector(`.stack-card[data-object-id="${id}"]`);
      const rect = anchor?.getBoundingClientRect();
      if (!rect?.width || !rect.height) {
        if (performance.now() - start > 600) finish();
        else frame = requestAnimationFrame(fly);
        return;
      }
      const scale = Math.min(rect.width / face.offsetWidth, rect.height / face.offsetHeight);
      const x = rect.left + rect.width / 2 - parseFloat(face.style.left);
      const y = rect.top + rect.height / 2 - parseFloat(face.style.top) + face.offsetHeight * .05 * scale;
      animation = face.animate([{}, {
        transform: `translate(-50%, -55%) translate(${x}px, ${y}px) scale(${scale})`,
        scale: 1, translate: "0px 0px",
      }], { duration: 380, easing: "cubic-bezier(.22,.68,.24,1)", fill: "both" });
      animation.onfinish = finish;
    };
    fly();
    return () => {
      clearTimeout(watchdog);
      cancelAnimationFrame(frame);
      animation?.cancel();
      face.remove();
      release();
    };
  }, [drop, entryId, pending]);

  return { beginDrop, entry, travelling, dropPointer: entry ? dropPointer : null };
}
