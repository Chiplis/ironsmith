import { playHoverCue } from "@/lib/audio/player";
import { HAND_ACTIVATE_SELECTED_EVENT, handCardPriorityActions } from '@/lib/hand-priority-action';
import { compressedHandSelection, reservedHandHalfWidth } from "@/lib/hand-selection-layout";
import useUiText from "@/i18n/useUiText";
import useKeyboardPointerSuspend from "@/hooks/useKeyboardPointerSuspend";
import { Fragment, useRef, useMemo, useEffect, useLayoutEffect, useCallback, useState } from "react";
import { useGame } from "@/context/GameContext";
import { useHover } from "@/context/HoverContext";
import { useDragActions, useDragSession } from "@/context/DragContext";
import useNewCards from "@/hooks/useNewCards";
import useManabrewHandScale, {
  MANABREW_HAND_CARD_BASE,
  MANABREW_HAND_FAN_PARAMS,
  useViewportHeight,
  useViewportWidth,
} from "@/hooks/useManabrewHandScale";
import { handSideReserve } from "@/lib/floating-dock-position";
import {
  CARD_FRAME_RENDER_HEIGHT,
  CARD_FRAME_RENDER_WIDTH,
} from "@/components/cards/MiniatureCardFrame";
import GameCard from "@/components/cards/GameCard";
import useHandReflow from "@/hooks/useHandReflow";
import useHandBattlefieldClearance from "@/hooks/useHandBattlefieldClearance";
import { samePlayerId } from "@/lib/player-display";
import { handCardSourcePoint, plainRect } from "@/lib/hand-drag-intent";
import {
  HAND_KEYBOARD_CAST_EVENT,
  handKeyboardCastNeedsPointer,
  handKeyboardCastPlan,
  keyboardPlacementDragArgs,
} from "@/lib/hand-cast-keyboard";

import { reconcilePseudoHand } from "@/lib/pseudo-hand";
import { setSelectedHandCardId, isHandOpen, handNavigationKeyAllowed, handKeyboardEntryCard, installHandNumberShortcut, onHandOpenChange, setHandOpen, useHandOpen, useHandNumbersVisible } from "@/lib/hand-open";

const HAND_ROULETTE_THRESHOLD = 10;
const HAND_ROULETTE_VISIBLE_CARDS = 7;
const HAND_ROULETTE_EDGE_PADDING = 12;
const HAND_ROULETTE_WRAP_GAP = 20;
const HAND_ROULETTE_CYCLE_COUNT = 3;
const HAND_ROULETTE_CENTER_CYCLE = 1;
const HAND_SELECTED_LAYOUT_Z_INDEX = 20000;
const HAND_DRAG_START_DISTANCE_SQ = 14 * 14;
// Safety fallback only; the flight completion event normally reveals the card.
const DRAW_TO_HAND_REVEAL_DELAY_MS = 3500;
// Leave room for staggered flights if the animation overlay is unavailable.
const DRAW_TO_HAND_REVEAL_STAGGER_MS = 150;
const HAND_ACTION_HOVER_EVENT = "ironsmith:hand-action-hover";
const HAND_HOVER_ACTIVATION_DELAY_MS = 35;

/** Map card_types array to a glow kind for hand display. */
function handGlowFromTypes(cardTypes) {
  if (!cardTypes || cardTypes.length === 0) return "spell";
  // Priority order: more specific types win
  if (cardTypes.includes("instant")) return "instant";
  if (cardTypes.includes("sorcery")) return "sorcery";
  if (cardTypes.includes("creature")) return "creature";
  if (cardTypes.includes("enchantment")) return "enchantment";
  if (cardTypes.includes("battle")) return "battle";
  if (cardTypes.includes("planeswalker")) return "planeswalker";
  if (cardTypes.includes("artifact")) return "artifact";
  if (cardTypes.includes("land")) return "land";
  return "spell";
}

/**
 * Build a map of objectId → actions for all interactable hand cards.
 * Also builds a list of "extra" pseudo-hand cards from non-hand zones.
 */
function buildPlayableMaps(state, player) {
  const handPlayable = new Map();   // objectId → actions[] (from hand)
  const extraPlayable = new Map();  // objectId → { name, card, actions[], fromZone, glowKind, ownerId }

  const actions =
    state?.decision?.kind === "priority"
    && samePlayerId(state?.decision?.player, state?.perspective)
    && Array.isArray(state?.decision?.actions)
      ? state.decision.actions
      : [];

  const handIds = new Set((player?.hand_cards || []).map((c) => Number(c.id)));

  // Build zone lookup for cards across all visible zones so pseudo-hand can
  // surface cross-owner play-from cards such as Ragavan hits in exile.
  const cardNameById = new Map();
  const cardSnapshotById = new Map();
  // Graveyard, exile, command and ante are owner zones, so the player whose
  // zone lists a card is the card's owner.
  const ownerById = new Map();
  const addZoneCards = (cards, ownerId) => {
    for (const card of cards || []) {
      const objId = Number(card?.id);
      if (!Number.isFinite(objId)) continue;
      cardNameById.set(objId, card.name);
      cardSnapshotById.set(objId, card);
      ownerById.set(objId, ownerId);
    }
  };
  for (const snapshotPlayer of state?.players || []) {
    const ownerId = snapshotPlayer?.id;
    addZoneCards(snapshotPlayer?.library_cards, ownerId);
    addZoneCards(snapshotPlayer?.graveyard_cards, ownerId);
    addZoneCards(snapshotPlayer?.exile_cards, ownerId);
    addZoneCards(snapshotPlayer?.command_cards, ownerId);
    addZoneCards(snapshotPlayer?.ante_cards, ownerId);
    addZoneCards(snapshotPlayer?.hand_cards, ownerId);
  }

  for (const action of actions) {
    if (action.object_id == null) {
      continue;
    }

    const objId = Number(action.object_id);
    const isHandCard = handIds.has(objId);
    const isHandInteraction =
      action.kind === "cast_spell"
      || action.kind === "play_land"
      || action.kind === "special_action"
      || action.kind === "activate_ability"
      || action.kind === "activate_mana_ability"
      || action.kind === "serum_powder_mulligan"
      || action.kind === "begin_with_gemstone_caverns";

    if (isHandCard && isHandInteraction) {
      // An abandoned payment search is unknown, not unaffordable: keep the card (white glow).
      if (state.decision.analysis_complete === true && action.payment_proven === false && !action.payment_unknown) continue;
      if (!handPlayable.has(objId)) handPlayable.set(objId, []);
      handPlayable.get(objId).push(action);
      continue;
    }

    // Card from another zone (graveyard flashback, exile, etc.)
    // Keep this list focused on cast/play actions so battlefield activations
    // don't show up as extra pseudo-hand cards.
    if (action.kind === "cast_spell" || action.kind === "play_land") {
      if (!extraPlayable.has(objId)) {
        const card = cardSnapshotById.get(objId);
        extraPlayable.set(objId, {
          name: cardNameById.get(objId) || action.label?.replace(/^(Cast|Play)\s+/i, "") || `Card ${objId}`,
          card: card || { id: objId, name: cardNameById.get(objId) || `Card ${objId}` },
          actions: [],
          fromZone: action.from_zone || "other",
          glowKind: card?.pseudo_hand_glow_kind || "extra",
          ownerId: ownerById.get(objId) ?? null,
        });
      }
      extraPlayable.get(objId).actions.push(action);
    }
  }

  // Surface non-hand cards that currently have permission to be played/cast
  // from their zone, even if they aren't payable right now.
  const addPseudoHandCandidates = (cards, fromZone) => {
    for (const card of cards || []) {
      if (!card?.show_in_pseudo_hand) continue;
      const objId = Number(card.id);
      if (!Number.isFinite(objId) || handIds.has(objId)) continue;
      if (!extraPlayable.has(objId)) {
        extraPlayable.set(objId, {
          name: card.name || cardNameById.get(objId) || `Card ${objId}`,
          card,
          actions: [],
          fromZone,
          glowKind: card.pseudo_hand_glow_kind || "extra",
          ownerId: ownerById.get(objId) ?? null,
        });
      }
    }
  };

  for (const snapshotPlayer of state?.players || []) {
    addPseudoHandCandidates(snapshotPlayer?.library_cards, "library");
    addPseudoHandCandidates(snapshotPlayer?.graveyard_cards, "graveyard");
    addPseudoHandCandidates(snapshotPlayer?.exile_cards, "exile");
    addPseudoHandCandidates(snapshotPlayer?.command_cards, "command");
    addPseudoHandCandidates(snapshotPlayer?.ante_cards, "ante");
  }

  return { handPlayable, extraPlayable };
}

// A hovered hand card is meant to read exactly like one on the table, so it
// grows until it occupies the frame renderer's own layout size instead of a
// fixed multiple of the resting card. Below that size the renderer has to
// shrink the finished frame, which is what made the hand's zoom look smaller
// than the battlefield's. The viewport still gets the last word so the grown
// card cannot run off a small screen.
function computeManabrewHoverScale(cardW, cardH, viewportHeight) {
  const target = Math.max(1, Math.min(
    CARD_FRAME_RENDER_WIDTH / Math.max(1, cardW),
    CARD_FRAME_RENDER_HEIGHT / Math.max(1, cardH),
  ));
  if (typeof window === "undefined" || !viewportHeight) return target;
  const widthRoom = Math.max(1, window.innerWidth - 24) / Math.max(1, cardW);
  const heightRoom = (viewportHeight * 0.78) / Math.max(1, cardH);
  return Math.max(1, Math.min(target, widthRoom, heightRoom));
}

function computeManabrewHandDimensions(scale, viewportHeight) {
  const cardW = Math.round(MANABREW_HAND_CARD_BASE.cardW * scale);
  const cardH = Math.round(MANABREW_HAND_CARD_BASE.cardH * scale);
  const hoverScale = computeManabrewHoverScale(cardW, cardH, viewportHeight);
  return {
    cardW,
    cardH,
    hoverScale,
    hoverLift: Math.round(MANABREW_HAND_FAN_PARAMS.hoverLift * scale),
    neighborPush: Math.round(MANABREW_HAND_FAN_PARAMS.neighborPush * scale),
    maxSpread: Math.round(MANABREW_HAND_FAN_PARAMS.maxSpread * scale),
    minSpread: Math.round(MANABREW_HAND_FAN_PARAMS.minSpread * scale),
    spreadWidth: Math.round(MANABREW_HAND_FAN_PARAMS.spreadWidth * scale),
  };
}

// Use the same available height as the local battlefield inspector, without
// changing the hand's hover placement or its compressed fan layout.
function useLocalPreviewHeight(enabled, viewportWidth, viewportHeight) {
  const [height, setHeight] = useState(null);
  useLayoutEffect(() => {
    if (!enabled) return undefined;
    const controls = document.querySelector('.topbar-shell');
    const board = document.querySelector('[data-my-zone] .my-zone-board-shell');
    const measure = () => {
      const top = Math.max(8, ...[controls, board].map(element => {
        const rect = element?.getBoundingClientRect();
        return rect?.width > 0 && rect.height > 0 ? rect.top : 8;
      }));
      const preferred = viewportWidth <= 1180 ? 460 : Math.min(680, Math.max(520, viewportWidth * .32));
      setHeight(Math.max(1, Math.min(preferred, viewportHeight - top - 8)));
    };
    measure();
    const observer = new ResizeObserver(measure);
    for (const element of [controls, board]) if (element) observer.observe(element);
    return () => observer.disconnect();
  }, [enabled, viewportWidth, viewportHeight]);
  return enabled ? height : null;
}

// Where the bottom-left navigation (Lobby, Build) ends. The desktop hand
// keeps its right edge for the decision dock and grows left up to here.
function useNavigationRightEdge(enabled) {
  const [right, setRight] = useState(null);
  useLayoutEffect(() => {
    if (!enabled) return undefined;
    let observed = null;
    const observer = new ResizeObserver(() => measure());
    const measure = () => {
      const nav = document.querySelector('.table-shell[data-focused-hud="true"] .home-navigation');
      if (nav !== observed) {
        if (observed) observer.unobserve(observed);
        if (nav) observer.observe(nav);
        observed = nav;
      }
      const rect = nav?.getBoundingClientRect();
      setRight(rect && rect.width > 0 ? Math.round(rect.right) : null);
    };
    measure();
    window.addEventListener("resize", measure);
    // The navigation mounts with the table, possibly after the hand.
    const retry = setTimeout(measure, 500);
    return () => { clearTimeout(retry); observer.disconnect(); window.removeEventListener("resize", measure); };
  }, [enabled]);
  return enabled ? right : null;
}

// Clears the fan's outermost card, whose rotation reaches past its slot.
const HAND_NAVIGATION_GAP = 30;
// Space between the real hand and the cards playable from other zones.
const HAND_ZONE_GAP_RATIO = 0.45;

function computeManabrewSpread(total, dims) {
  if (total <= 1) return 0;
  const zoneGap = dims.zoneGap || 0;
  if (dims.packWidth) {
    return Math.max(0, Math.min(
      dims.maxSpread,
      (dims.packWidth - zoneGap - dims.cardW) / (total - 1)
    ));
  }
  return Math.max(
    dims.minSpread,
    Math.min(dims.maxSpread, Math.floor((dims.spreadWidth - zoneGap - dims.cardW) / (total - 1)))
  );
}

function computeManabrewBaseLayout(total, dims) {
  if (total === 0) return [];
  if (total === 1) return [{ x: 0, drop: 0, rot: 0 }];

  const spread = computeManabrewSpread(total, dims);
  const totalWidth = (total - 1) * spread;
  const arcDeg = Math.min(MANABREW_HAND_FAN_PARAMS.maxArcDeg, total * 2.5);

  return Array.from({ length: total }, (_, index) => {
    const t = (index / (total - 1)) * 2 - 1;
    return {
      x: -totalWidth / 2 + index * spread,
      drop: (1 - Math.cos((t * Math.PI) / 2)) * (MANABREW_HAND_FAN_PARAMS.arcRadius * 0.015),
      rot: t * (arcDeg / 2),
    };
  });
}

function computeRouletteWidth(total, dims) {
  const visibleCards = Math.min(HAND_ROULETTE_VISIBLE_CARDS, total);
  const stride = computeManabrewSpread(total, dims);
  return Math.round(
    dims.cardW
    + Math.max(0, visibleCards - 1) * stride
    + (HAND_ROULETTE_EDGE_PADDING * 2 * (dims.cardW / MANABREW_HAND_CARD_BASE.cardW))
  );
}

function computeHandRowWidth(total, dims) {
  if (total <= 0) return 0;
  const stride = computeManabrewSpread(total, dims);
  return Math.round(dims.cardW + Math.max(0, total - 1) * stride + (dims.zoneGap || 0));
}

function buildHandCardRowStyle(index, total, { dims, activeIndex = null, activeIsPlayable = false, centerActive = false, spreadAroundActive = false } = {}) {
  const spread = computeManabrewSpread(total, dims);
  const baseLayout = computeManabrewBaseLayout(total, dims);
  const base = baseLayout[index] || { drop: 0, rot: 0 };
  const isActive = activeIndex === index;

  const compressed = dims.packWidth && spreadAroundActive
    ? compressedHandSelection(baseLayout, dims, activeIndex) : null;
  let pushX = 0;
  if (compressed) {
    pushX = compressed[index].x - base.x;
  } else if (isActive && centerActive && !activeIsPlayable) {
    // Keep the active hand card in the visual center, including at either
    // edge, so arrow-key reading never forces the player to chase the fan.
    const totalWidth = Math.max(0, (total - 1) * spread);
    const selectedCenter = -totalWidth / 2 + index * spread;
    pushX = -selectedCenter;
  } else if (!isActive && activeIndex !== null && activeIndex >= 0 && spreadAroundActive) {
    const sign = index < activeIndex ? -1 : 1;
    // Keep each rest just outside the enlarged card's footprint. Use the
    // actual rotated rectangle bounds so adjacent cards such as Lightning
    // Bolt remain readable without splitting the two sides unnecessarily far.
    const horizontalReach = (layout, scale) => {
      const angle = Math.abs(layout.rot) * Math.PI / 180;
      return scale * (
        (dims.cardW / 2 * Math.cos(angle))
        + (dims.cardH / 2 * Math.sin(angle))
      );
    };
    const activeReach = horizontalReach(baseLayout[activeIndex], dims.hoverScale);
    const clearance = Math.max(2, dims.cardW * 0.015);
    let sidePush = 0;
    baseLayout.forEach((layout, neighborIndex) => {
      if (Math.sign(neighborIndex - activeIndex) !== sign) return;
      const distance = Math.abs(neighborIndex - activeIndex) * spread;
      sidePush = Math.max(
        sidePush,
        activeReach + horizontalReach(layout, 0.94) + clearance - distance
      );
    });
    pushX = sign * Math.max(0, sidePush);
  }

  const fanRotate = isActive && centerActive && !activeIsPlayable ? "0deg" : `${base.rot.toFixed(2)}deg`;
  const fanTranslateX = `${pushX.toFixed(1)}px`;
  const fanTranslateY = isActive
    ? `${(-dims.hoverLift).toFixed(1)}px`
    : `${base.drop.toFixed(1)}px`;
  // De-emphasize the rest of the fan just enough to expose their art and
  // hover targets next to the active reading card.
  const cardScale = compressed ? compressed[index].scale : isActive
    ? dims.hoverScale
    : (activeIndex !== null && activeIndex >= 0 ? 0.94 : 1);

  return {
    flex: `0 0 ${dims.cardW}px`,
    width: `${dims.cardW}px`,
    minWidth: `${dims.cardW}px`,
    maxWidth: `${dims.cardW}px`,
    height: `${dims.cardH}px`,
    minHeight: `${dims.cardH}px`,
    maxHeight: `${dims.cardH}px`,
    marginLeft: index === 0 ? "0px" : `${(spread - dims.cardW).toFixed(1)}px`,
    zIndex: isActive ? HAND_SELECTED_LAYOUT_Z_INDEX : index + 2,
    "--card-rotate": fanRotate,
    "--card-translate-x": fanTranslateX,
    "--card-translate-y": fanTranslateY,
    "--card-scale": String(cardScale),
  };
}

function splitHandCardRowStyle(style, { scrollSnapAlign } = {}) {
  const {
    flex,
    width,
    minWidth,
    maxWidth,
    height,
    minHeight,
    maxHeight,
    marginLeft,
    zIndex,
    "--card-rotate": cardRotate,
    "--card-translate-x": cardTranslateX,
    "--card-translate-y": cardTranslateY,
    "--card-scale": cardScale,
  } = style;

  return {
    wrapperStyle: {
      flex,
      width,
      minWidth,
      maxWidth,
      height,
      minHeight,
      maxHeight,
      marginLeft,
      zIndex,
      scrollSnapAlign,
    },
    cardStyle: {
      flex,
      width: "100%",
      minWidth: "100%",
      maxWidth: "100%",
      height: "100%",
      minHeight: "100%",
      maxHeight: "100%",
      "--card-rotate": cardRotate,
      "--card-translate-x": cardTranslateX,
      "--card-translate-y": cardTranslateY,
      "--card-scale": cardScale,
    },
  };
}

function elevateHandCardWrapperStyle(wrapperStyle, isInspected) {
  if (!isInspected) return wrapperStyle;
  return {
    ...wrapperStyle,
    zIndex: HAND_SELECTED_LAYOUT_Z_INDEX,
  };
}

function addValuesToSet(current, values) {
  let next = current;
  for (const value of values) {
    if (next.has(value)) continue;
    if (next === current) next = new Set(current);
    next.add(value);
  }
  return next;
}

function rectContainsPoint(rect, x, y) {
  return (
    x >= rect.left
    && x <= rect.right
    && y >= rect.top
    && y <= rect.bottom
  );
}

function stableHandSlotObjectIdAtPoint(handList, hoverableHandObjectIds, selectedObjectIdKey, clientX, clientY) {
  const candidates = [];
  const items = handList.querySelectorAll(".hand-layout-item[data-hand-object-id]");

  for (const item of items) {
    const rect = item.getBoundingClientRect();
    if (!rectContainsPoint(rect, clientX, clientY)) continue;

    const objectId = item.getAttribute("data-hand-object-id");
    if (!objectId || !hoverableHandObjectIds.has(objectId)) continue;

    const centerX = rect.left + (rect.width / 2);
    const centerY = rect.top + (rect.height / 2);
    candidates.push({
      objectId,
      distance: Math.abs(clientX - centerX) + (Math.abs(clientY - centerY) * 0.35),
      isSelected: selectedObjectIdKey != null && objectId === selectedObjectIdKey,
    });
  }

  candidates.sort((a, b) => a.distance - b.distance);
  return candidates.find((candidate) => !candidate.isSelected)?.objectId
    || candidates[0]?.objectId
    || null;
}

export default function HandZone({
  player,
  selectedObjectId,
  isExpanded = false,
  layout = "fan",
  availableWidth = null,
}) {
  const ui = useUiText();
  const { state, multiplayer } = useGame();
  const { hoveredObjectId, hoveredLinkedObjectIds, activeHoveredLinkedObjectIds, clearHover, clearAnchoredCardPreview } = useHover();
  const { startDrag, updateDrag, endDrag } = useDragActions();
  const dragState = useDragSession();
  // A card being dragged out of the hand goes back to its tucked slot as a
  // ghost: the hover/inspection treatment it was wearing when the gesture
  // started would otherwise keep it raised over the field the drag is aiming
  // at. Only the rendering is suppressed, so the card resumes its reading
  // state once the gesture ends.
  const dragSourceObjectId = dragState?.objectId != null ? String(dragState.objectId) : null;
  const handScale = useManabrewHandScale(layout === "mobile-fullscreen");
  const viewportHeight = useViewportHeight();
  const viewportWidth = useViewportWidth();
  const dragThresholdRef = useRef(null);
  const activePointerIdRef = useRef(null);
  const dragHandlersRef = useRef(null);
  const dragScrollLockRef = useRef(null);
  const hoverSuppressedUntilRef = useRef(0);
  const [handDropHoverSuppressed, setHandHoverSuppressed] = useState(false);
  const hoverClearTimerRef = useRef(null);
  const hoverActivateTimerRef = useRef(null);
  const pointerHoverTargetRef = useRef(null);
  const keyboardNavigationRef = useRef(false);
  const handListRef = useRef(null);
  const handScrollRef = useRef(null);
  const centerCycleRef = useRef(null);
  const collapsedCardRectsRef = useRef(new Map());
  const rouletteCycleSpanRef = useRef(0);
  const rouletteRecenteringRef = useRef(false);
  const mobileSelectedPreviewRafRef = useRef(null);
  const drawRevealTimersRef = useRef(new Map());
  const tuckHideTimersRef = useRef(new Map());
  const [persistHiddenDrawCardIds, setPersistHiddenDrawCardIds] = useState(() => new Set());
  const [departingTuckCardIds, setDepartingTuckCardIds] = useState(() => new Set());
  const [seenHandTransitionIds, setSeenHandTransitionIds] = useState(() => new Set());
  const [handTransitionsHydrated, setHandTransitionsHydrated] = useState(false);
  const [menuHoveredHandObjectId, setMenuHoveredHandObjectId] = useState(null);
  const [hoveredHandObjectId, setHoveredHandObjectId] = useState(null);
  const [keyboardSelectedObjectId, setKeyboardSelectedObjectId] = useState(null);
  const [pinnedHandObjectId, setPinnedHandObjectId] = useState(null);
  const [mobileHandDismissed, setMobileHandDismissed] = useState(false);
  const [keyboardNavigationActive, setKeyboardNavigationActive] = useState(false);
  const rawHandCards = useMemo(
    () => (player?.can_view_hand && player?.hand_cards) || [],
    [player?.can_view_hand, player?.hand_cards]
  );
  const drawTransitionItems = useMemo(() => {
    const items = [];
    const playerKeys = new Set(
      [player?.id, player?.index]
        .filter((value) => value != null)
        .map((value) => String(value))
    );
    for (const transition of state?.zone_transitions || []) {
      const fromZone = String(transition?.from_zone ?? transition?.fromZone ?? "").trim().toLowerCase();
      const toZone = String(transition?.to_zone ?? transition?.toZone ?? "").trim().toLowerCase();
      if (fromZone !== "library" || toZone !== "hand") continue;
      const ownerKey = transition?.owner ?? transition?.controller;
      if (playerKeys.size > 0 && ownerKey != null && !playerKeys.has(String(ownerKey))) continue;
      const transitionId = transition?.id;
      if (transitionId == null) continue;
      const objectId = transition?.new_object_id ?? transition?.newObjectId ?? transition?.card?.id ?? null;
      if (objectId != null) items.push({ transitionId: String(transitionId), objectId: String(objectId) });
    }
    return items;
  }, [player?.id, player?.index, state?.zone_transitions]);
  const tuckTransitionItems = useMemo(() => {
    const items = [];
    const playerKeys = new Set(
      [player?.id, player?.index]
        .filter((value) => value != null)
        .map((value) => String(value))
    );
    for (const transition of state?.zone_transitions || []) {
      const fromZone = String(transition?.from_zone ?? transition?.fromZone ?? "").trim().toLowerCase();
      const toZone = String(transition?.to_zone ?? transition?.toZone ?? "").trim().toLowerCase();
      if (fromZone !== "hand" || toZone !== "library") continue;
      const ownerKey = transition?.owner ?? transition?.controller;
      if (playerKeys.size > 0 && ownerKey != null && !playerKeys.has(String(ownerKey))) continue;
      const transitionId = transition?.id;
      if (transitionId == null) continue;
      const objectId = transition?.old_object_id
        ?? transition?.oldObjectId
        ?? transition?.card?.id
        ?? transition?.new_object_id
        ?? transition?.newObjectId
        ?? null;
      if (objectId != null) items.push({ transitionId: String(transitionId), objectId: String(objectId) });
    }
    return items;
  }, [player?.id, player?.index, state?.zone_transitions]);
  const rawHandCardIdsSignature = useMemo(
    () => rawHandCards.map((card) => String(card.id)).join("|"),
    [rawHandCards]
  );
  const rawHandCardIdSet = useMemo(
    () => new Set(rawHandCards.map((card) => String(card.id))),
    [rawHandCards]
  );
  const pendingDrawCardIds = useMemo(() => {
    if (!player?.can_view_hand || !handTransitionsHydrated
      || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return new Set();
    const ids = new Set();
    for (const item of drawTransitionItems) {
      if (seenHandTransitionIds.has(item.transitionId)) continue;
      if (!rawHandCardIdSet.has(item.objectId)) continue;
      ids.add(item.objectId);
    }
    return ids;
  }, [drawTransitionItems, handTransitionsHydrated, player?.can_view_hand, rawHandCardIdSet, seenHandTransitionIds]);
  useLayoutEffect(() => {
    void rawHandCardIdsSignature;
    if (!player?.can_view_hand) return undefined;

    const transitionItems = [...drawTransitionItems, ...tuckTransitionItems];
    if (!handTransitionsHydrated) {
      const transitionIds = transitionItems.map((item) => item.transitionId);
      queueMicrotask(() => {
        setSeenHandTransitionIds((current) => addValuesToSet(current, transitionIds));
        setHandTransitionsHydrated(true);
      });
      return undefined;
    }

    const addedHiddenIds = [];
    const departingHiddenIds = [];
    const newlySeenTransitionIds = [];
    const visibleHandIds = new Set(rawHandCards.map((card) => String(card.id)));
    for (const item of drawTransitionItems) {
      if (seenHandTransitionIds.has(item.transitionId)) continue;
      newlySeenTransitionIds.push(item.transitionId);
      if (!visibleHandIds.has(item.objectId) || drawRevealTimersRef.current.has(item.objectId)) continue;
      if (!window.matchMedia("(prefers-reduced-motion: reduce)").matches) addedHiddenIds.push(item.objectId);
    }
    for (const item of tuckTransitionItems) {
      if (seenHandTransitionIds.has(item.transitionId)) continue;
      newlySeenTransitionIds.push(item.transitionId);
      if (!visibleHandIds.has(item.objectId) || tuckHideTimersRef.current.has(item.objectId)) continue;
      departingHiddenIds.push(item.objectId);
    }
    if (newlySeenTransitionIds.length === 0 && addedHiddenIds.length === 0 && departingHiddenIds.length === 0) {
      return undefined;
    }

    addedHiddenIds.forEach((id, index) => {
      const delay = DRAW_TO_HAND_REVEAL_DELAY_MS + (index * DRAW_TO_HAND_REVEAL_STAGGER_MS);
      const timerId = window.setTimeout(() => {
        drawRevealTimersRef.current.delete(id);
        setPersistHiddenDrawCardIds((current) => {
          if (!current.has(id)) return current;
          const next = new Set(current);
          next.delete(id);
          return next;
        });
      }, delay);
      drawRevealTimersRef.current.set(id, timerId);
    });
    departingHiddenIds.forEach((id) => {
      const timerId = window.setTimeout(() => {
        tuckHideTimersRef.current.delete(id);
        setDepartingTuckCardIds((current) => {
          if (!current.has(id)) return current;
          const next = new Set(current);
          next.delete(id);
          return next;
        });
      }, 1080);
      tuckHideTimersRef.current.set(id, timerId);
    });
    queueMicrotask(() => {
      setSeenHandTransitionIds((current) => addValuesToSet(current, newlySeenTransitionIds));
      setPersistHiddenDrawCardIds((current) => {
        let next = current;
        for (const id of addedHiddenIds) {
          if (next.has(id)) continue;
          if (next === current) next = new Set(current);
          next.add(id);
        }
        return next;
      });
      setDepartingTuckCardIds((current) => {
        let next = current;
        for (const id of departingHiddenIds) {
          if (next.has(id)) continue;
          if (next === current) next = new Set(current);
          next.add(id);
        }
        return next;
      });
    });

    return undefined;
  }, [
    drawTransitionItems,
    handTransitionsHydrated,
    player?.can_view_hand,
    rawHandCardIdsSignature,
    rawHandCards,
    seenHandTransitionIds,
    tuckTransitionItems,
  ]);
  useEffect(() => {
    const visibleIds = new Set(rawHandCards.map((card) => String(card.id)));
    const staleDrawIds = [];
    for (const id of persistHiddenDrawCardIds) {
      if (visibleIds.has(id)) continue;
      staleDrawIds.push(id);
      const timerId = drawRevealTimersRef.current.get(id);
      if (timerId != null) window.clearTimeout(timerId);
      drawRevealTimersRef.current.delete(id);
    }
    const staleTuckIds = [];
    for (const id of departingTuckCardIds) {
      if (visibleIds.has(id)) continue;
      staleTuckIds.push(id);
      const timerId = tuckHideTimersRef.current.get(id);
      if (timerId != null) window.clearTimeout(timerId);
      tuckHideTimersRef.current.delete(id);
    }
    if (staleDrawIds.length === 0 && staleTuckIds.length === 0) return;
    queueMicrotask(() => {
      setPersistHiddenDrawCardIds((current) => {
        let next = current;
        for (const id of staleDrawIds) {
          if (!next.has(id)) continue;
          if (next === current) next = new Set(current);
          next.delete(id);
        }
        return next;
      });
      setDepartingTuckCardIds((current) => {
        let next = current;
        for (const id of staleTuckIds) {
          if (!next.has(id)) continue;
          if (next === current) next = new Set(current);
          next.delete(id);
        }
        return next;
      });
    });
  }, [departingTuckCardIds, persistHiddenDrawCardIds, rawHandCards]);
  useLayoutEffect(() => {
    const reveal = (event) => {
      const id = String(event.detail.objectId);
      window.clearTimeout(drawRevealTimersRef.current.get(id));
      drawRevealTimersRef.current.delete(id);
      setPersistHiddenDrawCardIds(current => {
        if (!current.has(id)) return current;
        const next = new Set(current);
        next.delete(id);
        return next;
      });
    };
    window.addEventListener("ironsmith:hand-flight-landed", reveal);
    return () => window.removeEventListener("ironsmith:hand-flight-landed", reveal);
  }, []);
  const hiddenDrawCardIds = useMemo(() => {
    const ids = new Set(departingTuckCardIds);
    for (const id of persistHiddenDrawCardIds) {
      ids.add(id);
    }
    for (const id of pendingDrawCardIds) {
      ids.add(id);
    }
    return ids;
  }, [departingTuckCardIds, pendingDrawCardIds, persistHiddenDrawCardIds]);
  useEffect(() => () => {
    for (const timerId of drawRevealTimersRef.current.values()) {
      window.clearTimeout(timerId);
    }
    for (const timerId of tuckHideTimersRef.current.values()) {
      window.clearTimeout(timerId);
    }
    drawRevealTimersRef.current.clear();
    tuckHideTimersRef.current.clear();
  }, []);
  // Reserve an invisible slot during the card flight so revealing it does not
  // change the fan geometry. Track visible cards separately for their entrance.
  const reserveDrawSlots = layout !== "vertical-rail";
  const handCards = useMemo(() => {
    const excludedIds = reserveDrawSlots ? departingTuckCardIds : hiddenDrawCardIds;
    return excludedIds.size === 0
      ? rawHandCards
      : rawHandCards.filter((card) => !excludedIds.has(String(card.id)));
  }, [departingTuckCardIds, hiddenDrawCardIds, rawHandCards, reserveDrawSlots]);
  const previousExpandedRef = useRef(isExpanded);
  const visibleHandCardIds = handCards
    .filter((card) => !hiddenDrawCardIds.has(String(card.id)))
    .map((card) => card.id);
  const { newIds, bumpedIds } = useNewCards(visibleHandCardIds);

  const isMe = player?.id === state?.perspective;

  const actionsPausedForSync = Boolean(multiplayer?.matchStarted && multiplayer?.submittingAction);
  const [pseudoHandCache, setPseudoHandCache] = useState({ state: null, perspective: null, cards: new Map() });
  const { handPlayable, extraPlayable } = useMemo(() => {
    const maps = isMe
      ? buildPlayableMaps(state, player)
      : { handPlayable: new Map(), extraPlayable: new Map() };
    const previous = pseudoHandCache;
    maps.extraPlayable = reconcilePseudoHand(
      previous.perspective === state?.perspective ? previous.cards : new Map(),
      maps.extraPlayable,
      state,
    );
    if (!isMe) maps.extraPlayable.clear();
    return maps;
  }, [isMe, state, player, pseudoHandCache]);
  if (pseudoHandCache.state !== state) {
    setPseudoHandCache({ state, perspective: state?.perspective, cards: extraPlayable });
  }
  const displayedHandPlayable = useMemo(
    () => actionsPausedForSync ? new Map() : handPlayable,
    [actionsPausedForSync, handPlayable]
  );
  const priorityActionObjectIds = useMemo(() => {
    const ids = new Set();
    const decision = state?.decision;
    if (!decision || decision.kind !== "priority" || !samePlayerId(decision.player, state?.perspective)) {
      return ids;
    }
    for (const action of decision.actions || []) {
      if (action.kind === "pass_priority" || action.object_id == null) continue;
      ids.add(String(action.object_id));
    }
    return ids;
  }, [state?.decision, state?.perspective]);

  // Extra playable cards as array for rendering
  const extraCards = useMemo(() => {
    const cards = [];
    for (const [objId, data] of extraPlayable) {
      cards.push({
        id: objId,
        name: data.name,
        card: data.card,
        fromZone: data.fromZone,
        actions: actionsPausedForSync ? [] : data.actions,
        glowKind: data.glowKind,
        ownerId: data.ownerId,
      });
    }
    return cards;
  }, [actionsPausedForSync, extraPlayable]);
  const hoverableHandObjectIds = useMemo(() => {
    const ids = new Set();
    for (const card of handCards) {
      if (!hiddenDrawCardIds.has(String(card.id))) ids.add(String(card.id));
    }
    for (const extra of extraCards) ids.add(String(extra.id));
    return ids;
  }, [extraCards, handCards, hiddenDrawCardIds]);
  useEffect(() => {
    if (typeof window === "undefined") return undefined;
    const handleHandActionHover = (event) => {
      if (performance.now() < hoverSuppressedUntilRef.current) return;
      const rawObjectId = event?.detail?.objectId ?? null;
      const normalizedObjectId = rawObjectId != null ? String(rawObjectId) : null;
      const lifted = Boolean(normalizedObjectId && hoverableHandObjectIds.has(normalizedObjectId));
      setMenuHoveredHandObjectId(lifted ? normalizedObjectId : null);
      // Claiming the hover tells the menu this card already has a readable
      // surface here, so it can leave the frame preview closed.
      if (lifted && event.detail) event.detail.claimed = true;
    };
    window.addEventListener(HAND_ACTION_HOVER_EVENT, handleHandActionHover);
    return () => {
      window.removeEventListener(HAND_ACTION_HOVER_EVENT, handleHandActionHover);
    };
  }, [hoverableHandObjectIds]);
  // Decision options use the shared hover context; priority action groups
  // also dispatch the explicit hand-hover event. Both use the normal fan.
  const optionHoveredHandObjectId = hoverableHandObjectIds.has(String(hoveredObjectId))
    ? String(hoveredObjectId)
    : state?.decision?.kind === "mana_payment"
      ? [...activeHoveredLinkedObjectIds].find(id => hoverableHandObjectIds.has(id))
      : null;
  const activeMenuHoveredHandObjectId = optionHoveredHandObjectId || (
    menuHoveredHandObjectId && hoverableHandObjectIds.has(menuHoveredHandObjectId)
      ? menuHoveredHandObjectId
      : null
  );
  const selectedObjectIdKey = selectedObjectId != null ? String(selectedObjectId) : null;
  const handLayoutSignature = useMemo(
    () => [
      handCards.map((card) => card.id).join("|"),
      extraCards.map((card) => `extra-${card.id}`).join("|"),
      layout,
      handScale.toFixed(3),
    ].join("::"),
    [extraCards, handCards, handScale, layout]
  );
  const renderedHandCardCount = handCards.length + extraCards.length;
  const hasExtra = extraCards.length > 0;
  const isMobileFan = layout === "mobile-fan" || layout === "mobile-fullscreen";
  // A fresh menu hover is intentional even after an outside click dismissed
  // the fan. Keep drag/drop suppression, but let the menu raise its card.
  const handHoverSuppressed = handDropHoverSuppressed
    || (isMobileFan && mobileHandDismissed && !activeMenuHoveredHandObjectId);
  const isVerticalRail = layout === "vertical-rail";
  const localPreviewHeight = useLocalPreviewHeight(
    (layout === 'fan' || layout === 'mobile-fan') && !(availableWidth > 0), viewportWidth, viewportHeight
  );
  const navigationRight = useNavigationRightEdge(
    (layout === "fan" || layout === "mobile-fan") && !(availableWidth > 0)
  );
  // Cards playable from another zone sit apart from the real hand: a fixed
  // gap the fan's overlap cannot close, carved out of the same width.
  const hasZoneGap = hasExtra && handCards.length > 0;
  const handDimensions = useMemo(() => {
    const baseDimensions = computeManabrewHandDimensions(handScale, viewportHeight);
    const dimensions = {
      ...baseDimensions,
      zoneGap: hasZoneGap ? Math.round(baseDimensions.cardW * HAND_ZONE_GAP_RATIO) : 0,
    };
    // The fullscreen hand is already sized for reading. Desktop's upward lift
    // would move its title above the safe header on short landscape phones.
    if (layout === "mobile-fullscreen") {
      return { ...dimensions, hoverLift: 0, hoverScale: 1.05 };
    }
    if (layout === "mobile-fan" && availableWidth > 0) {
      return { ...dimensions, minSpread: 0, spreadWidth: Math.max(dimensions.cardW, availableWidth - 48) };
    }
    // Desktop renders the fanned hand without an availableWidth (phones pass
    // one and are handled above).
    if ((layout === "fan" || layout === "mobile-fan") && viewportWidth > 0) {
      // Fixed desktop hand width: centred, leaving room on the right for the
      // decision dock. Cards squeeze together inside it (see
      // computeManabrewSpread) instead of growing the row.
      const reserve = handSideReserve(viewportWidth);
      // The right edge stays where the dock expects it; the left edge starts
      // just past the navigation (Lobby, Build), which never moves.
      const left = navigationRight == null ? reserve : navigationRight + HAND_NAVIGATION_GAP;
      const right = viewportWidth - reserve;
      const packWidth = Math.min(
        dimensions.spreadWidth,
        Math.max(dimensions.cardW * 2, right - left - 32)
      );
      // Centre the packed fan in its lane, never past the reserved right edge.
      const centerShift = Math.round(Math.min(right - packWidth / 2 - 16, (left + right) / 2) - viewportWidth / 2);
      const hoverScale = localPreviewHeight == null ? dimensions.hoverScale : Math.min(
        localPreviewHeight / dimensions.cardH,
        (localPreviewHeight * 63 / 88) / dimensions.cardW
      );
      return { ...dimensions, packWidth, hoverScale, centerShift };
    }
    return dimensions;
  }, [handScale, viewportHeight, viewportWidth, layout, availableWidth, localPreviewHeight, navigationRight, hasZoneGap]);
  // The shell is centred on the screen; the lane's own centre may sit left of that.
  useLayoutEffect(() => {
    const shell = handListRef.current?.closest(".hand-reveal-shell");
    if (!shell) return undefined;
    shell.style.setProperty("--hand-center-shift", `${handDimensions.centerShift ?? 0}px`);
    return () => shell.style.removeProperty("--hand-center-shift");
  }, [handDimensions.centerShift]);
  const isRoulette = !isVerticalRail && !isMobileFan && !handDimensions.packWidth
    && renderedHandCardCount >= HAND_ROULETTE_THRESHOLD;
  // Only one interaction source may drive the fan at a time. In particular,
  // do not combine a stale keyboard selection with a newly hovered card while
  // the pointer is taking control back from the arrow-key mode.
  const interactionObjectId = keyboardNavigationActive
    ? keyboardSelectedObjectId
    : hoveredHandObjectId;
  useEffect(() => {
    if (interactionObjectId != null && activePointerIdRef.current == null && !dragState && !handHoverSuppressed) {
      playHoverCue(interactionObjectId);
    }
  }, [interactionObjectId, dragState, handHoverSuppressed]);
  const activeFanObjectId = dragState || handHoverSuppressed
    ? null
    : keyboardNavigationActive
      ? keyboardSelectedObjectId
      : activeMenuHoveredHandObjectId
        || interactionObjectId
        || pinnedHandObjectId
        || selectedObjectIdKey;
  const activeFanIndex = useMemo(() => {
    if (!activeFanObjectId) return null;
    const handIndex = handCards.findIndex((card) => String(card.id) === activeFanObjectId);
    if (handIndex >= 0) return handIndex;
    const extraIndex = extraCards.findIndex((card) => String(card.id) === activeFanObjectId);
    return extraIndex >= 0 ? handCards.length + extraIndex : null;
  }, [activeFanObjectId, extraCards, handCards]);
  const activeFanIsPlayable = useMemo(() => {
    if (!activeFanObjectId) return false;
    const handCard = handCards.find((card) => String(card.id) === activeFanObjectId);
    if (handCard) return (displayedHandPlayable.get(Number(handCard.id)) || []).length > 0;
    const extra = extraCards.find((card) => String(card.id) === activeFanObjectId);
    return Boolean(extra?.actions?.length);
  }, [activeFanObjectId, extraCards, handCards, displayedHandPlayable]);
  // Both pointer hover and keyboard focus keep the card in its slot. Explicit
  // click selection also uses the same in-place reading treatment.
  const activeFanShouldCenter = false;
  const activeFanShouldSpread = Boolean(activeFanObjectId);
  const rouletteWidth = useMemo(
    () => computeRouletteWidth(renderedHandCardCount, handDimensions),
    [handDimensions, renderedHandCardCount]
  );
  const nonRouletteWidth = useMemo(
    () => computeHandRowWidth(renderedHandCardCount, handDimensions) + 32,
    [handDimensions, renderedHandCardCount]
  );
  const surfaceWidth = isVerticalRail
    ? "100%"
    : handDimensions.packWidth
    ? `min(${Math.min(nonRouletteWidth, Math.round(handDimensions.packWidth) + 32)}px, 100%)`
    : isMobileFan
    ? `min(${nonRouletteWidth}px, 100%)`
    : isRoulette
    ? `min(${rouletteWidth}px, calc(100vw - 290px))`
    : `min(${nonRouletteWidth}px, 100%)`;
  const rouletteCycleIndexes = isRoulette
    ? Array.from({ length: HAND_ROULETTE_CYCLE_COUNT }, (_, index) => index)
    : [HAND_ROULETTE_CENTER_CYCLE];
  const handEntries = useMemo(() => {
    const entries = handCards.map((card, visualIndex) => ({
      kind: "hand",
      key: `hand-${card.id}`,
      card,
      visualIndex,
    }));
    if (hasExtra && handCards.length > 0) {
      entries.push({ kind: "separator", key: "separator" });
    }
    for (let extraIndex = 0; extraIndex < extraCards.length; extraIndex += 1) {
      const extra = extraCards[extraIndex];
      entries.push({
        kind: "extra",
        key: `extra-${extra.id}`,
        extra,
        visualIndex: handCards.length + extraIndex,
      });
    }
    return entries;
  }, [extraCards, handCards, hasExtra]);

  useHandReflow(handListRef, handLayoutSignature, isRoulette || isVerticalRail);

  useLayoutEffect(() => {
    // Preserve each card's settled position in the collapsed fan. Pointerdown
    // happens after the fan has opened, so measuring there would anchor the
    // cast arrow to the enlarged/raised card instead of its resting slot.
    if (isExpanded || dragState) return;
    const measurementRoot = isRoulette ? centerCycleRef.current : handListRef.current;
    if (!measurementRoot) return;
    const nextRects = new Map();
    for (const item of measurementRoot.querySelectorAll(".hand-layout-item[data-hand-object-id]")) {
      const cardElement = item.querySelector(":scope > .game-card.hand-card");
      const rect = plainRect(cardElement?.getBoundingClientRect?.());
      if (rect) nextRects.set(String(item.dataset.handObjectId), rect);
    }
    if (nextRects.size > 0) collapsedCardRectsRef.current = nextRects;
  }, [dragState, handLayoutSignature, isExpanded, isRoulette]);

  const handleCardClick = useCallback((event, card) => {
    const cardId = String(card.id);
    // Clicking the same pinned hand card is the direct, reversible way to
    // leave inspection without affecting any field-card selection.
    if (pinnedHandObjectId === cardId) {
      setPinnedHandObjectId(null);
      setKeyboardSelectedObjectId(null);
      keyboardNavigationRef.current = false;
      setKeyboardNavigationActive(false);
      clearHover();
      clearAnchoredCardPreview();
      return;
    }

    setKeyboardSelectedObjectId(cardId);
    setPinnedHandObjectId(cardId);
    keyboardNavigationRef.current = true;
    setKeyboardNavigationActive(true);
    event.currentTarget?.focus?.({ preventScroll: true });
    clearHover();
    clearAnchoredCardPreview();
    window.dispatchEvent(new CustomEvent("ironsmith:hand-inspection", { detail: { locked: true } }));
  }, [clearAnchoredCardPreview, clearHover, pinnedHandObjectId]);

  useEffect(() => {
    if (!isMobileFan && pinnedHandObjectId == null) return undefined;

    const dismissPinnedHandCard = (event) => {
      const target = event.target;
      // The main hand action must retain its selection until click submits it.
      if (target instanceof Element && target.closest('[data-hand-primary-action]')) return;
      // The floating inspector owns its ability clicks. Dismissing the hand
      // broadcasts hand-inspection and closes that frame during pointer-down,
      // before the ability's click handler can submit anything (even with an
      // empty mobile fan).
      if (target instanceof Element && target.closest(".floating-card-preview")) return;
      if (isMobileFan) {
        const surface = handListRef.current?.closest(".mobile-mtga-hand-fan")
          || handListRef.current?.closest(".hand-zone-surface");
        if (surface?.contains(target)) {
          setMobileHandDismissed(false);
          return;
        }
        // Touch hover has no mouseleave. Clear every source of fan expansion,
        // including pending hover work that could lift a card after dismissal.
        setMobileHandDismissed(true);
        window.clearTimeout(hoverActivateTimerRef.current);
        window.clearTimeout(hoverClearTimerRef.current);
        pointerHoverTargetRef.current = null;
        setHoveredHandObjectId(null);
        setMenuHoveredHandObjectId(null);
      }
      // Another hand card owns its own click path and replaces the selection;
      // only clicks outside the hand-card surface dismiss the current one.
      if (!isMobileFan && target instanceof Element && target.closest(".game-card.hand-card")) return;
      // The desktop dock also uses the mobile fan, so this runs for every
      // click. With nothing pinned there is no hand inspection to release;
      // clearing hover and broadcasting here would drop the field card's
      // frame on pointer-down only for its own click to reopen it.
      if (pinnedHandObjectId == null) return;
      setPinnedHandObjectId(null);
      setKeyboardSelectedObjectId(null);
      keyboardNavigationRef.current = false;
      setKeyboardNavigationActive(false);
      clearHover();
      clearAnchoredCardPreview();
      window.dispatchEvent(new CustomEvent("ironsmith:hand-inspection", { detail: { locked: false } }));
    };

    window.addEventListener("pointerdown", dismissPinnedHandCard, true);
    return () => window.removeEventListener("pointerdown", dismissPinnedHandCard, true);
  }, [clearAnchoredCardPreview, clearHover, isMobileFan, pinnedHandObjectId]);

  // Put every card back at rest: the keyboard selection, its focus lift and any
  // preview. Closing the hand only does this for a docked reveal shell, and a
  // card reached by number or arrow keys must settle wherever the hand sits.
  const putHandDown = useCallback(() => {
    setHandOpen(false);
    if (handListRef.current?.contains(document.activeElement)) document.activeElement.blur();
    keyboardNavigationRef.current = false;
    setKeyboardNavigationActive(false);
    setKeyboardSelectedObjectId(null);
    setPinnedHandObjectId(null);
    clearHover();
    clearAnchoredCardPreview();
  }, [clearAnchoredCardPreview, clearHover]);

  const handleKeyboardCardActivate = useCallback((event, card, plays, glowKind) => {
    const plan = handKeyboardCastPlan({ actions: plays, card });
    if (plan) {
      // Holding the card drops it back into its slot, so the layout item —
      // the slot itself, which the selection lift never moves — anchors the
      // arrow where the card actually is.
      const element = (
        event.currentTarget?.closest?.(".hand-layout-item")
        || event.currentTarget?.closest?.(".game-card")
        || event.currentTarget
      );
      const rect = plainRect(element?.getBoundingClientRect?.());
      // Activating a card tucks the rest of the keyboard-opened hand away.
      putHandDown();
      // A battlefield slot is the one thing the key press cannot decide, so the
      // card stays held and the slot follows the mouse until it is released.
      if (handKeyboardCastNeedsPointer(plan)) {
        startDrag(...keyboardPlacementDragArgs({ card, actions: plan.actions, glowKind, rect }));
        return;
      }
      // Everything else is the same request a released drag makes: one way to
      // play it casts at once, several open the picker.
      window.dispatchEvent(new CustomEvent(HAND_KEYBOARD_CAST_EVENT, {
        detail: {
          objectId: card.id,
          cardName: card.name,
          card: { ...card, id: card.id, name: card.name },
          actions: plan.actions,
          glowKind,
          anchorRect: rect,
        },
      }));
      return;
    }

    setHandOpen(false);
    const targetDecision = state?.decision?.kind === "targets" ? state.decision : null;
    const targetId = Number(card?.id);
    const legalTarget = targetDecision?.requirements?.some((requirement) =>
      (requirement.legal_targets || []).some((target) =>
        target.kind === "object" && Number(target.object) === targetId
      )
    );
    if (legalTarget) {
      event.preventDefault();
      window.dispatchEvent(new CustomEvent("ironsmith:target-choice", {
        detail: { target: { kind: "object", object: targetId } },
      }));
      return;
    }
    handleCardClick(event, card);
  }, [handleCardClick, putHandDown, startDrag, state]);

  const handleCardDoubleClick = (event, card, plays, glowKind) => {
    if (!plays.length) return;
    event.preventDefault();
    event.stopPropagation();
    setHandOpen(false);
    window.dispatchEvent(new CustomEvent(HAND_KEYBOARD_CAST_EVENT, {
      detail: { objectId: card.id, cardName: card.name, card, actions: plays, glowKind,
        anchorRect: plainRect(event.currentTarget?.getBoundingClientRect?.()) },
    }));
  };

  const releaseDragScrollLock = useCallback(() => {
    const scrollLock = dragScrollLockRef.current;
    if (!scrollLock) return;
    const { element, touchAction, overscrollBehavior } = scrollLock;
    if (element) {
      element.style.touchAction = touchAction;
      element.style.overscrollBehavior = overscrollBehavior;
    }
    dragScrollLockRef.current = null;
  }, []);

  const clearPendingDragListeners = () => {
    const handlers = dragHandlersRef.current;
    if (!handlers) return;
    document.removeEventListener("pointermove", handlers.onMove);
    document.removeEventListener("pointerup", handlers.onUp);
    document.removeEventListener("pointercancel", handlers.onCancel);
    dragHandlersRef.current = null;
    activePointerIdRef.current = null;
    releaseDragScrollLock();
  };

  useEffect(() => {
    return () => {
      if (hoverClearTimerRef.current) {
        clearTimeout(hoverClearTimerRef.current);
        hoverClearTimerRef.current = null;
      }
      if (hoverActivateTimerRef.current) {
        clearTimeout(hoverActivateTimerRef.current);
        hoverActivateTimerRef.current = null;
      }
      const handlers = dragHandlersRef.current;
      if (!handlers) return;
      document.removeEventListener("pointermove", handlers.onMove);
      document.removeEventListener("pointerup", handlers.onUp);
      document.removeEventListener("pointercancel", handlers.onCancel);
      dragHandlersRef.current = null;
      activePointerIdRef.current = null;
      releaseDragScrollLock();
    };
  }, [releaseDragScrollLock]);

  useLayoutEffect(() => {
    const handList = handListRef.current;
    if (!handList) return undefined;

    const clearSelectedPreviewVars = () => {
      const cards = handList.querySelectorAll(".game-card.hand-card");
      for (const node of cards) {
        node.style.removeProperty("--mobile-hand-selected-shift-x");
        node.style.removeProperty("--mobile-hand-selected-shift-y");
      }
    };

    clearSelectedPreviewVars();

    if (!isMobileFan || selectedObjectId == null || typeof window === "undefined") {
      return clearSelectedPreviewVars;
    }

    mobileSelectedPreviewRafRef.current = window.requestAnimationFrame(() => {
      mobileSelectedPreviewRafRef.current = null;
      const selectedCard = handList.querySelector(".game-card.hand-card.inspected");
      if (!selectedCard) return;

      const rect = selectedCard.getBoundingClientRect();
      const viewportWidth = window.innerWidth;
      const targetCenterX = Math.min(
        viewportWidth - rect.width * 0.65,
        Math.max(rect.width * 0.65, viewportWidth * 0.46)
      );
      const shiftX = Math.max(-260, Math.min(260, targetCenterX - (rect.left + (rect.width / 2))));
      const shiftY = Math.max(78, Math.min(116, window.innerHeight * 0.24));

      selectedCard.style.setProperty("--mobile-hand-selected-shift-x", `${shiftX.toFixed(1)}px`);
      selectedCard.style.setProperty("--mobile-hand-selected-shift-y", `${shiftY.toFixed(1)}px`);
    });

    return () => {
      if (mobileSelectedPreviewRafRef.current != null) {
        cancelAnimationFrame(mobileSelectedPreviewRafRef.current);
        mobileSelectedPreviewRafRef.current = null;
      }
      clearSelectedPreviewVars();
    };
  }, [isMobileFan, selectedObjectId]);


  useEffect(() => {
    let timer;
    const onDrop = () => {
      hoverSuppressedUntilRef.current = performance.now() + 200;
      setHandHoverSuppressed(true);
      document.documentElement.setAttribute("data-hand-drop-cooldown", "true");
      window.clearTimeout(hoverActivateTimerRef.current);
      window.clearTimeout(hoverClearTimerRef.current);
      pointerHoverTargetRef.current = null;
      setHoveredHandObjectId(null);
      setMenuHoveredHandObjectId(null);
      setKeyboardSelectedObjectId(null);
      setPinnedHandObjectId(null);
      clearHover();
      clearAnchoredCardPreview();
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        setHandHoverSuppressed(false);
        document.documentElement.removeAttribute("data-hand-drop-cooldown");
      }, 200);
    };
    window.addEventListener("ironsmith:hand-card-dropped", onDrop);
    return () => {
      window.removeEventListener("ironsmith:hand-card-dropped", onDrop);
      window.clearTimeout(timer);
      document.documentElement.removeAttribute("data-hand-drop-cooldown");
    };
  }, [clearHover, clearAnchoredCardPreview]);

  const scheduleHoverTarget = useCallback((objectId) => {
    if (performance.now() < hoverSuppressedUntilRef.current) return;
    const normalizedObjectId = String(objectId);
    pointerHoverTargetRef.current = normalizedObjectId;
    if (hoverActivateTimerRef.current) clearTimeout(hoverActivateTimerRef.current);
    hoverActivateTimerRef.current = window.setTimeout(() => {
      hoverActivateTimerRef.current = null;
      if (keyboardNavigationRef.current || performance.now() < hoverSuppressedUntilRef.current) return;
      setHoveredHandObjectId(normalizedObjectId);
      clearHover();
      clearAnchoredCardPreview();
    }, HAND_HOVER_ACTIVATION_DELAY_MS);
  }, [clearAnchoredCardPreview, clearHover]);

  const handleHoverEnter = useCallback((objectId) => {
    if (performance.now() < hoverSuppressedUntilRef.current) return;
    // Once arrow-key navigation starts, keep the keyboard selection stable
    // until the pointer actually moves. Transformed cards can pass beneath a
    // stationary cursor and fire synthetic mouse-enter events otherwise.
    if (keyboardNavigationRef.current) return;
    // Hand hover owns the only active inspection surface. Clear a field
    // preview before the small hand-hover debounce starts, so two details
    // never overlap during that transition.
    clearHover();
    clearAnchoredCardPreview();
    window.dispatchEvent(new CustomEvent("ironsmith:hand-inspection", { detail: { locked: false, source: "hover" } }));
    if (hoverClearTimerRef.current) {
      clearTimeout(hoverClearTimerRef.current);
      hoverClearTimerRef.current = null;
    }
    if (hoverActivateTimerRef.current) {
      clearTimeout(hoverActivateTimerRef.current);
      hoverActivateTimerRef.current = null;
    }
    const normalizedObjectId = String(objectId);
    // Ignore synthetic enter events caused by the active card moving under a
    // stationary cursor. Real pointer movement updates this ref first.
    if (
      hoveredHandObjectId != null
      && pointerHoverTargetRef.current === String(hoveredHandObjectId)
      && pointerHoverTargetRef.current !== normalizedObjectId
    ) return;
    scheduleHoverTarget(normalizedObjectId);
  }, [clearAnchoredCardPreview, clearHover, hoveredHandObjectId, scheduleHoverTarget]);

  const resumeHandPointer = useCallback(() => {
    keyboardNavigationRef.current = false;
    setKeyboardNavigationActive(false);
    setKeyboardSelectedObjectId(null);
  }, []);
  const suspendHandPointer = useKeyboardPointerSuspend(resumeHandPointer);

  const handleKeyboardNavigation = useCallback(() => {
    suspendHandPointer();
    if (hoverActivateTimerRef.current) {
      clearTimeout(hoverActivateTimerRef.current);
      hoverActivateTimerRef.current = null;
    }
    keyboardNavigationRef.current = true;
    setKeyboardNavigationActive(true);
    if (hoverClearTimerRef.current) {
      clearTimeout(hoverClearTimerRef.current);
      hoverClearTimerRef.current = null;
    }
    setHoveredHandObjectId(null);
  }, [suspendHandPointer]);

  // Both hand shortcuts reveal the same numbered, keyboard-owned hand.
  const handOpen = useHandOpen();
  const selectedHandId = keyboardSelectedObjectId ?? pinnedHandObjectId ?? hoveredHandObjectId;
  useEffect(() => {
    if (isMe) setSelectedHandCardId(handOpen ? selectedHandId : null);
  }, [isMe, handOpen, selectedHandId]);
  useEffect(() => {
    if (!isMe) return undefined;
    const activate = event => {
      if (!isHandOpen() || actionsPausedForSync || !samePlayerId(state?.decision?.player, state?.perspective)) return;
      const objectId = String(event.detail?.objectId ?? selectedHandId);
      const handCard = handCards.find(card => String(card.id) === objectId);
      // A card the pseudo-hand surfaces from another zone plays the same way.
      const extra = handCard ? null : extraCards.find(entry => String(entry.id) === objectId);
      const card = handCard || (extra ? extra.card || { id: extra.id, name: extra.name } : null);
      const plays = extra ? extra.actions : handCardPriorityActions(state?.decision, card?.id);
      if (!card || !plays.length) return;
      const list = centerCycleRef.current || handListRef.current;
      const element = [...(list?.querySelectorAll('.game-card.hand-card') || [])].find(node => node.dataset.objectId === String(card.id));
      if (!element || !element.getClientRects().length || element.closest('[inert], [aria-hidden="true"]')) return;
      handleKeyboardCardActivate({ currentTarget: element, preventDefault() {} }, card, plays, extra ? extra.glowKind || "extra" : null);
    };
    window.addEventListener(HAND_ACTIVATE_SELECTED_EVENT, activate);
    return () => window.removeEventListener(HAND_ACTIVATE_SELECTED_EVENT, activate);
  }, [isMe, state, handCards, extraCards, selectedHandId, actionsPausedForSync, handleKeyboardCardActivate]);
  const showHandNumbers = useHandNumbersVisible() && isMe;
  // Hand cards number first, then the pseudo-hand cards that can be played
  // right now, in the order the hand shows them. Unplayable pseudo-hand cards
  // (shown only for their play permission) get no number.
  const numberedHandIds = JSON.stringify([
    ...handCards.map(card => String(card.id)),
    ...[...extraPlayable].filter(([, data]) => data.actions?.length > 0).map(([id]) => String(id)),
  ]);
  const handNumberById = useMemo(
    () => new Map(JSON.parse(numberedHandIds).map((id, index) => [id, index + 1])),
    [numberedHandIds],
  );
  useEffect(() => {
    if (!isMe) return undefined;
    const ids = JSON.parse(numberedHandIds);
    return installHandNumberShortcut(document, () => {
      const list = centerCycleRef.current || handListRef.current;
      const cards = [...(list?.querySelectorAll('.game-card.hand-card[role="button"]') || [])];
      return ids.map(id => cards.find(card => card.getAttribute("data-object-id") === id));
    }, card => {
      handleKeyboardNavigation();
      setHandOpen(true);
      card.focus({ preventScroll: true });
    });
  }, [isMe, numberedHandIds, handleKeyboardNavigation]);
  useHandBattlefieldClearance(handListRef, `${layout}:${Boolean(player)}`, handOpen || activeFanIndex != null);
  useEffect(() => {
    if (!handOpen || !isMe) return undefined;
    const onKeyDown = event => {
      const list = centerCycleRef.current || handListRef.current;
      if (!isHandOpen() || !list || !handNavigationKeyAllowed(event, document)) return;
      const card = handKeyboardEntryCard(event, list);
      event.preventDefault();
      event.stopImmediatePropagation();
      if (!card) return;
      handleKeyboardNavigation();
      card.focus({ preventScroll: true });
    };
    // Capture at the window before field cards or target/placement controls
    // can handle the same arrow. Casting closes the hand and releases them.
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [handOpen, isMe, handleKeyboardNavigation]);
  // Closing the hand with either shortcut puts every card back down, keyboard selection
  // and focus included.
  useEffect(() => onHandOpenChange((open) => {
    const list = centerCycleRef.current || handListRef.current;
    if (open || !isMe || !list) return;
    if (list.contains(document.activeElement)) document.activeElement.blur();
    keyboardNavigationRef.current = false;
    setKeyboardNavigationActive(false);
    setKeyboardSelectedObjectId(null);
    setPinnedHandObjectId(null);
    clearHover();
    clearAnchoredCardPreview();
  }), [clearAnchoredCardPreview, clearHover, isMe]);

  const handleCardFocus = useCallback((_event, card) => {
    handleHoverEnter(card.id);
    // Focus selects the same rendered card in the hand. It deliberately does
    // not open the separate inspector rail.
    setKeyboardSelectedObjectId(String(card.id));
    if (keyboardNavigationRef.current) setPinnedHandObjectId(String(card.id));
  }, [handleHoverEnter]);
  const handleHoverLeave = useCallback(() => {
    if (keyboardNavigationRef.current) return;
    if (performance.now() < hoverSuppressedUntilRef.current) return;
    if (hoverActivateTimerRef.current) {
      clearTimeout(hoverActivateTimerRef.current);
      hoverActivateTimerRef.current = null;
    }
    if (hoverClearTimerRef.current) {
      clearTimeout(hoverClearTimerRef.current);
    }
    // Small delay smooths hover-out when moving across dense hand cards.
    hoverClearTimerRef.current = setTimeout(() => {
      if (
        hoveredHandObjectId != null
        && pointerHoverTargetRef.current === String(hoveredHandObjectId)
      ) {
        hoverClearTimerRef.current = null;
        return;
      }
      setHoveredHandObjectId(null);
      clearHover();
      hoverClearTimerRef.current = null;
    }, 110);
  }, [clearHover, hoveredHandObjectId]);

  useEffect(() => {
    const wasExpanded = previousExpandedRef.current;
    previousExpandedRef.current = isExpanded;
    if (wasExpanded && !isExpanded && hoveredHandObjectId != null) {
      handleHoverLeave();
    }
  }, [handleHoverLeave, hoveredHandObjectId, isExpanded]);

  const resolveHandHoverObjectId = useCallback((clientX, clientY) => {
    const handList = handListRef.current;
    if (!handList || typeof document === "undefined" || typeof document.elementsFromPoint !== "function") {
      return null;
    }

    let selectedCandidate = null;
    for (const element of document.elementsFromPoint(clientX, clientY)) {
      const cardEl = element?.closest?.(".game-card.hand-card");
      if (!cardEl || !handList.contains(cardEl)) continue;

      const objectId = cardEl.getAttribute("data-object-id");
      if (!objectId || !hoverableHandObjectIds.has(objectId)) continue;
      if (selectedObjectIdKey != null && objectId === selectedObjectIdKey) {
        selectedCandidate = objectId;
        continue;
      }
      return objectId;
    }

    if (isMobileFan) {
      return stableHandSlotObjectIdAtPoint(
        handList,
        hoverableHandObjectIds,
        selectedObjectIdKey,
        clientX,
        clientY
      ) || selectedCandidate;
    }

    return selectedCandidate;
  }, [hoverableHandObjectIds, isMobileFan, selectedObjectIdKey]);

  const handleHandPointerMove = useCallback((event) => {
    if (performance.now() < hoverSuppressedUntilRef.current) return;
    if (event.pointerType === "touch" || activePointerIdRef.current != null) return;
    // The capture-phase suspension hook resumes us only after coordinates
    // change. Layout-generated boundary events must never release the lock.
    if (keyboardNavigationRef.current) return;

    const objectId = resolveHandHoverObjectId(event.clientX, event.clientY);
    pointerHoverTargetRef.current = objectId;
    if (objectId == null) {
      if (hoveredHandObjectId != null) {
        handleHoverLeave();
      }
      return;
    }

    // This layout also serves the desktop hand. An outside click dismisses
    // its fan, but returning with a mouse should resume hover without a click.
    // Touch movement was excluded above so outside-tap dismissal stays intact.
    setMobileHandDismissed(false);
    if (hoverClearTimerRef.current) {
      clearTimeout(hoverClearTimerRef.current);
      hoverClearTimerRef.current = null;
    }
    if (hoveredHandObjectId !== objectId) {
      scheduleHoverTarget(objectId);
    }
  }, [handleHoverLeave, hoveredHandObjectId, resolveHandHoverObjectId, scheduleHoverTarget]);

  const handleHandPointerLeave = useCallback((event) => {
    if (event.pointerType === "touch") return;
    if (keyboardNavigationRef.current) return;
    pointerHoverTargetRef.current = null;
    handleHoverLeave();
  }, [handleHoverLeave]);

  const recenterRouletteIfNeeded = useCallback(() => {
    if (!isRoulette) return;
    const scrollEl = handScrollRef.current;
    const cycleSpan = rouletteCycleSpanRef.current;
    if (!scrollEl || cycleSpan <= 0 || rouletteRecenteringRef.current) return;

    const minScrollLeft = cycleSpan * 0.5;
    const maxScrollLeft = cycleSpan * 1.5;
    let nextScrollLeft = scrollEl.scrollLeft;

    while (nextScrollLeft < minScrollLeft) {
      nextScrollLeft += cycleSpan;
    }
    while (nextScrollLeft > maxScrollLeft) {
      nextScrollLeft -= cycleSpan;
    }

    if (Math.abs(nextScrollLeft - scrollEl.scrollLeft) < 0.5) return;

    rouletteRecenteringRef.current = true;
    scrollEl.scrollLeft = nextScrollLeft;
    requestAnimationFrame(() => {
      rouletteRecenteringRef.current = false;
    });
  }, [isRoulette]);

  useLayoutEffect(() => {
    if (!isRoulette) {
      rouletteCycleSpanRef.current = 0;
      rouletteRecenteringRef.current = false;
      return;
    }

    const scrollEl = handScrollRef.current;
    const centerCycleEl = centerCycleRef.current;
    if (!scrollEl || !centerCycleEl) return;

    const cycleSpan = centerCycleEl.offsetWidth + HAND_ROULETTE_WRAP_GAP;
    const previousSpan = rouletteCycleSpanRef.current;
    const offsetWithinCycle = previousSpan > 0 ? scrollEl.scrollLeft - previousSpan : 0;
    rouletteCycleSpanRef.current = cycleSpan;
    rouletteRecenteringRef.current = true;
    scrollEl.scrollLeft = cycleSpan + offsetWithinCycle;
    requestAnimationFrame(() => {
      rouletteRecenteringRef.current = false;
    });
  }, [handLayoutSignature, isRoulette]);

  useLayoutEffect(() => {
    if (isRoulette) return undefined;
    const scrollEl = handScrollRef.current;
    if (!scrollEl) return undefined;

    scrollEl.scrollLeft = 0;
    const frameId = requestAnimationFrame(() => {
      scrollEl.scrollLeft = 0;
    });
    return () => cancelAnimationFrame(frameId);
  }, [isRoulette]);

  const handleRouletteWheel = useCallback((event) => {
    if (!isRoulette) return;
    const scrollEl = handScrollRef.current;
    if (!scrollEl) return;
    const primaryDelta = Math.abs(event.deltaX) > Math.abs(event.deltaY)
      ? event.deltaX
      : event.deltaY;
    if (primaryDelta === 0) return;
    event.preventDefault();
    scrollEl.scrollBy({
      left: primaryDelta * 1.1,
      behavior: "auto",
    });
  }, [isRoulette]);

  const handleRouletteScroll = useCallback(() => {
    recenterRouletteIfNeeded();
  }, [recenterRouletteIfNeeded]);

  useEffect(() => {
    const scrollEl = handScrollRef.current;
    if (!scrollEl) return undefined;

    scrollEl.addEventListener("wheel", handleRouletteWheel, { passive: false });
    return () => {
      scrollEl.removeEventListener("wheel", handleRouletteWheel);
    };
  }, [handleRouletteWheel]);

  const handlePointerDown = (e, card, plays, glowKind) => {
    if (plays.length === 0) return;
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    // React nulls event.currentTarget after dispatch, so the deferred
    // pointerup/cancel closures below need their own reference.
    const captureTarget = e.currentTarget;
    try {
      captureTarget?.setPointerCapture?.(e.pointerId);
    } catch {
      // Touch browsers can reject capture during rapid gesture changes.
    }
    clearPendingDragListeners();
    activePointerIdRef.current = e.pointerId;
    const sx = e.clientX;
    const sy = e.clientY;
    const sourceRect = e.currentTarget?.closest?.(".game-card")?.getBoundingClientRect?.() || null;
    // The grabbed card is still wearing its hover lift when the gesture
    // starts, so its own rect sits well above the fan. The layout item around
    // it is the resting slot itself — hover and inspection move the card by
    // transform inside it, never the box — which is where the drag puts the
    // card back, and so where its arrow must start from.
    const layoutSlotRect = plainRect(
      e.currentTarget?.closest?.(".hand-layout-item")?.getBoundingClientRect?.()
    );
    const collapsedSourceRect = layoutSlotRect
      || collapsedCardRectsRef.current.get(String(card.id))
      || plainRect(sourceRect);
    // Keep the outer hand bounds as a fallback for layouts without a cached
    // collapsed card slot (for example, a newly revealed mobile card).
    const sourceContainer = (
      e.currentTarget?.closest?.(".hand-reveal-shell")
      || e.currentTarget?.closest?.(".mobile-hand-rail-zone")
      || e.currentTarget?.closest?.(".hand-zone-surface")
    );
    const sourceContainerRect = sourceContainer?.getBoundingClientRect?.() || null;
    dragThresholdRef.current = {
      sx,
      sy,
      card,
      plays,
      glowKind,
      sourceRect: plainRect(sourceRect),
      sourceContainerRect: plainRect(sourceContainerRect),
      hiddenSourcePoint: handCardSourcePoint(collapsedSourceRect),
      dragging: false,
    };

    const onMove = (me) => {
      if (activePointerIdRef.current != null && me.pointerId !== activePointerIdRef.current) {
        return;
      }
      const dt = dragThresholdRef.current;
      if (!dt) return;
      const dx = me.clientX - dt.sx;
      const dy = me.clientY - dt.sy;
      if (!dt.dragging && (dx * dx + dy * dy) > HAND_DRAG_START_DISTANCE_SQ) {
        dt.dragging = true;
        if (
          dragScrollLockRef.current == null
          && (isVerticalRail || isMobileFan)
          && me.pointerType !== "mouse"
          && handScrollRef.current
        ) {
          dragScrollLockRef.current = {
            element: handScrollRef.current,
            touchAction: handScrollRef.current.style.touchAction,
            overscrollBehavior: handScrollRef.current.style.overscrollBehavior,
          };
          handScrollRef.current.style.touchAction = "none";
          handScrollRef.current.style.overscrollBehavior = "none";
        }
        startDrag(
          card.id,
          card.name,
          plays,
          glowKind,
          me.clientX,
          me.clientY,
          dt.sourceRect || null,
          {
            ...card,
            id: card.id,
            name: card.name,
            card_types: Array.isArray(card.card_types) ? [...card.card_types] : [],
            member_ids: Array.isArray(card.member_ids) ? [...card.member_ids] : [],
            member_stable_ids: Array.isArray(card.member_stable_ids) ? [...card.member_stable_ids] : [],
            type_line: card.type_line || null,
            mana_cost: card.mana_cost || null,
            oracle_text: card.oracle_text || null,
            effect_text: card.effect_text || null,
          },
          dt.sourceContainerRect || null,
          dt.hiddenSourcePoint || null,
        );
      }
      if (dt.dragging) {
        if (me.cancelable) {
          me.preventDefault();
        }
        updateDrag(me.clientX, me.clientY);
      }
    };

    const onUp = (ue) => {
      if (activePointerIdRef.current != null && ue.pointerId !== activePointerIdRef.current) {
        return;
      }
      try {
        captureTarget?.releasePointerCapture?.(ue.pointerId);
      } catch {
        // No-op if capture was never established.
      }
      clearPendingDragListeners();
      const dt = dragThresholdRef.current;
      dragThresholdRef.current = null;
      if (dt && !dt.dragging) {
        handleCardClick(ue, card);
      }
    };

    const onCancel = (ce) => {
      if (activePointerIdRef.current != null && ce.pointerId !== activePointerIdRef.current) {
        return;
      }
      try {
        captureTarget?.releasePointerCapture?.(ce.pointerId);
      } catch {
        // No-op if capture was never established.
      }
      clearPendingDragListeners();
      dragThresholdRef.current = null;
      endDrag();
    };

    dragHandlersRef.current = { onMove, onUp, onCancel };
    document.addEventListener("pointermove", onMove);
    document.addEventListener("pointerup", onUp);
    document.addEventListener("pointercancel", onCancel);
  };

  if (!player) return null;

  if (player.can_view_hand) {
    const renderVerticalEntry = (entry) => {
      if (entry.kind === "separator") {
        return <div key={entry.key} className="mobile-hand-rail-divider" aria-hidden="true" />;
      }

      if (entry.kind === "hand") {
        const { card, visualIndex } = entry;
        const plays = displayedHandPlayable.get(Number(card.id)) || [];
        const isPlayable = plays.length > 0;
        const baseGlowKind = isPlayable ? handGlowFromTypes(card.card_types) : null;
        const isActionLinkedHover = (
          hoveredLinkedObjectIds.has(String(card.id))
          || (
            hoveredObjectId != null
            && String(hoveredObjectId) === String(card.id)
            && priorityActionObjectIds.has(String(card.id))
          )
        );
        const isMenuActionPreview = activeMenuHoveredHandObjectId === String(card.id);
        const glowKind = isMenuActionPreview
          ? baseGlowKind
          : isActionLinkedHover ? "action-link" : baseGlowKind;
        const cardObjectId = String(card.id);
        const isDragSource = dragSourceObjectId === cardObjectId;
        const isHovered = !handHoverSuppressed && !isDragSource && !keyboardNavigationActive && (hoveredHandObjectId === cardObjectId || isMenuActionPreview);
        const isKeyboardSelected = !isDragSource && keyboardNavigationActive && keyboardSelectedObjectId === cardObjectId;
        const isInspected = !handHoverSuppressed && !isDragSource && !isMobileFan && (
          ((selectedObjectIdKey != null && cardObjectId === selectedObjectIdKey)
            || cardObjectId === keyboardSelectedObjectId)
          || cardObjectId === pinnedHandObjectId
          || isMenuActionPreview
        );
        const isNew = newIds.has(card.id);
        const isBumped = bumpedIds.has(card.id);
        let bumpDir = 0;
        if (isBumped) {
          if (visualIndex > 0 && newIds.has(handCards[visualIndex - 1].id)) bumpDir = 1;
          else if (visualIndex < handCards.length - 1 && newIds.has(handCards[visualIndex + 1].id)) bumpDir = -1;
        }
        return (
          <GameCard
            key={entry.key}
            card={card}
            variant="hand"
            handNumber={showHandNumbers && !isKeyboardSelected ? handNumberById.get(cardObjectId) ?? null : null}
            isPlayable={isPlayable}
            paymentProven={plays.some(action => action.payment_proven !== false)}
            glowKind={glowKind}
            isNew={isNew}
            isBumped={isBumped}
            bumpDirection={bumpDir}
            handCircuitMode="full"
            suppressTooltip={isMobileFan}
            isDragging={isDragSource}
            isHovered={isHovered}
            isInspected={isInspected}
            onClick={isPlayable ? undefined : (event) => handleCardClick(event, card)}
            onDoubleClick={isPlayable ? (event) => handleCardDoubleClick(event, card, plays, glowKind) : undefined}
            onKeyboardActivate={(event) => handleKeyboardCardActivate(event, card, plays, glowKind)}
            onKeyboardNavigation={handleKeyboardNavigation}
            onPointerDown={isPlayable ? (event) => handlePointerDown(event, card, plays, glowKind) : undefined}
            onMouseEnter={(event) => { handleHoverEnter(card.id); if (!keyboardNavigationRef.current) event.currentTarget.focus({ preventScroll: true }); }}
            onMouseLeave={isMobileFan ? undefined : handleHoverLeave}
            onFocus={(event) => handleCardFocus(event, card)}
            className={`mobile-hand-rail-card${isPlayable ? " mobile-hand-rail-card--draggable" : ""}${isKeyboardSelected ? " keyboard-selected" : ""}${isDragSource ? " hand-card--drag-source" : ""} !w-full !max-w-none !min-w-0 !basis-auto !flex-none self-stretch p-1`}
            style={{
              width: "100%",
              minWidth: "0px",
              maxWidth: "100%",
              minHeight: "var(--mobile-hand-rail-card-height, 42px)",
              height: "var(--mobile-hand-rail-card-height, 42px)",
            }}
          />
        );
      }

      const { extra } = entry;
      const card = extra.card || { id: extra.id, name: extra.name };
      const plays = extra.actions;
      const isPlayable = plays.length > 0;
      const baseGlowKind = extra.glowKind || (isPlayable ? "extra" : null);
      const isActionLinkedHover = (
        hoveredLinkedObjectIds.has(String(extra.id))
        || (
          hoveredObjectId != null
          && String(hoveredObjectId) === String(extra.id)
          && priorityActionObjectIds.has(String(extra.id))
        )
      );
      const isMenuActionPreview = activeMenuHoveredHandObjectId === String(extra.id);
      const glowKind = isMenuActionPreview
        ? baseGlowKind
        : isActionLinkedHover ? "action-link" : baseGlowKind;
      const extraObjectId = String(extra.id);
      const isDragSource = dragSourceObjectId === extraObjectId;
      const isHovered = !handHoverSuppressed && !isDragSource && !keyboardNavigationActive && (hoveredHandObjectId === extraObjectId || isMenuActionPreview);
      const isKeyboardSelected = !isDragSource && keyboardNavigationActive && keyboardSelectedObjectId === extraObjectId;
      const isInspected = !handHoverSuppressed && !isDragSource && !isMobileFan && (
          ((selectedObjectIdKey != null && extraObjectId === selectedObjectIdKey)
            || extraObjectId === keyboardSelectedObjectId)
          || extraObjectId === pinnedHandObjectId
          || isMenuActionPreview
      );
      return (
        <GameCard
          key={entry.key}
          card={card}
          variant="hand"
          handNumber={showHandNumbers && !isKeyboardSelected ? handNumberById.get(extraObjectId) ?? null : null}
          isPlayable={isPlayable}
          paymentProven={plays.some(action => action.payment_proven !== false)}
          glowKind={glowKind}
          pseudoHandOwnerId={extra.ownerId}
          pseudoHandZone={extra.fromZone}
          handCircuitMode="full"
          suppressTooltip={isMobileFan}
          isDragging={isDragSource}
          isHovered={isHovered}
          isInspected={isInspected}
          onClick={isPlayable ? undefined : (event) => handleCardClick(event, card)}
            onDoubleClick={isPlayable ? (event) => handleCardDoubleClick(event, card, plays, glowKind) : undefined}
          onKeyboardActivate={(event) => handleKeyboardCardActivate(event, card, plays, glowKind)}
          onKeyboardNavigation={handleKeyboardNavigation}
          onPointerDown={plays.length > 0 ? (event) => handlePointerDown(event, card, plays, baseGlowKind || "extra") : undefined}
        onMouseEnter={(event) => { handleHoverEnter(extra.id); if (!keyboardNavigationRef.current) event.currentTarget.focus({ preventScroll: true }); }}
        onMouseLeave={isMobileFan ? undefined : handleHoverLeave}
        onFocus={(event) => handleCardFocus(event, extra)}
          className={`mobile-hand-rail-card mobile-hand-rail-card--extra${plays.length > 0 ? " mobile-hand-rail-card--draggable" : ""}${isKeyboardSelected ? " keyboard-selected" : ""}${isDragSource ? " hand-card--drag-source" : ""} !w-full !max-w-none !min-w-0 !basis-auto !flex-none self-stretch p-1`}
          style={{
            width: "100%",
            minWidth: "0px",
            maxWidth: "100%",
            minHeight: "var(--mobile-hand-rail-card-height, 42px)",
            height: "var(--mobile-hand-rail-card-height, 42px)",
          }}
        />
      );
    };

    const renderHandEntry = (entry, cycleIndex) => {
      const isPrimaryCycle = !isRoulette || cycleIndex === HAND_ROULETTE_CENTER_CYCLE;

      if (entry.kind === "separator") {
        return (
          <div
            key={`${cycleIndex}-${entry.key}`}
            className="hand-zone-separator shrink-0 self-stretch"
            style={{ flex: `0 0 ${handDimensions.zoneGap}px`, width: `${handDimensions.zoneGap}px` }}
            aria-hidden="true"
          />
        );
      }

      if (entry.kind === "hand") {
        const { card, visualIndex } = entry;
        const plays = displayedHandPlayable.get(Number(card.id)) || [];
        const isPlayable = plays.length > 0;
        const baseGlowKind = isPlayable ? handGlowFromTypes(card.card_types) : null;
        const isActionLinkedHover = (
          hoveredLinkedObjectIds.has(String(card.id))
          || (
            hoveredObjectId != null
            && String(hoveredObjectId) === String(card.id)
            && priorityActionObjectIds.has(String(card.id))
          )
        );
        const isMenuActionPreview = activeMenuHoveredHandObjectId === String(card.id);
        const glowKind = isMenuActionPreview
          ? baseGlowKind
          : isActionLinkedHover ? "action-link" : baseGlowKind;
        const cardObjectId = String(card.id);
        const isDragSource = dragSourceObjectId === cardObjectId;
        const isHovered = !handHoverSuppressed && !isDragSource && !keyboardNavigationActive && (hoveredHandObjectId === cardObjectId || isMenuActionPreview);
        const isKeyboardSelected = !isDragSource && keyboardNavigationActive && keyboardSelectedObjectId === cardObjectId;
        const isInspected = !handHoverSuppressed && !isDragSource && !isMobileFan && (
          ((selectedObjectIdKey != null && cardObjectId === selectedObjectIdKey)
            || cardObjectId === keyboardSelectedObjectId)
          || cardObjectId === pinnedHandObjectId
          || isMenuActionPreview
        );
        const isDrawInFlight = reserveDrawSlots && hiddenDrawCardIds.has(cardObjectId);
        const isNew = isPrimaryCycle && !isDrawInFlight && newIds.has(card.id);
        const { wrapperStyle: baseWrapperStyle, cardStyle } = splitHandCardRowStyle(
          buildHandCardRowStyle(visualIndex, renderedHandCardCount, {
            dims: handDimensions,
            activeIndex: isPrimaryCycle ? activeFanIndex : null,
            activeIsPlayable: isPrimaryCycle ? activeFanIsPlayable : false,
            centerActive: isPrimaryCycle ? activeFanShouldCenter : false,
            spreadAroundActive: isPrimaryCycle ? activeFanShouldSpread : false,
          }),
          { scrollSnapAlign: isRoulette ? "start" : undefined }
        );
        const wrapperStyle = elevateHandCardWrapperStyle(baseWrapperStyle, isInspected);
        return (
          <div
            key={`${cycleIndex}-${entry.key}`}
            className={`hand-layout-item shrink-0 overflow-visible${isDragSource ? " hand-layout-item--drag-source" : ""}${isInspected ? " hand-layout-item--selected" : ""}${isHovered && !isInspected ? " hand-layout-item--hovered" : ""}`}
            data-hand-object-id={cardObjectId}
            data-hand-draw-pending={isDrawInFlight ? "true" : undefined}
            aria-hidden={isDrawInFlight ? true : undefined}
            inert={isDrawInFlight ? true : undefined}
            style={isDrawInFlight ? { ...wrapperStyle, visibility: "hidden", pointerEvents: "none" } : wrapperStyle}
          >
            <GameCard
              card={card}
              variant="hand"
              handNumber={showHandNumbers && !isKeyboardSelected ? handNumberById.get(cardObjectId) ?? null : null}
              isPlayable={isPlayable}
              paymentProven={plays.some(action => action.payment_proven !== false)}
              glowKind={glowKind}
              isNew={isNew}
              handCircuitMode={isExpanded ? "full" : "top"}
              suppressTooltip={isMobileFan}
              isDragging={isDragSource && isPrimaryCycle}
              isHovered={isHovered}
              isInspected={isInspected}
              onClick={isPlayable ? undefined : (e) => handleCardClick(e, card)}
            onDoubleClick={isPlayable ? (event) => handleCardDoubleClick(event, card, plays, glowKind) : undefined}
              onKeyboardActivate={(event) => handleKeyboardCardActivate(event, card, plays, glowKind)}
              onKeyboardNavigation={handleKeyboardNavigation}
              onPointerDown={isPlayable ? (e) => handlePointerDown(e, card, plays, glowKind) : undefined}
              onMouseEnter={(event) => { handleHoverEnter(card.id); if (!keyboardNavigationRef.current) event.currentTarget.focus({ preventScroll: true }); }}
              onMouseLeave={isMobileFan ? undefined : handleHoverLeave}
              onFocus={(event) => handleCardFocus(event, card)}
              className={[
                isMobileFan && isPlayable ? "hand-card--mobile-draggable" : null,
                isKeyboardSelected ? "keyboard-selected" : null,
                isDragSource ? "hand-card--drag-source" : null,
              ].filter(Boolean).join(" ") || undefined}
              style={cardStyle}
            />
          </div>
        );
      }

      const { extra, visualIndex } = entry;
      const card = extra.card || { id: extra.id, name: extra.name };
      const plays = extra.actions;
      const isPlayable = plays.length > 0;
      const baseGlowKind = extra.glowKind || (isPlayable ? "extra" : null);
      const isActionLinkedHover = (
        hoveredLinkedObjectIds.has(String(extra.id))
        || (
          hoveredObjectId != null
          && String(hoveredObjectId) === String(extra.id)
          && priorityActionObjectIds.has(String(extra.id))
        )
      );
      const isMenuActionPreview = activeMenuHoveredHandObjectId === String(extra.id);
      const glowKind = isMenuActionPreview
        ? baseGlowKind
        : isActionLinkedHover ? "action-link" : baseGlowKind;
      const extraObjectId = String(extra.id);
      const isDragSource = dragSourceObjectId === extraObjectId;
      const isHovered = !handHoverSuppressed && !isDragSource && !keyboardNavigationActive && (hoveredHandObjectId === extraObjectId || isMenuActionPreview);
      const isKeyboardSelected = !isDragSource && keyboardNavigationActive && keyboardSelectedObjectId === extraObjectId;
      const isInspected = !handHoverSuppressed && !isDragSource && !isMobileFan && (
          ((selectedObjectIdKey != null && extraObjectId === selectedObjectIdKey)
            || extraObjectId === keyboardSelectedObjectId)
          || extraObjectId === pinnedHandObjectId
          || isMenuActionPreview
      );
      const { wrapperStyle: baseWrapperStyle, cardStyle } = splitHandCardRowStyle(
        buildHandCardRowStyle(visualIndex, renderedHandCardCount, {
            dims: handDimensions,
            activeIndex: isPrimaryCycle ? activeFanIndex : null,
            activeIsPlayable: isPrimaryCycle ? activeFanIsPlayable : false,
            centerActive: isPrimaryCycle ? activeFanShouldCenter : false,
            spreadAroundActive: isPrimaryCycle ? activeFanShouldSpread : false,
        }),
        { scrollSnapAlign: isRoulette ? "start" : undefined }
      );
      const wrapperStyle = elevateHandCardWrapperStyle(baseWrapperStyle, isInspected);
      return (
        <div
          key={`${cycleIndex}-${entry.key}`}
          className={`hand-layout-item shrink-0 overflow-visible${isDragSource ? " hand-layout-item--drag-source" : ""}${isInspected ? " hand-layout-item--selected" : ""}${isHovered && !isInspected ? " hand-layout-item--hovered" : ""}`}
          data-hand-object-id={extraObjectId}
          style={wrapperStyle}
        >
          <GameCard
            card={card}
            variant="hand"
            handNumber={showHandNumbers && !isKeyboardSelected ? handNumberById.get(extraObjectId) ?? null : null}
            isPlayable={isPlayable}
            paymentProven={plays.some(action => action.payment_proven !== false)}
            glowKind={glowKind}
            pseudoHandOwnerId={extra.ownerId}
          pseudoHandZone={extra.fromZone}
            isNew={isPrimaryCycle}
            handCircuitMode={isExpanded ? "full" : "top"}
            suppressTooltip={isMobileFan}
            isDragging={isDragSource && isPrimaryCycle}
            isHovered={isHovered}
            isInspected={isInspected}
            onClick={isPlayable ? undefined : (e) => handleCardClick(e, card)}
            onDoubleClick={isPlayable ? (event) => handleCardDoubleClick(event, card, plays, glowKind) : undefined}
            onKeyboardActivate={(event) => handleKeyboardCardActivate(event, card, plays, glowKind)}
            onKeyboardNavigation={handleKeyboardNavigation}
            onPointerDown={plays.length > 0 ? (e) => handlePointerDown(e, card, plays, baseGlowKind || "extra") : undefined}
            onMouseEnter={(event) => { handleHoverEnter(extra.id); if (!keyboardNavigationRef.current) event.currentTarget.focus({ preventScroll: true }); }}
            onMouseLeave={isMobileFan ? undefined : handleHoverLeave}
            onFocus={(event) => handleCardFocus(event, extra)}
            className={[
              isMobileFan && isPlayable ? "hand-card--mobile-draggable" : null,
              isKeyboardSelected ? "keyboard-selected" : null,
              isDragSource ? "hand-card--drag-source" : null,
            ].filter(Boolean).join(" ") || undefined}
            style={cardStyle}
          />
        </div>
      );
    };

    if (isVerticalRail) {
      return (
        <section className="mobile-hand-rail-zone min-h-0 h-full overflow-hidden" data-card-navigation-scope="hand" data-hand-navigation-scope="hand" data-keyboard-navigation={keyboardNavigationActive ? "true" : undefined}>
          <div className="mobile-hand-rail-scroll min-h-0 h-full overflow-y-auto overflow-x-hidden pr-0.5">
            <div
              ref={handListRef}
              className="mobile-hand-rail-list flex min-h-full flex-col items-stretch gap-1.5 pb-1"
            >
              {handEntries.map((entry) => renderVerticalEntry(entry))}
              {handCards.length === 0 && extraCards.length === 0 && (
                <div className="mobile-hand-rail-empty text-muted-foreground p-2 text-center text-[11px] italic">{ui("Empty hand")}</div>
              )}
            </div>
          </div>
        </section>
      );
    }

      return (
        <section
          className={`hand-zone-surface min-w-0 bg-transparent px-2 py-1 h-full min-h-0 overflow-visible ${isRoulette ? "hand-zone-surface-roulette" : "max-w-full"} ${isMobileFan ? "hand-zone-surface-mobile-fan" : ""}`}
          data-card-navigation-scope="hand"
          data-hand-navigation-scope="hand"
          data-keyboard-navigation={keyboardNavigationActive ? "true" : undefined}
          style={{
            width: surfaceWidth,
            maxWidth: isRoulette ? surfaceWidth : "100%",
            // The mobile fan sets its own hover transform in CSS; hand it the
            // frame-sized zoom the fanned layout computes.
            "--hand-hover-scale": String(handDimensions.hoverScale),
          }}
        >
        <div className={`hand-zone-viewport min-h-0 h-full w-full min-w-0 overflow-visible ${isRoulette ? "hand-zone-viewport-roulette" : ""} ${isMobileFan ? "hand-zone-viewport-mobile-fan" : ""}`}>
          <div
            ref={handScrollRef}
            className={`hand-zone-scroll min-h-0 h-full w-full min-w-0 -mx-2 px-2 ${handDimensions.packWidth ? "overflow-visible" : "overflow-x-auto overflow-y-hidden overscroll-x-contain"} ${isRoulette ? "hand-zone-scroll-roulette" : ""} ${isMobileFan ? "hand-zone-scroll-mobile-fan" : ""}`}
            onScroll={handleRouletteScroll}
            onPointerMove={handleHandPointerMove}
            onPointerLeave={handleHandPointerLeave}
          >
            <div
              ref={handListRef}
              className={`hand-zone-row flex min-h-full w-max flex-nowrap items-end pt-1 pb-2 overflow-visible ${isRoulette ? "hand-zone-row-roulette justify-start px-1.5" : "mx-auto min-w-full justify-center pl-4 pr-4"} ${isMobileFan ? "hand-zone-row-mobile-fan" : ""}`}
            >
              {rouletteCycleIndexes.map((cycleIndex) => (
                <Fragment key={`cycle-${cycleIndex}`}>
                  <div
                    ref={cycleIndex === HAND_ROULETTE_CENTER_CYCLE ? centerCycleRef : null}
                    className="hand-zone-cycle flex min-h-full flex-nowrap items-end overflow-visible"
                    data-hand-reserved-half-width={handDimensions.packWidth ? reservedHandHalfWidth(computeManabrewBaseLayout(renderedHandCardCount, handDimensions), handDimensions) : undefined}
                  >
                    {handEntries.map((entry) => renderHandEntry(entry, cycleIndex))}
                  </div>
                  {isRoulette && cycleIndex < HAND_ROULETTE_CYCLE_COUNT - 1 && (
                    <div
                      aria-hidden="true"
                      className="hand-zone-cycle-gap shrink-0"
                      style={{ width: `${HAND_ROULETTE_WRAP_GAP}px` }}
                    />
                  )}
                </Fragment>
              ))}

              {handCards.length === 0 && extraCards.length === 0 && (
                <div className="text-muted-foreground text-[17px] p-3 italic">{ui("Empty hand")}</div>
              )}
            </div>
          </div>
        </div>
      </section>
    );
  }

  // Opponent hand - show card backs
  const backs = Math.min(player.hand_size, 8);
  return (
    <section className="border border-[#41566f] bg-[#10161f] p-2 grid gap-1.5 h-full overflow-hidden" style={{ gridTemplateRows: "auto minmax(0,1fr)" }}>
      <h3 className="m-0 text-[#a4bdd7] uppercase tracking-wider text-[16px] font-semibold">{ui("Hand (")}{player.hand_size})
      </h3>
      <div className="flex gap-1.5 flex-nowrap pb-0.5 items-end min-h-0 overflow-hidden">
        {backs > 0
          ? Array.from({ length: backs }, (_, i) => (
              <div
                key={i}
                className="game-card p-1 text-[14px] grid content-end"
                style={{
                  width: `${handDimensions.cardW}px`,
                  minWidth: `${handDimensions.cardW}px`,
                  height: `${handDimensions.cardH}px`,
                  minHeight: `${handDimensions.cardH}px`,
                }}
              >
                <span className="card-label text-muted-foreground">{ui("Card")}</span>
              </div>
            ))
          : <div className="text-muted-foreground text-[17px] p-3 italic">{ui("Empty hand")}</div>
        }
      </div>
    </section>
  );
}
