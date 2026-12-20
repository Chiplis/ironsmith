import useGameSounds from "@/hooks/useGameSounds";
import useUiText from "@/i18n/useUiText";
import { zoneHasLegalTargets } from "@/lib/zone-piles";
import { createFrameStore } from "@/lib/frame-store";
import { createCardVisualSnapshotCache } from "@/lib/card-visual-snapshot";
import { objectExistsInState } from "@/lib/inspector-selection";
import { startTransition, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useGame } from "@/context/GameContext";
import { useStackCast } from "@/context/StackCastContext";
import { useCombatArrowControls } from "@/context/useCombatArrows";
import { useDragActions, useDragSession, usePlacementActions } from "@/context/DragContext";
import { useHoverActions, useHoveredObjectId } from "@/context/HoverContext";
import useViewportLayout from "@/hooks/useViewportLayout";
import useManabrewHandScale from "@/hooks/useManabrewHandScale";
import useBattlefieldAppearance from "@/hooks/useBattlefieldAppearance";
import useGraphicsQuality from "@/hooks/useGraphicsQuality";
import ForgeBoard from "@/components/board/ForgeBoard";
import CardStackPile from "@/components/right-rail/CardStackPile";
import useCardStackMode from "@/hooks/useCardStackMode";
import { noteCastDrag, noteCastRelease } from "@/lib/stack-cast-origins";
import TableCore from "@/components/board/TableCore";
import HandZone from "@/components/board/HandZone";
import RematchDeckView from "@/components/board/RematchDeckView";
import RightRail from "@/components/right-rail/RightRail";
import FloatingCardPreview from "@/components/right-rail/FloatingCardPreview";
import { settleHeldCard } from "@/lib/motion/held-card";
import DragOverlay from "@/components/overlays/DragOverlay";
import ActionPopover from "@/components/overlays/ActionPopover";
import CastParticles from "@/components/overlays/CastParticles";
import ArrowOverlay from "@/components/overlays/ArrowOverlay";
import ZoneMoveEffects from "@/components/overlays/ZoneMoveEffects";
import GameEffectAnimations from "@/components/overlays/GameEffectAnimations";
import { copyTextToClipboard } from "@/lib/clipboard";
import { resolveGameAnimations } from "@/lib/game-animations";
import { getPlayerAccent } from "@/lib/player-colors";
import {
  buildStackTargetPresentation,
  getVisibleStackObjects,
  normalizeZoneViews,
  stackInspectObjectId,
  hoveredObjectZoneViews,
  stackEntryTargetObjectIds,
  stackSelectionKeys,
} from "@/lib/stack-targets";
import { buildObjectControllerById, optionForClickedObjects } from "@/lib/decision-object-meta";
import { buildCombatStateArrows } from "@/lib/combat-arrows";
import { samePlayerId } from "@/lib/player-display";
import { sameActionRef } from "@/lib/sync-commands";
import {
  dropTargetCandidateFromElements,
  legalTargetForDropCandidates,
  castIntentSourcePoint,
  castMayNeedTargets,
  plainRect,
  pointIsOutsideRect,
  shouldBeginTargetCastIntent,
  targetDecisionAllowsNoTargets,
} from "@/lib/hand-drag-intent";
import { requestObjectSelection } from "@/lib/object-selection";
import { useHandOpen, useHandShellLift } from "@/lib/hand-open";
import {
  HAND_KEYBOARD_CAST_EVENT,
  handKeyboardCastNeedsPointer,
  handKeyboardCastPlan,
  keyboardPlacementDragArgs,
} from "@/lib/hand-cast-keyboard";

const HAND_PEEK_HEIGHT_DEFAULT = 72;
const TOP_LEFT_INSPECTOR_INSET = 6;
const TOP_LEFT_INSPECTOR_ZONE_GAP = 6;
const TOP_LEFT_INSPECTOR_MIN_HEIGHT = 96;
const TRANSITION_TRACKED_ZONE_IDS = ["battlefield", "hand", "graveyard", "exile", "command", "ante"];
const SINGLE_ACTION_AUTO_DROP_MIN_DISTANCE_SQ = 18 * 18;
const INSPECTOR_SHADER_REVEAL_CONSUME_MS = 2500;

const ZONE_TRANSITION_LABELS = {
  battlefield: "Battlefield",
  hand: "Hand",
  library: "Deck",
  graveyard: "Graveyard",
  stack: "Stack",
  exile: "Exile",
  command: "Command",
  ante: "Ante",
  outside_game: "Outside",
  hidden: "Hidden",
};


function rectContainsPoint(rect, x, y, fuzz = 0) {
  if (!rect) return false;
  return (
    x >= (rect.left - fuzz)
    && x <= (rect.right + fuzz)
    && y >= (rect.top - fuzz)
    && y <= (rect.bottom + fuzz)
  );
}

function rectIntersectsRect(a, b, fuzz = 0) {
  if (!a || !b) return false;
  return !(
    a.right < (b.left - fuzz)
    || a.left > (b.right + fuzz)
    || a.bottom < (b.top - fuzz)
    || a.top > (b.bottom + fuzz)
  );
}

function getMobileDragPreviewRect(dragState) {
  if (!dragState) return null;
  const x = Number(dragState.currentX);
  const y = Number(dragState.currentY);
  if (!Number.isFinite(x) || !Number.isFinite(y)) return null;

  // The mobile drag preview is rendered at 180x140 and translated by about
  // half its width / 60% of its height relative to the pointer.
  return {
    left: x - 90,
    right: x + 90,
    top: y - 84,
    bottom: y + 56,
  };
}

function activeBattlefieldPlacementSlot() {
  if (typeof document === "undefined") return null;
  const slot = document.querySelector(
    '[data-battlefield-drop-grid="true"] [data-battlefield-drop-slot][data-active="true"]'
  );
  if (!slot) return null;
  const row = Number(slot.getAttribute("data-row"));
  const column = Number(slot.getAttribute("data-column"));
  if (!Number.isFinite(row) || !Number.isFinite(column)) return null;
  return { row, column, anchorRect: plainRect(slot.getBoundingClientRect()), automatic: slot.hasAttribute("data-placement-id"),
    region: slot.getAttribute("data-placement-region") || null };
}

function dropTargetCandidateAtPoint(x, y) {
  if (typeof document === "undefined") return null;
  const elements = typeof document.elementsFromPoint === "function"
    ? document.elementsFromPoint(x, y)
    : [document.elementFromPoint(x, y)].filter(Boolean);
  return dropTargetCandidateFromElements(elements);
}

function getTrackedZoneCards(player, zone) {
  switch (zone) {
    case "battlefield":
      return player?.battlefield || [];
    case "hand":
      return player?.hand_cards || [];
    case "graveyard":
      return player?.graveyard_cards || [];
    case "exile":
      return player?.exile_cards || [];
    case "command":
      return player?.command_cards || [];
    case "ante":
      return player?.ante_cards || [];
    default:
      return [];
  }
}

function stackObjectTransitionCard(stackObject) {
  if (!stackObject || stackObject.ability_kind) return null;

  const id = Number(stackObject.inspect_object_id ?? stackObject.id);
  const stableId = Number(stackObject.stable_id ?? stackObject.source_stable_id);
  if (!Number.isFinite(id) && !Number.isFinite(stableId)) return null;

  return {
    id: Number.isFinite(id) ? id : stableId,
    stable_id: Number.isFinite(stableId) ? stableId : id,
    name: stackObject.name || "",
    mana_cost: stackObject.mana_cost ?? null,
    card_types: [],
    __transition_origin: "stack",
  };
}

function getTrackedStackCardsForPlayer(stackObjects, playerId) {
  const normalizedPlayerId = Number(playerId);
  if (!Number.isFinite(normalizedPlayerId)) return [];

  return (Array.isArray(stackObjects) ? stackObjects : [])
    .filter((stackObject) => Number(stackObject?.controller) === normalizedPlayerId)
    .map(stackObjectTransitionCard)
    .filter(Boolean);
}

function cloneZoneCardSnapshot(card) {
  if (!card || typeof card !== "object") return null;
  return {
    ...card,
    member_ids: Array.isArray(card.member_ids) ? [...card.member_ids] : card.member_ids,
    member_stable_ids: Array.isArray(card.member_stable_ids)
      ? [...card.member_stable_ids]
      : card.member_stable_ids,
  };
}

function collectCardTrackingKeys(card) {
  const keys = [];
  if (Array.isArray(card?.member_stable_ids) && card.member_stable_ids.length > 0) {
    for (const stableId of card.member_stable_ids) {
      const normalized = Number(stableId);
      if (Number.isFinite(normalized)) {
        keys.push(`stable:${normalized}`);
      }
    }
  }
  const stableId = Number(card?.stable_id);
  if (Number.isFinite(stableId)) {
    keys.push(`stable:${stableId}`);
  }
  const objectId = Number(card?.id);
  if (Number.isFinite(objectId)) {
    keys.push(`object:${objectId}`);
  }
  return Array.from(new Set(keys));
}

function zoneTransitionLabel(zone) {
  return ZONE_TRANSITION_LABELS[normalizeTransitionZone(zone)] || "Hidden";
}

function normalizeTransitionZone(zone) {
  const normalized = String(zone || "").trim().toLowerCase();
  if (normalized === "outside the game") return "outside_game";
  return normalized;
}

function shouldShowTransitionPreviewForZones(fromZone, toZone) {
  if (fromZone === toZone) return false;
  if (fromZone === "hidden" && toZone === "hidden") return false;
  if ((fromZone === "hidden" && toZone === "hand") || (fromZone === "hand" && toZone === "hidden")) {
    return false;
  }
  return true;
}

function buildZoneTransitionSnapshot(players, stackObjects = []) {
  const snapshot = {};
  for (const player of players || []) {
    const playerKey = String(player?.id ?? player?.index ?? "");
    if (!playerKey) continue;
    snapshot[playerKey] = {};
    for (const zone of TRANSITION_TRACKED_ZONE_IDS) {
      snapshot[playerKey][zone] = getTrackedZoneCards(player, zone)
        .map((card) => cloneZoneCardSnapshot(card))
        .filter(Boolean);
    }
    snapshot[playerKey].hand.push(
      ...getTrackedStackCardsForPlayer(stackObjects, player?.id ?? player?.index)
    );
  }
  return snapshot;
}

function normalizeTransitionCardName(card) {
  return String(card?.name || "")
    .trim()
    .toLowerCase();
}

function buildTransitionCardFingerprint(card, relaxed = false) {
  const name = normalizeTransitionCardName(card);
  if (!name) return null;

  const owner = Number(card?.owner);
  const controller = Number(card?.controller);
  const typeLine = String(card?.type_line || "").trim().toLowerCase();
  const power = card?.power != null ? String(card.power) : "";
  const toughness = card?.toughness != null ? String(card.toughness) : "";

  if (relaxed) {
    return [
      name,
      Number.isFinite(owner) ? owner : "?",
    ].join("|");
  }

  return [
    name,
    Number.isFinite(owner) ? owner : "?",
    Number.isFinite(controller) ? controller : "?",
    typeLine,
    power,
    toughness,
  ].join("|");
}

function buildZoneCardEntries(snapshot) {
  const entries = [];
  for (const zone of TRANSITION_TRACKED_ZONE_IDS) {
    const zoneCards = Array.isArray(snapshot?.[zone]) ? snapshot[zone] : [];
    for (const [index, card] of zoneCards.entries()) {
      if (!card) continue;
      entries.push({
        entryKey: `${zone}:${index}`,
        zone,
        card,
        trackingKeys: collectCardTrackingKeys(card),
        strictFingerprint: buildTransitionCardFingerprint(card, false),
        relaxedFingerprint: buildTransitionCardFingerprint(card, true),
      });
    }
  }
  return entries;
}

function chooseFallbackTransitionMatch(previousEntry, candidateEntries) {
  if (!Array.isArray(candidateEntries) || candidateEntries.length === 0) return null;
  if (candidateEntries.length === 1) return candidateEntries[0];

  const preferredZones = previousEntry?.zone === "battlefield"
    ? ["graveyard", "exile", "command", "ante", "hand", "battlefield"]
    : [previousEntry?.zone, "graveyard", "exile", "command", "ante", "hand", "battlefield"];

  for (const zone of preferredZones) {
    const match = candidateEntries.find((entry) => entry.zone === zone);
    if (match) return match;
  }

  return candidateEntries[0];
}

function buildTransitionPreview(playerKey, previousEntry, currentEntry, tokenSeed) {
  const fromZone = previousEntry?.zone || "hidden";
  const toZone = currentEntry?.zone || "hidden";
  if (!shouldShowTransitionPreviewForZones(fromZone, toZone)) return null;

  const card = cloneZoneCardSnapshot(currentEntry?.card || previousEntry?.card);
  if (!card) return null;

  return {
    token: `${playerKey}:${tokenSeed}:${Date.now()}:${Math.random().toString(36).slice(2, 8)}`,
    objectId: currentEntry?.card?.id ?? previousEntry?.card?.id ?? null,
    fromObjectId: previousEntry?.card?.id ?? null,
    toObjectId: currentEntry?.card?.id ?? null,
    fromZone,
    toZone,
    playerKey,
    fromTransitionOrigin: previousEntry?.card?.__transition_origin || null,
    card,
    trackingKeys: Array.from(new Set([
      ...(previousEntry?.trackingKeys || []),
      ...(currentEntry?.trackingKeys || []),
    ])),
    title: `${zoneTransitionLabel(fromZone)} -> ${zoneTransitionLabel(toZone)}`,
  };
}

function isResolvingCastToGraveyardPreview(preview) {
  return (
    preview?.toZone === "graveyard"
    && preview?.fromTransitionOrigin === "stack"
  );
}

function orderZoneTransitionPreviews(previews) {
  return previews
    .map((preview, index) => ({ preview, index }))
    .sort((left, right) => {
      const leftCastToGraveyard = isResolvingCastToGraveyardPreview(left.preview);
      const rightCastToGraveyard = isResolvingCastToGraveyardPreview(right.preview);
      if (leftCastToGraveyard !== rightCastToGraveyard) {
        return leftCastToGraveyard ? 1 : -1;
      }
      return left.index - right.index;
    })
    .map((entry) => entry.preview);
}

function visibleCardRectPriority(el) {
  if (!el) return 0;
  if (el.classList.contains("battlefield-row-card--layout-hold")) return 60;
  if (el.classList.contains("battlefield-row-card")) return 50;
  if (el.classList.contains("field-card")) return 30;
  if (el.classList.contains("hand-card")) return 20;
  return 10;
}

function setVisibleCardRect(rects, key, snapshot) {
  if (!key || !snapshot) return;
  const current = rects.get(key);
  if (current && (current.rectPriority || 0) >= (snapshot.rectPriority || 0)) return;
  rects.set(key, snapshot);
}

function collectVisibleCardRects(cloneCache) {
  if (typeof document === "undefined") return new Map();
  const rects = new Map();
  const cardEls = document.querySelectorAll(".game-card[data-object-id]");

  for (const el of cardEls) {
    const rect = el.getBoundingClientRect();
    if (!rect || rect.width <= 0 || rect.height <= 0) continue;
    const rectPriority = visibleCardRectPriority(el);

    const snapshot = {
      left: rect.left,
      top: rect.top,
      right: rect.right,
      bottom: rect.bottom,
      width: rect.width,
      height: rect.height,
      x: rect.x,
      y: rect.y,
      rectPriority,
      sourceCloneHtml: cloneCache.read(el),
      sourceImageUrl: el.querySelector("img")?.currentSrc || el.querySelector("img")?.src || null,
    };
    const objectId = el.getAttribute("data-object-id");
    const stableId = el.getAttribute("data-stable-id");
    const memberStableIds = String(el.getAttribute("data-member-stable-ids") || "")
      .split(",")
      .map((value) => value.trim())
      .filter(Boolean);

    if (objectId) setVisibleCardRect(rects, `object:${objectId}`, snapshot);
    if (stableId) setVisibleCardRect(rects, `stable:${stableId}`, snapshot);
    for (const memberStableId of memberStableIds) {
      setVisibleCardRect(rects, `stable:${memberStableId}`, snapshot);
    }
  }

  return rects;
}

function buildZoneTransitionPreviews(previousSnapshot, currentSnapshot, playerKey) {
  const previousEntries = buildZoneCardEntries(previousSnapshot);
  const currentEntries = buildZoneCardEntries(currentSnapshot);
  const previousMatched = new Set();
  const currentMatched = new Set();
  const previews = [];

  const currentEntriesByTrackingKey = new Map();
  for (const entry of currentEntries) {
    for (const trackingKey of entry.trackingKeys) {
      if (!currentEntriesByTrackingKey.has(trackingKey)) {
        currentEntriesByTrackingKey.set(trackingKey, []);
      }
      currentEntriesByTrackingKey.get(trackingKey).push(entry);
    }
  }

  for (const previousEntry of previousEntries) {
    let matchedCurrentEntry = null;
    let matchedTrackingKey = null;

    for (const trackingKey of previousEntry.trackingKeys) {
      const candidates = (currentEntriesByTrackingKey.get(trackingKey) || [])
        .filter((entry) => !currentMatched.has(entry.entryKey));
      if (candidates.length === 0) continue;
      matchedCurrentEntry = candidates[0];
      matchedTrackingKey = trackingKey;
      break;
    }

    if (!matchedCurrentEntry) continue;
    previousMatched.add(previousEntry.entryKey);
    currentMatched.add(matchedCurrentEntry.entryKey);
    const preview = buildTransitionPreview(playerKey, previousEntry, matchedCurrentEntry, matchedTrackingKey);
    if (preview) previews.push(preview);
  }

  const unmatchedPreviousEntries = previousEntries.filter((entry) => !previousMatched.has(entry.entryKey));
  const unmatchedCurrentEntries = currentEntries.filter((entry) => !currentMatched.has(entry.entryKey));

  const currentEntriesByStrictFingerprint = new Map();
  const currentEntriesByRelaxedFingerprint = new Map();
  for (const entry of unmatchedCurrentEntries) {
    if (entry.strictFingerprint) {
      if (!currentEntriesByStrictFingerprint.has(entry.strictFingerprint)) {
        currentEntriesByStrictFingerprint.set(entry.strictFingerprint, []);
      }
      currentEntriesByStrictFingerprint.get(entry.strictFingerprint).push(entry);
    }
    if (entry.relaxedFingerprint) {
      if (!currentEntriesByRelaxedFingerprint.has(entry.relaxedFingerprint)) {
        currentEntriesByRelaxedFingerprint.set(entry.relaxedFingerprint, []);
      }
      currentEntriesByRelaxedFingerprint.get(entry.relaxedFingerprint).push(entry);
    }
  }

  for (const previousEntry of unmatchedPreviousEntries) {
    let matchedCurrentEntry = null;
    if (previousEntry.strictFingerprint) {
      matchedCurrentEntry = chooseFallbackTransitionMatch(
        previousEntry,
        (currentEntriesByStrictFingerprint.get(previousEntry.strictFingerprint) || [])
          .filter((entry) => !currentMatched.has(entry.entryKey))
      );
    }
    if (!matchedCurrentEntry && previousEntry.relaxedFingerprint) {
      matchedCurrentEntry = chooseFallbackTransitionMatch(
        previousEntry,
        (currentEntriesByRelaxedFingerprint.get(previousEntry.relaxedFingerprint) || [])
          .filter((entry) => !currentMatched.has(entry.entryKey))
      );
    }

    if (matchedCurrentEntry) {
      currentMatched.add(matchedCurrentEntry.entryKey);
      const preview = buildTransitionPreview(
        playerKey,
        previousEntry,
        matchedCurrentEntry,
        previousEntry.relaxedFingerprint || previousEntry.strictFingerprint || previousEntry.entryKey
      );
      if (preview) previews.push(preview);
      continue;
    }

    const hiddenPreview = buildTransitionPreview(playerKey, previousEntry, null, previousEntry.entryKey);
    if (hiddenPreview) previews.push(hiddenPreview);
  }

  for (const currentEntry of unmatchedCurrentEntries) {
    if (currentMatched.has(currentEntry.entryKey)) continue;
    const hiddenPreview = buildTransitionPreview(playerKey, null, currentEntry, currentEntry.entryKey);
    if (hiddenPreview) previews.push(hiddenPreview);
  }

  return previews;
}

function transitionPreviewKeySet(preview) {
  const keys = new Set(preview?.trackingKeys || []);
  const add = (prefix, value) => {
    const normalized = Number(value);
    if (Number.isFinite(normalized)) keys.add(`${prefix}:${normalized}`);
  };
  add("object", preview?.objectId);
  add("object", preview?.fromObjectId);
  add("object", preview?.toObjectId);
  add("object", preview?.card?.id);
  add("stable", preview?.card?.stable_id);
  return keys;
}

function transitionPreviewMatchesCard(preview, card, toZone) {
  if (normalizeTransitionZone(preview?.toZone) !== toZone) return false;
  const previewKeys = transitionPreviewKeySet(preview);
  return collectCardTrackingKeys(card).some((key) => previewKeys.has(key));
}

function transitionPreviewMatchesPreview(left, right) {
  if (normalizeTransitionZone(left?.fromZone) !== normalizeTransitionZone(right?.fromZone)) {
    return false;
  }
  if (normalizeTransitionZone(left?.toZone) !== normalizeTransitionZone(right?.toZone)) {
    return false;
  }
  const leftKeys = transitionPreviewKeySet(left);
  for (const key of transitionPreviewKeySet(right)) {
    if (leftKeys.has(key)) return true;
  }
  return false;
}

function stableTrackingKeysForPreview(preview) {
  return Array.from(transitionPreviewKeySet(preview))
    .filter((key) => String(key).startsWith("stable:"))
    .sort();
}

function originConsolidationKeys(preview) {
  const playerKey = String(preview?.playerKey ?? "");
  const toZone = normalizeTransitionZone(preview?.toZone);
  return stableTrackingKeysForPreview(preview).map((stableKey) =>
    `${playerKey}|${toZone}|${stableKey}`
  );
}

function hasHiddenTransitionOrigin(preview) {
  return normalizeTransitionZone(preview?.fromZone) === "hidden";
}

function chooseKnownOriginPreview(current, candidate) {
  if (!current) return candidate;
  const currentRuntime = current.runtimeTransitionId != null;
  const candidateRuntime = candidate.runtimeTransitionId != null;
  if (candidateRuntime && !currentRuntime) return candidate;
  return current;
}

function mergeTransitionPreviewTracking(preview, mergedPreviews = []) {
  if (!Array.isArray(mergedPreviews) || mergedPreviews.length === 0) return preview;
  const trackingKeys = new Set(preview?.trackingKeys || []);
  for (const merged of mergedPreviews) {
    for (const key of transitionPreviewKeySet(merged)) {
      trackingKeys.add(key);
    }
  }
  return {
    ...preview,
    trackingKeys: Array.from(trackingKeys),
  };
}

function consolidateHiddenOriginTransitionPreviews(previews) {
  if (!Array.isArray(previews) || previews.length === 0) return [];

  const knownOriginByKey = new Map();
  for (const preview of previews) {
    if (!preview || hasHiddenTransitionOrigin(preview)) continue;
    for (const key of originConsolidationKeys(preview)) {
      knownOriginByKey.set(key, chooseKnownOriginPreview(knownOriginByKey.get(key), preview));
    }
  }

  const hiddenIndexesToDrop = new Set();
  const hiddenPreviewsByKnownToken = new Map();
  previews.forEach((preview, index) => {
    if (!preview || !hasHiddenTransitionOrigin(preview)) return;
    const replacement = originConsolidationKeys(preview)
      .map((key) => knownOriginByKey.get(key))
      .find(Boolean);
    if (!replacement) return;
    hiddenIndexesToDrop.add(index);
    const token = replacement.token;
    if (!hiddenPreviewsByKnownToken.has(token)) {
      hiddenPreviewsByKnownToken.set(token, []);
    }
    hiddenPreviewsByKnownToken.get(token).push(preview);
  });

  return previews
    .filter((preview, index) => preview && !hiddenIndexesToDrop.has(index))
    .map((preview) =>
      mergeTransitionPreviewTracking(preview, hiddenPreviewsByKnownToken.get(preview.token))
    );
}

function isHiddenCardName(name) {
  return /^hidden\s+card$/i.test(String(name || "").trim());
}

function buildRuntimeZoneTransitionPreviews(state, processedTransitionIds = new Set()) {
  const transitions = Array.isArray(state?.zone_transitions) ? state.zone_transitions : [];
  return transitions
    .filter((transition) => {
      const transitionId = transition?.id;
      return transitionId != null && !processedTransitionIds.has(String(transitionId));
    })
    .map((transition) => {
      const card = transition?.card && typeof transition.card === "object"
        ? cloneZoneCardSnapshot({
          ...transition.card,
          owner: transition.owner,
          controller: transition.controller,
          zone: normalizeTransitionZone(transition.to_zone ?? transition.toZone),
        })
        : null;
      if (!card || isHiddenCardName(card.name)) return null;
      const fromZone = normalizeTransitionZone(transition.from_zone ?? transition.fromZone);
      const toZone = normalizeTransitionZone(transition.to_zone ?? transition.toZone);
      if (!shouldShowTransitionPreviewForZones(fromZone, toZone)) return null;
      const playerKey = String(transition.owner ?? transition.controller ?? "");
      const transitionId = String(transition.id);
      const stableId = Number(transition.stable_id ?? transition.stableId ?? card.stable_id);
      const oldObjectId = Number(transition.old_object_id ?? transition.oldObjectId);
      const newObjectId = Number(transition.new_object_id ?? transition.newObjectId ?? card.id);
      const trackingKeys = collectCardTrackingKeys(card);
      if (Number.isFinite(stableId)) trackingKeys.push(`stable:${stableId}`);
      if (Number.isFinite(oldObjectId)) trackingKeys.push(`object:${oldObjectId}`);
      if (Number.isFinite(newObjectId)) trackingKeys.push(`object:${newObjectId}`);
      return {
        token: `${playerKey}:zone:${transitionId}:${Date.now()}:${Math.random().toString(36).slice(2, 8)}`,
        runtimeTransitionId: transitionId,
        objectId: Number.isFinite(newObjectId) ? newObjectId : (card.id ?? null),
        fromObjectId: Number.isFinite(oldObjectId) ? oldObjectId : null,
        toObjectId: Number.isFinite(newObjectId) ? newObjectId : null,
        fromZone,
        toZone,
        playerKey,
        fromTransitionOrigin: fromZone,
        card,
        trackingKeys: Array.from(new Set(trackingKeys)),
        title: `${zoneTransitionLabel(fromZone)} -> ${zoneTransitionLabel(toZone)}`,
      };
    })
    .filter(Boolean);
}

function buildViewedCardsTransitionPreviews(state, existingPreviews = []) {
  const viewedCards = state?.viewed_cards || null;
  if (viewedCards?.visibility !== "public") return [];
  const cards = Array.isArray(viewedCards.cards) ? viewedCards.cards : [];
  if (cards.length === 0) return [];

  const toZone = normalizeTransitionZone(viewedCards.zone);
  if (!TRANSITION_TRACKED_ZONE_IDS.includes(toZone)) return [];
  if (!shouldShowTransitionPreviewForZones("hidden", toZone)) return [];

  const playerKey = String(viewedCards.subject ?? "");
  return cards
    .filter((card) => card && !existingPreviews.some((preview) =>
      transitionPreviewMatchesCard(preview, card, toZone)
    ))
    .map((card, index) => {
      const previewCard = cloneZoneCardSnapshot({
        ...card,
        owner: viewedCards.subject,
        controller: viewedCards.subject,
        zone: toZone,
      });
      return {
        token: `${playerKey}:viewed:${card.id ?? card.stable_id ?? index}:${Date.now()}:${Math.random().toString(36).slice(2, 8)}`,
        objectId: card.id ?? null,
        fromObjectId: null,
        toObjectId: card.id ?? null,
        fromZone: "hidden",
        toZone,
        playerKey,
        fromTransitionOrigin: null,
        card: previewCard,
        trackingKeys: collectCardTrackingKeys(previewCard),
        title: `${zoneTransitionLabel("hidden")} -> ${zoneTransitionLabel(toZone)}`,
      };
    });
}

export default function Workspace({
  onChangePerspective = null,
  zoneViews,
  setZoneViews,
  deckLoadingMode,
  puzzleSetupMode = false,
  onLoadDecks,
  onTestDecks,
  onCancelDeckLoading,
  onLoadPuzzle,
  onCancelPuzzleSetup,
  notices = [],
  onDismissNotice,
  mobileOpponentIndex = 0,
  setMobileOpponentIndex,
  mobileViewMode = "battlefield",
  setMobileViewMode,
  middleUtilityControls = null,
  middleTopbar = null,
  middleAddCardBar = null,
  zoneActionControls = null,
}) {
  const ui = useUiText();
  const [battlefieldAppearance] = useBattlefieldAppearance();
  const [graphicsQuality] = useGraphicsQuality();
  const [selectedObjectId, setSelectedObjectId] = useState(null);
  const [focusedStackObjectId, setFocusedStackObjectId] = useState(null);
  const [pinnedInspectorObjectId, setPinnedInspectorObjectId] = useState(null);
  const [suppressFallbackInspector, setSuppressFallbackInspector] = useState(false);
  const [handActionMenu, setHandActionMenu] = useState(null);
  const { setHandAim } = useStackCast();
  const [pendingCastTargetDrop, setPendingCastTargetDrop] = useState(null);
  const [zoneActivityByPlayer, setZoneActivityByPlayer] = useState({});
  const [transientInspectorPreviews, setTransientInspectorPreviews] = useState([]);
  const [transientInspectorPreviewIndex, setTransientInspectorPreviewIndex] = useState(0);
  const [opponentsZoneHostRect, setOpponentsZoneHostRect] = useState(null);
  const workspaceRef = useRef(null);
  const handShellRef = useRef(null);
  const handOpen = useHandOpen();
  useHandShellLift(handShellRef, handOpen);
  const previousStackIdsRef = useRef([]);
  const previousZoneTransitionSnapshotRef = useRef(null);
  const previousCardRectsRef = useRef(new Map());
  const cardVisualSnapshots = useMemo(() => createCardVisualSnapshotCache(), []);
  useEffect(() => () => cardVisualSnapshots.dispose(), [cardVisualSnapshots]);
  const processedRuntimeZoneTransitionIdsRef = useRef(new Set());
  const transitionInspectorRevealTimerRef = useRef(null);
  const castIntentDispatchKeyRef = useRef(null);
  const {
    game,
    state,
    dispatch,
    isSnapshotRendered,
    cancelDecision,
    refresh,
    runWasmInteraction,
    setStatus,
    inspectorDebug,
    multiplayer,
    playerAccentOverrides,
  } = useGame();
  const {
    clearCombatStateArrows,
    clearStackArrows,
    updateCombatStateArrows,
    updateStackArrows,
  } = useCombatArrowControls();
  const { endDrag, markCastIntent, resumeDrag, setCastTargetPreview, startDrag } = useDragActions();
  const dragState = useDragSession();
  const {
    clearPendingPlacement,
    commitPlacementSlot,
    reservePlacement,
    stagePlacement,
  } = usePlacementActions();
  const { clearAnchoredCardPreview, clearHover, hoverCard } = useHoverActions();
  const hoveredObjectId = useHoveredObjectId();
  useGameSounds(state, deckLoadingMode || puzzleSetupMode, dragState?.objectId, hoveredObjectId);
  const { nonDesktopViewport, tabletCompactViewport } = useViewportLayout();
  const handScale = useManabrewHandScale();
  const HAND_PEEK_HEIGHT = Math.round(HAND_PEEK_HEIGHT_DEFAULT * handScale);
  const HAND_COLLAPSED_SHELL_HEIGHT = HAND_PEEK_HEIGHT;
  const showTopDock = !nonDesktopViewport && !tabletCompactViewport;
  const showRematchSideboarding = multiplayer?.rematch?.phase === "sideboarding";

  useEffect(() => {
    const dismissFieldInspectorForHand = () => {
      setSelectedObjectId(null);
      setPinnedInspectorObjectId(null);
      setSuppressFallbackInspector(true);
      clearAnchoredCardPreview();
      clearHover();
    };
    window.addEventListener("ironsmith:hand-inspection", dismissFieldInspectorForHand);
    return () => window.removeEventListener("ironsmith:hand-inspection", dismissFieldInspectorForHand);
  }, [clearAnchoredCardPreview, clearHover]);

  const players = useMemo(() => state?.players || [], [state?.players]);
  const perspective = state?.perspective;
  const me = players.find((p) => p.id === perspective) || players[0];
  const selectedObjectIsValid = objectExistsInState(state, selectedObjectId);
  const decision = state?.decision || null;
  const combatDeclarationActive = decision?.kind === "attackers" || decision?.kind === "blockers";
  const targetHighlightDecision = decision?.kind === "targets" ? decision : dragState?.castIntent?.targetDecision;
  const legalTargetObjectIds = useMemo(() => {
    const ids = new Set();
    if (!targetHighlightDecision || targetHighlightDecision.kind !== "targets") return ids;
    for (const req of targetHighlightDecision.requirements || []) {
      for (const target of req.legal_targets || []) {
        if (target.kind === "object" && target.object != null) {
          ids.add(Number(target.object));
        }
      }
    }
    return ids;
  }, [targetHighlightDecision]);
  const legalTargetPlayerIds = useMemo(() => {
    const ids = new Set();
    if (!targetHighlightDecision || targetHighlightDecision.kind !== "targets") return ids;
    for (const req of targetHighlightDecision.requirements || []) {
      for (const target of req.legal_targets || []) {
        if (target.kind === "player" && target.player != null) {
          ids.add(Number(target.player));
        }
      }
    }
    return ids;
  }, [targetHighlightDecision]);
  const stackTargetPresentation = useMemo(
    () => buildStackTargetPresentation(state, zoneViews, focusedStackObjectId ?? selectedObjectId),
    [focusedStackObjectId, selectedObjectId, state, zoneViews]
  );
  // Hovering a decision option that stands for a card in a pile opens that
  // pile, so the card has something on screen to highlight and to sit beside.
  const hoveredObjectZones = useMemo(
    () => (combatDeclarationActive ? [] : hoveredObjectZoneViews(state, hoveredObjectId, zoneViews)),
    [combatDeclarationActive, hoveredObjectId, state, zoneViews]
  );
  const temporaryZoneViews = useMemo(
    () => (combatDeclarationActive
      ? []
      : Array.from(new Set([
        ...stackTargetPresentation.temporaryZoneViews,
        ...hoveredObjectZones,
      ]))),
    [combatDeclarationActive, hoveredObjectZones, stackTargetPresentation.temporaryZoneViews]
  );
  const effectiveZoneViews = useMemo(() => {
    const merged = new Set(normalizeZoneViews(zoneViews));
    for (const zone of temporaryZoneViews) {
      merged.add(zone);
    }
    return normalizeZoneViews(Array.from(merged));
  }, [temporaryZoneViews, zoneViews]);
  const stackArrowSignature = useMemo(
    () => stackTargetPresentation.arrows.map((arrow) => arrow.key).join("|"),
    [stackTargetPresentation.arrows]
  );
  const hasTransientInspectorPreview = transientInspectorPreviews.length > 0;
  const activeTransientInspectorPreview = hasTransientInspectorPreview
    ? transientInspectorPreviews[Math.min(transientInspectorPreviewIndex, transientInspectorPreviews.length - 1)] || null
    : null;
  const topLeftInspectorHeight = opponentsZoneHostRect
    ? Math.floor(opponentsZoneHostRect.top - TOP_LEFT_INSPECTOR_INSET - TOP_LEFT_INSPECTOR_ZONE_GAP)
    : null;
  const showTopLeftInspectorDock = (
    showTopDock
    && !deckLoadingMode
    && topLeftInspectorHeight != null
    && topLeftInspectorHeight >= TOP_LEFT_INSPECTOR_MIN_HEIGHT
  );
  const showMiddleInspectorDock = (
    !nonDesktopViewport
    && !deckLoadingMode
    && !puzzleSetupMode
    && Boolean(middleTopbar || middleAddCardBar)
  );

  const clearTransientInspectorPreviews = useCallback(() => {
    if (transitionInspectorRevealTimerRef.current) {
      clearTimeout(transitionInspectorRevealTimerRef.current);
      transitionInspectorRevealTimerRef.current = null;
    }
    setTransientInspectorPreviews([]);
    setTransientInspectorPreviewIndex(0);
  }, []);

  const targetingModeActive = Boolean(dragState?.castIntent) || decision?.kind === "targets";
  const previousTargetingModeRef = useRef(false);
  useEffect(() => {
    const wasTargeting = previousTargetingModeRef.current;
    previousTargetingModeRef.current = targetingModeActive;
    if (!targetingModeActive || wasTargeting) return;

    // A regular inspector may be pinned before a cast enters target mode.
    // Clear that ownership at the mode boundary so it cannot reappear when
    // the target decision is submitted.
    queueMicrotask(() => {
      clearTransientInspectorPreviews();
      clearAnchoredCardPreview();
      clearHover();
      setSelectedObjectId(null);
      setPinnedInspectorObjectId(null);
      setFocusedStackObjectId(null);
    });
  }, [clearAnchoredCardPreview, clearHover, clearTransientInspectorPreviews, targetingModeActive]);

  const showTransitionInspectorPreviews = useCallback((previews) => {
    if (!Array.isArray(previews) || previews.length === 0) return;

    setSuppressFallbackInspector(true);
    setTransientInspectorPreviews(previews);
    setTransientInspectorPreviewIndex(0);
    setZoneActivityByPlayer({});

    if (transitionInspectorRevealTimerRef.current) {
      clearTimeout(transitionInspectorRevealTimerRef.current);
      transitionInspectorRevealTimerRef.current = null;
    }

    if (previews.some((preview) => preview?.inspectorShaderReveal === true)) {
      const revealDelayMs = previews.reduce((maxDelay, preview) => (
        preview?.inspectorShaderReveal
          ? Math.max(maxDelay, Number(preview?.inspectorRevealDelayMs) || 0)
          : maxDelay
      ), 0);
      transitionInspectorRevealTimerRef.current = setTimeout(() => {
        transitionInspectorRevealTimerRef.current = null;
        setTransientInspectorPreviews((currentPreviews) => (
          currentPreviews.map((preview) => (
            preview?.inspectorShaderReveal
              ? { ...preview, inspectorShaderReveal: false }
              : preview
          ))
        ));
      }, revealDelayMs + INSPECTOR_SHADER_REVEAL_CONSUME_MS);
    }
  }, []);

  const showPreviousTransientInspectorPreview = useCallback(() => {
    setTransientInspectorPreviewIndex((currentIndex) => {
      const count = transientInspectorPreviews.length;
      if (count <= 1) return currentIndex;
      return (currentIndex - 1 + count) % count;
    });
  }, [transientInspectorPreviews.length]);

  const showNextTransientInspectorPreview = useCallback(() => {
    setTransientInspectorPreviewIndex((currentIndex) => {
      const count = transientInspectorPreviews.length;
      if (count <= 1) return currentIndex;
      return (currentIndex + 1) % count;
    });
  }, [transientInspectorPreviews.length]);

  useEffect(() => {
    if (selectedObjectId == null) return;
    if (selectedObjectIsValid) return;
    const invalidSelection = String(selectedObjectId);
    queueMicrotask(() => {
      setSelectedObjectId((currentSelection) => (
        String(currentSelection) === invalidSelection ? null : currentSelection
      ));
      setPinnedInspectorObjectId((currentPinned) => (
        currentPinned != null && String(currentPinned) === invalidSelection ? null : currentPinned
      ));
    });
  }, [selectedObjectId, selectedObjectIsValid]);

  useEffect(() => {
    const stackObjects = getVisibleStackObjects(state);
    const currentStackIds = stackObjects.flatMap((entry) => stackSelectionKeys(entry));
    const previousStackIds = previousStackIdsRef.current;
    const removedIds = previousStackIds.filter((id) => !currentStackIds.includes(id));

    const selectedStackEntryStillVisible =
      selectedObjectId != null && currentStackIds.includes(String(selectedObjectId));

    if (
      removedIds.length > 0
      && selectedObjectId != null
      && !combatDeclarationActive
      && previousStackIds.includes(String(selectedObjectId))
      && !selectedStackEntryStillVisible
    ) {
      const nextTopId = stackInspectObjectId(stackObjects[0]);
      const selectedSnapshot = String(selectedObjectId);
      queueMicrotask(() => {
        setSelectedObjectId((currentSelection) => {
          if (String(currentSelection) !== selectedSnapshot) return currentSelection;
          return nextTopId != null ? String(nextTopId) : null;
        });
        setPinnedInspectorObjectId(null);
      });
    }

    previousStackIdsRef.current = currentStackIds;
  }, [state, selectedObjectId, combatDeclarationActive]);

  useEffect(() => {
    if (focusedStackObjectId == null) return;
    const visibleStackKeys = new Set(
      getVisibleStackObjects(state).flatMap((entry) => stackSelectionKeys(entry))
    );
    if (visibleStackKeys.has(String(focusedStackObjectId))) return;
    queueMicrotask(() => {
      setFocusedStackObjectId((currentFocused) => (
        String(currentFocused) === String(focusedStackObjectId) ? null : currentFocused
      ));
    });
  }, [focusedStackObjectId, state]);

  useLayoutEffect(() => {
    const currentSnapshot = buildZoneTransitionSnapshot(players, state?.stack_objects || []);
    const previousSnapshot = previousZoneTransitionSnapshotRef.current;
    previousZoneTransitionSnapshotRef.current = currentSnapshot;
    const runtimePreviews = buildRuntimeZoneTransitionPreviews(
      state,
      processedRuntimeZoneTransitionIdsRef.current
    );

    if (deckLoadingMode || puzzleSetupMode || players.length === 0 || !previousSnapshot) {
      for (const preview of runtimePreviews) {
        if (preview.runtimeTransitionId != null) {
          processedRuntimeZoneTransitionIdsRef.current.add(String(preview.runtimeTransitionId));
        }
      }
      return;
    }

    if (Object.keys(previousSnapshot).length !== players.length) {
      for (const preview of runtimePreviews) {
        if (preview.runtimeTransitionId != null) {
          processedRuntimeZoneTransitionIdsRef.current.add(String(preview.runtimeTransitionId));
        }
      }
      return;
    }

    const nextPreviews = [];
    for (const player of players) {
      const playerKey = String(player?.id ?? player?.index ?? "");
      const previousPlayerSnapshot = previousSnapshot[playerKey];
      const currentPlayerSnapshot = currentSnapshot[playerKey];
      if (!previousPlayerSnapshot || !currentPlayerSnapshot) continue;

      nextPreviews.push(...buildZoneTransitionPreviews(
        previousPlayerSnapshot,
        currentPlayerSnapshot,
        playerKey
      ));
    }

    const dedupedDiffPreviews = nextPreviews.filter((preview) =>
      !runtimePreviews.some((runtimePreview) =>
        transitionPreviewMatchesPreview(runtimePreview, preview)
      )
    );
    const orderedRuntimeAndDiffPreviews = [
      ...runtimePreviews,
      ...dedupedDiffPreviews,
    ];
    orderedRuntimeAndDiffPreviews.push(
      ...buildViewedCardsTransitionPreviews(state, orderedRuntimeAndDiffPreviews)
    );

    const consolidatedPreviews = consolidateHiddenOriginTransitionPreviews(
      orderedRuntimeAndDiffPreviews
    );
    const orderedPreviews = orderZoneTransitionPreviews(consolidatedPreviews);
    const animationFrame = resolveGameAnimations({
      previews: orderedPreviews,
      state,
      previousCardRects: previousCardRectsRef.current,
    });

    if (animationFrame.previews.length === 0) {
      return;
    }
    for (const preview of animationFrame.previews) {
      if (preview.runtimeTransitionId != null) {
        processedRuntimeZoneTransitionIdsRef.current.add(String(preview.runtimeTransitionId));
      }
    }

    const visualEffects = animationFrame.visualEffects.map((effect) => {
      const accent = getPlayerAccent(players, effect.playerKey, perspective, playerAccentOverrides);
      return {
        ...effect,
        accentColor: accent?.hex || null,
        accentRgb: accent?.rgb || null,
      };
    });

    if (visualEffects.length > 0) {
      window.dispatchEvent(
        new CustomEvent("ironsmith:zone-move-effects", {
          detail: { effects: visualEffects },
        })
      );
    }

    queueMicrotask(() => {
      startTransition(() => {
        showTransitionInspectorPreviews(animationFrame.previews.filter((preview) =>
          !["graveyard", "exile"].includes(preview.toZone)
        ));
      });
    });
  }, [
    deckLoadingMode,
    players,
    playerAccentOverrides,
    perspective,
    puzzleSetupMode,
    showTransitionInspectorPreviews,
    state,
  ]);

  const visibleCardRectFrameRef = useRef(null);
  const refreshVisibleCardRects = useCallback(() => {
    if (visibleCardRectFrameRef.current != null) return;
    // Child rows can fit repeatedly during the same commit. Read geometry once
    // after those writes, retaining the previous visible frame for transitions.
    visibleCardRectFrameRef.current = window.requestAnimationFrame(() => {
      visibleCardRectFrameRef.current = null;
      previousCardRectsRef.current = collectVisibleCardRects(cardVisualSnapshots);
    });
  }, [cardVisualSnapshots]);

  useLayoutEffect(refreshVisibleCardRects);

  useLayoutEffect(() => {
    window.addEventListener("ironsmith:battlefield-layout-fitted", refreshVisibleCardRects);
    return () => {
      window.removeEventListener("ironsmith:battlefield-layout-fitted", refreshVisibleCardRects);
      if (visibleCardRectFrameRef.current != null) {
        window.cancelAnimationFrame(visibleCardRectFrameRef.current);
        visibleCardRectFrameRef.current = null;
      }
    };
  }, [refreshVisibleCardRects]);

  useEffect(() => {
    if (!combatDeclarationActive) return;
    queueMicrotask(() => {
      clearTransientInspectorPreviews();
      setFocusedStackObjectId(null);
      setSelectedObjectId(null);
      setPinnedInspectorObjectId(null);
    });
  }, [clearTransientInspectorPreviews, combatDeclarationActive]);

  // Every seat keeps seeing who attacks what and who blocks whom until the
  // engine clears its combat state at end of combat.
  const objectControllerById = useMemo(() => buildObjectControllerById(state), [state]);
  const combatStateArrows = useMemo(
    () => buildCombatStateArrows(state?.combat, objectControllerById),
    [objectControllerById, state?.combat]
  );
  useEffect(() => {
    if (combatStateArrows.length === 0) {
      clearCombatStateArrows();
      return;
    }
    updateCombatStateArrows(combatStateArrows);
  }, [clearCombatStateArrows, combatStateArrows, updateCombatStateArrows]);
  useEffect(() => clearCombatStateArrows, [clearCombatStateArrows]);

  useEffect(() => {
    if (combatDeclarationActive || stackTargetPresentation.arrows.length === 0) {
      clearStackArrows();
      return undefined;
    }

    let firstFrameId = 0;
    let secondFrameId = 0;
    firstFrameId = window.requestAnimationFrame(() => {
      secondFrameId = window.requestAnimationFrame(() => {
        updateStackArrows(stackTargetPresentation.arrows);
      });
    });

    return () => {
      if (firstFrameId) window.cancelAnimationFrame(firstFrameId);
      if (secondFrameId) window.cancelAnimationFrame(secondFrameId);
    };
  }, [
    clearStackArrows,
    combatDeclarationActive,
    effectiveZoneViews,
    stackArrowSignature,
    stackTargetPresentation.arrows,
    updateStackArrows,
  ]);

  useEffect(() => () => {
    if (transitionInspectorRevealTimerRef.current) {
      clearTimeout(transitionInspectorRevealTimerRef.current);
      transitionInspectorRevealTimerRef.current = null;
    }
  }, []);

  useLayoutEffect(() => {
    const root = workspaceRef.current;
    if (!root || deckLoadingMode || nonDesktopViewport) return undefined;

    let rafId = null;
    let resizeObserver = null;

    const measureDockTop = () => {
      const opponentsEl = root.querySelector("[data-opponents-zones]");
      if (!opponentsEl) {
        setOpponentsZoneHostRect(null);
        return;
      }

      const opponentsRect = opponentsEl.getBoundingClientRect();
      const nextOpponentsRect = {
        top: Math.round(opponentsRect.top),
        height: Math.round(opponentsRect.height),
      };
      setOpponentsZoneHostRect((currentRect) => (
        currentRect == null
        || currentRect.top !== nextOpponentsRect.top
        || currentRect.height !== nextOpponentsRect.height
          ? nextOpponentsRect
          : currentRect
      ));
    };

    const scheduleMeasure = () => {
      if (rafId != null) cancelAnimationFrame(rafId);
      rafId = requestAnimationFrame(() => {
        rafId = null;
        measureDockTop();
      });
    };

    scheduleMeasure();

    resizeObserver = new ResizeObserver(scheduleMeasure);
    resizeObserver.observe(root);
    const tableEl = root.querySelector("[data-drop-zone]");
    const opponentsEl = root.querySelector("[data-opponents-zones]");
    if (tableEl) resizeObserver.observe(tableEl);
    if (opponentsEl) resizeObserver.observe(opponentsEl);
    window.addEventListener("resize", scheduleMeasure);

    return () => {
      if (rafId != null) cancelAnimationFrame(rafId);
      resizeObserver?.disconnect();
      window.removeEventListener("resize", scheduleMeasure);
    };
  }, [deckLoadingMode, effectiveZoneViews, nonDesktopViewport, players.length]);

  const handleInspectObject = useCallback(
    async (objectId, options = null) => {
      if (combatDeclarationActive) return;
      // A detail request only ever opens the inspector. It is never consumed
      // as a choice, so a stack entry stays readable while a decision is
      // holding on to the click.
      const detailOnly = options?.detailOnly === true;
      if (!detailOnly && decision?.kind === "targets") {
        // Target clicks are choices, never inspector requests. Clear any
        // regular-mode frame before dispatching a legal choice, and consume
        // illegal target-card clicks so they cannot pin an anchored frame.
        clearTransientInspectorPreviews();
        clearAnchoredCardPreview();
        clearHover();
        setSelectedObjectId(null);
        setPinnedInspectorObjectId(null);
        setFocusedStackObjectId(null);
        // A stack tile is targeted by the spell it stands for, never by the
        // permanent an ability on the stack came from.
        const targetObjectId = options?.source === "stack"
          ? (stackEntryTargetObjectIds(options?.stackEntry)[0] ?? null)
          : objectId;
        if (
          samePlayerId(decision.player, state?.perspective)
          && targetObjectId != null
          && legalTargetObjectIds.has(Number(targetObjectId))
        ) {
          window.dispatchEvent(
            new CustomEvent("ironsmith:target-choice", {
              detail: { target: { kind: "object", object: Number(targetObjectId) } },
            })
          );
        }
        return;
      }
      // An option that names an object can be taken by clicking the object
      // itself: the creature to sacrifice, the cards to put back on a mulligan.
      // Routed through the same event the option row uses, so single-select
      // submits and multi-select toggles exactly as they do from the list.
      if (
        !detailOnly
        && decision?.kind === "select_options"
        && samePlayerId(decision.player, state?.perspective)
      ) {
        // Check the whole merged permanent together: different members may
        // refer to different modes, so a first-match shortcut is ambiguous.
        const clickedIds = Array.isArray(options?.candidateObjectIds) && options.candidateObjectIds.length > 0
          ? options.candidateObjectIds
          : [objectId];
        const option = optionForClickedObjects(decision, clickedIds);
        if (option) {
          window.dispatchEvent(
            new CustomEvent("ironsmith:select-option-choice", {
              detail: { optionIndex: option.index },
            })
          );
          return;
        }
      }
      if (
        !detailOnly
        && decision?.kind === "select_objects"
        && samePlayerId(decision.player, state?.perspective)
      ) {
        const candidateIds = Array.isArray(options?.candidateObjectIds) && options.candidateObjectIds.length > 0
          ? options.candidateObjectIds
          : [objectId];
        const matchedCandidate = (decision.candidates || []).find((candidate) =>
          candidate?.legal !== false
          && candidateIds.some((candidateId) => String(candidate?.id) === String(candidateId))
        );
        if (matchedCandidate) {
          // A click on a card only ever chooses it; the check badge on the
          // card is what gives it back.
          requestObjectSelection(matchedCandidate.id, "add");
          return;
        }
      }
      if (
        options?.source === "hand"
        && objectId != null
        && selectedObjectId != null
        && String(selectedObjectId) === String(objectId)
      ) {
        clearTransientInspectorPreviews();
        clearAnchoredCardPreview();
        clearHover();
        setSelectedObjectId(null);
        setPinnedInspectorObjectId(null);
        setFocusedStackObjectId(null);
        setSuppressFallbackInspector(true);
        return;
      }
      const stackEntry = options?.source === "stack" ? options?.stackEntry : null;
      if (
        stackEntry
        && !detailOnly
        && state?.duel_ai_seat == null
        && !multiplayer.matchStarted
        && game
        && Number.isFinite(Number(stackEntry.controller))
        && Number(stackEntry.controller) !== Number(state?.perspective)
      ) {
        const nextPerspective = Number(stackEntry.controller);
        const perspectiveChanged = await runWasmInteraction(async () => {
          try {
            await game.setPerspective(nextPerspective);
            await refresh(`Viewing as player ${nextPerspective}`);
            return true;
          } catch (err) {
            setStatus(`Change player failed: ${err}`, true);
            return false;
          }
        });
        if (!perspectiveChanged) {
          return;
        }
      }
      clearTransientInspectorPreviews();
      clearAnchoredCardPreview();
      if (stackEntry) {
        const stackObjectId = stackEntry.id != null ? String(stackEntry.id) : null;
        const inspectorObjectId = stackInspectObjectId(stackEntry);
        clearHover();
        setSelectedObjectId(inspectorObjectId != null ? String(inspectorObjectId) : null);
        // Anchor beside the clicked stack tile while the inspector resolves
        // inspect_object_id to the originating spell or ability card.
        setPinnedInspectorObjectId(stackObjectId);
        setSuppressFallbackInspector(false);
        setFocusedStackObjectId(stackObjectId);
        return;
      }
      setSelectedObjectId(objectId);
      setFocusedStackObjectId(null);
      setPinnedInspectorObjectId(objectId == null ? null : String(objectId));
      setSuppressFallbackInspector(false);
      if (objectId != null) hoverCard(objectId);
    },
    [
      combatDeclarationActive,
      clearHover,
      clearAnchoredCardPreview,
      decision,
      game,
      hoverCard,
      legalTargetObjectIds,
      multiplayer.matchStarted,
      refresh,
      runWasmInteraction,
      selectedObjectId,
      setStatus,
      state?.perspective,
      state?.duel_ai_seat,
      clearTransientInspectorPreviews,
    ]
  );

  const handleFocusStackObject = useCallback((stackEntry) => {
    const stackObjectId = stackEntry?.id;
    if (stackObjectId == null) return;
    clearTransientInspectorPreviews();
    clearHover();
    setSelectedObjectId(null);
    setPinnedInspectorObjectId(null);
    setSuppressFallbackInspector(false);
    setFocusedStackObjectId((currentFocused) => (
      String(currentFocused) === String(stackObjectId)
        ? null
        : String(stackObjectId)
    ));
  }, [clearHover, clearTransientInspectorPreviews]);

  const mobileZoneHeaderControls = null;

  const handleNoticeCopy = useCallback(
    async (copyTarget) => {
      if (!copyTarget?.copyText) return;
      const copied = await copyTextToClipboard(copyTarget.copyText);
      if (copied) {
        setStatus(copyTarget.copyStatusMessage || "Copied to clipboard");
      } else {
        setStatus("Could not copy to clipboard", true);
      }
    },
    [setStatus]
  );

  const triggerPriorityCardAction = useCallback((requestedAction, card = null, placementSlot = null) => {
    const currentDecision = state?.decision || null;
    if (currentDecision?.kind !== "priority") return false;
    const liveAction = (currentDecision.actions || []).find((action) => (
      requestedAction?.action_ref
        ? sameActionRef(requestedAction.action_ref, action?.action_ref)
        : Number(action?.index) === Number(requestedAction?.index)
    ));
    if (!liveAction) return false;

    let finishRelease;
    if (
      card
      && (liveAction.kind === "cast_spell" || liveAction.kind === "play_land")
    ) {
      if (!castMayNeedTargets(liveAction)) {
        finishRelease = settleHeldCard(card.id, liveAction.kind === "play_land" && graphicsQuality !== "off");
      }
      if (placementSlot && !placementSlot.automatic) commitPlacementSlot(card, placementSlot);
    }

    if (liveAction.kind === "untap_land") {
      cancelDecision();
    } else {
      const submitted = dispatch(
        { type: "priority_action", action_index: liveAction.index, action_ref: liveAction.action_ref },
        liveAction.label,
        // A lone provisional action is a request to cast the card, not an
        // explicit choice to pay its normal cost. Let the engine offer any
        // methods discovered after this gesture began.
        { castingAction: requestedAction?.casting_method_chosen ? liveAction : null }
      );
      if (card && placementSlot) reservePlacement(card, liveAction, placementSlot, submitted);
      if (finishRelease) Promise.resolve(submitted).then(() => finishRelease(isSnapshotRendered), () => finishRelease());
    }
    clearPendingPlacement();
    return true;
  }, [cancelDecision, clearPendingPlacement, commitPlacementSlot, dispatch, graphicsQuality, isSnapshotRendered, reservePlacement, state?.decision]);

  useEffect(() => {
    if (!dragState) {
      castIntentDispatchKeyRef.current = null;
      return undefined;
    }

    const beginIntentIfOutsideHand = (event) => {
      if (dragState.castIntent || !shouldBeginTargetCastIntent(dragState.actions)) return;
      if (!pointIsOutsideRect(
        dragState.sourceContainerRect,
        event?.clientX ?? dragState.currentX,
        event?.clientY ?? dragState.currentY,
      )) return;

      const action = dragState.actions[0];
      const dispatchKey = `${dragState.objectId}:${dragState.startX}:${dragState.startY}`;
      if (castIntentDispatchKeyRef.current === dispatchKey) return;
      castIntentDispatchKeyRef.current = dispatchKey;
      const sourcePoint = castIntentSourcePoint({ ...dragState,
        currentX: event?.clientX ?? dragState.currentX,
        currentY: event?.clientY ?? dragState.currentY,
      });
      markCastIntent(sourcePoint);
      // A unique cast can enter the engine's targeting decision immediately.
      // When several payment/cast paths exist, keep this as a provisional
      // target gesture until the player chooses one at the release point.
      if (dragState.actions.length === 1) {
        triggerPriorityCardAction(action, dragState.card, null);
      }
    };

    const frameId = requestAnimationFrame(beginIntentIfOutsideHand);
    document.addEventListener("pointermove", beginIntentIfOutsideHand, { passive: true });
    return () => {
      cancelAnimationFrame(frameId);
      document.removeEventListener("pointermove", beginIntentIfOutsideHand);
    };
  }, [
    dragState,
    markCastIntent,
    triggerPriorityCardAction,
  ]);

  const previewObjectId = dragState?.objectId;
  const previewActions = dragState?.actions;
  const previewCastIntent = dragState?.castIntent;
  useEffect(() => {
    if (!previewCastIntent || previewActions.length < 2 || previewCastIntent.targetDecision) return;
    let cancelled = false;
    game.previewCastTargets(previewActions, state?.perspective ?? 0).then((targetDecision) => {
      if (!cancelled) setCastTargetPreview(previewObjectId, previewCastIntent.startedAt, targetDecision);
    }).catch((error) => {
      if (!cancelled) setStatus(`Target preview failed: ${error?.message || error}`, true);
    });
    return () => { cancelled = true; };
  }, [game, previewCastIntent, previewObjectId, previewActions, state?.perspective, setCastTargetPreview, setStatus]);

  const requestHandCardAction = useCallback(({
    objectId,
    cardName,
    card,
    actions,
    anchorRect,
    placementSlot = null,
    glowKind = null,
    keyboard = false,
  }) => {
    const currentDecision = state?.decision || null;
    if (currentDecision?.kind !== "priority") return false;
    const liveActions = (currentDecision.actions || []).filter((live) =>
      (actions || []).some((held) => (
        Number(held?.index) === Number(live?.index)
        || sameActionRef(held?.action_ref, live?.action_ref)
      ))
    );
    if (liveActions.length === 0) return false;
    if (liveActions.length === 1) {
      return triggerPriorityCardAction(liveActions[0], card, placementSlot);
    }
    if (placementSlot && card) {
      stagePlacement(card, liveActions, placementSlot);
    } else {
      clearPendingPlacement();
    }
    setHandActionMenu({
      objectId,
      cardName,
      card,
      actions: liveActions,
      anchorRect: placementSlot?.anchorRect || anchorRect,
      placementSlot,
      glowKind,
      keyboard,
    });
    return true;
  }, [clearPendingPlacement, stagePlacement, state?.decision, triggerPriorityCardAction]);


  // A key press on a selected hand card has aimed at nothing yet. Casting it
  // here rather than at a release point means a single way to play it goes
  // straight to the engine — and on to payment, or to the targeting arrow that
  // already follows the mouse — while several ways open the picker first.
  useEffect(() => {
    const onKeyboardCast = (event) => {
      const detail = event?.detail;
      if (!detail?.actions?.length) return;
      requestHandCardAction({ ...detail, keyboard: true });
    };
    window.addEventListener(HAND_KEYBOARD_CAST_EVENT, onKeyboardCast);
    return () => window.removeEventListener(HAND_KEYBOARD_CAST_EVENT, onKeyboardCast);
  }, [requestHandCardAction]);

  useEffect(() => {
    if (!pendingCastTargetDrop) return;
    if (decision == null) return;
    if (decision.kind === "priority") {
      if (!pendingCastTargetDrop.sawIntermediateDecision) return;
      const clearFrameId = requestAnimationFrame(() => {
        setPendingCastTargetDrop(null);
      });
      return () => cancelAnimationFrame(clearFrameId);
    }
    const frameId = requestAnimationFrame(() => {
      // Payment and additional-cost decisions can sit between declaring the
      // cast and choosing targets. Keep the remembered release target through
      // those steps, but note that returning to priority means the cast was
      // cancelled and the gesture should be discarded.
      if (decision.kind !== "targets") {
        setPendingCastTargetDrop((current) => (
          current && !current.sawIntermediateDecision
            ? { ...current, sawIntermediateDecision: true }
            : current
        ));
        return;
      }
      if (!samePlayerId(decision.player, state?.perspective)) {
        setPendingCastTargetDrop(null);
        return;
      }

      if (pendingCastTargetDrop.candidate?.kind === "zone") {
        setPendingCastTargetDrop(null);
        if (zoneHasLegalTargets(state, decision, pendingCastTargetDrop.candidate)) {
          window.dispatchEvent(new CustomEvent("ironsmith:open-target-zone", {
            detail: pendingCastTargetDrop.candidate,
          }));
        }
        return;
      }

      const currentCandidate = dropTargetCandidateAtPoint(
        pendingCastTargetDrop.x,
        pendingCastTargetDrop.y,
      );
      const target = legalTargetForDropCandidates(decision, [
        pendingCastTargetDrop.candidate,
        currentCandidate,
      ]);
      setPendingCastTargetDrop(null);
      // The release looked like a target when it happened but is not one now
      // that the engine has asked. Leave the decision open to be aimed again
      // rather than throwing the cast away.
      if (!target) return;

      window.dispatchEvent(new CustomEvent("ironsmith:target-choice", {
        detail: {
          target,
          submitIfComplete: true,
          fromHandDrag: true,
          point: { x: pendingCastTargetDrop.x, y: pendingCastTargetDrop.y },
        },
      }));
    });
    return () => cancelAnimationFrame(frameId);
  }, [decision, pendingCastTargetDrop, state]);

  // Handle drag drop — if user drops on the battlefield area, dispatch the action
  useEffect(() => {
    const onPointerUp = (e) => {
      const placementSlot = activeBattlefieldPlacementSlot();
      const ds = endDrag();
      if (!ds || !ds.actions || ds.actions.length === 0) return;
      // The card stack launches the spell's comet from here.
      noteCastRelease(ds.cardName, e.clientX, e.clientY);
      const el = document.elementFromPoint(e.clientX, e.clientY);
      if (ds.castIntent) {
        if (ds.actions.length === 1 && (decision?.kind === "targets" || decision?.kind === "priority")) {
          setHandAim({
            decision,
            objectId: ds.objectId,
            stableId: ds.card?.stable_id ?? ds.objectId,
            sourcePoint: ds.castIntent.sourcePoint,
            motion: createFrameStore(),
            point: { x: e.clientX, y: e.clientY },
          });
        }
        const candidate = dropTargetCandidateAtPoint(e.clientX, e.clientY);
        const targetDecision = state?.decision?.kind === "targets"
          ? state.decision
          : ds.castIntent.targetDecision;
        const optionalTargets = targetDecisionAllowsNoTargets(targetDecision);
        const missedTarget = !optionalTargets && (!candidate || (targetDecision?.kind === "targets"
          && !legalTargetForDropCandidates(targetDecision, [candidate])
          && !zoneHasLegalTargets(state, targetDecision, candidate)));
        clearHover();
        // Letting go over dead space is not a decision to cancel. The cast
        // stays where it is and its targeting arrow goes back to following the
        // mouse, so the player can keep aiming; only a deliberate click on
        // dead space cancels it. A provisional gesture — several ways to cast
        // the card — has started nothing in the engine, so it just ends.
        if (missedTarget) {
          setPendingCastTargetDrop(null);
          // With one way to cast it the spell is already on the stack, so the
          // decision's own arrow takes over the aiming. With several, nothing
          // has entered the engine yet and there would be nothing to aim at,
          // so the gesture keeps going without the button until a click picks
          // a target or a second release over dead space lets it go.
          if (ds.actions.length > 1 && !ds.held) resumeDrag(ds);
          return;
        }
        const pendingTargetDrop = {
          candidate,
          x: e.clientX,
          y: e.clientY,
          sourceObjectId: ds.objectId,
        };
        setPendingCastTargetDrop(pendingTargetDrop);
        if (ds.actions.length > 1) {
          requestHandCardAction({
            objectId: ds.objectId,
            cardName: ds.cardName,
            card: ds.card,
            actions: ds.actions,
            anchorRect: {
              left: e.clientX,
              top: e.clientY,
              right: e.clientX,
              bottom: e.clientY,
              width: 0,
              height: 0,
            },
          });
        }
        return;
      }
      const currentDecision = state?.decision || null;
      if (currentDecision?.kind !== "priority") {
        return;
      }

      // Check if dropped over the table area (anywhere above the hand). On
      // mobile the whole scene carries [data-drop-zone], so only the explicit
      // mobile drop targets count there — otherwise a small drag that starts
      // and ends inside the hand fan would play the card.
      const isOverTable = !nonDesktopViewport && !!el?.closest("[data-drop-zone]");

      let isOverMobileSelfZoneDropTarget = false;
      if (nonDesktopViewport) {
        const dropTargets = Array.from(
          document.querySelectorAll("[data-mobile-hand-drop-target]")
        );
        const previewRect = getMobileDragPreviewRect(ds);
        isOverMobileSelfZoneDropTarget = dropTargets.some((target) => {
          const rect = target.getBoundingClientRect();
          return (
            rectContainsPoint(rect, e.clientX, e.clientY, 8)
            || rectIntersectsRect(previewRect, rect, 8)
          );
        });
      }

      if (!isOverTable && !isOverMobileSelfZoneDropTarget) return;

      window.dispatchEvent(new CustomEvent("ironsmith:hand-card-dropped"));

      const currentActionIndices = new Set(
        (currentDecision.actions || []).map((action) => Number(action?.index))
      );

      if (ds.actions.length === 1) {
        const onlyAction = ds.actions[0];
        if (!currentActionIndices.has(Number(onlyAction?.index))) {
          return;
        }
        const dx = Number(ds.currentX) - Number(ds.startX);
        const dy = Number(ds.currentY) - Number(ds.startY);
        if (!Number.isFinite(dx) || !Number.isFinite(dy) || ((dx * dx) + (dy * dy)) < SINGLE_ACTION_AUTO_DROP_MIN_DISTANCE_SQ) {
          return;
        }
        if (!castMayNeedTargets(onlyAction)) window.__castParticles?.(e.clientX, e.clientY, ds.glowKind || "spell");
        triggerPriorityCardAction(onlyAction, ds.card, placementSlot);
        return;
      }

      // Multiple possible actions use the same small action-only picker as a
      // hand click. The card itself remains the readable full-card surface.
      if (nonDesktopViewport) {
        const liveActions = (currentDecision.actions || []).filter((live) =>
          ds.actions.some((held) => sameActionRef(held?.action_ref, live?.action_ref))
        );
        if (liveActions.length === 0) {
          return;
        }
        if (liveActions.length === 1) {
          if (!castMayNeedTargets(liveActions[0])) window.__castParticles?.(e.clientX, e.clientY, ds.glowKind || "spell");
          triggerPriorityCardAction(liveActions[0], ds.card, placementSlot);
          clearHover();
          return;
        }
        window.dispatchEvent(new CustomEvent("ironsmith:mobile-card-actions", {
          detail: {
            objectId: ds.objectId,
            cardName: ds.cardName,
            actions: liveActions,
            anchorRect: {
              left: e.clientX,
              top: e.clientY,
              right: e.clientX,
              bottom: e.clientY,
              width: 0,
              height: 0,
            },
          },
        }));
        clearHover();
        return;
      }
      requestHandCardAction({
        objectId: ds.objectId,
        cardName: ds.cardName,
        card: ds.card,
        actions: ds.actions,
        anchorRect: {
          left: e.clientX,
          top: e.clientY,
          right: e.clientX,
          bottom: e.clientY,
          width: 0,
          height: 0,
        },
        placementSlot,
      });
      clearHover();
    };

    const onPointerCancel = () => {
      endDrag();
      setPendingCastTargetDrop(null);
    };

    const onWindowBlur = () => {
      endDrag();
      setPendingCastTargetDrop(null);
    };

    document.addEventListener("pointerup", onPointerUp);
    document.addEventListener("pointercancel", onPointerCancel);
    window.addEventListener("blur", onWindowBlur);
    return () => {
      document.removeEventListener("pointerup", onPointerUp);
      document.removeEventListener("pointercancel", onPointerCancel);
      window.removeEventListener("blur", onWindowBlur);
    };
  }, [
    clearHover,
    decision,
    endDrag,
    setHandAim,
    nonDesktopViewport,
    requestHandCardAction,
    resumeDrag,
    state,
    triggerPriorityCardAction,
  ]);

  useEffect(() => {
    const onDeadZonePointerDown = (event) => {
      if (event.button !== 0) return;
      const target = event.target;
      if (!(target instanceof Element)) return;
      if (target.closest("[data-object-id]")) return;
      if (target.closest(".zone-viewer")) return;
      if (target.closest("[data-card-inspector], .ironsmith-inspector-shell")) return;
      if (target.closest("button, input, label, a, [role='button']")) return;

      clearTransientInspectorPreviews();
      setFocusedStackObjectId(null);
      setSelectedObjectId(null);
      setPinnedInspectorObjectId(null);
      setSuppressFallbackInspector(true);
      clearAnchoredCardPreview();
      clearHover();
    };

    document.addEventListener("pointerdown", onDeadZonePointerDown, true);
    return () => {
      document.removeEventListener("pointerdown", onDeadZonePointerDown, true);
    };
  }, [
    clearHover,
    clearAnchoredCardPreview,
    clearTransientInspectorPreviews,
  ]);

  const cardStackMode = useCardStackMode();
  const castDragName = dragState?.cardName ?? null;
  useEffect(() => {
    noteCastDrag(castDragName);
  }, [castDragName]);

  const closeFloatingCardPreview = useCallback(() => {
    setSelectedObjectId(null);
    setPinnedInspectorObjectId(null);
    setSuppressFallbackInspector(true);
    clearAnchoredCardPreview();
    clearHover();
  }, [clearAnchoredCardPreview, clearHover]);

  return (
    <section
      ref={workspaceRef}
      className="relative min-h-0 h-full w-full min-w-0 overflow-visible"
      data-workspace-shell
      data-action-lighting={graphicsQuality === "high" && !deckLoadingMode && !puzzleSetupMode && !showRematchSideboarding ? "on" : undefined}
      style={{ "--hand-peek-height": `${HAND_PEEK_HEIGHT}px` }}
    >
      {battlefieldAppearance.compactCards && !deckLoadingMode && !puzzleSetupMode && !showRematchSideboarding && (
        <ForgeBoard state={state} playerAccentOverrides={playerAccentOverrides} interactionLocked={Boolean(dragState || state?.decision?.kind === "targets")} />
      )}
      {cardStackMode && !deckLoadingMode && !puzzleSetupMode && !showRematchSideboarding && (
        <CardStackPile
          selectedObjectId={selectedObjectId}
          focusedStackObjectId={focusedStackObjectId}
          onInspectObject={handleInspectObject}
        />
      )}
      <DragOverlay />
      {handActionMenu?.anchorRect && (
        <ActionPopover
          anchorRect={handActionMenu.anchorRect}
          actions={handActionMenu.actions}
          collapseEquivalentActions={false}
          focusOnOpen={Boolean(handActionMenu.keyboard)}
          numberHotkeys
          ariaLabel={handActionMenu.keyboard
            ? ui("Ways to play {0}", { 0: handActionMenu.cardName || ui("this card") })
            : null}
          onAction={(action) => {
            const chosenAction = { ...action, casting_method_chosen: true };
            const plan = handActionMenu.keyboard && !handActionMenu.placementSlot
              ? handKeyboardCastPlan({ actions: [action], card: handActionMenu.card })
              : null;
            setHandActionMenu(null);
            if (handKeyboardCastNeedsPointer(plan)) {
              // The chosen way to play it is a permanent: hand the slot back to
              // the mouse exactly as a single-option permanent does.
              startDrag(...keyboardPlacementDragArgs({
                card: handActionMenu.card,
                actions: [chosenAction],
                glowKind: handActionMenu.glowKind,
                rect: handActionMenu.anchorRect,
              }));
              return;
            }
            triggerPriorityCardAction(
              chosenAction,
              handActionMenu.card,
              handActionMenu.placementSlot
            );
          }}
          onClose={() => {
            setHandActionMenu(null);
            clearPendingPlacement();
            setPendingCastTargetDrop(null);
          }}
          variant="game"
        />
      )}
      {!showRematchSideboarding && (
        <FloatingCardPreview
          automaticOnly={nonDesktopViewport}
          disabled={deckLoadingMode || puzzleSetupMode}
          pinnedObjectId={pinnedInspectorObjectId}
          onRequestClose={closeFloatingCardPreview}
          excludedObjectIds={[focusedStackObjectId]}
        />
      )}
      <CastParticles />
      <ZoneMoveEffects />
      <GameEffectAnimations suspended={deckLoadingMode || puzzleSetupMode} stackPile={cardStackMode && !showRematchSideboarding} />
      <ArrowOverlay />
      {notices.length > 0 && (
        <div className="absolute top-2 right-2 z-[120] flex max-w-[min(460px,clamp(52vw,58vw,65vw))] flex-col gap-2">
          {notices.map((notice) => {
            const toneClasses = notice.tone === "success"
              ? "workspace-notice workspace-notice--success"
              : notice.tone === "error"
                ? "workspace-notice workspace-notice--error"
                : notice.tone === "warning"
                  ? "workspace-notice workspace-notice--warning"
                : "workspace-notice workspace-notice--info";
            const actions = Array.isArray(notice.actions)
              ? notice.actions.filter((action) => action?.copyText)
              : [];
            const clickable = Boolean(notice.copyText) && actions.length === 0;
            return (
              <div
                key={notice.id}
                className={`relative overflow-hidden border shadow-[0_10px_26px_rgba(0,0,0,0.45)] ${toneClasses}`}
              >
                {clickable ? (
                  <button
                    type="button"
                    className="workspace-notice-body w-full px-3 py-2 pr-9 text-left transition-colors"
                    onClick={() => handleNoticeCopy(notice)}
                    title={ui("Click to copy")}
                  >
                    <div className="workspace-notice-title text-[13px] font-bold uppercase tracking-wide">
                      {ui(notice.title)}
                    </div>
                    {notice.body ? (
                      <div className="workspace-notice-text mt-1 text-[13px] font-semibold leading-tight">
                        {ui(notice.body)}
                      </div>
                    ) : null}
                  </button>
                ) : (
                  <div className="workspace-notice-body px-3 py-2 pr-9 text-left">
                    <div className="workspace-notice-title text-[13px] font-bold uppercase tracking-wide">
                      {ui(notice.title)}
                    </div>
                    {notice.body ? (
                      <div className="workspace-notice-text mt-1 text-[13px] font-semibold leading-tight">
                        {ui(notice.body)}
                      </div>
                    ) : null}
                  </div>
                )}
                {actions.length > 0 ? (
                  <div className="flex gap-2 overflow-x-auto px-3 pb-3 pr-9">
                    {actions.map((action, index) => (
                      <button
                        key={`${notice.id}:${action.label}:${index}`}
                        type="button"
                        className="workspace-notice-action shrink-0 border px-2.5 py-1 text-[11px] font-bold uppercase tracking-wide transition-colors"
                        onClick={() => handleNoticeCopy(action)}
                        title={ui(action.label)}
                      >
                        {ui(action.label)}
                      </button>
                    ))}
                  </div>
                ) : null}
                <button
                  type="button"
                  className="workspace-notice-dismiss absolute right-1.5 top-1.5 px-1 text-[12px] font-bold text-current opacity-80 transition-opacity hover:opacity-100"
                  onClick={() => onDismissNotice?.(notice.id)}
                  aria-label={ui("Dismiss {0}", { 0: notice.title })}
                >
                  x
                </button>
              </div>
            );
          })}
        </div>
      )}
      <div className="workspace-table-stage min-h-0 h-full overflow-visible">
        {showRematchSideboarding ? (
          <RematchDeckView />
        ) : (
          <TableCore
            onChangePerspective={onChangePerspective}
            selectedObjectId={selectedObjectId}
            onInspect={handleInspectObject}
            focusedStackObjectId={focusedStackObjectId}
            onFocusStackObject={handleFocusStackObject}
            zoneViews={effectiveZoneViews}
            setZoneViews={setZoneViews}
            zoneActivityByPlayer={zoneActivityByPlayer}
            deckLoadingMode={deckLoadingMode}
            puzzleSetupMode={puzzleSetupMode}
            onLoadDecks={onLoadDecks}
            onTestDecks={onTestDecks}
            onCancelDeckLoading={onCancelDeckLoading}
            onLoadPuzzle={onLoadPuzzle}
            onCancelPuzzleSetup={onCancelPuzzleSetup}
            legalTargetPlayerIds={legalTargetPlayerIds}
            legalTargetObjectIds={legalTargetObjectIds}
            myZoneHeaderControls={mobileZoneHeaderControls}
            mobileOpponentIndex={mobileOpponentIndex}
            setMobileOpponentIndex={setMobileOpponentIndex}
            mobileViewMode={mobileViewMode}
            setMobileViewMode={setMobileViewMode}
            middleUtilityControls={middleUtilityControls}
            middleTopbar={middleTopbar}
            middleAddCardBar={middleAddCardBar}
            zoneActionControls={zoneActionControls}
            middleInspectorDock={null}
          />
        )}
      </div>
      {!showRematchSideboarding && !showMiddleInspectorDock && showTopLeftInspectorDock && (
        <div
          className="pointer-events-none fixed left-[6px] top-[6px] z-[70] flex items-start justify-start overflow-visible"
          style={{
            width: "min(360px, 32vw)",
            height: `${topLeftInspectorHeight}px`,
          }}
          data-inspector-dock="top"
        >
          <div className="pointer-events-none relative flex h-full w-full items-start justify-start overflow-visible">
            <RightRail
              pinnedObjectId={pinnedInspectorObjectId}
              selectedObjectId={selectedObjectId}
              transientInspectorPreview={activeTransientInspectorPreview}
              transientInspectorPreviewIndex={transientInspectorPreviewIndex}
              transientInspectorPreviewCount={transientInspectorPreviews.length}
              onShowPreviousTransientInspectorPreview={showPreviousTransientInspectorPreview}
              onShowNextTransientInspectorPreview={showNextTransientInspectorPreview}
              suppressFallback={suppressFallbackInspector}
              inline
              inlineDockPlacement="top"
              inlineExpandedSide="left"
              inlineExpandedAnchor="top"
              inlineFillWidth
              allowTopInlinePlacement
              allowHoverFallback={false}
            />
          </div>
        </div>
      )}
      {!showRematchSideboarding && !deckLoadingMode && !nonDesktopViewport && !puzzleSetupMode && (
        <div
          className="pointer-events-none fixed inset-x-0 bottom-2 z-30 flex items-end gap-1.5 overflow-visible px-2"
          style={{ height: `${HAND_PEEK_HEIGHT}px` }}
          data-bottom-dock
          data-inspector-dock="bottom"
        >
          <div
            className="pointer-events-none relative min-w-0 flex-1 h-full overflow-visible"
            data-hand-dock-lane
          >
            <div
              ref={handShellRef}
              className="hand-reveal-shell absolute left-1/2 bottom-0"
              data-open={handOpen ? "true" : "false"}
              aria-expanded={handOpen ? "true" : "false"}
              style={{
                height: `${HAND_COLLAPSED_SHELL_HEIGHT}px`,
              }}
            >
              <div
                className="hand-reveal-body"
                style={{ height: "100%" }}
              >
                <HandZone
                  player={me}
                  selectedObjectId={selectedObjectId}
                  onInspect={handleInspectObject}
                  isExpanded={false}
                  layout="mobile-fan"
                />
              </div>
            </div>
          </div>
          <div className="pointer-events-none relative flex shrink-0 items-end gap-1.5 self-end overflow-visible">
            {!showMiddleInspectorDock ? (
              <RightRail
                pinnedObjectId={pinnedInspectorObjectId}
                selectedObjectId={selectedObjectId}
                transientInspectorPreview={activeTransientInspectorPreview}
                transientInspectorPreviewIndex={transientInspectorPreviewIndex}
                transientInspectorPreviewCount={transientInspectorPreviews.length}
                onShowPreviousTransientInspectorPreview={showPreviousTransientInspectorPreview}
                onShowNextTransientInspectorPreview={showNextTransientInspectorPreview}
                suppressFallback={suppressFallbackInspector}
                inline
                allowTopInlinePlacement={showTopLeftInspectorDock}
                allowHoverFallback={false}
              />
            ) : null}
            {!showMiddleInspectorDock && inspectorDebug && (
              <RightRail
                pinnedObjectId={pinnedInspectorObjectId}
                selectedObjectId={selectedObjectId}
                transientInspectorPreview={activeTransientInspectorPreview}
                transientInspectorPreviewIndex={transientInspectorPreviewIndex}
                transientInspectorPreviewCount={transientInspectorPreviews.length}
                onShowPreviousTransientInspectorPreview={showPreviousTransientInspectorPreview}
                onShowNextTransientInspectorPreview={showNextTransientInspectorPreview}
                suppressFallback={suppressFallbackInspector}
                inline
                allowTopInlinePlacement={showTopLeftInspectorDock}
                allowHoverFallback={false}
                inspectorVariant="debug"
              />
            )}
          </div>
        </div>
      )}
    </section>
  );
}
