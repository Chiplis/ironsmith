import { frameCardForEntry } from '@/lib/stack-entry-frame.js';
import useUiText from "@/i18n/useUiText";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useGame } from "@/context/GameContext";
import StackCard from "@/components/cards/StackCard";
import { stackEntryKindLabel } from "@/lib/stack-entry-kind";
import MiniatureCardFrame, {
  CARD_FRAME_RENDER_HEIGHT,
  CARD_FRAME_RENDER_WIDTH,
} from "@/components/cards/MiniatureCardFrame";
import useStackPresence from "@/hooks/useStackPresence";
import { useScryfallImage } from "@/hooks/useScryfallImageUrl";
import { beginStackArrival } from "@/lib/stack-arrival-activity";
import { requestInspectorDetails } from "@/lib/inspector-details-cache";
import { findObjectCardInState, resolveStackInspectObjectId } from "@/lib/inspector-selection";
import { usePresentedStackObjects, useStackCast } from "@/context/StackCastContext";
import { stackEntryAimedObjectIds, stackEntryTargetObjectIds } from "@/lib/stack-targets";
import { visibleFrameCards } from "@/lib/stack-frame-preview";
import { cn } from "@/lib/utils";
import { DEFAULT_PLAYER_ACCENT, getPlayerAccent } from "@/lib/player-colors";
import { launchComet, prefersReducedMotion } from "@/lib/motion/stack-fx";
import { PRIORITY_DRAIN_END, PRIORITY_DRAIN_START, priorityWindowElapsed } from "@/lib/priority-stops";
import { rewindPriorityDrain } from "@/lib/priority-drain";
import {
  cancelMotion,
  forgetArrivals,
  PILE_EXIT_MS,
  playArrival,
  playExit,
  playPromotion,
  playViewPop,
} from "./card-stack-motion";
import { ChevronLeft, ChevronRight } from "lucide-react";

const CARD_ASPECT = CARD_FRAME_RENDER_WIDTH / CARD_FRAME_RENDER_HEIGHT;
// Without the board's stack dock the front card takes this share of the
// table, within these bounds.
const CARD_MIN_HEIGHT = 150;
const CARD_MAX_HEIGHT = 290;
const CARD_TABLE_SHARE = 0.32;
// Older entries peek above the front card within a fixed depth band.
// The pager keeps every entry accessible when the stack is very deep.
const STEP_SHARE = 0.045;
// Older cards rise at most this share of a card above the front one.
const MAX_HEADROOM_SHARE = 0.24;
const MAX_VISIBLE_DEPTH = 5;
// Below the front card: the viewed entry's position and the chevrons.
const PAGER_HEIGHT = 32;
const FANNED_STEP_SHARE = 0.06;
// Older entries drift this share of a card width towards the board.
const DRIFT_SHARE = 0.04;
const ABILITY_SCALE = 1;
// An entry the top one targets leaves the pile and sits beside it, this
// share of a card width away, so the arrow between them has room.
const PULL_GAP_SHARE = 0.34;
const PULL_SCALE = 0.94;
// Scale used only by layouts without a local board dock.
const FRAME_SCALE = 1.33;

// The pile sits where the Stack rail used to: the board's stack dock
// (MyZone keeps an empty .my-zone-stack-rail for it). Layouts without that
// dock fall back to the table.
function measureFrame() {
  const dock = document.querySelector("[data-card-stack-anchor]");
  const dockRect = dock?.getBoundingClientRect();

  const table = document.querySelector(".table-shell")?.getBoundingClientRect();
  const tableRect = table && table.width > 0 && table.height > 0
    ? table
    : new DOMRect(0, 0, window.innerWidth, window.innerHeight);
  let dockBox = dockRect && dockRect.width > 0 && dockRect.height > 0 ? dockRect : null;
  // The front card stops above the local player's header (name, life),
  // where the hover frame ends too. Only things beside the pile count, and
  // none that come and go with decisions (the phase track), so its size
  // holds still.
  const floor = dockBox
    ? [...document.querySelectorAll(".table-shared-player-header, .local-player-mana-dock")]
      .map((element) => element.getBoundingClientRect())
      .filter((rect) => rect.width > 0 && rect.top > dockBox.top
        && rect.left < dockBox.right && rect.right > dockBox.left)
      .reduce((top, rect) => Math.min(top, rect.top - 6), Infinity)
    : Infinity;
  if (dockBox && floor < dockBox.bottom) {
    dockBox = new DOMRect(dockBox.left, dockBox.top, dockBox.width, Math.max(0, floor - dockBox.top));
  }
  return { dock: dockBox, table: tableRect };
}

function sameRect(a, b) {
  if (!a || !b) return a === b;
  return ["left", "top", "width", "height"].every((key) => Math.round(a[key]) === Math.round(b[key]));
}

// Polled each frame while the pile is up: the dock moves with decision bars
// and zone piles without resizing.
function usePileFrame(active) {
  const [frame, setFrame] = useState(null);
  useLayoutEffect(() => {
    let id = null;
    const tick = () => {
      const next = measureFrame();
      setFrame((previous) => (
        previous && sameRect(previous.dock, next.dock) && sameRect(previous.table, next.table)
          ? previous
          : next
      ));
      if (active) id = requestAnimationFrame(tick);
    };
    // Seed the empty pile once so the first spell can mount with the rest
    // of the table. Still check the live dock before paint on activation.
    if (active) tick();
    else id = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(id);
  }, [active]);
  return frame;
}

function pileGeometry(frame, count, fanned) {
  const { dock, table } = frame;
  let height;
  let left;
  let bottom;
  if (dock) {
    // Reserve a fixed band for older cards and hover motion. Even a very
    // deep stack stays inside the local board, below the phase tracker.
    height = Math.min(CARD_FRAME_RENDER_HEIGHT * 0.8, Math.max(0, (dock.height - PAGER_HEIGHT - 32) / (1 + MAX_HEADROOM_SHARE)));
    // A gutter keeps the card off the window edge the dock starts at.
    left = Math.max(dock.left, 0) + 12;
    bottom = dock.bottom - PAGER_HEIGHT;
  } else {
    height = Math.max(CARD_MIN_HEIGHT, Math.min(CARD_MAX_HEIGHT, table.height * CARD_TABLE_SHARE)) * FRAME_SCALE;
    left = Math.min(table.left + table.width * 0.78, table.right - (height * CARD_ASPECT) / 2 - 24) - (height * CARD_ASPECT) / 2;
    bottom = table.top + table.height * 0.47 + height / 2;
  }
  height = Math.round(height);
  const width = Math.round(height * CARD_ASPECT);
  // Older entries stay inside the dock, including when the pile fans out.
  const tableRoom = Math.max(0, bottom - height - ((dock?.top ?? table.top) + 32));
  const headroom = Math.min(tableRoom, height * MAX_HEADROOM_SHARE);
  const gaps = Math.max(0, Math.min(MAX_VISIBLE_DEPTH, count - 1));
  const step = gaps ? Math.min(height * (fanned ? FANNED_STEP_SHARE : STEP_SHARE), headroom / gaps) : 0;
  const top = Math.round(bottom - height);
  // The whole fan grows about the front card's bottom edge. Leave room for
  // its floating motion and rim, and keep the pager at its resting position.
  const room = top + height - (dock ? dock.top + 12 : 8);
  const hoverScale = height > 0 ? Math.max(1, Math.min(
    CARD_FRAME_RENDER_HEIGHT * 0.75 / height,
    room / (height + gaps * step),
  )) : 1;
  return {
    width,
    height,
    step,
    left: Math.round(left),
    top,
    hoverScale,
    room,
  };
}

// The live entries the viewed one targets: they leave the pile to sit beside
// it, so its arrow has somewhere to land.
function pulledEntryKeys(entries, viewedKey) {
  const live = entries.filter((entry) => !entry.__leaving);
  const viewed = live.find((entry) => entry.__timeline_key === viewedKey) || live[0];
  if (!viewed) return [];
  const aimed = new Set(stackEntryAimedObjectIds(viewed).map(String));
  if (aimed.size === 0) return [];
  return live
    .filter((entry) => entry !== viewed && (
      aimed.has(String(entry.id))
      || stackEntryTargetObjectIds(entry).some((id) => aimed.has(String(id)))
    ))
    .map((entry) => entry.__timeline_key);
}

// Card frames remembered by stable id from every visible zone, so a spell on
// the stack (or an ability whose source has left) keeps its layout, faces
// and printing -- objectDetails carries none of those.
const rememberedCards = new Map();
const REMEMBERED_LIMIT = 600;

function rememberVisibleCards(state) {
  for (const card of visibleFrameCards(state)) {
    if (card?.stable_id == null) continue;
    const key = String(card.stable_id);
    rememberedCards.delete(key);
    rememberedCards.set(key, card);
  }
  while (rememberedCards.size > REMEMBERED_LIMIT) {
    rememberedCards.delete(rememberedCards.keys().next().value);
  }
}

function isLandscapeCard(card) {
  const faces = card?.card_faces;
  const front = Array.isArray(faces) && faces.length ? faces[0] : card;
  return /\b(Battle|Plane|Phenomenon)\b/.test(String(front?.type_line ?? card?.type_line ?? ""));
}

function useStackEntrySource(entry) {
  const { game, state } = useGame();
  const stateRef = useRef(state);
  stateRef.current = state;
  const leaving = Boolean(entry.__leaving);
  const liveInspectId = resolveStackInspectObjectId(state, entry);
  // A resolving card keeps the face it had: by now its source may be a
  // different object in another zone.
  const inspectIdRef = useRef(liveInspectId);
  if (!leaving) inspectIdRef.current = liveInspectId;
  const inspectId = inspectIdRef.current;
  const [details, setDetails] = useState(null);
  const zoneCard = useMemo(
    () => (inspectId == null ? null : findObjectCardInState(state, inspectId)),
    // Only the source's identity matters here; a fresh snapshot of the same
    // object must not re-render its frame.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [inspectId],
  );
  useEffect(() => {
    if (leaving || !game || inspectId == null) return undefined;
    let active = true;
    requestInspectorDetails(game, stateRef.current, inspectId)
      .then((value) => {
        if (active && value) setDetails({ id: inspectId, value });
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [game, inspectId, leaving]);
  const rememberedKey = String(entry.source_stable_id ?? entry.stable_id ?? "");
  const remembered = useMemo(
    () => rememberedCards.get(rememberedKey) || null,
    // The snapshot taken when the entry (or its source) was last seen.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [rememberedKey, inspectId],
  );
  // The component lives as long as the stack occurrence: when the engine
  // re-issues the entry under a new id, the details already fetched still
  // describe this card, so they stay on screen until the new ones arrive.
  const value = details?.value ?? null;
  const source = value || zoneCard || remembered
    ? { ...(remembered || {}), ...(zoneCard || {}), ...(value || {}) }
    : null;
  return { inspectId, source };
}

// One key per stack occurrence that survives the engine re-issuing an entry:
// a spell by its card, an ability by its source and text, numbered from the
// bottom so identical triggers stay apart.
function stackOccurrenceKeys(liveEntries) {
  const counts = new Map();
  const keys = new Array(liveEntries.length);
  for (let index = liveEntries.length - 1; index >= 0; index -= 1) {
    const entry = liveEntries[index];
    const base = entry.ability_kind
      ? `ability:${entry.source_stable_id ?? entry.inspect_object_id ?? ""}:${entry.ability_text ?? entry.source_ability_text ?? ""}`
      : `spell:${entry.stable_id ?? entry.id}:${entry.name ?? ""}`;
    const count = counts.get(base) || 0;
    counts.set(base, count + 1);
    keys[index] = `${base}#${count}`;
  }
  return keys;
}

// The top entry's countdown: the card starts at the regular card frame's
// size and shrinks back into the pile as the auto-pass clock drains, on the
// same clock as the Countdown button (pauses, deferrals and all).
const COUNTDOWN_SETTLE_MS = 220;
const FRAME_RENDER_WATCHDOG_MS = 4000;
function useCountdownGrowth(nodeRef, window) {
  const animationRef = useRef(null);
  const windowRef = useRef(window);
  useLayoutEffect(() => { windowRef.current = window; }, [window]);
  const windowId = window?.id;
  useLayoutEffect(() => {
    const node = nodeRef.current;
    if (!node) return undefined;
    if (windowId == null) {
      // Held or gone: settle back from wherever the card is.
      const current = animationRef.current;
      animationRef.current = null;
      if (!current) return undefined;
      const shown = parseFloat(getComputedStyle(node).getPropertyValue("--card-stack-countdown")) || 0;
      current.cancel();
      if (shown <= 0.001 || prefersReducedMotion()) return undefined;
      node.animate([{ "--card-stack-countdown": shown }, { "--card-stack-countdown": 0 }],
        { duration: COUNTDOWN_SETTLE_MS, easing: "cubic-bezier(.2,.8,.3,1)" });
      return undefined;
    }
    let animation = animationRef.current;
    if (!animation || animation.id !== String(windowId)) {
      // A frame already on screen grows out to the regular size rather
      // than popping there; one still arriving simply shows at that size.
      const shownAtRest = node.parentElement?.style.opacity !== "0" && !prefersReducedMotion()
        && (parseFloat(getComputedStyle(node).getPropertyValue("--card-stack-countdown")) || 0) < 0.5;
      animation?.cancel();
      // Same holds as the button's fill.
      animation = node.animate([
        { offset: 0, "--card-stack-countdown": 1 },
        { offset: PRIORITY_DRAIN_START, "--card-stack-countdown": 1 },
        { offset: PRIORITY_DRAIN_END, "--card-stack-countdown": 0 },
        { offset: 1, "--card-stack-countdown": 0 },
      ],
        { duration: window.duration, easing: "linear", fill: "both" });
      animation.id = String(windowId);
      animationRef.current = animation;
      if (shownAtRest) {
        // The clock waits until the card has grown to full size.
        const grown = beginStackArrival();
        const growIn = node.animate([{ "--card-stack-countdown": 0 }, { "--card-stack-countdown": 1 }],
          { duration: COUNTDOWN_SETTLE_MS, easing: "cubic-bezier(.2,.8,.3,1)" });
        growIn.onfinish = growIn.oncancel = grown;
        globalThis.setTimeout(grown, COUNTDOWN_SETTLE_MS + 500);
      }
    }
    const sync = () => {
      const current = windowRef.current;
      if (animationRef.current !== animation || !current) return;
      // Hovering the hold button rewinds the card in step with its fill.
      if (rewindPriorityDrain(animation, current, sync, { reduced: prefersReducedMotion() })) return;
      animation.playbackRate = 1;
      animation.currentTime = Math.min(current.duration, priorityWindowElapsed(current, performance.now()));
      if (current.startedAt === null || current.pausedAt != null || prefersReducedMotion()) animation.pause();
      else animation.play();
    };
    sync();
    return undefined;
  }, [nodeRef, window, windowId]);
  useLayoutEffect(() => () => animationRef.current?.cancel(), []);
}

function CardStackPileEntry({
  entry,
  occurrenceKey,
  placement,
  isTop,
  isViewed,
  geometry,
  isActive,
  isCasting,
  onInspectObject,
}) {
  const { state, playerAccentOverrides, postActionPriorityWindow, holdPostActionPriority } = useGame();
  const motionRef = useRef(null);
  const floatRef = useRef(null);
  const animationRef = useRef(null);
  const { inspectId, source } = useStackEntrySource(entry);
  const frameCard = useMemo(() => frameCardForEntry(entry, source), [entry, source]);
  const art = useScryfallImage(entry.source_kind ? "" : entry.name || source?.name || "", "art_crop");
  const artUrl = art.url;
  const isAbility = Boolean(entry.ability_kind);
  const owner = source?.owner ?? entry.controller;
  const accent = getPlayerAccent(state?.players || [], owner, state?.perspective, playerAccentOverrides);
  const cardEntry = useMemo(() => ({ ...entry, __frame_owner: owner }), [entry, owner]);
  const leaving = Boolean(entry.__leaving);

  const rgb = accent?.rgb || DEFAULT_PLAYER_ACCENT.rgb;
  const motionArgs = useRef(null);
  motionArgs.current = { entry, state, inspectId, owner, rgb, occurrenceKey };
  const track = (animation) => {
    cancelMotion(animationRef.current);
    animationRef.current = animation;
  };

  // Arrival: a comet (bolt, wisp, spiral...) from whatever put the entry on
  // the stack, then the frame ignites where it lands.
  useLayoutEffect(() => {
    const node = motionRef.current;
    if (!node || leaving) return undefined;
    const cancel = playArrival({
      node,
      ...motionArgs.current,
      pileNode: node.closest("[data-card-stack-pile]"),
      onMotion: track,
    });
    return () => {
      cancel();
      cancelMotion(animationRef.current);
      animationRef.current = null;
    };
    // Mount only: the arrival plays once per stack occurrence.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Departure, by destination: onto the battlefield, burnt to a pile,
  // shattered by a counter, or (an ability) dispersed.
  useLayoutEffect(() => {
    const node = motionRef.current;
    if (!node || !leaving) return;
    cancelMotion(animationRef.current);
    playExit({ node, ...motionArgs.current, onMotion: track });
  }, [leaving]);

  // Brought into view, or left on top: spring forward / rise with a ring.
  const wasViewed = useRef(isViewed);
  useLayoutEffect(() => {
    if (isViewed && !wasViewed.current && !leaving) {
      const roomAbove = geometry.room / geometry.hoverScale - geometry.height + placement.y;
      const animation = playViewPop(motionRef.current, roomAbove);
      if (animation) track(animation);
    }
    wasViewed.current = isViewed;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isViewed]);
  const wasTop = useRef(isTop);
  useLayoutEffect(() => {
    if (isTop && !wasTop.current && !leaving) playPromotion(motionRef.current, rgb);
    wasTop.current = isTop;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isTop]);

  // Landscape frames (battles, planes) lie on their side in the pile. The
  // type predicts it; a rendered canvas's own aspect settles it.
  const faceRef = useRef(null);
  const [renderedLandscape, setRenderedLandscape] = useState(null);
  useEffect(() => {
    const face = faceRef.current;
    if (!face) return undefined;
    const read = () => {
      const canvas = face.querySelector('canvas[data-mse-frame="ready"]');
      if (canvas?.width > 0 && canvas.height > 0) setRenderedLandscape(canvas.width > canvas.height);
    };
    read();
    const observer = new MutationObserver(read);
    observer.observe(face, { subtree: true, attributes: true, attributeFilter: ["data-mse-frame", "width", "height"] });
    return () => observer.disconnect();
  }, []);
  // The auto-pass countdown waits until this frame has actually painted,
  // art included: until then the player has not really seen the object.
  const frameGateRef = useRef(null);
  useLayoutEffect(() => {
    if (leaving) return undefined;
    const done = beginStackArrival();
    const release = () => {
      window.clearTimeout(watchdog);
      frameGateRef.current = null;
      done();
    };
    // A frame that never finishes must not hold the countdown forever.
    const watchdog = window.setTimeout(release, FRAME_RENDER_WATCHDOG_MS);
    frameGateRef.current = release;
    return release;
  }, [leaving]);
  useEffect(() => {
    const face = faceRef.current;
    if (!face || !frameGateRef.current) return undefined;
    const check = () => {
      if (!frameGateRef.current || !art.ready) return;
      const canvas = face.querySelector("canvas[data-card-glint-frame], canvas[data-mse-frame]");
      const status = canvas?.dataset.cardGlintFrame ?? canvas?.dataset.mseFrame;
      if (canvas && (status === "pending" || status === "updating")) return;
      // Painted on the next frame: the countdown starts once it is on screen.
      requestAnimationFrame(() => frameGateRef.current?.());
    };
    check();
    const observer = new MutationObserver(check);
    observer.observe(face, { subtree: true, childList: true, attributes: true,
      attributeFilter: ["data-card-glint-frame", "data-mse-frame"] });
    return () => observer.disconnect();
  }, [art.ready, artUrl, leaving]);
  const landscape = renderedLandscape ?? isLandscapeCard(frameCard);
  const { x, y, depth, pulled } = placement;
  const width = landscape ? geometry.height : geometry.width;
  const height = landscape ? geometry.width : geometry.height;
  // A landscape card keeps the portrait card's center line.
  const landscapeShift = landscape ? (geometry.height - geometry.width) / 2 : 0;
  const scale = (pulled ? PULL_SCALE : 1 - Math.min(depth, 6) * 0.035) * (isAbility ? ABILITY_SCALE : 1);
  // The countdown enlarges only the top frame. Its ceiling is independent
  // of the pile's hover zoom, including while that zoom is animating.
  const shownHeight = Math.max(width, height) * scale;
  const countdownHeight = Math.min(CARD_FRAME_RENDER_HEIGHT, geometry.room + y);
  const countdownStart = shownHeight > 0 ? Math.max(1, countdownHeight / shownHeight) : 1;
  // Only the frame showing the countdown doubles as Respond. Hover pauses
  // the clock, so a paused window must still accept the click.
  const countdown = isTop && !leaving && Number(state?.stack_size) > 0 && postActionPriorityWindow?.presented
    ? postActionPriorityWindow : null;
  useCountdownGrowth(floatRef, countdown);
  const slotStyle = {
    width: `${width}px`,
    height: `${height}px`,
    // Deep entries remain mounted for continuity, but only the browsed one
    // needs a visible face beyond the pile's five background layers.
    visibility: depth > MAX_VISIBLE_DEPTH && !isViewed ? "hidden" : undefined,
    // The viewed entry comes forward over the cards in front of it.
    zIndex: pulled ? 120 : isViewed ? 110 : 100 - depth,
    transform: `translate3d(${x}px, ${y + landscapeShift}px, 0) scale(${scale})`,
    "--card-stack-depth": pulled ? 0 : depth,
  };

  return (
    <div
      className="card-stack-slot"
      style={slotStyle}
      data-top={isTop ? "true" : undefined}
      data-pulled={pulled ? "true" : undefined}
      data-viewed={isViewed ? "true" : undefined}
      data-leaving={leaving ? "true" : undefined}
      data-ability={isAbility ? "true" : undefined}
      data-casting={isCasting ? "true" : undefined}
      data-landscape={landscape ? "true" : undefined}
      data-stack-key={entry.__timeline_key}
      data-stack-occurrence={occurrenceKey}
      inert={leaving || undefined}
      aria-hidden={leaving || undefined}
    >
      <div ref={motionRef} className="card-stack-motion">
        <div ref={floatRef} className="card-stack-float"
          style={{ "--card-stack-countdown-start": countdownStart }}>
          <StackCard
            entry={cardEntry}
            variant="frame"
            isLeaving={leaving}
            isActive={isActive}
            onClick={countdown ? holdPostActionPriority : leaving ? undefined : onInspectObject}
            className="card-stack-card"
            arrowRoute={pulled ? "direct" : undefined}
          >
            <span className="card-stack-glow" aria-hidden="true">
              <span className="card-stack-rim" />
            </span>
            <span ref={faceRef} className="card-stack-face">
              <MiniatureCardFrame
                card={frameCard}
                stackKey={occurrenceKey}
                imageUrl={artUrl}
                renderWidth={landscape ? CARD_FRAME_RENDER_HEIGHT : CARD_FRAME_RENDER_WIDTH}
                renderHeight={landscape ? CARD_FRAME_RENDER_WIDTH : CARD_FRAME_RENDER_HEIGHT}
              />
            </span>
            <span className="card-stack-sheen" aria-hidden="true" />
          </StackCard>
        </div>
      </div>
    </div>
  );
}

// The desktop layouts’ stack: the entries as a literal pile of rendered
// cards, newest in front, each glowing with its owner's color. One entry is
// "viewed" -- the top one unless a click or the chevrons picked another -- and
// the pager under the pile shows where it sits.
// Where the mouse last was. A card that appears or grows under a resting
// cursor gets no pointer event, so hovering is judged from this position.
let lastPointer = null;
let pointerTracking = false;
function trackPointer() {
  if (pointerTracking || typeof window === "undefined") return;
  pointerTracking = true;
  window.addEventListener("pointermove", (event) => {
    lastPointer = event.pointerType === "mouse" ? { x: event.clientX, y: event.clientY } : null;
  }, { capture: true, passive: true });
  document.addEventListener("mouseout", (event) => {
    if (!event.relatedTarget) lastPointer = null;
  }, { capture: true, passive: true });
}

// The countdown holds while the mouse is over a stack card, including one
// that just appeared (or grew) under a cursor that has not moved since.
function usePointerRestPause(priorityWindow) {
  const { pausePostActionPriority, resumePostActionPriority } = useGame();
  const windowRef = useRef(priorityWindow);
  useLayoutEffect(() => { windowRef.current = priorityWindow; }, [priorityWindow]);
  const id = priorityWindow?.id ?? null;
  useEffect(() => {
    trackPointer();
    if (id == null) return undefined;
    let frame = null;
    let mine = false;
    const step = () => {
      frame = requestAnimationFrame(step);
      const hit = lastPointer && document.elementFromPoint(lastPointer.x, lastPointer.y);
      const over = Boolean(hit?.closest("[data-card-stack-pile] .card-stack-slot:not([data-leaving])"));
      const current = windowRef.current;
      if (!current || current.id !== id) return;
      if (over && current.pausedAt == null) {
        mine = true;
        pausePostActionPriority(id);
      } else if (!over && mine) {
        mine = false;
        if (current.pausedAt != null) resumePostActionPriority(id);
      }
    };
    frame = requestAnimationFrame(step);
    return () => {
      cancelAnimationFrame(frame);
      if (mine) resumePostActionPriority(id);
    };
  }, [id, pausePostActionPriority, resumePostActionPriority]);
}

export default function CardStackPile({
  selectedObjectId = null,
  focusedStackObjectId = null,
  onInspectObject = null,
}) {
  const ui = useUiText();
  const { state, postActionPriorityWindow } = useGame();
  usePointerRestPause(postActionPriorityWindow);
  const stackObjects = usePresentedStackObjects(state);
  const { ready, droppedEntry } = useStackCast();
  rememberVisibleCards(state);
  // The engine re-issues an entry under a new id as its casting completes
  // or its targets are chosen. Same occurrence, same card: the old one goes
  // quietly and the new one takes its place without a second entrance.
  // Leaving entries are copies of their last live selves, so they keep the
  // occurrence key stamped here.
  const keyedObjects = useMemo(() => {
    const keys = stackOccurrenceKeys(stackObjects);
    return stackObjects.map((entry, index) => ({
      ...entry,
      __occurrence: keys[index],
      __dropped: entry === droppedEntry,
      __targetPoint: ready && !entry.ability_kind && ready.id === entry.id ? ready.point : null,
    }));
  }, [stackObjects, ready, droppedEntry]);
  const presentEntries = useStackPresence(keyedObjects, PILE_EXIT_MS);
  const entries = useMemo(() => {
    const live = new Set(keyedObjects.map((entry) => entry.__occurrence));
    return presentEntries.filter((entry) => !(entry.__leaving && live.has(entry.__occurrence)));
  }, [keyedObjects, presentEntries]);
  const active = entries.length > 0;
  const frame = usePileFrame(active);
  const [fanned, setFanned] = useState(false);
  const live = useMemo(() => entries.filter((entry) => !entry.__leaving), [entries]);
  const liveCount = live.length;
  useEffect(() => {
    if (stackObjects.length === 0) forgetArrivals();
  }, [stackObjects.length]);
  const viewedIndex = useMemo(() => {
    const focused = focusedStackObjectId == null ? null : String(focusedStackObjectId);
    const index = focused == null ? -1 : live.findIndex((entry) => String(entry.id) === focused);
    return Math.max(0, index);
  }, [focusedStackObjectId, live]);
  const viewedEntry = live[viewedIndex] ?? null;
  const viewedKey = viewedEntry?.__timeline_key ?? null;
  // Stepping through the stack: a spark hops from the card left behind to
  // the one now in view, and the pager's number rolls the same way.
  const previousView = useRef({ key: viewedKey, index: viewedIndex });
  const [viewDirection, setViewDirection] = useState(0);
  useLayoutEffect(() => {
    const previous = previousView.current;
    previousView.current = { key: viewedKey, index: viewedIndex };
    if (previous.key == null || viewedKey == null || previous.key === viewedKey) return;
    setViewDirection(Math.sign(viewedIndex - previous.index));
    const slot = (key) => document.querySelector(`[data-card-stack-pile] [data-stack-key="${CSS.escape(key)}"] .card-stack-motion`);
    const from = slot(previous.key);
    const to = slot(viewedKey);
    if (!from || !to || from.closest("[data-leaving]")) return;
    const accent = to.querySelector(".stack-card--frame");
    const rgb = accent ? getComputedStyle(accent).getPropertyValue("--glow-rgb").trim() : "";
    launchComet({
      from: from.getBoundingClientRect(),
      to: () => to.getBoundingClientRect(),
      rgb: rgb || DEFAULT_PLAYER_ACCENT.rgb,
      style: "spark",
    });
  }, [viewedIndex, viewedKey]);
  // The spell whose casting is underway (targets, costs): its rim races.
  const decision = state?.decision;
  const castingId = decision && decision.kind !== "priority" ? decision.source_id ?? null : null;
  const pulledKeys = useMemo(() => pulledEntryKeys(entries, viewedKey), [entries, viewedKey]);
  const pileCount = entries.length - pulledKeys.length;
  // A lone card has nothing to fan.
  const pileFanned = fanned && pileCount > 1;
  const geometry = useMemo(
    () => (frame ? pileGeometry(frame, pileCount, pileFanned) : null),
    [frame, pileCount, pileFanned],
  );
  // Pile entries count up from the front card; pulled ones line up beside
  // the viewed card, to the board side of it.
  const placements = useMemo(() => {
    if (!geometry) return new Map();
    const result = new Map();
    let depth = 0;
    for (const entry of entries) {
      if (pulledKeys.includes(entry.__timeline_key)) continue;
      result.set(entry.__timeline_key, {
        pulled: false,
        depth,
        x: Math.min(depth, MAX_VISIBLE_DEPTH) * geometry.width * DRIFT_SHARE,
        y: -Math.min(depth, MAX_VISIBLE_DEPTH) * geometry.step,
      });
      depth += 1;
    }
    const viewedY = result.get(viewedKey)?.y ?? 0;
    pulledKeys.forEach((key, index) => {
      result.set(key, {
        pulled: true,
        depth: 0,
        x: geometry.width * (1 + PULL_GAP_SHARE),
        y: viewedY + index * geometry.height * 0.22,
      });
    });
    return result;
  }, [entries, geometry, pulledKeys, viewedKey]);

  // The stack frame (FloatingCardPreview) sits right of the dock box: widen
  // that box to everything the pile covers, pulled-out cards included.
  const extent = active && geometry && frame?.dock
    ? Math.ceil(geometry.left - frame.dock.left + Math.max(
      geometry.width * (1 + Math.min(MAX_VISIBLE_DEPTH, Math.max(0, pileCount - 1)) * DRIFT_SHARE),
      pulledKeys.length > 0 ? geometry.width * (1 + PULL_GAP_SHARE + (1 + PULL_SCALE) / 2) : 0,
    ) + 12)
    : null;
  useLayoutEffect(() => {
    const dock = document.querySelector("[data-card-stack-anchor]");
    if (!dock) return undefined;
    if (extent == null) dock.style.removeProperty("--card-stack-extent");
    else dock.style.setProperty("--card-stack-extent", `${extent}px`);
    return () => dock.style.removeProperty("--card-stack-extent");
  }, [extent]);

  // Reserve only the resting pile footprint. Pulled-out/hovered cards may
  // expand over the board without making the battlefield chase the pointer.
  const laneWidth = active && geometry && frame?.dock
    ? Math.ceil(geometry.left - frame.dock.left
      + geometry.width * (1 + Math.min(MAX_VISIBLE_DEPTH, Math.max(0, entries.length - 1)) * DRIFT_SHARE) + 12)
    : 0;
  useLayoutEffect(() => {
    const dock = document.querySelector("[data-card-stack-anchor]");
    if (!dock) return undefined;
    dock.dataset.stackLaneWidth = String(laneWidth);
    window.dispatchEvent(new Event("ironsmith:stack-lane-changed"));
    return () => {
      delete dock.dataset.stackLaneWidth;
      window.dispatchEvent(new Event("ironsmith:stack-lane-changed"));
    };
  }, [laneWidth]);

  const selectedKey = useMemo(() => {
    const selected = selectedObjectId == null ? null : String(selectedObjectId);
    const match = selected != null && live.find((entry) => (
      String(entry.inspect_object_id ?? entry.id) === selected || String(entry.id) === selected
    ));
    return match ? match.__timeline_key : null;
  }, [live, selectedObjectId]);

  if (!active || !geometry || typeof document === "undefined") return null;

  const topKey = live[0]?.__timeline_key;
  const countLabel = ui("Stack entries: {0}", { 0: liveCount });
  // A chevron only opens the entry: it never switches the hotseat seat or
  // picks a target the way a click on the card can.
  const viewEntry = (index) => {
    const entry = live[index];
    if (!entry) return;
    onInspectObject?.(entry.inspect_object_id ?? entry.id, {
      source: "stack",
      stackEntry: entry,
      detailOnly: true,
    });
  };
  const place = liveCount > 1
    ? (viewedIndex === 0 ? "Top" : viewedIndex === liveCount - 1 ? "Bottom" : null)
    : null;
  return createPortal(
    <section
      className={cn("card-stack-pile", pileFanned && "card-stack-pile--fanned")}
      data-expanded={fanned ? "true" : undefined}
      onMouseEnter={() => setFanned(true)}
      onMouseLeave={() => setFanned(false)}
      style={{
        left: `${geometry.left}px`,
        top: `${geometry.top}px`,
        width: `${geometry.width}px`,
        height: `${geometry.height}px`,
        "--card-stack-hover-scale": geometry.hoverScale,
      }}
      data-card-stack-pile="true"
      data-stack-preview-anchor="true"
      data-inspector-stack-timeline
      aria-label={ui("Stack")}
    >
      <span className="sr-only">{countLabel}</span>
      <div
        className="card-stack-cards"
      >
        {entries.map((entry) => (
          <CardStackPileEntry
            // By occurrence, not by the engine's id: a spell re-issued as its
            // casting completes keeps this component and its rendered frame,
            // so finishing a payment changes nothing on screen.
            key={entry.__occurrence}
            entry={entry}
            occurrenceKey={entry.__occurrence}
            placement={placements.get(entry.__timeline_key)}
            isTop={entry.__timeline_key === topKey}
            isViewed={entry.__timeline_key === viewedKey}
            geometry={geometry}
            isActive={selectedKey != null && entry.__timeline_key === selectedKey}
            isCasting={castingId != null && !entry.ability_kind && (
              String(castingId) === String(entry.id) || String(castingId) === String(entry.inspect_object_id)
            )}
            onInspectObject={onInspectObject}
          />
        ))}
      </div>
      {entries.length > 0 ? (
        <nav
          className="card-stack-pager"
          aria-label={ui("Stack position")}
          data-empty={liveCount === 0 ? "true" : undefined}
        >
          <button
            type="button"
            className="card-stack-pager-button"
            disabled={viewedIndex <= 0}
            onClick={() => viewEntry(viewedIndex - 1)}
            aria-label={ui("Previous stack entry")}
            title={ui("Toward the top of the stack")}
          >
            <ChevronLeft aria-hidden="true" />
          </button>
          <span className="card-stack-pager-label" aria-live="polite">
            {viewedEntry ? (
              <span key={`kind-${viewedEntry.__occurrence}`} className="card-stack-pager-kind">
                {ui(stackEntryKindLabel(viewedEntry))}
              </span>
            ) : null}
            <span className="card-stack-pager-roll">
              <span key={viewedIndex} className="card-stack-pager-index" data-direction={viewDirection}>
                {viewedIndex + 1}
              </span>
            </span>
            <span key={`total-${liveCount}`} className="card-stack-pager-total">/ {Math.max(liveCount, 1)}</span>
            {place ? <span key={place} className="card-stack-pager-place">{ui(place)}</span> : null}
          </span>
          <button
            type="button"
            className="card-stack-pager-button"
            disabled={viewedIndex >= liveCount - 1}
            onClick={() => viewEntry(viewedIndex + 1)}
            aria-label={ui("Next stack entry")}
            title={ui("Toward the bottom of the stack")}
          >
            <ChevronRight aria-hidden="true" />
          </button>
        </nav>
      ) : null}
    </section>,
    document.body,
  );
}
