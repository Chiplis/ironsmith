import { allocateBattlefieldScene, arenaBattlefieldRegion, battlefieldObjectIds } from '@/lib/battlefield-scene-layout';
import { setFieldHoverDwell } from "@/lib/field-hover-dwell";
import useBattlefieldScene from '@/hooks/useBattlefieldScene';
import BattlefieldSceneCard from './scene/BattlefieldSceneCard';
import CombatStackCounter from './CombatStackCounter';
import { activeStackTargetKey, combatStackByCardId, combatStacksFromLayout, fannedPilesFromLayout } from '@/lib/combat-stacks';
import { clearBattlefieldPiles, publishBattlefieldPiles, useChosenTargetIds } from '@/lib/battlefield-piles';
import { useChosenObjectIds } from "@/context/ObjectSelectionContext";
import { arenaPermanentKind } from '@/lib/mobile-arena';
import { isSimpleTapManaAction, manaStripChoices } from "@/lib/land-mana-choices";
import { compactLandOffsets } from '@/lib/compact-land-layout';
import useBattlefieldAppearance from '@/hooks/useBattlefieldAppearance';
import { useManaPaymentEditor } from "@/context/ManaPaymentEditorContext.shared";
import useUiText from "@/i18n/useUiText";
import { useRef, useLayoutEffect, useEffect, useCallback, useId, useMemo, useState } from "react";
import ManaAbilityPopover from "@/components/overlays/ManaAbilityPopover";
import { manaPaymentActionMap, manaActivationCommand } from "@/lib/mana-payment-actions";
import { manaActionSourceId } from "@/lib/mana-color-choice";
import { Undo2 } from "lucide-react";
import { useHover } from "@/context/HoverContext";
import { useCombatArrows } from "@/context/useCombatArrows";
import {
  placementSlotForCard,
  useDragActions,
  useDragSession,
  useDragState,
  usePendingPlacement,
  usePlacementActions,
  usePlacementSlots,
  useReservedPlacements,
} from "@/context/DragContext";
import { useGame } from "@/context/GameContext";
import useNewCards from "@/hooks/useNewCards";
import { cancelMotion, uiSpring } from "@/lib/motion/anime";
import { createEffectTimeline as createTimeline } from "@/lib/motion/native-effects";
import {
  ALL_PAPER_LANES,
  battlefieldGridSlotAtPoint,
  battlefieldGridContentBounds,
  battlefieldPlacementCard,
  battlefieldPlacementForDrag,
  PAPER_BACK_LANES,
  PAPER_FRONT_LANES,
  normalizeBattlefieldLane,
  retainBattlefieldSlots,
} from "@/lib/battlefield-layout";
import { isTriggerOrderingDecision } from "@/lib/trigger-ordering";
import {
  DEATH_COLLAPSE_BOARD_HOLD_MS,
  RIFT_DISSOLVE_EXILE_BOARD_HOLD_MS,
} from "@/lib/game-animations";
import GameCard from "@/components/cards/GameCard";
import { Button } from "@/components/ui/button";
import { samePlayerId } from "@/lib/player-display";

const BOTTOM_BATTLEFIELD_SAFE_INSET = 60;
const LIVE_DAMAGE_ANIMATION_MS = 300;
const BATTLEFIELD_LAYOUT_SETTLE_MIN_DELTA_PX = 1.25;
// Four 60 fps frames: by then the hover grow has covered most of its distance.
const BATTLEFIELD_POINTER_HOVER_REPORT_DELAY_MS = 64;
const BATTLEFIELD_POINTER_LEFT_MARK_MS = 600;
const BATTLEFIELD_LAYOUT_SETTLE_MIN_MS = 180;
const BATTLEFIELD_LAYOUT_SETTLE_MAX_MS = 380;
const GHOST_BASE_ANIMATION_MS = 520;
const MAX_BATTLEFIELD_CARD_ZONE_WIDTH_RATIO = 0.155;
const DESKTOP_PORTRAIT_CARD_ASPECT = 63 / 88;
// Keep one calm, predictable seam between cards. Cards are rendered at 1.15x
// on desktop, so this logical gap still leaves a visible, compact gutter
// after the scaled card edges meet.
const BATTLEFIELD_GRID_GAP_PX = 18;
// Mirrors --battlefield-card-scale in base-and-cards.css. Desktop portrait
// cards are drawn larger than their grid track (anchored at the top), so the
// row gap has to absorb that growth or stacked rows visually touch.
const DESKTOP_PORTRAIT_VISUAL_SCALE = 1.15;
const DESKTOP_PORTRAIT_VISUAL_SCALE_QUERY = "(min-width: 900px)";
// Leave one card-width of breathing room on each side of a dense board. This
// keeps the first/last card reachable instead of pinning it to an edge where
// a pointer drag can be clipped by the viewport.
const BATTLEFIELD_EDGE_GUARD_COLUMNS = 2;
const BATTLEFIELD_BOTTOM_SCROLL_CLEARANCE_PX = 126;
const COMPACT_SCROLL_COLUMN_MAX_WIDTH = 200;
const ABSOLUTE_MIN_CARD_WIDTH = 10;
const ABSOLUTE_MIN_CARD_HEIGHT = 14;
const EMPTY_PAPER_SLOT_COLUMNS = 6;
// Once a board needs to wrap beyond a comfortable row, use the continuous
// matrix layout. Keeping this threshold modest prevents the old spacer-row
// rhythm from reappearing in ordinary showcase-sized boards.
const DENSE_BATTLEFIELD_THRESHOLD = 18;
const DENSE_BATTLEFIELD_MAX_COLUMNS = 24;
const MOBILE_OBJECT_LONG_PRESS_MS = 380;
const MOBILE_LONG_PRESS_SUPPRESS_WINDOW_MS = 700;
// While attackers or blockers are being declared a click on a permanent is a
// combat choice, so its card frame opens only on a deliberate hold. The ring
// stays hidden for the first stretch so an ordinary click never flashes it.
const COMBAT_INSPECT_HOLD_MS = 750;
const COMBAT_INSPECT_RING_DELAY_MS = 120;
const COMBAT_INSPECT_MOVE_CANCEL_DISTANCE_SQ = 8 * 8;
// A hover preview opens once the pointer has stayed on a card this long; the
// same ring counts it down and follows the pointer while it moves.
const FIELD_HOVER_DWELL_MS = 750;
const FIELD_HOVER_RING_DELAY_MS = 120;

function isCombatDeclaration(combatMode) {
  return combatMode?.mode === "attackers" || combatMode?.mode === "blockers";
}

// A white ring at the pointer that fills clockwise over the hold. Plain DOM:
// it tracks one press and must not re-render the battlefield.
function showCombatHoldRing(x, y, holdMs = COMBAT_INSPECT_HOLD_MS, delayMs = COMBAT_INSPECT_RING_DELAY_MS) {
  if (typeof document === "undefined") return () => {};
  const ring = document.createElement("div");
  ring.className = "combat-hold-ring";
  ring.setAttribute("aria-hidden", "true");
  ring.style.left = `${x}px`;
  ring.style.top = `${y}px`;
  ring.style.setProperty("--combat-hold-delay", `${delayMs}ms`);
  ring.style.setProperty("--combat-hold-fill", `${holdMs - delayMs}ms`);
  // Two half-rings that rotate into view: only transforms animate, so the
  // fill runs on the compositor and does not stall when the hover it sits on
  // makes the page render.
  ring.innerHTML = '<i class="combat-hold-ring__half combat-hold-ring__half--first"><b></b></i>'
    + '<i class="combat-hold-ring__half combat-hold-ring__half--second"><b></b></i>';
  document.body.appendChild(ring);
  const remove = (completed = false) => {
    if (!completed) { ring.remove(); return; }
    ring.dataset.complete = "true";
    window.setTimeout(() => ring.remove(), 220);
  };
  // The ring travels with the pointer without restarting its fill.
  remove.moveTo = (nextX, nextY) => {
    ring.style.left = `${nextX}px`;
    ring.style.top = `${nextY}px`;
  };
  return remove;
}
const MOBILE_LONG_PRESS_MOVE_CANCEL_DISTANCE_SQ = 16 * 16;
const MOBILE_BOTTOM_BACK_ROW_TRANSLATE_Y_PX = 32;
const MOBILE_BOTTOM_MIN_VISIBLE_BACK_ROW_RATIO = 0.6;
const MOBILE_BOTTOM_BACK_ROW_SCALE = 0.96;
const MOBILE_BOTTOM_DOCK_CLEARANCE_PX = 10;
const MOBILE_BATTLEFIELD_TOKEN_HIT_SLOP_X = 16;
const MOBILE_BATTLEFIELD_TOKEN_HIT_SLOP_Y = 16;
const BATTLEFIELD_MOVE_DRAG_DISTANCE_SQ = 6 * 6;
const BATTLEFIELD_MOVE_CLICK_SUPPRESS_MS = 700;
const BATTLEFIELD_KEYBOARD_EXIT_DELAY_MS = 80;

function buildPaperRowGroups(battlefieldSide, buckets, options = {}) {
  const rows = buildPaperRowGroupsInPlayerOrder(battlefieldSide, buckets, options);
  // Both front rows face the center, including dense and refreshed layouts.
  return battlefieldSide === "top" ? [...rows].reverse() : rows;
}

function buildPaperRowGroupsInPlayerOrder(battlefieldSide, buckets, options = {}) {
  const singleRow = options.singleRow === true;
  const mobileBattleMode = options.mobileBattleMode || "default";
  const minSlotsPerRow = Math.max(1, Number(options.minSlotsPerRow) || EMPTY_PAPER_SLOT_COLUMNS);
  const denseLayout = options.denseLayout === true;
  const rowsForCardCount = (cardCount, fallbackRows = 1) => (
    denseLayout
      ? Math.max(fallbackRows, Math.ceil(cardCount / DENSE_BATTLEFIELD_MAX_COLUMNS))
      : fallbackRows
  );
  if (singleRow) {
    return [
      { id: "main", lanes: ALL_PAPER_LANES, rowCount: 1, minSlotsPerRow },
    ];
  }
  if (mobileBattleMode === "top-dense") {
    return [
      { id: "front", lanes: PAPER_FRONT_LANES, rowCount: 1, minSlotsPerRow: Math.max(minSlotsPerRow, 5) },
      { id: "back", lanes: PAPER_BACK_LANES, rowCount: 1, minSlotsPerRow: Math.max(minSlotsPerRow, 7) },
    ];
  }
  if (mobileBattleMode === "bottom-dense") {
    return [
      { id: "front", lanes: PAPER_FRONT_LANES, rowCount: 1, minSlotsPerRow: Math.max(minSlotsPerRow, 5) },
      { id: "back", lanes: PAPER_BACK_LANES, rowCount: 1, minSlotsPerRow: Math.max(minSlotsPerRow, 7) },
    ];
  }
  const frontCount = PAPER_FRONT_LANES.reduce((total, lane) => total + ((buckets.get(lane) || []).length), 0);
  const backCount = PAPER_BACK_LANES.reduce((total, lane) => total + ((buckets.get(lane) || []).length), 0);
  const shouldSplitOpponentRows = battlefieldSide === "top"
    && (frontCount > EMPTY_PAPER_SLOT_COLUMNS || backCount > EMPTY_PAPER_SLOT_COLUMNS);

  if (denseLayout) {
    return [
      {
        id: "front",
        lanes: PAPER_FRONT_LANES,
        rowCount: rowsForCardCount(frontCount),
        minSlotsPerRow,
      },
      {
        id: "back",
        lanes: PAPER_BACK_LANES,
        rowCount: rowsForCardCount(backCount),
        minSlotsPerRow,
      },
    ];
  }

  return shouldSplitOpponentRows
    ? [
      { id: "front", lanes: PAPER_FRONT_LANES, rowCount: Math.ceil(frontCount / EMPTY_PAPER_SLOT_COLUMNS) || 1, minSlotsPerRow },
      { id: "back", lanes: PAPER_BACK_LANES, rowCount: Math.ceil(backCount / EMPTY_PAPER_SLOT_COLUMNS) || 1, minSlotsPerRow },
    ]
    : [
      { id: "front", lanes: PAPER_FRONT_LANES, rowCount: 1, minSlotsPerRow },
      { id: "back", lanes: PAPER_BACK_LANES, rowCount: 1, minSlotsPerRow },
    ];
}

function splitCardsIntoRows(cards, rowCount) {
  const rows = Array.from({ length: rowCount }, () => []);
  if (!Array.isArray(cards) || cards.length === 0) return rows;
  const chunkSize = Math.max(1, Math.ceil(cards.length / rowCount));
  for (let index = 0; index < cards.length; index += 1) {
    const rowIndex = Math.min(rowCount - 1, Math.floor(index / chunkSize));
    rows[rowIndex].push(cards[index]);
  }
  return rows;
}

function applyRememberedPlacementSlots(cards, gridPositionById, placementSlots, rowCount, maxCols) {
  if (!placementSlots?.size) return;
  for (const card of cards) {
    const desired = placementSlotForCard(placementSlots, card);
    if (
      !desired
      || desired.row < 1
      || desired.row > rowCount
      || desired.column < 1
      || desired.column > maxCols
    ) {
      continue;
    }

    const cardId = String(card.id);
    const current = gridPositionById.get(cardId);
    const occupant = cards.find((candidate) => {
      if (String(candidate.id) === cardId) return false;
      const position = gridPositionById.get(String(candidate.id));
      return position?.row === desired.row && position?.column === desired.column;
    });

    if (occupant && current) {
      gridPositionById.set(String(occupant.id), { ...current });
    }
    gridPositionById.set(cardId, {
      row: desired.row,
      column: desired.column,
      groupId: desired.row === 1 ? "front" : "back",
    });
  }
}

function buildPaperBattlefieldLayout(cards, battlefieldSide, alignStart = false, options = {}) {
  const buckets = new Map(ALL_PAPER_LANES.map((lane) => [lane, []]));

  for (const card of cards) {
    const lane = normalizeBattlefieldLane(card?.lane);
    buckets.get(lane).push(card);
  }
  const rowGroups = buildPaperRowGroups(battlefieldSide, buckets, options);

  const orderedRows = rowGroups.flatMap((group) => {
    const groupedCards = group.lanes.flatMap((lane) => buckets.get(lane) || []);
    const splitRows = splitCardsIntoRows(groupedCards, group.rowCount);
    return splitRows.map((rowCards, rowIndex) => ({
      id: `${group.id}-${rowIndex + 1}`,
      groupId: group.id,
      cards: rowCards,
      minSlots: group.minSlotsPerRow,
      signature: `${group.id}:${rowIndex + 1}:${group.lanes.map((lane) => `${lane}:${(buckets.get(lane) || []).length}`).join(",")}:${rowCards.length}`,
    }));
  });
  const orderedCards = [];
  const gridPositionById = new Map();
  const maxCols = Math.max(
    1,
    ...orderedRows.map((row) => Math.max(row.cards.length + 1, row.minSlots || 0)),
    cards.length === 0 ? EMPTY_PAPER_SLOT_COLUMNS : 0
  );

  orderedRows.forEach((row, rowIndex) => {
    if (row.cards.length === 0) return;
    const startColumn = alignStart
      ? 1
      : Math.floor((maxCols - row.cards.length) / 2) + 1;

    row.cards.forEach((card, columnIndex) => {
      orderedCards.push(card);
      gridPositionById.set(String(card.id), {
        row: rowIndex + 1,
        column: startColumn + columnIndex,
        groupId: row.groupId,
      });
    });
  });

  applyRememberedPlacementSlots(
    cards,
    gridPositionById,
    options.placementSlots,
    orderedRows.length,
    maxCols
  );

  return {
    orderedCards,
    gridPositionById,
    rowCount: orderedRows.length,
    maxCols,
    signature: orderedRows
      .map((row) => `${row.id}:${row.signature}`)
      .join("|"),
  };
}

function stableIdsForCard(card) {
  if (Array.isArray(card?.member_stable_ids) && card.member_stable_ids.length > 0) {
    return card.member_stable_ids.map((stableId) => String(stableId));
  }
  if (card?.stable_id != null) return [String(card.stable_id)];
  if (card?.id != null) return [String(card.id)];
  return [];
}

function collectActivatableActionsForCard(card, activatableMap) {
  if (!activatableMap || !card) return [];

  const actions = [];
  const seenActionIndices = new Set();
  const objectIds = [Number(card?.id)];
  if (Array.isArray(card?.member_ids)) {
    for (const memberId of card.member_ids) {
      objectIds.push(Number(memberId));
    }
  }

  for (const objectId of new Set(objectIds)) {
    if (!Number.isFinite(objectId) || !activatableMap.has(objectId)) continue;
    for (const action of activatableMap.get(objectId) || []) {
      const actionIndex = Number(action?.index);
      if (Number.isFinite(actionIndex)) {
        if (seenActionIndices.has(actionIndex)) continue;
        seenActionIndices.add(actionIndex);
      }
      actions.push(action);
    }
  }

  return actions;
}

function indexCardsByStableId(cards) {
  const index = new Map();
  for (const card of cards || []) {
    for (const stableId of stableIdsForCard(card)) {
      index.set(String(stableId), card);
    }
  }
  return index;
}

function normalizedTransitionZone(zone) {
  return String(zone || "").trim().toLowerCase();
}

function stableIdFromZoneTransition(transition) {
  const stableId = Number(
    transition?.stable_id ?? transition?.stableId ?? transition?.card?.stable_id
  );
  return Number.isFinite(stableId) ? String(stableId) : null;
}

function groupBattlefieldTransitions(transitions, zoneTransitions = []) {
  const grouped = new Map();
  for (const transition of zoneTransitions || []) {
    if (
      normalizedTransitionZone(transition?.from_zone ?? transition?.fromZone) !== "battlefield"
      || normalizedTransitionZone(transition?.to_zone ?? transition?.toZone) !== "graveyard"
    ) {
      continue;
    }
    const stableId = stableIdFromZoneTransition(transition);
    if (!stableId) continue;
    const entry = grouped.get(stableId) || {
      stableId,
      damaged: false,
      leaveKind: null,
    };
    entry.leaveKind = entry.leaveKind || "destroyed";
    grouped.set(stableId, entry);
  }

  for (const transition of transitions || []) {
    const stableId = transition?.stable_id == null ? null : String(transition.stable_id);
    if (!stableId) continue;
    const entry = grouped.get(stableId) || {
      stableId,
      damaged: false,
      leaveKind: null,
    };
    if (transition.kind === "damaged") {
      entry.damaged = true;
    } else if (
      transition.kind === "destroyed"
      || transition.kind === "sacrificed"
      || transition.kind === "exiled"
    ) {
      entry.leaveKind = transition.kind;
    }
    grouped.set(stableId, entry);
  }
  return grouped;
}

function cloneLeavingCard(card, stableId) {
  return {
    ...card,
    stable_id: Number(stableId),
    member_stable_ids: [Number(stableId)],
    count: 1,
  };
}

function cloneLayoutHoldCard(card, stableId, key) {
  return {
    ...cloneLeavingCard(card, stableId),
    __battlefield_layout_hold: true,
    __battlefield_layout_hold_key: key,
  };
}

function firstMatchingStableId(card, stableIds) {
  for (const stableId of stableIdsForCard(card)) {
    if (stableIds.has(String(stableId))) return String(stableId);
  }
  return null;
}

function holdDurationForLeaveKind(leaveKind) {
  if (leaveKind === "destroyed" || leaveKind === "sacrificed") return DEATH_COLLAPSE_BOARD_HOLD_MS;
  return RIFT_DISSOLVE_EXILE_BOARD_HOLD_MS;
}

function shouldHoldAnimatedLeaveKind(leaveKind) {
  return leaveKind === "exiled" || leaveKind === "destroyed" || leaveKind === "sacrificed";
}

function buildAnimatedLeaveLayoutHolds(transitions, zoneTransitions, previousCards, snapshotId) {
  const transitionGroups = groupBattlefieldTransitions(transitions, zoneTransitions);
  if (transitionGroups.size === 0) return [];

  const previousCardsByStableId = indexCardsByStableId(previousCards);
  const holds = [];
  const heldPreviousCardIds = new Set();
  for (const transition of transitionGroups.values()) {
    if (!shouldHoldAnimatedLeaveKind(transition.leaveKind)) continue;

    const stableId = transition.stableId;
    const previousCard = previousCardsByStableId.get(stableId);
    if (!previousCard) continue;
    const previousCardId = String(previousCard.id);
    if (heldPreviousCardIds.has(previousCardId)) continue;
    heldPreviousCardIds.add(previousCardId);

    const key = `layout-hold-${snapshotId ?? "unknown"}-${stableId}-${transition.leaveKind}`;
    holds.push({
      key,
      stableId,
      card: cloneLayoutHoldCard(previousCard, stableId, key),
      duration: holdDurationForLeaveKind(transition.leaveKind),
    });
  }
  return holds;
}

function mergeBattlefieldLayoutHolds(cards, activeHolds, previousCards) {
  if (!Array.isArray(activeHolds) || activeHolds.length === 0) return cards;

  const currentCards = Array.isArray(cards) ? cards : [];
  const currentStableIds = new Set(currentCards.flatMap((card) => stableIdsForCard(card)));
  const holdByStableId = new Map();
  for (const hold of activeHolds) {
    if (!hold?.stableId || !hold?.card || currentStableIds.has(String(hold.stableId))) continue;
    if (!holdByStableId.has(String(hold.stableId))) {
      holdByStableId.set(String(hold.stableId), hold);
    }
  }
  if (holdByStableId.size === 0) return currentCards;

  const currentByStableId = new Map();
  for (const card of currentCards) {
    for (const stableId of stableIdsForCard(card)) {
      if (!currentByStableId.has(String(stableId))) {
        currentByStableId.set(String(stableId), card);
      }
    }
  }

  const templateCards = Array.isArray(previousCards) && previousCards.length > 0
    ? previousCards
    : currentCards;
  const merged = [];
  const usedCurrentCards = new Set();
  const usedHoldStableIds = new Set();

  for (const templateCard of templateCards) {
    const currentStableId = firstMatchingStableId(templateCard, currentStableIds);
    if (currentStableId != null) {
      const currentCard = currentByStableId.get(currentStableId);
      if (currentCard && !usedCurrentCards.has(currentCard)) {
        merged.push(currentCard);
        usedCurrentCards.add(currentCard);
      }
      continue;
    }

    const holdStableId = firstMatchingStableId(templateCard, new Set(holdByStableId.keys()));
    if (holdStableId != null && !usedHoldStableIds.has(holdStableId)) {
      merged.push(holdByStableId.get(holdStableId).card);
      usedHoldStableIds.add(holdStableId);
    }
  }

  for (const hold of holdByStableId.values()) {
    if (!usedHoldStableIds.has(String(hold.stableId))) {
      merged.push(hold.card);
      usedHoldStableIds.add(String(hold.stableId));
    }
  }

  for (const card of currentCards) {
    if (!usedCurrentCards.has(card)) {
      merged.push(card);
    }
  }

  return merged;
}

function frozenPaperBattlefieldLayout(layoutCards, previousLayout, computedLayout) {
  if (!previousLayout || !Array.isArray(previousLayout.orderedCards)) return computedLayout;
  const gridPositionById = new Map(previousLayout.gridPositionById || []);
  const remainingCardsById = new Map();
  for (const card of layoutCards || []) {
    const key = String(card?.id);
    if (!key) continue;
    const cardsForId = remainingCardsById.get(key) || [];
    cardsForId.push(card);
    remainingCardsById.set(key, cardsForId);
  }

  const orderedCards = [];
  for (const previousCard of previousLayout.orderedCards) {
    const key = String(previousCard?.id);
    const cardsForId = remainingCardsById.get(key);
    if (!cardsForId || cardsForId.length === 0) continue;
    orderedCards.push(cardsForId.shift());
    if (cardsForId.length === 0) {
      remainingCardsById.delete(key);
    }
  }

  return {
    ...previousLayout,
    orderedCards,
    gridPositionById,
    signature: `frozen:${previousLayout.signature}:${orderedCards.map((card) => card?.id).join(",")}`,
  };
}

function readBattlefieldFitStyle(row) {
  if (!row) return null;
  return {
    cols: row.style.getPropertyValue("--bf-cols"),
    rows: row.style.getPropertyValue("--bf-rows"),
    cardWidth: row.style.getPropertyValue("--bf-card-width"),
    cardHeight: row.style.getPropertyValue("--bf-card-height"),
    cardOverlap: row.style.getPropertyValue("--bf-card-overlap"),
    rowScaleGap: row.style.getPropertyValue("--bf-row-scale-gap"),
    mobileBottomOffset: row.style.getPropertyValue("--mobile-battle-bottom-inline-offset"),
    overflowX: row.style.overflowX,
    overflowY: row.style.overflowY,
    overscrollBehaviorY: row.style.overscrollBehaviorY,
  };
}

function setOrRemoveRowStyle(row, property, value) {
  if (value) {
    row.style.setProperty(property, value);
  } else {
    row.style.removeProperty(property);
  }
}

function applyBattlefieldFitStyle(row, fitStyle) {
  if (!row || !fitStyle) return;
  setOrRemoveRowStyle(row, "--bf-cols", fitStyle.cols);
  setOrRemoveRowStyle(row, "--bf-rows", fitStyle.rows);
  setOrRemoveRowStyle(row, "--bf-card-width", fitStyle.cardWidth);
  setOrRemoveRowStyle(row, "--bf-card-height", fitStyle.cardHeight);
  setOrRemoveRowStyle(row, "--bf-card-overlap", fitStyle.cardOverlap);
  setOrRemoveRowStyle(row, "--bf-row-scale-gap", fitStyle.rowScaleGap);
  setOrRemoveRowStyle(row, "--mobile-battle-bottom-inline-offset", fitStyle.mobileBottomOffset);
  row.style.overflowX = fitStyle.overflowX || "visible";
  row.style.overflowY = fitStyle.overflowY || "visible";
  row.style.overscrollBehaviorY = fitStyle.overscrollBehaviorY || "";
}

function buildFrozenVisibleCards(previousCards, currentCards, activeHolds, previousPositions) {
  if (!Array.isArray(previousCards) || previousCards.length === 0) return [];
  const currentStableIds = new Set((currentCards || []).flatMap((card) => stableIdsForCard(card)));
  const heldStableIds = new Set(
    (activeHolds || [])
      .map((hold) => (hold?.stableId == null ? null : String(hold.stableId)))
      .filter(Boolean)
  );
  const frozenCards = [];

  for (const card of previousCards) {
    const stableIds = stableIdsForCard(card);
    if (stableIds.length === 0) continue;
    if (stableIds.some((stableId) => heldStableIds.has(String(stableId)))) continue;
    if (!stableIds.some((stableId) => currentStableIds.has(String(stableId)))) continue;
    const position = stableIds
      .map((stableId) => previousPositions?.get(String(stableId)))
      .find(Boolean);
    if (!position) continue;
    frozenCards.push({
      key: `frozen-visible-${card.id}-${stableIds.join("-")}`,
      card,
      position,
    });
  }

  return frozenCards;
}

function notifyBattlefieldLayoutFitted() {
  if (typeof window === "undefined") return;
  window.dispatchEvent(new CustomEvent("ironsmith:battlefield-layout-fitted"));
}

function normalizeNumericId(value) {
  const parsed = Number(value);
  return Number.isFinite(parsed) ? parsed : null;
}

function isTriggeredDecision(decision) {
  if (!decision) return false;
  if (isTriggerOrderingDecision(decision)) return true;

  const description = String(decision.description || "").toLowerCase();
  const reason = String(decision.reason || "").toLowerCase();
  const contextText = String(decision.context_text || "").toLowerCase();
  const consequenceText = String(decision.consequence_text || "").toLowerCase();
  const sourceName = String(decision.source_name || "").toLowerCase();

  return (
    description.includes("trigger")
    || reason.includes("trigger")
    || contextText.includes("trigger")
    || consequenceText.includes("trigger")
    || sourceName.includes("triggered ability")
  );
}

function resetLiveCardFxVars(node) {
  if (!node) return;
  node.style.removeProperty("--card-jolt-x");
  node.style.removeProperty("--card-jolt-y");
  node.style.removeProperty("--card-jolt-scale");
  node.style.removeProperty("--card-flash-brightness");
  node.style.removeProperty("--card-flash-saturate");
}

function findCardElementForStableId(row, stableId) {
  if (!row || stableId == null) return null;
  const needle = String(stableId);
  const nodes = row.querySelectorAll(".battlefield-row-card[data-member-stable-ids]");
  for (const node of nodes) {
    const stableIds = String(node.dataset.memberStableIds || "")
      .split(",")
      .map((value) => value.trim())
      .filter(Boolean);
    if (stableIds.includes(needle)) return node;
  }
  return null;
}

function measureLiveCardPositions(row) {
  const positions = new Map();
  if (!row) return positions;
  const rowRect = row.getBoundingClientRect();
  const nodes = row.querySelectorAll(".battlefield-row-card[data-member-stable-ids]");
  for (const node of nodes) {
    const rect = node.getBoundingClientRect();
    const stableIds = String(node.dataset.memberStableIds || "")
      .split(",")
      .map((value) => value.trim())
      .filter(Boolean);
    const image = node.querySelector(".game-card-surface > img") || node.querySelector("img");
    const sourceImageUrl = image?.currentSrc || image?.src
      || node.querySelector("svg image")?.getAttribute("href") || null;
    const position = {
      sourceImageUrl,
      left: rect.left - rowRect.left + row.scrollLeft,
      top: rect.top - rowRect.top + row.scrollTop,
      viewportLeft: rect.left,
      viewportTop: rect.top,
      width: rect.width,
      height: rect.height,
    };
    for (const stableId of stableIds) {
      positions.set(stableId, position);
    }
  }
  return positions;
}

function stableIdsFromCardNode(node) {
  return String(node?.dataset?.memberStableIds || "")
    .split(",")
    .map((value) => value.trim())
    .filter(Boolean);
}

function positionForCardNode(node, positions) {
  if (!node || !positions) return null;
  for (const stableId of stableIdsFromCardNode(node)) {
    const position = positions.get(stableId);
    if (position) return position;
  }
  return null;
}

function resetBattlefieldLayoutSettleVars(node) {
  if (!node) return;
  node.style.removeProperty("--battlefield-settle-x");
  node.style.removeProperty("--battlefield-settle-y");
}

function cancelBattlefieldLayoutSettleAnimations(motionStore) {
  if (!motionStore) return;
  for (const motion of motionStore.values()) {
    cancelMotion(motion);
  }
  motionStore.clear();
}

function playBattlefieldLayoutSettleAnimation(row, previousPositions, motionStore) {
  if (!row || !previousPositions || previousPositions.size === 0 || !motionStore) return;

  const rowRect = row.getBoundingClientRect();
  const nodes = row.querySelectorAll(
    ".battlefield-row-card[data-member-stable-ids]:not(.battlefield-row-card--layout-hold)"
  );
  for (const node of nodes) {
    const previousPosition = positionForCardNode(node, previousPositions);
    if (!previousPosition) continue;

    const rect = node.getBoundingClientRect();
    const previousLeft = Number.isFinite(previousPosition.viewportLeft)
      ? previousPosition.viewportLeft
      : rowRect.left + previousPosition.left - row.scrollLeft;
    const previousTop = Number.isFinite(previousPosition.viewportTop)
      ? previousPosition.viewportTop
      : rowRect.top + previousPosition.top - row.scrollTop;
    const deltaX = previousLeft - rect.left;
    const deltaY = previousTop - rect.top;
    const distance = Math.hypot(deltaX, deltaY);
    if (distance < BATTLEFIELD_LAYOUT_SETTLE_MIN_DELTA_PX) continue;

    const stableIds = stableIdsFromCardNode(node);
    const key = node.dataset.objectId || stableIds[0] || `${rect.left}:${rect.top}`;
    cancelMotion(motionStore.get(key));
    resetBattlefieldLayoutSettleVars(node);
    node.style.setProperty("--battlefield-settle-x", `${deltaX}px`);
    node.style.setProperty("--battlefield-settle-y", `${deltaY}px`);

    const duration = Math.max(
      BATTLEFIELD_LAYOUT_SETTLE_MIN_MS,
      Math.min(BATTLEFIELD_LAYOUT_SETTLE_MAX_MS, 210 + distance * 0.28)
    );
    const motion = createTimeline({ autoplay: true }).add(node, {
      "--battlefield-settle-x": "0px",
      "--battlefield-settle-y": "0px",
      duration,
      ease: uiSpring({ duration, bounce: 0.08 }),
      onComplete: () => {
        resetBattlefieldLayoutSettleVars(node);
        motionStore.delete(key);
      },
    });
    motionStore.set(key, motion);
  }
}

function computePaperVisualGridWidth(cols, cardWidth, gap, overlapPx = 0) {
  if (!Number.isFinite(cols) || cols <= 0) return 0;
  if (!Number.isFinite(cardWidth) || cardWidth <= 0) return 0;
  const safeGap = Number.isFinite(gap) ? gap : 0;
  const safeOverlap = Number.isFinite(overlapPx) ? overlapPx : 0;
  return (cols * cardWidth) - (Math.max(0, cols - 1) * safeOverlap) + (Math.max(0, cols - 1) * safeGap);
}

function playLiveDamageAnimation(node, motionStore, stableId) {
  if (!node || stableId == null) return;
  const key = String(stableId);
  cancelMotion(motionStore.get(key));
  resetLiveCardFxVars(node);

  const motion = createTimeline({ autoplay: true })
    .add(node, {
      keyframes: [
        {
          "--card-flash-brightness": 1.55,
          "--card-flash-saturate": 1.45,
          "--card-jolt-scale": 1.045,
          duration: 90,
        },
        {
          "--card-flash-brightness": 1,
          "--card-flash-saturate": 1,
          "--card-jolt-scale": 1,
          duration: 210,
        },
      ],
      ease: uiSpring({ duration: LIVE_DAMAGE_ANIMATION_MS, bounce: 0.16 }),
    })
    .add(node, {
      keyframes: [
        { "--card-jolt-x": "-6px", "--card-jolt-y": "-1px", duration: 54 },
        { "--card-jolt-x": "5px", "--card-jolt-y": "1px", duration: 64 },
        { "--card-jolt-x": "-3px", "--card-jolt-y": "0px", duration: 72 },
        { "--card-jolt-x": "0px", "--card-jolt-y": "0px", duration: 110 },
      ],
      ease: "out(3)",
      onComplete: () => {
        resetLiveCardFxVars(node);
        motionStore.delete(key);
      },
    }, 0);

  motionStore.set(key, motion);
}

function BattlefieldGhostCard({ ghost, compact, battlefieldVisualMode, onDone }) {
  const shellRef = useRef(null);
  const motionRef = useRef(null);

  useLayoutEffect(() => {
    const node = shellRef.current;
    if (!node) return undefined;

    cancelMotion(motionRef.current);
    node.style.opacity = "";
    node.style.transform = "";
    node.style.filter = "";

    const timeline = createTimeline({ autoplay: true });
    if (ghost.includeDamage) {
      timeline.add(node, {
        keyframes: [
          { scale: 1.05, filter: "brightness(1.6) saturate(1.45)", duration: 80 },
          { scale: 1, filter: "brightness(1.12) saturate(1.15)", duration: 100 },
        ],
        ease: "out(3)",
      });
    }

    if (ghost.kind === "sacrificed") {
      timeline.add(node, {
        keyframes: [
          { translateY: -4, scale: 1.02, duration: 100 },
          { translateY: 26, scale: 0.62, rotateZ: 7, opacity: 0, duration: ghost.duration },
        ],
        ease: uiSpring({ duration: ghost.duration, bounce: 0.08 }),
      });
    } else if (ghost.kind === "destroyed") {
      timeline.add(node, {
        keyframes: [
          { scale: 1.07, duration: 85 },
          {
            translateY: -16,
            scale: 0.74,
            rotateZ: -9,
            opacity: 0,
            filter: "brightness(1.7) saturate(0.38) blur(2px)",
            duration: ghost.duration,
          },
        ],
        ease: "out(4)",
      });
    } else {
      timeline.add(node, {
        keyframes: [
          { translateY: -10, scale: 1.03, duration: 95 },
          {
            translateY: -32,
            scale: 0.82,
            opacity: 0,
            filter: "brightness(1.9) saturate(0.18) blur(2.2px)",
            duration: ghost.duration,
          },
        ],
        ease: "out(3)",
      });
    }

    motionRef.current = timeline;
    const timeout = window.setTimeout(() => onDone?.(ghost.key), ghost.totalDuration);
    return () => {
      window.clearTimeout(timeout);
      cancelMotion(motionRef.current);
      motionRef.current = null;
    };
  }, [ghost, onDone]);

  return (
    <div
      ref={shellRef}
      className="pointer-events-none absolute z-[18]"
      style={{
        left: `${ghost.left}px`,
        top: `${ghost.top}px`,
        width: `${ghost.width}px`,
        height: `${ghost.height}px`,
        transformOrigin: "50% 50%",
      }}
    >
      <GameCard
        card={ghost.card}
        sourceImageUrl={ghost.sourceImageUrl}
        compact={compact}
        className="battlefield-ghost-card"
        battlefieldVisualMode={battlefieldVisualMode}
        hideDebugBadge
        style={{
          width: "100%",
          minWidth: "100%",
          height: "100%",
          minHeight: "100%",
        }}
      />
    </div>
  );
}

export default function BattlefieldRow({
  cards = [],
  compact = false,
  battlefieldSide = "bottom",
  alignStart = false,
  paperLayoutMode = "default",
  paperMinSlotsPerRow = null,
  layoutOverride = null,
  topSafeInset = 0,
  bottomSafeInset = BOTTOM_BATTLEFIELD_SAFE_INSET,
  bottomOcclusionViewportTop = null,
  selectedObjectId,
  onInspect,
  onCardClick,
  onCardPointerDown,
  onMobileCardActionMenu = null,
  onMobileCardLongPress = null,
  activatableMap,
  legalTargetObjectIds = new Set(),
  allowVerticalScroll = false,
  forceSingleColumn = false,
  enablePlacementPreview = false,
  enableReposition = enablePlacementPreview,
}) {
  const ui = useUiText();
  const rowRef = useRef(null);
  const keyboardNavigationRef = useRef(false);
  const handInspectionLockedRef = useRef(false);
  const keyboardExitTimerRef = useRef(null);
  const previousCardsRef = useRef(cards);
  const previousPaperLayoutRef = useRef(null);
  const stablePaperLayoutRef = useRef(null);
  const previousPaperFitStyleRef = useRef(null);
  const previousPositionsRef = useRef(new Map());
  const lastProcessedSnapshotIdRef = useRef(null);
  const liveDamageMotionsRef = useRef(new Map());
  const layoutSettleMotionsRef = useRef(new Map());
  const previousFreezePaperLayoutRef = useRef(false);
  const pendingLayoutSettlePositionsRef = useRef(null);
  const layoutHoldTimersRef = useRef(new Map());
  const { state, cancelDecision, dispatch, loading } = useGame();
  const dragSession = useDragSession();
  // Targeting a spell does not move permanents or change placement slots.
  // Keep the grid subscribed to session changes, not every aiming sample.
  const dragState = useDragState({ trackPointer: !dragSession?.castIntent });
  const { startDrag, updateDrag, endDrag } = useDragActions();
  const pendingPlacement = usePendingPlacement();
  const rememberedSlots = usePlacementSlots();
  const reservations = useReservedPlacements(state, enablePlacementPreview);
  // Use the reserved cell on the very render that replaces the outline.
  // The normal stable layout retains it afterwards, without a permanent
  // override that could move an existing pile or survive a cancelled cast.
  const placementSlots = useMemo(() => {
    if (!enablePlacementPreview || !reservations.length) return rememberedSlots;
    const slots = new Map(rememberedSlots);
    for (const { id, slot } of reservations) {
      if (slot) slots.set(`stable:${id}`, slot);
    }
    return slots;
  }, [enablePlacementPreview, rememberedSlots, reservations]);
  const { commitPlacementSlot } = usePlacementActions();
  const {
    hoverCard: setHoveredCard,
    clearHover: clearHoveredCard,
    clearAnchoredCardPreview,
    hoveredObjectId,
    hoveredLinkedObjectIds,
    activeHoveredLinkedObjectIds,
  } = useHover();
  // Hovering a card re-renders the inspector and every hover consumer, which
  // can hold the main thread for many frames. A pointer hover therefore lets
  // the card's CSS grow start on screen and reports the hover a few frames
  // later, so the render cannot swallow the animation. Sweeping the pointer
  // across cards also skips the renders for cards it only passed over.
  const pendingPointerHoverRef = useRef(null);
  const cancelPointerHover = useCallback(() => {
    const pending = pendingPointerHoverRef.current;
    if (!pending) return;
    pendingPointerHoverRef.current = null;
    cancelAnimationFrame(pending.frame);
    clearTimeout(pending.timer);
  }, []);
  const hoverCard = useCallback((objectId) => {
    cancelPointerHover();
    setHoveredCard(objectId);
  }, [cancelPointerHover, setHoveredCard]);
  const clearHover = useCallback(() => {
    cancelPointerHover();
    clearHoveredCard();
  }, [cancelPointerHover, clearHoveredCard]);
  const hoverCardAfterPaint = useCallback((objectId) => {
    cancelPointerHover();
    if (document.visibilityState !== "visible") {
      setHoveredCard(objectId);
      return;
    }
    const pending = { frame: 0, timer: 0 };
    pendingPointerHoverRef.current = pending;
    pending.frame = requestAnimationFrame(() => {
      pending.timer = setTimeout(() => {
        if (pendingPointerHoverRef.current !== pending) return;
        pendingPointerHoverRef.current = null;
        setHoveredCard(objectId);
      }, BATTLEFIELD_POINTER_HOVER_REPORT_DELAY_MS);
    });
  }, [cancelPointerHover, setHoveredCard]);
  useEffect(() => cancelPointerHover, [cancelPointerHover]);
  // Pointer dwell: see lib/field-hover-dwell. `armFieldHoverDwell` runs on
  // entry and on every move inside the card until the pointer has rested.
  const fieldHoverDwellRef = useRef({ cardId: null, timer: 0, removeRing: null, dwelled: false });
  const stopFieldHoverDwellCountdown = useCallback(() => {
    const dwell = fieldHoverDwellRef.current;
    clearTimeout(dwell.timer);
    dwell.timer = 0;
    dwell.removeRing?.();
    dwell.removeRing = null;
  }, []);
  const endFieldHoverDwell = useCallback(() => {
    stopFieldHoverDwellCountdown();
    fieldHoverDwellRef.current = { cardId: null, timer: 0, removeRing: null, dwelled: false };
    setFieldHoverDwell(null);
  }, [stopFieldHoverDwellCountdown]);
  // The clicked card already owns the pinned frame: there is nothing left to
  // wait for, so the pointer moving over it never counts down again.
  const pinnedObjectIdRef = useRef(selectedObjectId);
  const pinnedDisplayCardsRef = useRef(null);
  useEffect(() => { pinnedObjectIdRef.current = selectedObjectId; }, [selectedObjectId]);
  const armFieldHoverDwell = useCallback((event, cardId) => {
    const id = String(cardId);
    let dwell = fieldHoverDwellRef.current;
    if (dwell.cardId === id && dwell.dwelled) return;
    const pinnedId = pinnedObjectIdRef.current;
    if (pinnedId != null && (String(pinnedId) === id
      || (pinnedDisplayCardsRef.current?.get(id)?.member_ids || []).some((memberId) => String(memberId) === String(pinnedId)))) {
      stopFieldHoverDwellCountdown();
      fieldHoverDwellRef.current = { cardId: id, timer: 0, removeRing: null, dwelled: true };
      setFieldHoverDwell({ dwelled: id });
      return;
    }
    // Moving inside the card does not restart the countdown; the ring just
    // follows the pointer.
    if (dwell.cardId === id && dwell.timer && !event.buttons) {
      dwell.removeRing?.moveTo(event.clientX, event.clientY);
      return;
    }
    stopFieldHoverDwellCountdown();
    // A held button is a click or a drag, not a rest. A card entered mid-drag
    // (a combat arrow looking for its target) previews as it always has.
    if (event.buttons) {
      if (dwell.cardId !== id) {
        fieldHoverDwellRef.current = { cardId: null, timer: 0, removeRing: null, dwelled: false };
        setFieldHoverDwell(null);
      }
      return;
    }
    if (dwell.cardId !== id) {
      dwell = fieldHoverDwellRef.current = { cardId: id, timer: 0, removeRing: null, dwelled: false };
    }
    setFieldHoverDwell({ pending: id });
    dwell.removeRing = showCombatHoldRing(event.clientX, event.clientY, FIELD_HOVER_DWELL_MS, FIELD_HOVER_RING_DELAY_MS);
    dwell.timer = window.setTimeout(() => {
      if (fieldHoverDwellRef.current !== dwell) return;
      dwell.timer = 0;
      dwell.removeRing?.(true);
      dwell.removeRing = null;
      dwell.dwelled = true;
      setFieldHoverDwell({ dwelled: id });
    }, FIELD_HOVER_DWELL_MS);
  }, [stopFieldHoverDwellCountdown]);
  useEffect(() => endFieldHoverDwell, [endFieldHoverDwell]);
  // The card the pointer just left still carries its app-reported hover until
  // the clear has rendered. Marking the node directly lets its shrink start on
  // time; the mark only needs to outlive that render.
  const pointerLeftTimersRef = useRef(new WeakMap());
  const markPointerOnCard = useCallback((node) => {
    if (!node) return;
    clearTimeout(pointerLeftTimersRef.current.get(node));
    delete node.dataset.pointerLeft;
  }, []);
  const markPointerLeftCard = useCallback((node) => {
    if (!node) return;
    clearTimeout(pointerLeftTimersRef.current.get(node));
    node.dataset.pointerLeft = "true";
    pointerLeftTimersRef.current.set(node, setTimeout(() => {
      delete node.dataset.pointerLeft;
    }, BATTLEFIELD_POINTER_LEFT_MARK_MS));
  }, []);

  useEffect(() => {
    const handleHandInspectionState = (event) => {
      handInspectionLockedRef.current = event.detail?.locked === true;
      if (handInspectionLockedRef.current) clearHover();
    };
    window.addEventListener("ironsmith:hand-inspection", handleHandInspectionState);
    return () => window.removeEventListener("ironsmith:hand-inspection", handleHandInspectionState);
  }, [clearHover]);
  const { combatMode, combatModeRef, dragArrow, startDragArrow, updateDragArrow, endDragArrow } = useCombatArrows();
  const paymentEditor = useManaPaymentEditor();
  const paymentActionMap = useMemo(() => manaPaymentActionMap(state), [state]);
  const effectiveActivatableMap = state?.decision?.kind === "mana_payment" ? paymentActionMap : activatableMap;
  const [manaPopover, setManaPopover] = useState(null);
  const [manaSubmitting, setManaSubmitting] = useState(false);
  const manaSubmittingRef = useRef(false);
  const manaCloseTimer = useRef(null);
  const keepManaPopover = useCallback(() => { clearTimeout(manaCloseTimer.current); }, []);
  const closeManaPopover = useCallback(() => {
    clearTimeout(manaCloseTimer.current);
    setManaPopover(null);
  }, []);
  useEffect(() => () => clearTimeout(keyboardExitTimerRef.current), []);
  // A menu opened by clicking a permanent is pinned: it stays while the
  // pointer wanders, until an option is chosen, the table is clicked outside
  // it, or another permanent's menu takes its place. Only a menu opened from
  // the keyboard still closes when the pointer or focus moves on.
  const manaPopoverPinnedRef = useRef(false);
  const closeUnpinnedManaPopover = useCallback(() => {
    if (!manaPopoverPinnedRef.current) closeManaPopover();
  }, [closeManaPopover]);
  const leaveManaPopover = useCallback(() => {
    clearTimeout(manaCloseTimer.current);
    if (manaPopoverPinnedRef.current) return;
    manaCloseTimer.current = setTimeout(() => setManaPopover(null), 180);
  }, []);
  // The menu closes itself a beat after an outside click; by then that click
  // may have opened another permanent's menu, which must survive it.
  const closeManaPopoverFor = useCallback((card) => {
    setManaPopover(current => (current?.card === card ? null : current));
  }, []);
  useEffect(() => () => clearTimeout(manaCloseTimer.current), []);
  const showManaPopover = useCallback((event, card) => {
    const actions = (paymentActionMap.get(Number(card?.id)) || []);
    if (!actions.length) return false;
    keepManaPopover();
    clearHover();
    clearAnchoredCardPreview();
    const keyboard = event.type === "keydown" || (event.type === "click" && event.detail === 0);
    manaPopoverPinnedRef.current = !keyboard;
    setManaPopover({ card, anchor: event.currentTarget, paymentKey: state.mana_payment.request_hash, keyboard });
    return true;
  }, [paymentActionMap, keepManaPopover, clearHover, clearAnchoredCardPreview, state]);
  const manaPopoverActions = manaPopover && manaPopover.paymentKey === state?.mana_payment?.request_hash
    ? (paymentActionMap.get(Number(manaPopover.card?.id)) || []).map(action => ({
      ...action,
      disabled: action.kind !== "plan_payment_source" && (loading || paymentEditor?.dirty || paymentEditor?.confirming),
    })) : [];
  const [ghosts, setGhosts] = useState([]);
  const [layoutHolds, setLayoutHolds] = useState([]);
  const [processedLayoutSnapshotId, setProcessedLayoutSnapshotId] = useState(null);
  const [paperColumnCapacity, setPaperColumnCapacity] = useState(EMPTY_PAPER_SLOT_COLUMNS);
  const [battlefieldAppearance] = useBattlefieldAppearance();
  const isPaperBattlefieldLayout = !compact;
  const sceneEnabled = isPaperBattlefieldLayout;
  const isMobileBattleTopLayout = paperLayoutMode === "mobile-battle-top";
  const isMobileBattleBottomLayout = paperLayoutMode === "mobile-battle-bottom";
  const canShowBattlefieldUndo = isPaperBattlefieldLayout && battlefieldSide === "bottom";
  const normalizedLayoutOverride = useMemo(() => {
    if (!layoutOverride || typeof layoutOverride !== "object") return null;
    const cols = Math.max(1, Math.floor(Number(layoutOverride.cols) || 1));
    const rows = Math.max(1, Math.floor(Number(layoutOverride.rows) || 1));
    const cardWidth = Math.max(ABSOLUTE_MIN_CARD_WIDTH, Math.floor(Number(layoutOverride.cardWidth) || 0));
    const cardHeight = Math.max(ABSOLUTE_MIN_CARD_HEIGHT, Math.floor(Number(layoutOverride.cardHeight) || 0));
    const overlapPx = 0;
    if (cardWidth <= 0 || cardHeight <= 0) return null;
    return {
      rows,
      cols,
      cardWidth,
      cardHeight,
      overlapPx,
      centerOffset: Math.floor(Number(layoutOverride.centerOffset) || 0),
      gap: Math.max(0, Number(layoutOverride.gap ?? BATTLEFIELD_GRID_GAP_PX)),
      aspect: Number(layoutOverride.aspect) > 0 ? Number(layoutOverride.aspect) : cardWidth / cardHeight,
    };
  }, [layoutOverride]);
  const isMobileBattleSingleRowLayout = paperLayoutMode === "single-row" && normalizedLayoutOverride != null;
  const useMobileBattlefieldToken = (
    isMobileBattleTopLayout
    || isMobileBattleBottomLayout
    || isMobileBattleSingleRowLayout
  );
  const useDesktopPortraitBattlefield = isPaperBattlefieldLayout && !useMobileBattlefieldToken && !battlefieldAppearance.compactCards;
  const suppressTooltip = isMobileBattleTopLayout || isMobileBattleBottomLayout || isMobileBattleSingleRowLayout;
  useLayoutEffect(() => {
    const row = rowRef.current;
    if (sceneEnabled || !row || !useDesktopPortraitBattlefield || typeof window === "undefined") return undefined;
    let frame = 0;
    const measure = () => {
      if (frame) window.cancelAnimationFrame(frame);
      frame = window.requestAnimationFrame(() => {
        frame = 0;
        const width = row.clientWidth;
        // Grow tracks with the field instead of manufacturing more 72px slots.
        const targetWidth = Math.max(44, Math.min(width / 6, row.clientHeight * .3));
        const measuredColumns = Math.floor(
          (width + BATTLEFIELD_GRID_GAP_PX)
          / (targetWidth + BATTLEFIELD_GRID_GAP_PX)
        );
        const next = Math.max(
          EMPTY_PAPER_SLOT_COLUMNS,
          measuredColumns - BATTLEFIELD_EDGE_GUARD_COLUMNS
        );
        setPaperColumnCapacity((current) => (current === next ? current : next));
      });
    };
    measure();
    const observer = typeof ResizeObserver === "function" ? new ResizeObserver(measure) : null;
    observer?.observe(row);
    return () => {
      if (frame) window.cancelAnimationFrame(frame);
      observer?.disconnect();
    };
  }, [sceneEnabled, useDesktopPortraitBattlefield]);
  const multiplayerBoard = (state?.players?.length || 0) > 2;
  const paperGridMinSlots = useDesktopPortraitBattlefield
    ? Math.max(Number(paperMinSlotsPerRow) || 0, paperColumnCapacity)
    : paperMinSlotsPerRow ?? (multiplayerBoard && battlefieldSide === "top" ? 3 : null);
  const currentSnapshotId = state?.snapshot_id ?? null;
  const immediateLayoutHolds = useMemo(
    () => (
      currentSnapshotId != null && processedLayoutSnapshotId !== currentSnapshotId
        ? buildAnimatedLeaveLayoutHolds(
          state?.battlefield_transitions,
          state?.zone_transitions,
          previousCardsRef.current,
          currentSnapshotId
        )
        : []
    ),
    [
      currentSnapshotId,
      processedLayoutSnapshotId,
      state?.battlefield_transitions,
      state?.zone_transitions,
    ]
  );
  const activeLayoutHolds = useMemo(
    () => [...layoutHolds, ...immediateLayoutHolds],
    [immediateLayoutHolds, layoutHolds]
  );
  const livePermanentPlacement = useMemo(
    () => battlefieldPlacementForDrag({
      actions: dragState?.actions,
      card: dragState?.card,
    }),
    [dragState?.actions, dragState?.card]
  );
  const pendingPermanentPlacement = useMemo(
    () => battlefieldPlacementForDrag({
      actions: pendingPlacement?.actions,
      card: pendingPlacement?.card,
    }),
    [pendingPlacement?.actions, pendingPlacement?.card]
  );
  const stagedPlacementSlot = enablePlacementPreview
    && battlefieldSide === "bottom"
    && pendingPermanentPlacement
      ? pendingPlacement?.slot || null
      : null;
  const heldPermanentPlacement = livePermanentPlacement || pendingPermanentPlacement;
  const isBattlefieldMoveDrag = livePermanentPlacement?.kind === "move_battlefield";
  const canPreviewHeldPlacement = isBattlefieldMoveDrag
    ? enableReposition && cards.some((card) => String(card.id) === String(dragState?.objectId))
    : enablePlacementPreview && !dragState?.castIntent;
  const pointerInsideBattlefield = useMemo(() => {
    if (stagedPlacementSlot) return true;
    if (!canPreviewHeldPlacement || !heldPermanentPlacement || !rowRef.current) return false;
    const x = Number(dragState?.currentX);
    const y = Number(dragState?.currentY);
    if (!Number.isFinite(x) || !Number.isFinite(y)) return false;
    const rect = rowRef.current.getBoundingClientRect();
    return x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom;
  }, [dragState?.currentX, dragState?.currentY, canPreviewHeldPlacement, heldPermanentPlacement, stagedPlacementSlot]);
  const layoutCards = useMemo(
    () => mergeBattlefieldLayoutHolds(
      cards,
      activeLayoutHolds,
      previousCardsRef.current
    ),
    [activeLayoutHolds, cards]
  );
  const usesDensePaperLayout = isPaperBattlefieldLayout
    && layoutCards.length > Math.max(DENSE_BATTLEFIELD_THRESHOLD, paperGridMinSlots);
  const automaticPaperLayout = useMemo(
    () => buildPaperBattlefieldLayout(layoutCards, battlefieldSide, alignStart, {
      singleRow: paperLayoutMode === "single-row",
      mobileBattleMode:
        paperLayoutMode === "mobile-battle-top"
          ? "top-dense"
          : paperLayoutMode === "mobile-battle-bottom"
            ? "bottom-dense"
            : "default",
      minSlotsPerRow: paperGridMinSlots,
      denseLayout: usesDensePaperLayout,
      placementSlots,
    }),
    [alignStart, battlefieldSide, layoutCards, paperGridMinSlots, paperLayoutMode, placementSlots, usesDensePaperLayout]
  );
  const stableLayoutKey = `${battlefieldSide}:${paperLayoutMode}`;
  const computedPaperLayout = useMemo(() => {
    if (sceneEnabled) return allocateBattlefieldScene(layoutCards,
      stablePaperLayoutRef.current?.key === stableLayoutKey ? stablePaperLayoutRef.current.layout : null,
      { columns: Math.max(1, paperGridMinSlots || 6), singleRow: paperLayoutMode === "single-row", side: battlefieldSide, placementSlots });
    if (!useDesktopPortraitBattlefield) return automaticPaperLayout;
    const previous = stablePaperLayoutRef.current;
    const layout = retainBattlefieldSlots(layoutCards,
      previous?.key === stableLayoutKey ? previous.layout : null,
      {
        columns: paperGridMinSlots,
        singleRow: paperLayoutMode === "single-row",
        dense: usesDensePaperLayout,
      });
    applyRememberedPlacementSlots(layoutCards, layout.gridPositionById, placementSlots, layout.rowCount, layout.maxCols);
    return layout;
  }, [sceneEnabled, battlefieldSide, automaticPaperLayout, layoutCards, paperGridMinSlots, paperLayoutMode, placementSlots, stableLayoutKey, useDesktopPortraitBattlefield, usesDensePaperLayout]);
  useLayoutEffect(() => {
    stablePaperLayoutRef.current = (sceneEnabled || useDesktopPortraitBattlefield)
      ? { key: stableLayoutKey, layout: computedPaperLayout } : null;
  }, [sceneEnabled, computedPaperLayout, stableLayoutKey, useDesktopPortraitBattlefield]);
  const shouldFreezePaperLayout = !sceneEnabled && isPaperBattlefieldLayout
    && !useDesktopPortraitBattlefield && activeLayoutHolds.length > 0;
  const frozenSourcePaperLayout = useMemo(
    () => (
      shouldFreezePaperLayout
        ? buildPaperBattlefieldLayout(previousCardsRef.current || [], battlefieldSide, alignStart, {
          singleRow: paperLayoutMode === "single-row",
          mobileBattleMode:
            paperLayoutMode === "mobile-battle-top"
              ? "top-dense"
              : paperLayoutMode === "mobile-battle-bottom"
                ? "bottom-dense"
                : "default",
          minSlotsPerRow: paperGridMinSlots,
          denseLayout: usesDensePaperLayout,
          placementSlots,
        })
        : null
    ),
    [alignStart, battlefieldSide, paperGridMinSlots, paperLayoutMode, placementSlots, shouldFreezePaperLayout, usesDensePaperLayout]
  );
  const paperLayout = useMemo(
    () => (
      shouldFreezePaperLayout
        ? frozenPaperBattlefieldLayout(
          layoutCards,
          frozenSourcePaperLayout || previousPaperLayoutRef.current,
          computedPaperLayout
        )
        : computedPaperLayout
    ),
    [computedPaperLayout, frozenSourcePaperLayout, layoutCards, shouldFreezePaperLayout]
  );
  const displayCards = isPaperBattlefieldLayout ? paperLayout.orderedCards : layoutCards;
  const automaticCompactPlacement = battlefieldAppearance.compactCards
    && !useMobileBattlefieldToken && canPreviewHeldPlacement
    && heldPermanentPlacement && !isBattlefieldMoveDrag;
  const placementCard = useMemo(
    () => battlefieldPlacementCard(livePermanentPlacement ? dragState?.card : pendingPlacement?.card, heldPermanentPlacement),
    [livePermanentPlacement, dragState?.card, pendingPlacement?.card, heldPermanentPlacement]
  );
  // Once the drag reaches the field, crossing a lane boundary or moving
  // over the stack must not collapse and then rebuild the same layout.
  const [previewSession, setPreviewSession] = useState(null);
  useLayoutEffect(() => {
    if (!dragSession) setPreviewSession(null);
    else if (automaticCompactPlacement && pointerInsideBattlefield) setPreviewSession(dragSession);
  }, [automaticCompactPlacement, dragSession, pointerInsideBattlefield]);
  const showPreview = automaticCompactPlacement && placementCard
    && (pointerInsideBattlefield || dragState?.keyboard || (dragSession && previewSession === dragSession));
  const previewId = showPreview ? `placement:${placementCard.stable_id ?? placementCard.id}` : null;
  const reservedCards = useMemo(() => {
    if (!enablePlacementPreview || !reservations.length) return [];
    const arrived = new Set(layoutCards.flatMap(stableIdsForCard));
    return reservations.filter(item => !arrived.has(item.id)).map(({ id, card }) => ({
      ...card, id: `placement:${id}`, stable_id: id, member_ids: [], member_stable_ids: [],
    }));
  }, [enablePlacementPreview, reservations, layoutCards]);
  // Fit the real cards and the outlines together. Only real permanents go
  // into the retained layout, so cancellation restores the previous fit.
  const previewLayout = useMemo(() => {
    if (!previewId && !reservedCards.length) return null;
    const previewCards = [...layoutCards, ...reservedCards];
    if (previewId) previewCards.push({ ...placementCard, id: previewId, stable_id: previewId,
      member_ids: [], member_stable_ids: [] });
    const layout = allocateBattlefieldScene(previewCards, paperLayout, {
      columns: paperLayout.maxCols, singleRow: paperLayoutMode === "single-row",
      side: battlefieldSide, placementSlots,
    });
    return { ...layout, hasPlacement: true };
  }, [previewId, reservedCards, placementCard, layoutCards,
    paperLayout, paperLayoutMode, battlefieldSide, placementSlots]);
  const sceneBaseWidth = 124;
  const sceneBaseHeight = useDesktopPortraitBattlefield ? 124 * 88 / 63
    : normalizedLayoutOverride ? 124 / normalizedLayoutOverride.aspect : 124 / 1.15;
  const battlefieldScene = useBattlefieldScene(rowRef, {
    layout: previewLayout || paperLayout,
    placementPreview: { card: placementCard, compact: battlefieldAppearance.compactCards && !useMobileBattlefieldToken },
    options: { baseWidth: sceneBaseWidth, baseHeight: sceneBaseHeight,
      // Reserve the maximum fan/tap/badge footprint up front, so tapping or
      // changing a counter never asks the layout to move adjacent objects.
      paddingX: useDesktopPortraitBattlefield ? 20 : 12,
      paddingY: useDesktopPortraitBattlefield ? 18 : 12,
      compactLands: battlefieldAppearance.compactCards && battlefieldAppearance.compactLands && !useMobileBattlefieldToken,
      gap: normalizedLayoutOverride?.gap ?? BATTLEFIELD_GRID_GAP_PX,
      preferredWidth: normalizedLayoutOverride?.cardWidth ?? Infinity,
      // A local field spans the full table in multiplayer. Give it a nominal
      // per-seat size budget, independent of opponents' changing card counts.
      preferredWidthFraction: multiplayerBoard && battlefieldSide === "bottom" && !useMobileBattlefieldToken
        ? 1 / (7 * (state.players.length - 1)) : Infinity,
      minWidth: normalizedLayoutOverride ? Math.min(40, normalizedLayoutOverride.cardWidth) : 44,
      singleRow: paperLayoutMode === "single-row", alignStart,
      anchorBottom: battlefieldSide === "top",
      top: Math.max(0, Number(topSafeInset) || 0),
      bottom: battlefieldSide === "bottom" && paperLayoutMode !== "single-row" ? bottomSafeInset : 0,
    },
  }, sceneEnabled);
  const landOffsets = useMemo(() => battlefieldAppearance.compactCards && battlefieldAppearance.compactLands && isPaperBattlefieldLayout && !useMobileBattlefieldToken
    ? compactLandOffsets(displayCards, paperLayout.gridPositionById) : new Map(),
  [battlefieldAppearance.compactCards, battlefieldAppearance.compactLands, isPaperBattlefieldLayout, useMobileBattlefieldToken, displayCards, paperLayout.gridPositionById]);
  // Every fanned pile is published so decisions can choose "the next copy"
  // of a pile: only its top card can be clicked.
  const fannedPiles = useMemo(
    () => (sceneEnabled ? fannedPilesFromLayout(paperLayout) : []),
    [sceneEnabled, paperLayout],
  );
  const pileRowKey = useId();
  useEffect(() => { publishBattlefieldPiles(pileRowKey, fannedPiles); }, [pileRowKey, fannedPiles]);
  useEffect(() => () => clearBattlefieldPiles(pileRowKey), [pileRowKey]);
  const chosenTargetIds = useChosenTargetIds();
  const chosenSelectIds = useChosenObjectIds();
  const decisionKind = state?.decision?.kind;
  const selectCandidateIds = useMemo(() => new Set(
    decisionKind === "select_objects"
      ? (state.decision.candidates || []).filter((candidate) => candidate.legal !== false).map((candidate) => String(candidate.id))
      : [],
  ), [decisionKind, state?.decision?.candidates]);
  // How many copies of each pile the open targets or selection prompt has chosen.
  const pileChoiceByHolder = useMemo(() => {
    const choosing = decisionKind === "select_objects" ? "select"
      : legalTargetObjectIds.size ? "targets" : null;
    if (!choosing) return new Map();
    const eligible = (id) => (choosing === "select" ? selectCandidateIds.has(String(id)) : legalTargetObjectIds.has(Number(id)));
    const chosen = new Set((choosing === "select" ? chosenSelectIds : chosenTargetIds).map(String));
    const map = new Map();
    for (const pile of fannedPiles) {
      const copies = pile.ids.filter(eligible);
      if (copies.length < 2) continue;
      map.set(String(pile.holderId), { chosen: copies.filter((id) => chosen.has(String(id))).length, total: copies.length });
    }
    return map;
  }, [decisionKind, legalTargetObjectIds, selectCandidateIds, chosenSelectIds, chosenTargetIds, fannedPiles]);
  // Fanned piles of interchangeable combat candidates are declared by count.
  const combatStacks = useMemo(
    () => (sceneEnabled && isCombatDeclaration(combatMode) && typeof combatMode.stackTargets === "function"
      ? combatStacksFromLayout(paperLayout, combatMode.candidates) : []),
    [sceneEnabled, combatMode, paperLayout],
  );
  const combatStackLookup = useMemo(() => combatStackByCardId(combatStacks), [combatStacks]);
  const combatStackLookupRef = useRef(combatStackLookup);
  combatStackLookupRef.current = combatStackLookup;
  const [stackTargetKeys, setStackTargetKeys] = useState({});
  const stackTargetKeysRef = useRef(stackTargetKeys);
  stackTargetKeysRef.current = stackTargetKeys;
  useEffect(() => {
    if (!isCombatDeclaration(combatMode)) setStackTargetKeys((prev) => (Object.keys(prev).length ? {} : prev));
  }, [combatMode]);
  const rememberStackTarget = useCallback((holderId, key) => {
    if (key == null) return;
    setStackTargetKeys((prev) => (prev[holderId] === key ? prev : { ...prev, [holderId]: key }));
  }, []);
  const clickCombatStack = useCallback((cm, stack) => {
    const key = activeStackTargetKey(cm.stackTargets(stack.ids), stackTargetKeysRef.current[stack.holderId]);
    if (key != null) cm.onStackClick?.(stack.ids, key);
  }, []);
  const opponentRowTracks = useMemo(() => {
    if (battlefieldSide !== "top" || !battlefieldAppearance.compactCards || !battlefieldAppearance.compactLands || useMobileBattlefieldToken) return null;
    return Array.from({ length: paperLayout.rowCount }, (_, index) => {
      const cards = displayCards.filter(card => paperLayout.gridPositionById.get(String(card.id))?.row === index + 1);
      return cards.length && cards.every(card => arenaPermanentKind(card) === 'land')
        ? 'calc(max(28px, min(calc(var(--bf-card-width, 124px) * .8), calc(var(--bf-card-height, 90px) * .76))) + clamp(4px, calc(var(--bf-card-height, 90px) * .0425), 6px) + 3px)'
        : multiplayerBoard && index === paperLayout.rowCount - 1 ? 'minmax(var(--bf-card-height, 101px), 1fr)' : 'var(--bf-card-height, 101px)';
    }).join(' ');
  }, [battlefieldSide, battlefieldAppearance.compactCards, battlefieldAppearance.compactLands, useMobileBattlefieldToken, paperLayout.rowCount, paperLayout.gridPositionById, displayCards, multiplayerBoard]);
  const occupiedPaperSlots = useMemo(() => {
    const occupied = new Set();
    for (const card of displayCards) {
      const position = paperLayout.gridPositionById.get(String(card?.id));
      if (position) occupied.add(`${position.row}:${position.column}`);
    }
    for (const card of reservedCards) {
      const position = previewLayout.gridPositionById.get(card.id);
      occupied.add(`${position.row}:${position.column}`);
    }
    return occupied;
  }, [displayCards, paperLayout.gridPositionById, reservedCards, previewLayout]);
  const resolvePlacementGridSlot = useCallback((x, y, options = {}) => {
    if (!rowRef.current || !isPaperBattlefieldLayout) return null;
    const row = rowRef.current;
    const rect = row.getBoundingClientRect();
    if (x < rect.left || x > rect.right || y < rect.top || y > rect.bottom) return null;
    if (landOffsets.size) for (const element of row.querySelectorAll('.battlefield-row-card[data-object-id]')) {
      const bounds = element.getBoundingClientRect();
      if (x >= bounds.left && x <= bounds.right && y >= bounds.top && y <= bounds.bottom) {
        const occupied = paperLayout.gridPositionById.get(element.dataset.objectId);
        return options.allowOccupied && occupied ? { row: occupied.row, column: occupied.column } : null;
      }
    }
    if (sceneEnabled) return battlefieldScene.cellAt(x - rect.left + row.scrollLeft, y - rect.top + row.scrollTop, options.allowOccupied);
    const styles = window.getComputedStyle(row);
    const cardWidth = Number.parseFloat(styles.getPropertyValue("--bf-card-width")) || 72;
    const cardHeight = Number.parseFloat(styles.getPropertyValue("--bf-card-height")) || 101;
    const parsedGap = Number.parseFloat(styles.columnGap);
    const gap = Number.isFinite(parsedGap) ? parsedGap : BATTLEFIELD_GRID_GAP_PX;
    const parsedRowGap = Number.parseFloat(styles.rowGap);
    const rowGap = Number.isFinite(parsedRowGap) ? parsedRowGap : gap;
    const overlap = Number.parseFloat(styles.getPropertyValue("--bf-card-overlap")) || 0;
    const slot = battlefieldGridSlotAtPoint({
      x: x + row.scrollLeft,
      y: y + row.scrollTop,
      ...battlefieldGridContentBounds(row, styles),
      rows: paperLayout.rowCount,
      columns: paperLayout.maxCols,
      cardWidth,
      cardHeight,
      gap,
      rowGap,
      overlap,
    });
    if (!slot || (!options.allowOccupied && occupiedPaperSlots.has(`${slot.row}:${slot.column}`))) {
      return null;
    }
    return slot;
  }, [
    sceneEnabled, battlefieldScene,
    isPaperBattlefieldLayout,
    occupiedPaperSlots,
    landOffsets,
    paperLayout.gridPositionById,
    paperLayout.maxCols,
    paperLayout.rowCount,
  ]);
  const placementGridSlot = useMemo(() => {
    if (previewId) return previewLayout.gridPositionById.get(previewId);
    if (stagedPlacementSlot) {
      const row = Number(stagedPlacementSlot.row);
      const column = Number(stagedPlacementSlot.column);
      if (
        Number.isFinite(row)
        && Number.isFinite(column)
        && row >= 1
        && row <= paperLayout.rowCount
        && column >= 1
        && column <= paperLayout.maxCols
        && !occupiedPaperSlots.has(`${row}:${column}`)
      ) {
        return { row, column };
      }
    }
    if (!pointerInsideBattlefield || !rowRef.current || !isPaperBattlefieldLayout) return null;
    return resolvePlacementGridSlot(dragState?.currentX, dragState?.currentY, {
      allowOccupied: isBattlefieldMoveDrag,
    });
  }, [
    dragState?.currentX,
    dragState?.currentY,
    isBattlefieldMoveDrag,
    isPaperBattlefieldLayout,
    occupiedPaperSlots,
    paperLayout.maxCols,
    paperLayout.rowCount,
    pointerInsideBattlefield,
    resolvePlacementGridSlot,
    stagedPlacementSlot,
    previewId,
    previewLayout,
  ]);
  const placementPreviewCard = Boolean(placementGridSlot && heldPermanentPlacement);
  const placementGridCells = useMemo(() => {
    const keyboardPlacement = dragState?.keyboard && livePermanentPlacement && canPreviewHeldPlacement;
    if ((!pointerInsideBattlefield && !keyboardPlacement && !previewId) || !isPaperBattlefieldLayout) return [];
    if (previewId && placementGridSlot) return [{
      key: previewId, placementId: previewId, region: arenaBattlefieldRegion(placementCard),
      ...placementGridSlot, occupied: false, active: true,
    }];
    const cells = [];
    for (let row = 1; row <= paperLayout.rowCount; row += 1) {
      for (let column = 1; column <= paperLayout.maxCols; column += 1) {
        cells.push({
          key: `${row}:${column}`,
          row,
          column,
          occupied: occupiedPaperSlots.has(`${row}:${column}`),
          active: placementGridSlot?.row === row && placementGridSlot?.column === column,
        });
      }
    }
    return cells;
  }, [
    previewId,
    dragState?.keyboard,
    livePermanentPlacement,
    canPreviewHeldPlacement,
    isPaperBattlefieldLayout,
    occupiedPaperSlots,
    paperLayout.maxCols,
    paperLayout.rowCount,
    placementGridSlot,
    placementCard,
    pointerInsideBattlefield,
  ]);
  const frozenVisibleCards = useMemo(
    () => (
      shouldFreezePaperLayout
        ? buildFrozenVisibleCards(
          previousCardsRef.current,
          cards,
          activeLayoutHolds,
          previousPositionsRef.current
        )
        : []
    ),
    [activeLayoutHolds, cards, shouldFreezePaperLayout]
  );
  const displayCardById = useMemo(() => {
    const index = new Map();
    for (const card of displayCards) {
      index.set(String(card?.id), card);
    }
    return index;
  }, [displayCards]);
  useEffect(() => { pinnedDisplayCardsRef.current = displayCardById; }, [displayCardById]);
  const hasMobileBottomBackRowCards = useMemo(
    () => (
      isMobileBattleBottomLayout
      && displayCards.some((card) => paperLayout.gridPositionById.get(String(card.id))?.row === 2)
    ),
    [displayCards, isMobileBattleBottomLayout, paperLayout.gridPositionById]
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
  const decisionSourceObjectId = useMemo(
    () => normalizeNumericId(state?.decision?.source_id),
    [state?.decision?.source_id]
  );
  const decisionSourceIsTriggered = useMemo(
    () => isTriggeredDecision(state?.decision),
    [state?.decision]
  );
  const undoTargetStableId = canShowBattlefieldUndo
    && state?.cancelable
    && state?.undo_land_stable_id != null
    ? String(state.undo_land_stable_id)
    : null;
  const cardIds = useMemo(
    () => displayCards
      .filter((card) => card?.__battlefield_placement_preview !== true)
      .flatMap(battlefieldObjectIds),
    [displayCards]
  );
  const { newIds, bumpedIds } = useNewCards(cardIds);
  const dragRef = useRef(null);
  const battlefieldMoveDragRef = useRef(null);
  const battlefieldMoveListenersRef = useRef(null);
  const battlefieldMoveClickSuppressRef = useRef({ cardId: null, suppressedAt: 0 });
  const combatInspectHoldRef = useRef(null);
  const combatInspectSuppressRef = useRef({ cardId: null, suppressedAt: 0 });
  const mobileCardPressRef = useRef({
    timer: null,
    cardId: null,
    suppressCardId: null,
    suppressedAt: 0,
    startX: 0,
    startY: 0,
  });
  const fitRafRef = useRef(null);
  const deferredFitRafRef = useRef(null);
  const settledFitRafRef = useRef(null);
  const positionCaptureRafRef = useRef(null);
  const positionCaptureRef = useRef(null);
  const pendingForceFitRef = useRef(false);
  const lastLayoutRef = useRef({
    width: -1,
    height: -1,
    cardsLength: -1,
    compact: null,
    allowVerticalScroll: null,
    forceSingleColumn: null,
    layoutSignature: "",
    bottomOcclusionViewportTop: null,
    selectedObjectId: null,
    layoutOverrideSignature: "",
  });
  const layoutOverrideSignature = normalizedLayoutOverride
    ? [
      normalizedLayoutOverride.rows,
      normalizedLayoutOverride.cols,
      normalizedLayoutOverride.cardWidth,
      normalizedLayoutOverride.cardHeight,
      normalizedLayoutOverride.overlapPx,
      normalizedLayoutOverride.centerOffset,
      normalizedLayoutOverride.gap,
    ].join(":")
    : "";
  const syncOverflowMode = useCallback((layout) => {
    const row = rowRef.current;
    if (!row) return;
    if ((!allowVerticalScroll && !usesDensePaperLayout && !useDesktopPortraitBattlefield) || !layout) {
      row.style.overflowY = "visible";
      row.style.overflowX = "visible";
      row.style.overscrollBehaviorY = "";
      return;
    }
    row.style.overflowY = "auto";
    row.style.overflowX = "hidden";
    row.style.overscrollBehaviorY = "contain";
  }, [allowVerticalScroll, usesDensePaperLayout, useDesktopPortraitBattlefield]);
  const handleGhostDone = useCallback((ghostKey) => {
    setGhosts((existing) => existing.filter((entry) => entry.key !== ghostKey));
  }, []);

  const addLayoutHolds = useCallback((nextHolds) => {
    if (!Array.isArray(nextHolds) || nextHolds.length === 0) return;

    setLayoutHolds((existing) => {
      const existingKeys = new Set(existing.map((entry) => entry.key));
      const additions = nextHolds.filter((hold) => hold?.key && !existingKeys.has(hold.key));
      if (additions.length === 0) return existing;
      return [...existing, ...additions];
    });

    for (const hold of nextHolds) {
      if (!hold?.key || layoutHoldTimersRef.current.has(hold.key)) continue;
      const timerId = window.setTimeout(() => {
        layoutHoldTimersRef.current.delete(hold.key);
        setLayoutHolds((existing) => existing.filter((entry) => entry.key !== hold.key));
      }, hold.duration || RIFT_DISSOLVE_EXILE_BOARD_HOLD_MS);
      layoutHoldTimersRef.current.set(hold.key, timerId);
    }
  }, []);
  const mobileObjectGesturesEnabled = (
    (isMobileBattleTopLayout || isMobileBattleBottomLayout || isMobileBattleSingleRowLayout)
    && (typeof onMobileCardActionMenu === "function" || typeof onMobileCardLongPress === "function")
  );

  const clearBattlefieldMoveListeners = useCallback(() => {
    const listeners = battlefieldMoveListenersRef.current;
    if (!listeners) return;
    document.removeEventListener("pointermove", listeners.onMove);
    document.removeEventListener("pointerup", listeners.onUp);
    document.removeEventListener("pointercancel", listeners.onCancel);
    battlefieldMoveListenersRef.current = null;
  }, []);

  const clearMobileCardPress = useCallback((options = {}) => {
    const { preserveSuppressCardId = false } = options;
    const current = mobileCardPressRef.current;
    if (current.timer) {
      clearTimeout(current.timer);
    }
    mobileCardPressRef.current = {
      timer: null,
      cardId: null,
      suppressCardId: preserveSuppressCardId ? current.suppressCardId : null,
      suppressedAt: preserveSuppressCardId ? current.suppressedAt : 0,
      startX: 0,
      startY: 0,
    };
  }, []);

  useEffect(() => () => {
    clearMobileCardPress();
    clearBattlefieldMoveListeners();
  }, [clearBattlefieldMoveListeners, clearMobileCardPress]);

  const fitCards = useCallback(() => {
    if (sceneEnabled) return;
    const row = rowRef.current;
    if (!row) return;

    if (shouldFreezePaperLayout && previousPaperFitStyleRef.current) {
      applyBattlefieldFitStyle(row, previousPaperFitStyleRef.current);
      return;
    }

    if (normalizedLayoutOverride) {
      row.style.setProperty("--bf-cols", String(normalizedLayoutOverride.cols));
      row.style.setProperty("--bf-rows", String(normalizedLayoutOverride.rows));
      row.style.setProperty("--bf-card-width", `${normalizedLayoutOverride.cardWidth}px`);
      row.style.setProperty("--bf-card-height", `${normalizedLayoutOverride.cardHeight}px`);
      row.style.setProperty("--bf-card-overlap", `${normalizedLayoutOverride.overlapPx}px`);
      if (normalizedLayoutOverride.centerOffset > 0) {
        row.style.setProperty(
          "--mobile-battle-bottom-inline-offset",
          `${normalizedLayoutOverride.centerOffset}px`
        );
      } else {
        row.style.removeProperty("--mobile-battle-bottom-inline-offset");
      }
      syncOverflowMode({
        rows: normalizedLayoutOverride.rows,
        cardHeight: normalizedLayoutOverride.cardHeight,
        gap: normalizedLayoutOverride.gap,
        viewportHeight: row.clientHeight,
      });
      if (isPaperBattlefieldLayout && !placementPreviewCard) {
        previousPaperFitStyleRef.current = readBattlefieldFitStyle(row);
        notifyBattlefieldLayoutFitted();
      }
      return;
    }

    const rowStyles = window.getComputedStyle(row);
    const width = row.clientWidth - (parseFloat(rowStyles.paddingLeft) || 0) - (parseFloat(rowStyles.paddingRight) || 0);
    const height = row.clientHeight;
    if (width <= 0 || height <= 0) return;

    const aspect = useDesktopPortraitBattlefield ? DESKTOP_PORTRAIT_CARD_ASPECT : 1.15;
    const gap = Number.parseFloat(rowStyles.columnGap) || BATTLEFIELD_GRID_GAP_PX;
    const rowGap = Number.parseFloat(rowStyles.rowGap) || gap;
    const hasCards = displayCards.length > 0;
    const minWidth = compact ? 30 : 44;
    const minHeight = compact ? 42 : 34;
    const rowRect = row.getBoundingClientRect();
    row.style.setProperty("--bf-layout-gap", rowStyles.columnGap);
    const rowPaddingTop = Number.parseFloat(rowStyles.paddingTop || "0") || 0;
    const hasMeasuredBottomOcclusion = (
      isPaperBattlefieldLayout
      && battlefieldSide === "bottom"
      && Number.isFinite(bottomOcclusionViewportTop)
    );
    const visibleBoundaryFromBottomOcclusion = hasMeasuredBottomOcclusion
      ? Math.max(0, Math.min(height, bottomOcclusionViewportTop - rowRect.top))
      : null;
    // Floating decisions (including the phase track and payment panel) must
    // never participate in battlefield sizing. Reserve stable board space.
    const effectiveHeight = Math.max(
      minHeight,
      height
      - rowPaddingTop
      - (battlefieldSide === "top" ? Number.parseFloat(rowStyles.paddingBottom) || 0 : 0)
      - (
        isPaperBattlefieldLayout && battlefieldSide === "bottom" && !hasMeasuredBottomOcclusion
          ? bottomSafeInset
          : 0
      )
    );
    let best = null;

    if (isPaperBattlefieldLayout) {
      const rows = paperLayout.rowCount;
      const cols = paperLayout.maxCols;
      const widthLimit = (width - (cols - 1) * gap) / cols;
      const heightLimit = ((effectiveHeight - (rows - 1) * rowGap) / rows) * aspect;
      const bottomOcclusionWidthLimit = (
        hasMobileBottomBackRowCards
        && visibleBoundaryFromBottomOcclusion != null
      )
        ? (
          (
            visibleBoundaryFromBottomOcclusion
            - rowPaddingTop
            - gap
            - MOBILE_BOTTOM_BACK_ROW_TRANSLATE_Y_PX
          ) / (1 + (MOBILE_BOTTOM_MIN_VISIBLE_BACK_ROW_RATIO * MOBILE_BOTTOM_BACK_ROW_SCALE))
        ) * aspect
        : Infinity;
      const cardWidth = Math.floor(Math.min(
        widthLimit,
        heightLimit,
        bottomOcclusionWidthLimit
      ));
      const cardHeight = Math.floor(cardWidth / aspect);
      if (Number.isFinite(cardWidth) && Number.isFinite(cardHeight)) {
        best = {
          rows,
          cols,
          cardWidth: Math.max(ABSOLUTE_MIN_CARD_WIDTH, cardWidth),
          cardHeight: Math.max(ABSOLUTE_MIN_CARD_HEIGHT, cardHeight),
        };
      }
    } else if (forceSingleColumn) {
      if (!hasCards) {
        row.style.removeProperty("--bf-cols");
        row.style.removeProperty("--bf-rows");
        row.style.removeProperty("--bf-card-width");
        row.style.removeProperty("--bf-card-height");
        row.style.removeProperty("--bf-card-overlap");
        row.style.removeProperty("--mobile-battle-bottom-inline-offset");
        row.style.overflowY = "visible";
        row.style.overflowX = "visible";
        return;
      }
      const cardWidth = Math.max(
        22,
        Math.floor(Math.min(width, COMPACT_SCROLL_COLUMN_MAX_WIDTH))
      );
      const cardHeight = Math.max(minHeight, Math.floor(cardWidth / aspect));
      best = {
        rows: displayCards.length,
        cols: 1,
        cardWidth,
        cardHeight,
      };
    } else {
      if (!hasCards) {
        row.style.removeProperty("--bf-cols");
        row.style.removeProperty("--bf-rows");
        row.style.removeProperty("--bf-card-width");
        row.style.removeProperty("--bf-card-height");
        row.style.removeProperty("--bf-card-overlap");
        row.style.removeProperty("--mobile-battle-bottom-inline-offset");
        row.style.overflowY = "visible";
        row.style.overflowX = "visible";
        return;
      }
      const maxRows = Math.min(displayCards.length, compact ? 8 : 10);
      for (let rows = 1; rows <= maxRows; rows++) {
        const cols = Math.ceil(displayCards.length / rows);
        const widthLimit = (width - (cols - 1) * gap) / cols;
        const heightLimit = ((effectiveHeight - (rows - 1) * rowGap) / rows) * aspect;
        const cardWidth = Math.floor(Math.min(widthLimit, heightLimit));
        const cardHeight = Math.floor(cardWidth / aspect);
        if (!Number.isFinite(cardWidth) || !Number.isFinite(cardHeight)) continue;
        if (cardWidth < minWidth || cardHeight < minHeight) continue;
        if (!best || cardWidth > best.cardWidth) {
          best = { rows, cols, cardWidth, cardHeight };
        }
      }
    }

    if (!best) {
      if (isPaperBattlefieldLayout) {
        const cols = Math.max(1, paperLayout.maxCols);
        const rows = Math.max(1, paperLayout.rowCount);
        const widthLimit = (width - (cols - 1) * gap) / cols;
        const heightLimit = ((effectiveHeight - (rows - 1) * rowGap) / rows) * aspect;
        const bottomOcclusionWidthLimit = (
          hasMobileBottomBackRowCards
          && visibleBoundaryFromBottomOcclusion != null
        )
          ? (
            (
              visibleBoundaryFromBottomOcclusion
              - rowPaddingTop
              - gap
              - MOBILE_BOTTOM_BACK_ROW_TRANSLATE_Y_PX
            ) / (1 + (MOBILE_BOTTOM_MIN_VISIBLE_BACK_ROW_RATIO * MOBILE_BOTTOM_BACK_ROW_SCALE))
          ) * aspect
          : Infinity;
        const cardWidth = Math.max(
          ABSOLUTE_MIN_CARD_WIDTH,
          Math.floor(Math.min(widthLimit, heightLimit, bottomOcclusionWidthLimit))
        );
        const cardHeight = Math.max(ABSOLUTE_MIN_CARD_HEIGHT, Math.floor(cardWidth / aspect));
        best = { rows, cols, cardWidth, cardHeight };
      } else {
        const cols = Math.max(1, Math.floor((width + gap) / (minWidth + gap)));
        const rows = Math.ceil(displayCards.length / cols);
        const widthLimit = (width - (cols - 1) * gap) / cols;
        const cardWidth = Math.max(22, Math.floor(widthLimit));
        const cardHeight = Math.max(minHeight, Math.floor(cardWidth / aspect));
        best = { rows, cols, cardWidth, cardHeight };
      }
    }

    const mobileBattleWidthRatio = (isMobileBattleTopLayout || isMobileBattleBottomLayout)
      ? 0.086
      : multiplayerBoard && battlefieldSide === "top" ? 0.24 : MAX_BATTLEFIELD_CARD_ZONE_WIDTH_RATIO;
    // Fit each desktop field to its own tracks. A narrow or crowded opponent
    // must not impose its size on every other player, and fixed pixel caps
    // prevent sparse fields from growing on larger displays.
    const desktopPaper = isPaperBattlefieldLayout && !useMobileBattlefieldToken;
    const visualScale = useDesktopPortraitBattlefield
      && window.matchMedia?.(DESKTOP_PORTRAIT_VISUAL_SCALE_QUERY)?.matches
      ? DESKTOP_PORTRAIT_VISUAL_SCALE : 1;
    const desktopWidthLimit = (width - (best.cols - 1) * gap)
      / (best.cols + visualScale - 1);
    // The computed row gap includes the previous fit's scaled overhang.
    // Derive the new fit from the base gap to avoid size feedback.
    const desktopHeightLimit = ((effectiveHeight - (best.rows - 1) * gap)
      / (best.rows * visualScale)) * aspect;
    const maxCardWidth = forceSingleColumn
      ? Math.max(ABSOLUTE_MIN_CARD_WIDTH, Math.floor(width - 4))
      : desktopPaper
        ? Math.min(desktopWidthLimit, desktopHeightLimit)
        : Math.floor(width * mobileBattleWidthRatio);
    const clampedCardWidth = Math.max(
      isPaperBattlefieldLayout ? ABSOLUTE_MIN_CARD_WIDTH : 22,
      Math.floor(desktopPaper ? maxCardWidth : Math.min(best.cardWidth, maxCardWidth))
    );
    best = {
      ...best,
      cardWidth: clampedCardWidth,
      cardHeight: Math.max(
        isPaperBattlefieldLayout ? ABSOLUTE_MIN_CARD_HEIGHT : minHeight,
        Math.floor(clampedCardWidth / aspect)
      ),
    };

    row.style.setProperty("--bf-cols", String(best.cols));
    row.style.setProperty("--bf-rows", String(best.rows));
    row.style.setProperty("--bf-card-width", `${best.cardWidth}px`);
    row.style.setProperty("--bf-card-height", `${best.cardHeight}px`);
    const usesScaledPortraitCards = useDesktopPortraitBattlefield
      && window.matchMedia?.(DESKTOP_PORTRAIT_VISUAL_SCALE_QUERY)?.matches;
    if (usesScaledPortraitCards) {
      row.style.setProperty(
        "--bf-row-scale-gap",
        `${Math.ceil(best.cardHeight * (DESKTOP_PORTRAIT_VISUAL_SCALE - 1))}px`
      );
    } else {
      row.style.removeProperty("--bf-row-scale-gap");
    }
    const overlapPx = 0;
    row.style.setProperty("--bf-card-overlap", `${overlapPx}px`);
    if (isMobileBattleBottomLayout) {
      const visualWidth = computePaperVisualGridWidth(best.cols, best.cardWidth, gap, overlapPx);
      const centeredOffset = Math.max(0, Math.floor((width - visualWidth) / 2));
      row.style.setProperty(
        "--mobile-battle-bottom-inline-offset",
        `${centeredOffset}px`
      );
    } else {
      row.style.removeProperty("--mobile-battle-bottom-inline-offset");
    }
    syncOverflowMode({
      rows: best.rows,
      cardHeight: best.cardHeight,
      gap,
      viewportHeight: effectiveHeight,
    });
    if (isPaperBattlefieldLayout && !placementPreviewCard) {
      previousPaperFitStyleRef.current = readBattlefieldFitStyle(row);
      notifyBattlefieldLayoutFitted();
    }
  }, [
    sceneEnabled,
    battlefieldSide,
    bottomSafeInset,
    bottomOcclusionViewportTop,
    compact,
    displayCards.length,
    forceSingleColumn,
    hasMobileBottomBackRowCards,
    isPaperBattlefieldLayout,
    isMobileBattleBottomLayout,
    isMobileBattleTopLayout,
    normalizedLayoutOverride,
    paperLayout.maxCols,
    paperLayout.rowCount,
    placementPreviewCard,
    shouldFreezePaperLayout,
    syncOverflowMode,
    multiplayerBoard,
    useMobileBattlefieldToken,
    useDesktopPortraitBattlefield,
  ]);

  const scheduleFitCards = useCallback((force = false) => {
    if (sceneEnabled) return;
    pendingForceFitRef.current = pendingForceFitRef.current || force;
    if (fitRafRef.current != null) return;
    fitRafRef.current = window.requestAnimationFrame(() => {
      fitRafRef.current = null;
      const row = rowRef.current;
      if (!row) return;

      const width = row.clientWidth;
      const height = row.clientHeight;
      const prev = lastLayoutRef.current;
      const layoutChanged = (
        Math.abs(width - prev.width) >= 2
        || Math.abs(height - prev.height) >= 2
        || prev.cardsLength !== displayCards.length
        || prev.compact !== compact
        || prev.allowVerticalScroll !== allowVerticalScroll
        || prev.forceSingleColumn !== forceSingleColumn
        || prev.layoutSignature !== paperLayout.signature
        || prev.bottomOcclusionViewportTop !== bottomOcclusionViewportTop
        || prev.selectedObjectId !== selectedObjectId
        || prev.layoutOverrideSignature !== layoutOverrideSignature
      );
      const forceNow = pendingForceFitRef.current;
      pendingForceFitRef.current = false;
      if (!forceNow && !layoutChanged) return;

      lastLayoutRef.current = {
        width,
        height,
        cardsLength: displayCards.length,
        compact,
        allowVerticalScroll,
        forceSingleColumn,
        layoutSignature: paperLayout.signature,
        bottomOcclusionViewportTop,
        selectedObjectId,
        layoutOverrideSignature,
      };
      fitCards();
    });
  }, [
    sceneEnabled,
    allowVerticalScroll,
    bottomOcclusionViewportTop,
    compact,
    displayCards.length,
    fitCards,
    forceSingleColumn,
    layoutOverrideSignature,
    paperLayout.signature,
    selectedObjectId,
  ]);

  const scheduleSettledFit = useCallback(() => {
    scheduleFitCards(true);
    if (deferredFitRafRef.current != null) {
      window.cancelAnimationFrame(deferredFitRafRef.current);
      deferredFitRafRef.current = null;
    }
    if (settledFitRafRef.current != null) {
      window.cancelAnimationFrame(settledFitRafRef.current);
      settledFitRafRef.current = null;
    }
    deferredFitRafRef.current = window.requestAnimationFrame(() => {
      deferredFitRafRef.current = null;
      scheduleFitCards(true);
      settledFitRafRef.current = window.requestAnimationFrame(() => {
        settledFitRafRef.current = null;
        scheduleFitCards(true);
      });
    });
  }, [scheduleFitCards]);

  useLayoutEffect(() => {
    scheduleFitCards(true);
  }, [scheduleFitCards]);

  useLayoutEffect(() => {
    const row = rowRef.current;
    if (!row) return undefined;
    if (!shouldFreezePaperLayout) {
      row.style.removeProperty("--bf-freeze-row-left");
      row.style.removeProperty("--bf-freeze-row-top");
      return undefined;
    }

    const updateFreezeOrigin = () => {
      const rect = row.getBoundingClientRect();
      row.style.setProperty("--bf-freeze-row-left", `${rect.left}px`);
      row.style.setProperty("--bf-freeze-row-top", `${rect.top}px`);
    };

    updateFreezeOrigin();
    const frameId = window.requestAnimationFrame(updateFreezeOrigin);
    return () => {
      window.cancelAnimationFrame(frameId);
    };
  }, [shouldFreezePaperLayout]);

  useEffect(() => {
    if (!isMobileBattleBottomLayout) return undefined;
    scheduleSettledFit();
    return undefined;
  }, [bottomOcclusionViewportTop, isMobileBattleBottomLayout, scheduleSettledFit]);

  useEffect(() => {
    if (!isMobileBattleBottomLayout && !isMobileBattleTopLayout) return undefined;
    scheduleSettledFit();
    return undefined;
  }, [
    isMobileBattleBottomLayout,
    isMobileBattleTopLayout,
    scheduleSettledFit,
    selectedObjectId,
  ]);

  useEffect(() => {
    if (!isMobileBattleBottomLayout || typeof window === "undefined") return undefined;
    const handleHandBoundsChange = () => {
      scheduleSettledFit();
    };
    window.addEventListener("ironsmith:mobile-hand-bounds-change", handleHandBoundsChange);
    return () => {
      window.removeEventListener("ironsmith:mobile-hand-bounds-change", handleHandBoundsChange);
    };
  }, [isMobileBattleBottomLayout, scheduleSettledFit]);

  useEffect(() => {
    const row = rowRef.current;
    if (!row) return;
    const observer = new ResizeObserver(() => {
      scheduleFitCards();
    });
    observer.observe(row);
    return () => {
      observer.disconnect();
    };
  }, [scheduleFitCards]);

  useEffect(() => {
    const onResize = () => scheduleFitCards();
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, [scheduleFitCards]);

  const captureLivePositions = useCallback(() => {
    const row = rowRef.current;
    if (!row || placementPreviewCard || !isPaperBattlefieldLayout || shouldFreezePaperLayout) return;
    previousPositionsRef.current = row.battlefieldScene?.positions() || measureLiveCardPositions(row);
    previousCardsRef.current = displayCards;
    previousPaperLayoutRef.current = paperLayout;
  }, [displayCards, isPaperBattlefieldLayout, paperLayout, placementPreviewCard, shouldFreezePaperLayout]);

  useLayoutEffect(() => {
    // A freeze or preview can begin before a previously scheduled frame runs.
    positionCaptureRef.current = captureLivePositions;
  }, [captureLivePositions]);

  const schedulePositionCapture = useCallback(() => {
    // Keep the card metadata and geometry from the same visible frame. Multiple
    // publications and fit notifications before that frame need only one read.
    if (positionCaptureRafRef.current != null) return;
    positionCaptureRafRef.current = window.requestAnimationFrame(() => {
      positionCaptureRafRef.current = null;
      positionCaptureRef.current?.();
    });
  }, []);

  useEffect(() => {
    if (!isPaperBattlefieldLayout || typeof window === "undefined") return undefined;
    const handleBattlefieldLayoutFitted = () => {
      const row = rowRef.current;
      if (!row || placementPreviewCard || shouldFreezePaperLayout || layoutSettleMotionsRef.current.size > 0) return;
      schedulePositionCapture();
    };
    window.addEventListener("ironsmith:battlefield-layout-fitted", handleBattlefieldLayoutFitted);
    return () => {
      window.removeEventListener("ironsmith:battlefield-layout-fitted", handleBattlefieldLayoutFitted);
    };
  }, [isPaperBattlefieldLayout, placementPreviewCard, schedulePositionCapture, shouldFreezePaperLayout]);

  useLayoutEffect(() => {
    const wasFrozen = previousFreezePaperLayoutRef.current;
    previousFreezePaperLayoutRef.current = shouldFreezePaperLayout;

    if (!isPaperBattlefieldLayout) {
      pendingLayoutSettlePositionsRef.current = null;
      return;
    }
    if (wasFrozen && !shouldFreezePaperLayout && previousPositionsRef.current.size > 0) {
      pendingLayoutSettlePositionsRef.current = new Map(previousPositionsRef.current);
    }
  }, [isPaperBattlefieldLayout, shouldFreezePaperLayout]);

  useEffect(() => () => {
    if (positionCaptureRafRef.current != null) {
      window.cancelAnimationFrame(positionCaptureRafRef.current);
      positionCaptureRafRef.current = null;
    }
    positionCaptureRef.current = null;
    if (fitRafRef.current != null) {
      window.cancelAnimationFrame(fitRafRef.current);
      fitRafRef.current = null;
    }
    if (deferredFitRafRef.current != null) {
      window.cancelAnimationFrame(deferredFitRafRef.current);
      deferredFitRafRef.current = null;
    }
    if (settledFitRafRef.current != null) {
      window.cancelAnimationFrame(settledFitRafRef.current);
      settledFitRafRef.current = null;
    }
  }, []);

  useLayoutEffect(() => {
    const row = rowRef.current;
    const snapshotId = state?.snapshot_id ?? null;
    if (!row || placementPreviewCard || snapshotId == null || lastProcessedSnapshotIdRef.current === snapshotId) {
      return;
    }
    if (!isPaperBattlefieldLayout) {
      previousPaperLayoutRef.current = null;
      previousPaperFitStyleRef.current = null;
      previousPositionsRef.current = new Map();
      previousCardsRef.current = displayCards;
      lastProcessedSnapshotIdRef.current = snapshotId;
      if (immediateLayoutHolds.length > 0) setProcessedLayoutSnapshotId(snapshotId);
      return;
    }

    const previousCards = previousCardsRef.current || [];
    const previousCardsByStableId = indexCardsByStableId(previousCards);
    const currentCardsByStableId = indexCardsByStableId(displayCards);
    const transitionGroups = groupBattlefieldTransitions(
      state?.battlefield_transitions,
      state?.zone_transitions
    );
    const ghostsToAdd = [];
    const offsetsByCardId = new Map();

    for (const transition of transitionGroups.values()) {
      const stableId = transition.stableId;
      if (transition.leaveKind) {
        if (shouldHoldAnimatedLeaveKind(transition.leaveKind)) {
          continue;
        }
        const previousCard = previousCardsByStableId.get(stableId);
        const previousPosition = previousPositionsRef.current.get(stableId);
        if (previousCard && previousPosition) {
          const offsetIndex = offsetsByCardId.get(previousCard.id) || 0;
          offsetsByCardId.set(previousCard.id, offsetIndex + 1);
          ghostsToAdd.push({
            key: `ghost-${snapshotId}-${stableId}-${transition.leaveKind}`,
            card: cloneLeavingCard(previousCard, stableId),
            sourceImageUrl: previousPosition.sourceImageUrl,
            kind: transition.leaveKind,
            includeDamage: transition.damaged,
            duration: GHOST_BASE_ANIMATION_MS,
            totalDuration: GHOST_BASE_ANIMATION_MS + (transition.damaged ? 180 : 0),
            left: previousPosition.left + (offsetIndex * 5),
            top: previousPosition.top - (offsetIndex * 3),
            width: previousPosition.width,
            height: previousPosition.height,
          });
        }
        continue;
      }

      if (!transition.damaged) continue;
      if (!currentCardsByStableId.has(stableId)) continue;
      const node = findCardElementForStableId(row, stableId);
      if (node) {
        playLiveDamageAnimation(node, liveDamageMotionsRef.current, stableId);
      }
    }

    if (ghostsToAdd.length > 0) {
      setGhosts((existing) => [...existing, ...ghostsToAdd]);
    }
    addLayoutHolds(buildAnimatedLeaveLayoutHolds(
      state?.battlefield_transitions,
      state?.zone_transitions,
      previousCards,
      snapshotId
    ));

    // The position capture below updates card metadata together with geometry.
    lastProcessedSnapshotIdRef.current = snapshotId;
    // Only removing provisional leave holds changes the rendered layout. A
    // phase-only snapshot must not force a second synchronous board render
    // from this layout effect (which would block hover and animation updates).
    if (immediateLayoutHolds.length > 0) setProcessedLayoutSnapshotId(snapshotId);
  }, [
    displayCards,
    isPaperBattlefieldLayout,
    addLayoutHolds,
    placementPreviewCard,
    paperLayout,
    shouldFreezePaperLayout,
    state?.battlefield_transitions,
    state?.zone_transitions,
    state?.snapshot_id,
    immediateLayoutHolds.length,
  ]);

  useLayoutEffect(() => {
    const row = rowRef.current;
    const snapshotId = state?.snapshot_id ?? null;
    if (!row || placementPreviewCard || !isPaperBattlefieldLayout || lastProcessedSnapshotIdRef.current !== snapshotId) {
      return;
    }
    if (shouldFreezePaperLayout) {
      return;
    }
    if (pendingLayoutSettlePositionsRef.current) {
      fitCards();
      // Layout-settle animation consumes the fitted positions synchronously.
      if (positionCaptureRafRef.current != null) {
        window.cancelAnimationFrame(positionCaptureRafRef.current);
        positionCaptureRafRef.current = null;
      }
      captureLivePositions();
    } else {
      schedulePositionCapture();
    }
  }, [
    captureLivePositions,
    displayCards,
    fitCards,
    isPaperBattlefieldLayout,
    paperLayout,
    placementPreviewCard,
    shouldFreezePaperLayout,
    schedulePositionCapture,
    state?.snapshot_id,
  ]);

  useLayoutEffect(() => {
    const previousPositions = pendingLayoutSettlePositionsRef.current;
    if (!previousPositions || !isPaperBattlefieldLayout || shouldFreezePaperLayout) return;

    pendingLayoutSettlePositionsRef.current = null;
    playBattlefieldLayoutSettleAnimation(
      rowRef.current,
      previousPositions,
      layoutSettleMotionsRef.current
    );
  }, [displayCards, isPaperBattlefieldLayout, shouldFreezePaperLayout, state?.snapshot_id]);

  useEffect(() => () => {
    for (const motion of liveDamageMotionsRef.current.values()) {
      cancelMotion(motion);
    }
    liveDamageMotionsRef.current.clear();
    cancelBattlefieldLayoutSettleAnimations(layoutSettleMotionsRef.current);
    for (const timerId of layoutHoldTimersRef.current.values()) {
      window.clearTimeout(timerId);
    }
    layoutHoldTimersRef.current.clear();
  }, []);

  const cancelCombatInspectHold = useCallback(() => {
    const hold = combatInspectHoldRef.current;
    if (!hold) return;
    combatInspectHoldRef.current = null;
    clearTimeout(hold.timer);
    hold.removeRing();
  }, []);

  useEffect(() => cancelCombatInspectHold, [cancelCombatInspectHold]);

  const startCombatInspectHold = useCallback((event, card) => {
    cancelCombatInspectHold();
    if (mobileObjectGesturesEnabled || !isCombatDeclaration(combatModeRef.current)) return;
    if (event.button !== 0 || event.isPrimary === false) return;
    const removeRing = showCombatHoldRing(event.clientX, event.clientY);
    const timer = window.setTimeout(() => {
      combatInspectHoldRef.current = null;
      removeRing(true);
      // The release that follows must neither toggle the attack/block nor
      // count as a click.
      combatInspectSuppressRef.current = { cardId: String(card.id), suppressedAt: performance.now() };
      if (dragRef.current) dragRef.current.held = true;
      handInspectionLockedRef.current = false;
      // The workspace ignores inspect requests while combat is being declared,
      // so the frame is opened the way a rested pointer opens it: as a hover
      // that has already served its delay.
      stopFieldHoverDwellCountdown();
      fieldHoverDwellRef.current = { cardId: String(card.id), timer: 0, removeRing: null, dwelled: true };
      setFieldHoverDwell({ dwelled: card.id });
      hoverCard(card.id);
    }, COMBAT_INSPECT_HOLD_MS);
    combatInspectHoldRef.current = { timer, removeRing, startX: event.clientX, startY: event.clientY };
  }, [cancelCombatInspectHold, combatModeRef, hoverCard, mobileObjectGesturesEnabled, stopFieldHoverDwellCountdown]);

  // Combat drag handlers
  const handleCombatPointerDown = useCallback((e, card) => {
    const cm = combatModeRef.current;
    if (!cm || !cm.candidates.has(Number(card.id))) return;
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();

    const sx = e.clientX;
    const sy = e.clientY;
    dragRef.current = { sx, sy, cardId: Number(card.id), dragging: false };

    const onMove = (me) => {
      const dt = dragRef.current;
      if (!dt) return;
      const dx = me.clientX - dt.sx;
      const dy = me.clientY - dt.sy;
      if (!dt.dragging && !dt.held && (dx * dx + dy * dy) > 36) {
        dt.dragging = true;
        cancelCombatInspectHold();
        startDragArrow(dt.cardId, me.clientX, me.clientY, cm.color);
      }
      if (dt.dragging) {
        updateDragArrow(me.clientX, me.clientY);
        if (cm.mode === "attackers" || cm.mode === "blockers") {
          const hoverEl = document
            .elementFromPoint(me.clientX, me.clientY)
            ?.closest?.(".game-card[data-object-id]");
          if (hoverEl) {
            const hoverId = Number(hoverEl.dataset.objectId);
            if (Number.isFinite(hoverId)) hoverCard(hoverId);
            else clearHover();
          } else {
            clearHover();
          }
        }
      }
    };

    const onUp = (ue) => {
      document.removeEventListener("pointermove", onMove);
      document.removeEventListener("pointerup", onUp);
      document.removeEventListener("pointercancel", onUp);
      const dt = dragRef.current;
      dragRef.current = null;
      endDragArrow();
      cancelCombatInspectHold();

      const curMode = combatModeRef.current;
      if (!dt) return;

      const stack = curMode?.onStackClick ? combatStackLookupRef.current.get(String(dt.cardId)) : null;
      if (stack) {
        if (dt.dragging) {
          rememberStackTarget(stack.holderId, curMode.onStackDrop?.(stack.ids, ue.clientX, ue.clientY));
          clearHover();
        } else if (!dt.held) {
          clickCombatStack(curMode, stack);
        }
      } else if (dt.dragging && curMode?.onDrop) {
        curMode.onDrop(dt.cardId, ue.clientX, ue.clientY);
        clearHover();
      } else if (!dt.dragging && !dt.held) {
        // Click (no drag) — toggle via onClick or fall through to onCardClick
        if (curMode?.onClick) {
          curMode.onClick(dt.cardId);
        }
      }
    };

    document.addEventListener("pointermove", onMove);
    document.addEventListener("pointerup", onUp);
    document.addEventListener("pointercancel", onUp);
  }, [combatModeRef, startDragArrow, updateDragArrow, endDragArrow, hoverCard, clearHover, cancelCombatInspectHold, rememberStackTarget, clickCombatStack]);

  const handleBattlefieldMovePointerDown = useCallback((event, card) => {
    const canReposition = (
      enableReposition
      && paperLayoutMode === "default"
      && isPaperBattlefieldLayout
      && state?.decision?.kind === "priority"
    );
    if (
      !canReposition
      || event.defaultPrevented
      || event.button !== 0
      || event.isPrimary === false
    ) {
      return false;
    }

    clearBattlefieldMoveListeners();
    const pointerId = event.pointerId;
    const sourceElement = event.currentTarget;
    const sourceRect = sourceElement?.getBoundingClientRect?.() || null;
    const sourceContainerRect = rowRef.current?.getBoundingClientRect?.() || null;
    battlefieldMoveDragRef.current = {
      card,
      dragging: false,
      pointerId,
      startX: event.clientX,
      startY: event.clientY,
    };

    const onMove = (moveEvent) => {
      const movement = battlefieldMoveDragRef.current;
      if (!movement || (pointerId != null && moveEvent.pointerId !== pointerId)) return;
      const dx = moveEvent.clientX - movement.startX;
      const dy = moveEvent.clientY - movement.startY;
      if (!movement.dragging && ((dx * dx) + (dy * dy)) > BATTLEFIELD_MOVE_DRAG_DISTANCE_SQ) {
        movement.dragging = true;
        battlefieldMoveClickSuppressRef.current = {
          cardId: String(card.id),
          suppressedAt: performance.now(),
        };
        clearHover();
        onInspect?.(null);
        startDrag(
          card.id,
          card.name,
          [{ kind: "move_battlefield", object_id: card.id }],
          "creature",
          moveEvent.clientX,
          moveEvent.clientY,
          sourceRect,
          {
            ...card,
            card_types: Array.isArray(card.card_types) ? [...card.card_types] : [],
            member_ids: Array.isArray(card.member_ids) ? [...card.member_ids] : [],
            member_stable_ids: Array.isArray(card.member_stable_ids) ? [...card.member_stable_ids] : [],
          },
          sourceContainerRect,
        );
      }
      if (!movement.dragging) return;
      if (moveEvent.cancelable) moveEvent.preventDefault();
      updateDrag(moveEvent.clientX, moveEvent.clientY);
    };

    const finishDrag = (finishEvent, canceled = false) => {
      const movement = battlefieldMoveDragRef.current;
      if (!movement || (pointerId != null && finishEvent.pointerId !== pointerId)) return;
      battlefieldMoveDragRef.current = null;
      clearBattlefieldMoveListeners();
      if (!movement.dragging) return;

      battlefieldMoveClickSuppressRef.current = {
        cardId: String(card.id),
        suppressedAt: performance.now(),
      };
      if (!canceled) {
        const slot = resolvePlacementGridSlot(finishEvent.clientX, finishEvent.clientY, {
          allowOccupied: true,
        });
        if (slot) commitPlacementSlot(card, slot);
      }
      endDrag();
      clearHover();
      if (finishEvent.cancelable) finishEvent.preventDefault();
    };

    const onUp = (upEvent) => finishDrag(upEvent, false);
    const onCancel = (cancelEvent) => finishDrag(cancelEvent, true);
    battlefieldMoveListenersRef.current = { onMove, onUp, onCancel };
    document.addEventListener("pointermove", onMove, { passive: false });
    document.addEventListener("pointerup", onUp, { passive: false });
    document.addEventListener("pointercancel", onCancel, { passive: false });
    return true;
  }, [
    clearBattlefieldMoveListeners,
    clearHover,
    commitPlacementSlot,
    enableReposition,
    endDrag,
    isPaperBattlefieldLayout,
    onInspect,
    paperLayoutMode,
    resolvePlacementGridSlot,
    startDrag,
    state?.decision?.kind,
    updateDrag,
  ]);

  const activatePaymentMana = useCallback(async (action, manaColor = null) => {
    if (paymentEditor?.confirming) return;
    if (action.kind === "plan_payment_source" && paymentEditor) {
      closeManaPopover();
      clearHover();
      clearAnchoredCardPreview();
      paymentEditor.select(action, { replace: !action.repeatable });
      return;
    }
    if (paymentEditor) {
      if (paymentEditor.dirty || paymentEditor.confirming) return;
      closeManaPopover();
      await paymentEditor.activate(action, { manaColor });
      return;
    }
    if (loading || manaSubmittingRef.current) return;
    manaSubmittingRef.current = true;
    setManaSubmitting(true);
    closeManaPopover();
    clearHover();
    clearAnchoredCardPreview();
    try {
      await dispatch(manaActivationCommand(action), `Activated ${action.source_name}'s mana ability`, { manaColor });
    } finally {
      manaSubmittingRef.current = false;
      setManaSubmitting(false);
    }
  }, [loading, closeManaPopover, clearHover, clearAnchoredCardPreview, dispatch, paymentEditor]);

  // Only actions offered by the current decision can activate from the strip.
  const [openManaLandId, setOpenManaLandId] = useState(null);
  const chooseLandMana = useCallback((action, color) => {
    setOpenManaLandId(null);
    // The clicked pip answers an "any color" ability's color prompt.
    const manaColor = color ? { color, sourceId: manaActionSourceId(action) } : null;
    if (state?.decision?.kind === "mana_payment") {
      void activatePaymentMana(action, manaColor);
      return;
    }
    if (state?.decision?.kind !== "priority" || loading) return;
    clearHover();
    clearAnchoredCardPreview();
    void dispatch({ type: "priority_action", action_index: action.index, action_ref: action.action_ref }, action.label, { manaColor });
  }, [state?.decision?.kind, activatePaymentMana, loading, clearHover, clearAnchoredCardPreview, dispatch]);
  useEffect(() => {
    if (openManaLandId == null) return undefined;
    // Any press outside the open land, or Escape, closes its strip.
    const close = (event) => {
      if (event.type === "keydown" ? event.key !== "Escape" : event.target?.closest?.(`[data-object-id="${openManaLandId}"]`)) return;
      setOpenManaLandId(null);
    };
    document.addEventListener("pointerdown", close, true);
    document.addEventListener("keydown", close, true);
    return () => {
      document.removeEventListener("pointerdown", close, true);
      document.removeEventListener("keydown", close, true);
    };
  }, [openManaLandId]);

  const handleCardSelectionClick = useCallback((event, card) => {
    // Mouse hover owns the strip. Taps and keyboard activation toggle it.
    const toggleManaStrip = () => {
      if (event.nativeEvent?.pointerType === "touch" || event.type === "keydown" || mobileObjectGesturesEnabled) {
        setOpenManaLandId(open => open === String(card.id) ? null : String(card.id));
      }
    };
    // An explicit field click is allowed to take ownership from the hand.
    handInspectionLockedRef.current = false;
    // A direct field click is also a navigation starting point. Preserve the
    // focus so the next arrow key continues from this exact permanent.
    keyboardNavigationRef.current = !mobileObjectGesturesEnabled;
    clearTimeout(keyboardExitTimerRef.current);
    event.currentTarget?.focus?.({ preventScroll: true });
    const manaActions = (paymentActionMap.get(Number(card?.id)) || []);
    if (manaActions.length) {
      event.preventDefault();
      event.stopPropagation();
      const landChoices = manaActions.every(action => action.kind === "activate_mana_ability")
        ? manaStripChoices(manaActions) : [];
      if (manaActions.length === 1 && landChoices.length === 1 && isSimpleTapManaAction(manaActions[0])) void activatePaymentMana(manaActions[0]);
      else if (landChoices.length) toggleManaStrip();
      else showManaPopover(event, card);
      return;
    }
    const press = mobileCardPressRef.current;
    if (press.suppressCardId === String(card.id)) {
      const fresh = (performance.now() - press.suppressedAt) < MOBILE_LONG_PRESS_SUPPRESS_WINDOW_MS;
      clearMobileCardPress();
      if (fresh) {
        event.preventDefault();
        event.stopPropagation();
        return;
      }
    }

    const moveSuppression = battlefieldMoveClickSuppressRef.current;
    if (moveSuppression.cardId === String(card.id)) {
      const fresh = (performance.now() - moveSuppression.suppressedAt) < BATTLEFIELD_MOVE_CLICK_SUPPRESS_MS;
      battlefieldMoveClickSuppressRef.current = { cardId: null, suppressedAt: 0 };
      if (fresh) {
        event.preventDefault();
        event.stopPropagation();
        return;
      }
    }

    const cm = combatModeRef.current;
    // Declaring attackers or blockers: a pointer click is only ever a combat
    // choice. The card frame opens from the hold (startCombatInspectHold),
    // whose own release lands here and is dropped. Keyboard activation
    // (detail 0) still inspects.
    const combatPointerClick = isCombatDeclaration(cm) && !mobileObjectGesturesEnabled
      && event.type === "click" && event.detail > 0;
    if (combatPointerClick) {
      const held = combatInspectSuppressRef.current;
      combatInspectSuppressRef.current = { cardId: null, suppressedAt: 0 };
      if (held.cardId === String(card.id)
        && (performance.now() - held.suppressedAt) < MOBILE_LONG_PRESS_SUPPRESS_WINDOW_MS) {
        event.preventDefault();
        event.stopPropagation();
        return;
      }
    }
    if (cm?.onTargetCardClick) {
      const hasActiveSelection = cm.mode === "attackers"
        ? cm.selectedAttacker != null
        : cm.selectedBlocker != null;
      if (hasActiveSelection && cm.onTargetCardClick(Number(card.id))) {
        event.preventDefault();
        event.stopPropagation();
        return;
      }
    }

    if (combatPointerClick) return;

    const cardObjectIds = [Number(card?.id)];
    if (Array.isArray(card?.member_ids)) {
      for (const memberId of card.member_ids) {
        cardObjectIds.push(Number(memberId));
      }
    }
    const isLegalTargetCard = cardObjectIds.some((id) => legalTargetObjectIds.has(id));
    const cardActions = collectActivatableActionsForCard(card, effectiveActivatableMap);
    const untapLandAction = cardActions.find((action) => action?.kind === "untap_land");
    if (untapLandAction) {
      event.preventDefault();
      event.stopPropagation();
      cancelDecision();
      return;
    }

    if (mobileObjectGesturesEnabled && isLegalTargetCard && onCardClick) {
      onCardClick(event, card);
      return;
    }

    // Targeting keeps the click as a target choice.
    if (!isLegalTargetCard && state?.decision?.kind === "priority" && cardActions.some(action => action.kind === "activate_mana_ability")) {
      toggleManaStrip();
      if (mobileObjectGesturesEnabled) {
        event.preventDefault();
        event.stopPropagation();
        return;
      }
    }

    if (mobileObjectGesturesEnabled && typeof onMobileCardActionMenu === "function") {
      const didOpenMenu = onMobileCardActionMenu({
        card,
        actions: cardActions,
        anchorRect: event.currentTarget?.getBoundingClientRect?.() || null,
      });
      if (didOpenMenu) {
        event.preventDefault();
        event.stopPropagation();
        return;
      }
    }

    if (mobileObjectGesturesEnabled) {
      event.preventDefault();
      event.stopPropagation();
      return;
    }

    if (onCardClick) {
      onCardClick(event, card);
      return;
    }

    onInspect?.(card.id);
  }, [
    effectiveActivatableMap,
    state?.decision?.kind,
    showManaPopover,
    paymentActionMap,
    activatePaymentMana,
    cancelDecision,
    clearMobileCardPress,
    combatModeRef,
    mobileObjectGesturesEnabled,
    onCardClick,
    onInspect,
    onMobileCardActionMenu,
    legalTargetObjectIds,
  ]);

  const handleCardKeyboardActivate = useCallback((event, card) => {
    const cm = combatModeRef.current;
    const cardId = Number(card?.id);
    if (cm?.candidates?.has?.(cardId) && typeof cm.onClick === "function") {
      event.preventDefault();
      event.stopPropagation();
      const stack = cm.onStackClick ? combatStackLookupRef.current.get(String(cardId)) : null;
      if (stack) clickCombatStack(cm, stack);
      else cm.onClick(cardId);
      return;
    }
    handleCardSelectionClick(event, card);
  }, [combatModeRef, handleCardSelectionClick, clickCombatStack]);

  const handleRowClickFallback = useCallback((event) => {
    if (!isMobileBattleSingleRowLayout) return;
    if (event.defaultPrevented) return;
    if (!(event.target instanceof Element)) return;
    if (event.target.closest(".battlefield-row-card[data-object-id]")) return;
    if (event.target.closest("button, a, input, textarea, select, [role='button']")) return;

    const hitElement = document.elementFromPoint(event.clientX, event.clientY);
    let hitCardEl = hitElement?.closest?.(".battlefield-row-card[data-object-id]") || null;

    if (!hitCardEl && rowRef.current) {
      const withinExpandedRect = (rect, x, y) => (
        x >= (rect.left - MOBILE_BATTLEFIELD_TOKEN_HIT_SLOP_X)
        && x <= (rect.right + MOBILE_BATTLEFIELD_TOKEN_HIT_SLOP_X)
        && y >= (rect.top - MOBILE_BATTLEFIELD_TOKEN_HIT_SLOP_Y)
        && y <= (rect.bottom + MOBILE_BATTLEFIELD_TOKEN_HIT_SLOP_Y)
      );

      let bestMatch = null;
      let bestDistanceSq = Infinity;
      const cardNodes = rowRef.current.querySelectorAll(".battlefield-row-card[data-object-id]");

      for (const node of cardNodes) {
        const rect = node.getBoundingClientRect();
        if (!withinExpandedRect(rect, event.clientX, event.clientY)) continue;

        const centerX = rect.left + (rect.width / 2);
        const centerY = rect.top + (rect.height / 2);
        const distanceSq = ((event.clientX - centerX) ** 2) + ((event.clientY - centerY) ** 2);
        if (distanceSq < bestDistanceSq) {
          bestMatch = node;
          bestDistanceSq = distanceSq;
        }
      }

      hitCardEl = bestMatch;
    }

    const fallbackCardId = hitCardEl?.dataset?.objectId;
    if (!fallbackCardId) return;

    const fallbackCard = displayCardById.get(String(fallbackCardId));
    if (!fallbackCard) return;

    event.preventDefault();
    event.stopPropagation();
    handleCardSelectionClick(event, fallbackCard);
  }, [displayCardById, handleCardSelectionClick, isMobileBattleSingleRowLayout]);

  const handleCardPointerPressStart = useCallback((event, card, isCombatCandidate = false) => {
    if ((paymentActionMap.get(Number(card?.id)) || []).length) return;
    stopFieldHoverDwellCountdown();
    startCombatInspectHold(event, card);
    if (isCombatCandidate) {
      handleCombatPointerDown(event, card);
      return;
    }

    onCardPointerDown?.(event, card);

    if (handleBattlefieldMovePointerDown(event, card)) return;

    if (!mobileObjectGesturesEnabled || typeof onMobileCardLongPress !== "function") return;
    if (event.defaultPrevented || event.button > 0 || event.isPrimary === false) return;

    clearMobileCardPress();
    const target = event.currentTarget;
    mobileCardPressRef.current = {
      timer: window.setTimeout(() => {
        mobileCardPressRef.current = {
          timer: null,
          cardId: String(card.id),
          suppressCardId: String(card.id),
          suppressedAt: performance.now(),
          startX: 0,
          startY: 0,
        };
        onMobileCardLongPress({
          card,
          anchorRect: target?.getBoundingClientRect?.() || null,
        });
      }, MOBILE_OBJECT_LONG_PRESS_MS),
      cardId: String(card.id),
      suppressCardId: null,
      suppressedAt: 0,
      startX: event.clientX,
      startY: event.clientY,
    };
  }, [
    clearMobileCardPress,
    paymentActionMap,
    handleBattlefieldMovePointerDown,
    handleCombatPointerDown,
    mobileObjectGesturesEnabled,
    onCardPointerDown,
    onMobileCardLongPress,
    startCombatInspectHold,
    stopFieldHoverDwellCountdown,
  ]);

  const handleCardPointerPressEnd = useCallback(() => {
    cancelCombatInspectHold();
    clearMobileCardPress({ preserveSuppressCardId: true });
  }, [cancelCombatInspectHold, clearMobileCardPress]);

  const handleCardPointerPressMove = useCallback((event) => {
    if (event.pointerType !== "touch" && fieldHoverDwellRef.current.cardId != null
      && (event.movementX !== 0 || event.movementY !== 0)) {
      armFieldHoverDwell(event, fieldHoverDwellRef.current.cardId);
    }
    const hold = combatInspectHoldRef.current;
    if (hold) {
      const hx = event.clientX - hold.startX, hy = event.clientY - hold.startY;
      if ((hx * hx) + (hy * hy) > COMBAT_INSPECT_MOVE_CANCEL_DISTANCE_SQ) cancelCombatInspectHold();
    }
    const press = mobileCardPressRef.current;
    if (!press.timer) return;
    const dx = event.clientX - press.startX;
    const dy = event.clientY - press.startY;
    if ((dx * dx) + (dy * dy) > MOBILE_LONG_PRESS_MOVE_CANCEL_DISTANCE_SQ) {
      clearMobileCardPress({ preserveSuppressCardId: true });
    }
  }, [armFieldHoverDwell, cancelCombatInspectHold, clearMobileCardPress]);

  const handleFieldKeyboardNavigation = useCallback((_event, nextCardElement) => {
    keyboardNavigationRef.current = true;
    clearTimeout(keyboardExitTimerRef.current);
    // If keyboard navigation begins from a hovered card, its stale hover state
    // would otherwise keep owning the inspector while focus moves elsewhere.
    // Release it once, then let the keyboard target become the sole detail.
    clearHover();
    clearAnchoredCardPreview();
    const nextObjectId = nextCardElement?.dataset?.objectId;
    if (nextObjectId != null) onInspect?.(nextObjectId);
  }, [clearAnchoredCardPreview, clearHover, onInspect]);

  const handleFieldPointerMove = useCallback((event, card) => {
    if (!keyboardNavigationRef.current || event.pointerType === "touch") return;
    if (event.movementX === 0 && event.movementY === 0) return;
    clearTimeout(keyboardExitTimerRef.current);
    const target = event.currentTarget;
    keyboardExitTimerRef.current = window.setTimeout(() => {
      keyboardNavigationRef.current = false;
      keyboardExitTimerRef.current = null;
      closeUnpinnedManaPopover();
      hoverCard(card.id);
      target?.focus?.({ preventScroll: true });
    }, BATTLEFIELD_KEYBOARD_EXIT_DELAY_MS);
  }, [closeUnpinnedManaPopover, hoverCard]);

  return (
    <div
      ref={rowRef}
      className={`battlefield-row ${displayCards.length === 0 ? "battlefield-row-empty" : ""} ${alignStart ? "battlefield-row--align-start" : ""} ${isMobileBattleBottomLayout ? "battlefield-row--mobile-bottom-inline-fit" : ""} ${shouldFreezePaperLayout ? "battlefield-row--layout-freeze" : ""} ${usesDensePaperLayout ? "battlefield-row--dense" : ""} relative grid gap-1.5 content-start justify-center min-h-0 h-full`}
      data-scene-layout={sceneEnabled ? "true" : undefined}
      data-card-navigation-scope="field"
      data-bf-side={battlefieldSide}
      data-battlefield-style={battlefieldAppearance.compactCards ? "compact" : "full"}
      data-placement-automatic={previewId ? "true" : undefined}
      data-placement-active={pointerInsideBattlefield || previewId || reservedCards.length ? "true" : "false"}
      data-battlefield-drop-grid={canPreviewHeldPlacement ? "true" : undefined}
      data-battlefield-grid-columns={isPaperBattlefieldLayout ? paperLayout.maxCols : undefined}
      data-battlefield-grid-rows={isPaperBattlefieldLayout ? paperLayout.rowCount : undefined}
      data-battlefield-column-capacity={isPaperBattlefieldLayout ? paperColumnCapacity : undefined}
      onClick={handleRowClickFallback}
      style={{
        "--bf-small-land-width": "calc(max(28px, min(calc(var(--bf-card-width, 124px) * .8), calc(var(--bf-card-height, 90px) * .76))) * 1.2)",
        "--bf-top-safe-inset": `${Math.max(0, Number(topSafeInset) || 0)}px`,
        "--bf-gap": `${normalizedLayoutOverride?.gap ?? BATTLEFIELD_GRID_GAP_PX}px`,
        gap: `${normalizedLayoutOverride?.gap ?? BATTLEFIELD_GRID_GAP_PX}px`,
        rowGap: normalizedLayoutOverride
          ? `${normalizedLayoutOverride.gap ?? BATTLEFIELD_GRID_GAP_PX}px`
          : `calc(${BATTLEFIELD_GRID_GAP_PX}px + var(--bf-row-scale-gap, 0px))`,
        columnGap: `${normalizedLayoutOverride?.gap ?? BATTLEFIELD_GRID_GAP_PX}px`,
        gridTemplateColumns: `repeat(var(--bf-cols, 1), minmax(0, calc(var(--bf-card-width, 72px) - var(--bf-card-overlap, 0px))))`,
        gridTemplateRows: isPaperBattlefieldLayout
          ? opponentRowTracks || `repeat(var(--bf-rows, 1), var(--bf-card-height, 101px))`
          : undefined,
        gridAutoRows: isPaperBattlefieldLayout ? undefined : "var(--bf-card-height, 101px)",
        // The hand is a fixed bottom rail. Give the battlefield its own
        // scrollable tail so the final row can be brought above that rail
        // instead of disappearing underneath it.
        paddingBottom: isPaperBattlefieldLayout && battlefieldSide === "bottom"
          ? `${BATTLEFIELD_BOTTOM_SCROLL_CLEARANCE_PX}px`
          : undefined,
        scrollbarGutter: (allowVerticalScroll || useDesktopPortraitBattlefield) ? "stable" : "auto",
      }}
    >
      {manaPopoverActions.length > 0 && manaPopover.anchor?.isConnected && (
        <ManaAbilityPopover ariaLabel={manaPopoverActions.some(action => action.kind === "plan_payment_source") ? "Choose payment source" : "Activate mana ability"} anchor={manaPopover.anchor} actions={manaPopoverActions} disabled={manaSubmitting || paymentEditor?.confirming || (loading && !paymentEditor)} focusOnOpen={manaPopover.keyboard}
          key={String(manaPopover.card?.id)} onClose={() => closeManaPopoverFor(manaPopover.card)} onEnter={keepManaPopover} onLeave={leaveManaPopover}
          onAction={activatePaymentMana} />
      )}
      {[...reservedCards.map(card => ({
        key: card.id, placementId: card.id, reserved: true, active: true,
        ...previewLayout.gridPositionById.get(card.id),
      })), ...placementGridCells].map((cell) => (
        <div
          key={`placement-slot-${cell.key}`}
          className={`battlefield-grid-drop-slot${cell.active ? " is-active" : ""}${cell.occupied ? " is-occupied" : ""}`}
          data-battlefield-drop-slot={cell.reserved ? undefined : "true"}
          data-placement-id={cell.placementId}
          data-placement-region={cell.region}
          data-row={cell.row}
          data-column={cell.column}
          data-active={cell.active ? "true" : "false"}
          data-occupied={cell.occupied ? "true" : "false"}
          aria-hidden="true"
          style={{
            gridRow: String(cell.row),
            gridColumn: String(cell.column),
            width: "var(--bf-card-width, 72px)",
            minWidth: "var(--bf-card-width, 72px)",
            height: "var(--bf-card-height, 101px)",
            minHeight: "var(--bf-card-height, 101px)",
          }}
        />
      ))}
      {displayCards.map((card, i) => {
        const paperGridPosition = isPaperBattlefieldLayout
          ? paperLayout.gridPositionById.get(String(card.id))
          : null;
        const isLayoutHold = card?.__battlefield_layout_hold === true;
        const cardActions = collectActivatableActionsForCard(card, effectiveActivatableMap);
        const isActivatable = !isLayoutHold && cardActions.length > 0;
        const cardObjectIds = [Number(card.id)];
        if (Array.isArray(card.member_ids)) {
          for (const memberId of card.member_ids) {
            cardObjectIds.push(Number(memberId));
          }
        }
        const isBattlefieldMoveSource = isBattlefieldMoveDrag
          && cardObjectIds.some((id) => String(id) === String(dragState?.objectId));
        const isLegalTarget = !isLayoutHold && cardObjectIds.some((id) => legalTargetObjectIds.has(id));
        const hasLinkedPriorityAction = !isLayoutHold && cardObjectIds.some((id) => priorityActionObjectIds.has(String(id)));
        const isTriggeredSource = (
          !isLayoutHold
          && decisionSourceIsTriggered
          && decisionSourceObjectId != null
          && cardObjectIds.some((id) => id === decisionSourceObjectId)
        );
        const isActivationSource = !isLayoutHold && !decisionSourceIsTriggered && (
          (decisionSourceObjectId != null && cardObjectIds.includes(decisionSourceObjectId))
          || (state?.cancelable && state?.undo_land_stable_id != null
            && stableIdsForCard(card).includes(String(state.undo_land_stable_id)))
        );
        const isNew = !isLayoutHold && newIds.has(String(card.id));
        const isBumped = !isLayoutHold && bumpedIds.has(String(card.id));
        let bumpDir = 0;
        if (isBumped) {
          if (i > 0 && newIds.has(String(displayCards[i - 1].id))) bumpDir = 1;
          else if (i < displayCards.length - 1 && newIds.has(String(displayCards[i + 1].id))) bumpDir = -1;
        }

        const isCombatCandidate = !isLayoutHold && combatMode?.candidates?.has(Number(card.id));
        const activeSourceId = combatMode?.mode === "attackers"
          ? Number(combatMode?.selectedAttacker ?? dragArrow?.fromId ?? NaN)
          : combatMode?.mode === "blockers"
            ? Number(combatMode?.selectedBlocker ?? dragArrow?.fromId ?? NaN)
            : NaN;
        const activeTargetObjects = (
          Number.isFinite(activeSourceId)
            ? (
              combatMode?.mode === "attackers"
                ? combatMode?.validTargetObjectsByAttacker?.[activeSourceId]
                : combatMode?.validTargetObjectsByBlocker?.[activeSourceId]
            )
            : combatMode?.validTargetObjects
        );
        const isCombatHoverTarget = (
          !isLayoutHold &&
          (combatMode?.mode === "attackers" || combatMode?.mode === "blockers") &&
          Number.isFinite(activeSourceId) &&
          !!activeTargetObjects?.has?.(Number(card.id)) &&
          hoveredObjectId != null &&
          String(card.id) === String(hoveredObjectId)
        );
        const isCombatTargetCard = (
          !isLayoutHold
          && (combatMode?.mode === "attackers" || combatMode?.mode === "blockers")
          && Number.isFinite(activeSourceId)
          && !!activeTargetObjects?.has?.(Number(card.id))
        );
        const isPaymentOptionHover = !isLayoutHold && state?.decision?.kind === "mana_payment"
          && cardObjectIds.some(id => activeHoveredLinkedObjectIds.has(String(id)));
        const isActionLinkedHover = (
          !isLayoutHold
          && (
            cardObjectIds.some((id) => hoveredLinkedObjectIds.has(String(id)))
            || (
              hoveredObjectId != null
              && hasLinkedPriorityAction
              && cardObjectIds.some((id) => String(id) === String(hoveredObjectId))
            )
          )
        );
        // Determine ability glow kind: mana vs non-mana
        let abilityGlow = null;
        if (isActivatable) {
          const hasMana = cardActions.some((a) => a.kind === "activate_mana_ability");
          const hasNonMana = cardActions.some((a) => a.kind === "activate_ability" || a.kind === "turn_face_up");
          abilityGlow = hasMana && !hasNonMana ? "mana" : hasNonMana ? "ability" : "mana";
        }
        const isInteractable = isActivatable || isCombatCandidate || isCombatTargetCard;
        const isSelectedCombatSource = (
          combatMode?.selectedAttacker === Number(card.id)
          || combatMode?.selectedBlocker === Number(card.id)
        );
        const combatGlowKind = isSelectedCombatSource
          ? "attack-selected"
          : isCombatHoverTarget
            ? "attack-selected"
            : isCombatCandidate
              ? (combatMode.mode === "attackers" ? "attack-candidate" : "blocker-candidate")
              : null;
        const appliedGlowKind = isActivationSource
          ? "activation-source"
          : isActionLinkedHover
          ? "action-link"
          : isLegalTarget
            ? "target-legal"
            : isCombatHoverTarget
              ? "attack-selected"
              : (isCombatCandidate ? combatGlowKind : (isTriggeredSource ? "ability" : abilityGlow));
        const showsUndoOverlay = canShowBattlefieldUndo
          && !isLayoutHold
          && undoTargetStableId != null
          && card?.tapped
          && stableIdsForCard(card).includes(String(undoTargetStableId));

        const manaChoices = isActivatable && !isLegalTarget ? manaStripChoices(cardActions) : [];
        const cardElement = (
          <GameCard
            key={sceneEnabled ? paperLayout.visualKeyById.get(String(card.id)) : card.__battlefield_layout_hold_key || card.id}
            card={card}
            compact={compact}
            className={[
              "battlefield-row-card",
              isPaymentOptionHover ? "payment-source-option-hover" : "",
              isLayoutHold ? "battlefield-row-card--layout-hold" : "",
              isPaperBattlefieldLayout && paperGridPosition?.row
                ? `battlefield-row-card--paper-row-${paperGridPosition.row}`
                : "",
              isPaperBattlefieldLayout && paperGridPosition?.groupId
                ? `battlefield-row-card--paper-group-${paperGridPosition.groupId}`
                : "",
              isBattlefieldMoveSource ? "battlefield-row-card--drag-source" : "",
            ].filter(Boolean).join(" ")}
            isInspected={selectedObjectId != null && cardObjectIds.some((id) => String(id) === String(selectedObjectId))}
            isPlayable={isInteractable}
            hasAvailableAction={isActivatable || isCombatCandidate}
            glowKind={appliedGlowKind}
            isDragging={isBattlefieldMoveSource && !isLayoutHold}
            isHovered={isCombatHoverTarget || isActionLinkedHover || isPaymentOptionHover}
            isNew={isNew}
            isBumped={isBumped}
            bumpDirection={bumpDir}
            battlefieldVisualMode={isMobileBattleSingleRowLayout ? "mobile-arena" : useMobileBattlefieldToken ? "mobile-token" : "portrait"}
            manaStripOpen={openManaLandId === String(card.id)}
            manaChoices={manaChoices}
            onManaChoice={chooseLandMana}
            suppressTooltip={suppressTooltip}
            onClick={isLayoutHold ? undefined : ((event) => handleCardSelectionClick(event, card))}
            onKeyboardActivate={isLayoutHold ? undefined : ((event) => handleCardKeyboardActivate(event, card))}
            onKeyboardNavigation={isLayoutHold ? undefined : handleFieldKeyboardNavigation}
            onPointerDown={isLayoutHold ? undefined : ((event) => handleCardPointerPressStart(event, card, isCombatCandidate))}
            onPointerMove={isLayoutHold ? undefined : ((event) => { handleCardPointerPressMove(event); handleFieldPointerMove(event, card); })}
            onPointerUp={isLayoutHold ? undefined : handleCardPointerPressEnd}
            onPointerCancel={isLayoutHold ? undefined : handleCardPointerPressEnd}
            onPointerEnter={!manaChoices.length ? undefined : (event) => {
              if (event.pointerType !== "touch" && !event.buttons) setOpenManaLandId(String(card.id));
            }}
            onPointerLeave={isLayoutHold ? undefined : (event) => {
              handleCardPointerPressEnd(event);
              if (event.pointerType !== "touch" && openManaLandId === String(card.id)) setOpenManaLandId(null);
            }}
            onMouseEnter={isLayoutHold ? undefined : ((event) => {
              if (mobileObjectGesturesEnabled) return;
              if (keyboardNavigationRef.current || handInspectionLockedRef.current) return;
              if ((paymentActionMap.get(Number(card.id)) || []).length) {
                clearHover();
                clearAnchoredCardPreview();
                return;
              }
              markPointerOnCard(event.currentTarget);
              armFieldHoverDwell(event, card.id);
              closeUnpinnedManaPopover(); hoverCardAfterPaint(card.id); event.currentTarget.focus({ preventScroll: true });
            })}
            onMouseLeave={isLayoutHold ? undefined : ((event) => { endFieldHoverDwell(); markPointerLeftCard(event.currentTarget); clearHover(); leaveManaPopover(); })}
            onFocus={isLayoutHold ? undefined : (() => {
              closeUnpinnedManaPopover();
              // Touch browsers focus the card before delivering its click.
              // Mobile focus must not open an inspector over the ability menu.
              if (mobileObjectGesturesEnabled) return;
              if ((paymentActionMap.get(Number(card.id)) || []).length) return;
              if (handInspectionLockedRef.current && !keyboardNavigationRef.current) return;
              // Mouse focus is only hover. Keyboard focus is the user's
              // explicit navigation request, so it also advances the detail.
              if (keyboardNavigationRef.current) {
                hoverCard(card.id);
                onInspect?.(card.id);
              } else {
                hoverCardAfterPaint(card.id);
              }
            })}
            centerOverlay={showsUndoOverlay ? (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                className="decision-neon-button decision-neon-button--danger decision-cancel-button h-8 w-8 rounded-none p-0"
                onClick={(event) => {
                  event.preventDefault();
                  event.stopPropagation();
                  cancelDecision();
                }}
                title={ui("Undo")}
                aria-label={ui("Undo tap of {0}", { 0: card.name || "land" })}
              >
                <Undo2 className="h-4 w-4" />
              </Button>
            ) : null}
            style={{
              ...(paperGridPosition
                ? {
                  gridRow: String(paperGridPosition.row),
                  gridColumn: String(paperGridPosition.column),
                }
                : undefined),
              left: landOffsets.has(String(card.id))
                ? `calc(${landOffsets.get(String(card.id)).widthUnits} * (var(--bf-card-width) - var(--bf-small-land-width)) + ${landOffsets.get(String(card.id)).gapUnits} * (var(--bf-layout-gap, var(--bf-gap)) - 6px))` : undefined,
              width: "var(--bf-card-width, 124px)",
              minWidth: "var(--bf-card-width, 124px)",
              height: "var(--bf-card-height, 96px)",
              minHeight: "var(--bf-card-height, 96px)",
              visibility: isLayoutHold || shouldFreezePaperLayout ? "hidden" : undefined,
              pointerEvents: isLayoutHold || shouldFreezePaperLayout ? "none" : undefined,
              cursor: isBattlefieldMoveSource
                ? "grabbing"
                : isCombatCandidate || isCombatTargetCard
                  ? "pointer"
                  : enableReposition && paperLayoutMode === "default"
                    ? "grab"
                    : undefined,
            }}
          />
        );
        const combatStack = combatStackLookup.get(String(card.id));
        let stackCounter = null;
        if (combatStack && combatStack.holderId === Number(card.id) && !isLayoutHold) {
          const targets = combatMode.stackTargets(combatStack.ids);
          const activeKey = activeStackTargetKey(targets, stackTargetKeys[combatStack.holderId]);
          stackCounter = targets.length ? (
            <CombatStackCounter
              mode={combatMode.mode}
              targets={targets}
              activeKey={activeKey}
              total={combatStack.ids.length}
              onSelectTarget={(key) => rememberStackTarget(combatStack.holderId, key)}
              onAdjust={(key, delta) => {
                rememberStackTarget(combatStack.holderId, key);
                combatMode.adjustStack(combatStack.ids, key, delta);
              }}
            />
          ) : null;
        }
        const pileChoice = !isLayoutHold && !stackCounter ? pileChoiceByHolder.get(String(card.id)) : null;
        if (pileChoice) {
          stackCounter = (
            <div className="pile-choice-badge" data-chosen={pileChoice.chosen > 0 ? "true" : "false"}
              title={ui("{0} of {1} chosen", { 0: pileChoice.chosen, 1: pileChoice.total })}>
              <b>{pileChoice.chosen}</b>/{pileChoice.total}
            </div>
          );
        }
        return sceneEnabled ? <BattlefieldSceneCard
          key={paperLayout.visualKeyById.get(String(card.id))}
          scene={battlefieldScene} objectKey={paperLayout.visualKeyById.get(String(card.id))}
          width={sceneBaseWidth} height={sceneBaseHeight}>{cardElement}{stackCounter}</BattlefieldSceneCard> : cardElement;
      })}
      {frozenVisibleCards.map(({ key, card, position }) => (
        <GameCard
          key={key}
          card={card}
          compact={compact}
          className="battlefield-freeze-card"
          sourceImageUrl={position.sourceImageUrl}
          battlefieldVisualMode={isMobileBattleSingleRowLayout ? "mobile-arena" : useMobileBattlefieldToken ? "mobile-token" : useDesktopPortraitBattlefield ? "portrait" : "classic"}
          suppressTooltip
          style={{
            position: "absolute",
            left: position.viewportLeft != null
              ? `calc(${position.viewportLeft}px - var(--bf-freeze-row-left, 0px))`
              : `${position.left}px`,
            top: position.viewportTop != null
              ? `calc(${position.viewportTop}px - var(--bf-freeze-row-top, 0px))`
              : `${position.top}px`,
            width: `${position.width}px`,
            minWidth: `${position.width}px`,
            height: `${position.height}px`,
            minHeight: `${position.height}px`,
            pointerEvents: "none",
            zIndex: 2,
          }}
        />
      ))}
      {ghosts.map((ghost) => (
        <BattlefieldGhostCard
          key={ghost.key}
          ghost={ghost}
          battlefieldVisualMode={isMobileBattleSingleRowLayout ? "mobile-arena" : useMobileBattlefieldToken ? "mobile-token" : useDesktopPortraitBattlefield ? "portrait" : "classic"}
          compact={compact}
          onDone={handleGhostDone}
        />
      ))}
    </div>
  );
}
