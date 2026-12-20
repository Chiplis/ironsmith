import { withinAdditionalTargetBudget } from "@/lib/additional-target-budget";
import DecisionObjectLabel from "./DecisionObjectLabel";
import { battlefieldPileFor, groupRowsByPile, pileChoice, publishChosenTargetIds, useBattlefieldPiles } from "@/lib/battlefield-piles";
import { SymbolText } from "@/lib/mana-symbols";
import useUiText from "@/i18n/useUiText";
import { useState, useMemo, useEffect, useLayoutEffect, useRef, useCallback } from "react";
import { useGame } from "@/context/GameContext";
import { useHover } from "@/context/HoverContext";
import { useCombatArrowControls } from "@/context/useCombatArrows";
import { useStackCast } from "@/context/StackCastContext";
import { useDragSession } from "@/context/DragContext";
import { Button } from "@/components/ui/button";
import { deadZoneAimPoint } from "@/lib/aim-dead-zone";
import { castHoverTargetAtPoint } from "@/lib/hand-drag-intent";
import { cn } from "@/lib/utils";
import { getCardRect, getPlayerTargetRect, centerOf } from "@/hooks/useCardPositions";
import { castNavigationKeyAllowed } from "@/lib/cast-keyboard-navigation";
import {
  buildInspectableObjectIdSet,
  buildObjectControllerById,
} from "@/lib/decision-object-meta";
import { decisionOptionAccentVars, getPlayerAccent } from "@/lib/player-colors";
import { usePointerClickGuard } from "@/lib/usePointerClickGuard";
import { X, ArrowRight } from "lucide-react";
import DecisionSummary from "./DecisionSummary";
import { getVisibleStackObjects } from "@/lib/stack-targets";
import { targetDropCompletesDecision } from "@/lib/hand-drag-intent";

const STRIP_ITEM_BASE_CLASS = "decision-option-row decision-option-row--strip decision-option-row--vertical-target-select h-auto min-h-9 w-full min-w-0 whitespace-normal text-left justify-start self-stretch px-2 text-[11px] font-semibold";
const STRIP_ITEM_ACTIVE_CLASS = "is-selected";
const STRIP_ITEM_DISABLED_CLASS = "is-disabled";
const STRIP_META_ITEM_CLASS = "decision-target-meta decision-target-heading-shell w-full min-w-0 self-stretch text-[11px] whitespace-normal";

function targetObjectId(target) {
  if (!target || target.kind === "player") return null;
  if (target.object != null) return String(target.object);
  if (target.id != null) return String(target.id);
  return null;
}

function targetAccent(state, objectControllerById, target, accentOverrides = null) {
  const objectId = targetObjectId(target);
  const controllerId = target?.kind === "player"
    ? Number(target.player)
    : target?.object_controller != null
      ? Number(target.object_controller)
      : target?.controller != null
        ? Number(target.controller)
        : objectId != null
          ? objectControllerById.get(String(objectId))
          : null;
  return getPlayerAccent(
    state?.players || [],
    controllerId ?? state?.perspective,
    state?.perspective,
    accentOverrides,
  );
}

function targetListKey(target) {
  if (!target) return "unknown";
  if (target.kind === "player") return `player:${target.player}`;
  const objectId = targetObjectId(target);
  if (objectId != null) return `object:${objectId}`;
  return "object:unknown";
}

function targetsMatch(left, right) {
  if (!left || !right) return false;
  if (left.kind !== right.kind) return false;
  if (left.kind === "player") return Number(left.player) === Number(right.player);
  return Number(targetObjectId(left)) === Number(targetObjectId(right));
}

// Sets and pairs refer to indices in each requirement's original legal_targets.
// Check partial selections in either order, including a later forced pick.
function compatibleTargets(requirements, selections) {
  if (!withinAdditionalTargetBudget(requirements, selections)) return false;
  const indices = selections.map((targets, index) => targets.map(target =>
    requirements[index].legal_targets.findIndex(candidate => targetsMatch(candidate, target))
  ));
  const valid = requirements.every((req, index) => {
    const picks = indices[index];
    if (picks.includes(-1) || new Set(picks).size !== picks.length) return false;
    if (req.legal_target_sets?.length && !req.legal_target_sets.some(set =>
      set.length >= req.min_targets && picks.every(pick => set.includes(pick))
    )) return false;

    const pair = req.pair_constraint;
    if (pair) {
      const anchors = indices[pair.prior_requirement];
      if (!anchors || (picks.length && !anchors.length && !requirements[pair.prior_requirement].min_targets)) return false;
      const canPair = (left, right) => pair.allowed_pairs.some(([a, b]) =>
        (left == null || left === a) && (right == null || right === b)
      );
      if (picks.some(pick => !canPair(anchors[0], pick))) return false;
      if (req.min_targets > 0 && anchors.length && !canPair(anchors[0], null)) return false;
    }

    return req.distinct_player_group == null || !selections[index].some(target =>
      requirements.some((other, prior) => prior < index
        && other.distinct_player_group === req.distinct_player_group
        && selections[prior].some(previous => targetsMatch(previous, target)))
    );
  });
  if (!valid) return false;

  // A pick can be locally legal but take the only remaining partner for
  // another required slot. Search just the linked slots, stopping as soon
  // as one completion satisfies the constraints projected by the engine.
  const pending = requirements.findIndex((req, i) =>
    selections[i].length < (req.min_targets ?? 1)
      && (req.distinct_player_group != null || req.pair_constraint
        || requirements.some(other => other.pair_constraint?.prior_requirement === i))
  );
  if (pending < 0) return true;
  return requirements[pending].legal_targets.some((target, candidate) =>
    !indices[pending].includes(candidate)
      && compatibleTargets(requirements, selections.map((slot, i) =>
        i === pending ? [...slot, target] : slot))
  );
}

function toDispatchTarget(target) {
  if (target.kind === "player") {
    return { kind: "player", player: Number(target.player) };
  }
  return { kind: "object", object: Number(targetObjectId(target)) };
}

function buildTargetNameMaps(state) {
  const objectNames = new Map();
  const playerNames = new Map();
  const players = state?.players || [];
  const zones = ["battlefield", "hand_cards", "graveyard_cards", "exile_cards"];

  for (const player of players) {
    const pid = Number(player?.id);
    const pidx = Number(player?.index);
    if (Number.isFinite(pid)) playerNames.set(pid, player?.name);
    if (Number.isFinite(pidx)) playerNames.set(pidx, player?.name);

    for (const zone of zones) {
      for (const card of player?.[zone] || []) {
        const cardId = Number(card?.id);
        if (Number.isFinite(cardId) && card?.name) {
          objectNames.set(cardId, card.name);
        }
        if (Array.isArray(card?.member_ids)) {
          for (let i = 0; i < card.member_ids.length; i += 1) {
            const memberId = Number(card.member_ids[i]);
            if (!Number.isFinite(memberId)) continue;
            const memberName = Array.isArray(card.member_names) ? card.member_names[i] : null;
            objectNames.set(memberId, memberName || card?.name || objectNames.get(memberId));
          }
        }
      }
    }
  }

  for (const stackObject of getVisibleStackObjects(state)) {
    const stackId = Number(stackObject?.id);
    if (Number.isFinite(stackId) && stackObject?.name) {
      objectNames.set(stackId, stackObject.name);
    }
    // A target names an ability on the stack by its own stack id.
    const targetId = Number(stackObject?.target_object_id);
    if (
      stackObject?.target_object_id != null
      && Number.isFinite(targetId)
      && stackObject?.name
      && !objectNames.has(targetId)
    ) {
      objectNames.set(
        targetId,
        stackObject.ability_kind ? `${stackObject.name} ability` : stackObject.name,
      );
    }
  }

  return { objectNames, playerNames };
}

function normalizeNumericId(value) {
  const parsed = Number(value);
  return Number.isFinite(parsed) ? parsed : null;
}

function stackObjectMatchesDecisionSource(stackObject, decision) {
  if (!stackObject || !decision) return false;

  const decisionSourceId = normalizeNumericId(decision?.source_id);
  const decisionSourceName = String(decision?.source_name || "").trim().toLowerCase();
  const topStackId = normalizeNumericId(stackObject?.id);
  const topInspectId = normalizeNumericId(stackObject?.inspect_object_id);
  const topName = String(stackObject?.name || "").trim().toLowerCase();

  if (
    decisionSourceId != null
    && (decisionSourceId === topStackId || decisionSourceId === topInspectId)
  ) {
    return true;
  }

  return Boolean(decisionSourceName && topName && decisionSourceName === topName);
}

function findMatchingVisibleStackSource(state, decision) {
  const visibleStackObjects = getVisibleStackObjects(state);
  if (visibleStackObjects.length === 0) return null;

  const exactMatch = visibleStackObjects.find((stackObject) =>
    stackObjectMatchesDecisionSource(stackObject, decision)
  );
  if (exactMatch) return exactMatch;

  return visibleStackObjects[0] || null;
}

// Anything the player could be doing other than aiming: a control, a panel,
// the inspector, a popover. A click on one of those is not a click on dead
// space, so it must never abandon the cast being aimed.
// Long enough to cover the click a browser fires after a gesture's pointerup,
// short enough that the player's next real click still lands.
const RELEASE_CLICK_GRACE_MS = 400;

const TARGETING_CHROME = [
  "button",
  "a",
  "input",
  "select",
  "textarea",
  "label",
  '[role="button"]',
  '[role="dialog"]',
  '[role="menu"]',
  "[data-action-popover]",
  ".interactive-card-frame-stage",
  ".table-persistent-utility-strip",
].join(", ");

function resolveTargetDecisionSourceId(state, decision) {
  const matchingStackObject = findMatchingVisibleStackSource(state, decision);
  const decisionSourceId = normalizeNumericId(decision?.source_id);

  if (matchingStackObject) {
    return normalizeNumericId(matchingStackObject?.id);
  }

  return decisionSourceId;
}

function isGenericObjectName(name, objectId = null) {
  if (!name) return true;
  const trimmed = String(name).trim();
  if (!trimmed) return true;
  if (objectId != null && trimmed === `Object #${objectId}`) return true;
  return /^Object\s+#?\d+$/i.test(trimmed);
}

function pickBestTargetName({ target, legalName, targetName, objectNames, playerNames }) {
  if (!target) return null;
  if (target.kind === "player") {
    const playerId = Number(target.player);
    return legalName || targetName || playerNames.get(playerId) || null;
  }

  const objectId = Number(targetObjectId(target));
  const fromState = objectNames.get(objectId) || null;
  if (legalName && !isGenericObjectName(legalName, objectId)) return legalName;
  if (targetName && !isGenericObjectName(targetName, objectId)) return targetName;
  return fromState || legalName || targetName || null;
}

function ActiveRequirementTargets({
  req,
  reqIdx,
  header,
  optionsMaxHeight = 360,
  canAct,
  isActive,
  canSelectTarget,
  selectedTargets = [],
  hoveredObjectId,
  hoverCard,
  clearHover,
  inspectableObjectIds,
  onSelectTarget,
  onSelectPile,
  onSubmitTarget,
  canSubmitLastTarget,
  onAimTarget,
  onSkipRequirement,
  showSkip,
  skipLabel,
  stripLayout = false,
  state,
  objectControllerById = new Map(),
  accentOverrides = null,
}) {
  const ui = useUiText();
  const { registerPointerDown, shouldHandleClick } = usePointerClickGuard();
  const legalTargets = req.legal_targets || [];
  const objectTargets = legalTargets.filter((target) => targetObjectId(target) != null);
  const hasHoverMatch = hoveredObjectId != null
    && objectTargets.some((target) => targetObjectId(target) === String(hoveredObjectId));
  const scopedTargets = legalTargets;

  const hideTimerRef = useRef(null);
  const targetButtonRefs = useRef(new Map());
  const panelContentRef = useRef(null);
  const heightAnimationFrameRef = useRef(null);
  const [visibleTargets, setVisibleTargets] = useState(scopedTargets);
  const [panelMaxHeight, setPanelMaxHeight] = useState(68);
  const showRows = scopedTargets.length > 0;
  const MIN_OPTIONS_PANEL_HEIGHT = 68;

  useEffect(() => {
    if (hideTimerRef.current) {
      clearTimeout(hideTimerRef.current);
      hideTimerRef.current = null;
    }
    hideTimerRef.current = setTimeout(() => {
      setVisibleTargets(showRows ? scopedTargets : []);
      hideTimerRef.current = null;
    }, showRows ? 0 : 180);
  }, [scopedTargets, showRows]);

  useEffect(
    () => () => {
      if (hideTimerRef.current) {
        clearTimeout(hideTimerRef.current);
        hideTimerRef.current = null;
      }
      if (heightAnimationFrameRef.current != null) {
        cancelAnimationFrame(heightAnimationFrameRef.current);
        heightAnimationFrameRef.current = null;
      }
    },
    []
  );

  useEffect(() => {
    if (stripLayout) return undefined;
    const contentNode = panelContentRef.current;
    if (!contentNode) return undefined;

    const publishPanelHeight = () => {
      const measured = Math.ceil(contentNode.scrollHeight);
      const nextHeight = Math.min(
        optionsMaxHeight,
        Math.max(MIN_OPTIONS_PANEL_HEIGHT, measured)
      );
      setPanelMaxHeight((prev) => (Math.abs(prev - nextHeight) > 1 ? nextHeight : prev));
    };

    const schedulePanelHeight = () => {
      if (heightAnimationFrameRef.current != null) {
        cancelAnimationFrame(heightAnimationFrameRef.current);
      }
      heightAnimationFrameRef.current = requestAnimationFrame(() => {
        publishPanelHeight();
        heightAnimationFrameRef.current = null;
      });
    };

    schedulePanelHeight();
    const observer = new ResizeObserver(schedulePanelHeight);
    observer.observe(contentNode);
    window.addEventListener("resize", schedulePanelHeight);

    return () => {
      observer.disconnect();
      window.removeEventListener("resize", schedulePanelHeight);
      if (heightAnimationFrameRef.current != null) {
        cancelAnimationFrame(heightAnimationFrameRef.current);
        heightAnimationFrameRef.current = null;
      }
    };
  }, [stripLayout, showRows, showSkip, visibleTargets.length, optionsMaxHeight]);

  useEffect(() => {
    if (!hasHoverMatch || hoveredObjectId == null) return;
    const key = `object:${String(hoveredObjectId)}`;
    if (!visibleTargets.some((target) => targetListKey(target) === key)) return;
    const node = targetButtonRefs.current.get(key);
    if (!node) return;
    node.scrollIntoView({ block: "nearest", inline: "nearest", behavior: "smooth" });
  }, [hasHoverMatch, hoveredObjectId, visibleTargets]);

  // Copies in one fanned battlefield pile share one row: it reads "Name ×N",
  // counts the chosen copies, and picks the next copy like the pile does.
  const pileFor = useBattlefieldPiles();
  const targetGroups = groupRowsByPile(visibleTargets, targetObjectId, pileFor);
  const targetButtons = targetGroups.map(({ items, pile }, tIdx) => {
    const target = items[0];
    const listKey = targetListKey(target);
    const pileChosen = pile
      ? items.filter((item) => selectedTargets.some((selection) => targetsMatch(selection, item))).length
      : 0;
    const isSelected = pile
      ? pileChosen > 0
      : selectedTargets.some((selection) => targetsMatch(selection, target));
    const isHoveredTarget =
      hoveredObjectId != null && listKey === `object:${String(hoveredObjectId)}`;
    const isUnavailable = !isSelected && (!isActive || !items.some((item) => canSelectTarget(item)));
    const label =
      target.kind === "player"
        ? target.name || `Player ${target.player}`
        : target.name || `Object ${target.object}`;
    const choose = () => {
      if (pile && onSelectPile?.(target)) return;
      onSelectTarget(target, reqIdx, { toggleExisting: true, strictRequirement: true });
    };
    const objectId = targetObjectId(target);
    const hoverObjectId =
      objectId != null && inspectableObjectIds?.has(String(objectId))
        ? String(objectId)
        : null;
    const accent = targetAccent(state, objectControllerById, target, accentOverrides);
    const showQuickSubmit = !pile && canSubmitLastTarget && !isSelected && !isUnavailable;
    return (
      <div
        key={`${listKey}:${tIdx}`}
        className={cn("decision-target-option", showQuickSubmit && "has-quick-submit", isHoveredTarget && "is-hovered")}
        onMouseEnter={() => hoverObjectId && hoverCard?.(hoverObjectId)}
        onMouseLeave={() => hoverObjectId && clearHover?.()}
      >
        <Button
          variant="ghost"
          size="sm"
          className={cn(
            stripLayout
              ? STRIP_ITEM_BASE_CLASS
              : "decision-option-row h-7 w-full justify-start rounded-none border-0 bg-[linear-gradient(180deg,rgba(49,42,36,0.94),rgba(21,18,17,0.98))] px-2.5 text-[13px] text-[#d8cbb0] transition-all hover:bg-[linear-gradient(180deg,rgba(82,66,45,0.98),rgba(33,25,19,0.98))] hover:text-[#fff1cb]",
            stripLayout && isSelected && STRIP_ITEM_ACTIVE_CLASS,
            !stripLayout && isSelected && "bg-[linear-gradient(180deg,rgba(95,75,50,0.98),rgba(42,32,21,0.98))] text-[#fff0cf]",
            stripLayout && !isSelected && isHoveredTarget && "is-highlighted",
            !stripLayout && !isSelected && isHoveredTarget && "bg-[linear-gradient(180deg,rgba(84,68,47,0.98),rgba(34,27,20,0.98))] text-[#f5e7c7]",
            isUnavailable
              && (stripLayout
                ? STRIP_ITEM_DISABLED_CLASS
                : "bg-[linear-gradient(180deg,rgba(38,33,29,0.94),rgba(18,16,15,0.98))] text-[#897b66] hover:bg-[linear-gradient(180deg,rgba(38,33,29,0.94),rgba(18,16,15,0.98))] hover:text-[#897b66]")
          )}
          style={decisionOptionAccentVars(accent)}
          disabled={!canAct || isUnavailable}
          onPointerDown={(event) => {
            if (!canAct || isUnavailable || !registerPointerDown(event)) return;
            event.preventDefault();
            choose();
          }}
          onClick={(event) => {
            if (!canAct || isUnavailable || !shouldHandleClick(event)) return;
            choose();
          }}
          aria-pressed={isSelected}
          data-keyboard-target="true"
          data-decision-option-object={hoverObjectId != null ? String(hoverObjectId) : undefined}
          onFocus={(event) => onAimTarget(target, event.currentTarget)}
          ref={(node) => {
            if (node) {
              targetButtonRefs.current.set(listKey, node);
            } else {
              targetButtonRefs.current.delete(listKey);
            }
          }}
        >
          <DecisionObjectLabel objectId={objectId} object={target} nameOnly>{ui(label)}</DecisionObjectLabel>
          {pile && (
            <span className="decision-target-pile-count" title={ui("{0} of {1} chosen", { 0: pileChosen, 1: items.length })}>
              ×{items.length}{pileChosen > 0 ? ` · ${pileChosen}/${items.length}` : ""}
            </span>
          )}
        </Button>
        {showQuickSubmit && (
          <Button
            variant="ghost"
            size="sm"
            className="decision-target-quick-submit"
            aria-label={ui("Select {0} and submit targets", { 0: label })}
            disabled={!canAct}
            onPointerDown={(event) => {
              if (!canAct || !registerPointerDown(event)) return;
              event.preventDefault();
              onSubmitTarget(target, reqIdx);
            }}
            onClick={(event) => {
              if (!canAct || !shouldHandleClick(event)) return;
              onSubmitTarget(target, reqIdx);
            }}
          >
            {ui("Submit")}
          </Button>
        )}
      </div>
    );
  });

  if (stripLayout) {
    return (
      <div className="transition-all duration-200">
        <div className="decision-strip-options-row decision-strip-options-row--vertical-targets flex w-full min-w-0 flex-col items-stretch gap-1 py-0">
          <div className={cn(STRIP_META_ITEM_CLASS, !isActive && "opacity-80")}>
            {header}
          </div>
          {targetButtons}
          {!showRows && (
            <div className="decision-empty-note px-2 text-[11px]">{ui("No legal targets.")}</div>
          )}
          {showSkip && (
            <Button
              variant="ghost"
              size="sm"
              className={cn(STRIP_ITEM_BASE_CLASS, "h-7 min-w-[124px]")}
              style={decisionOptionAccentVars(targetAccent(
                state,
                objectControllerById,
                null,
                accentOverrides,
              ))}
              disabled={!canAct}
              onPointerDown={(event) => {
                if (!canAct || !registerPointerDown(event)) return;
                event.preventDefault();
                onSkipRequirement();
              }}
              onClick={(event) => {
                if (!canAct || !shouldHandleClick(event)) return;
                onSkipRequirement();
              }}
            >
              {ui(skipLabel)}
            </Button>
          )}
        </div>
      </div>
    );
  }

  return (
    <div className="w-full">
      <div
        className={cn(
          "-mx-1.5 transition-all duration-200",
          showRows ? "opacity-100 translate-y-0" : "opacity-0 -translate-y-1 pointer-events-none"
        )}
      >
        <div className="decision-panel-header pointer-events-none sticky top-0 z-10 px-1.5 py-1">
          {header}
        </div>
        <div
          className="w-full overflow-y-auto overflow-x-hidden transition-[max-height] duration-300 ease-out"
          style={{ maxHeight: `${panelMaxHeight}px` }}
        >
          <div ref={panelContentRef} className="w-full">
            <div className="w-full divide-y divide-[rgba(128,107,78,0.28)]">
              {targetButtons}
            </div>
          </div>
        </div>
      </div>
      {showSkip && (
        <Button
          variant="ghost"
          size="sm"
          className="decision-option-row decision-option-row--panel mt-1 h-6 w-full justify-start border-y border-x-0 px-2.5 text-[12px]"
          style={decisionOptionAccentVars(targetAccent(
            state,
            objectControllerById,
            null,
            accentOverrides,
          ))}
          disabled={!canAct}
          onPointerDown={(event) => {
            if (!canAct || !registerPointerDown(event)) return;
            event.preventDefault();
            onSkipRequirement();
          }}
          onClick={(event) => {
            if (!canAct || !shouldHandleClick(event)) return;
            onSkipRequirement();
          }}
        >
          {ui(skipLabel)}
        </Button>
      )}
    </div>
  );
}

export default function TargetsDecision({
  decision,
  canAct,
  inspectorOracleTextHeight = 0,
  inlineSubmit = true,
  onSubmitActionChange = null,
  hideDescription = false,
  layout = "panel",
  showStripSummary = true,
}) {
  const ui = useUiText();
  const { cancelDecision, dispatch, state, playerAccentOverrides } = useGame();
  const {
    updateArrows,
    clearArrows,
    startDragArrow,
    updateDragArrow,
    endDragArrow,
  } = useCombatArrowControls();
  const { registerPointerDown, shouldHandleClick } = usePointerClickGuard();
  const { waiting, completeTargets, handAim, setHandAim } = useStackCast();
  const handDragState = useDragSession();
  const handCastTargetGestureActive = Boolean(handDragState?.castIntent);
  const stripLayout = layout === "strip";
  const compactStripLayout =
    stripLayout
    && typeof window !== "undefined"
    && window.matchMedia("(max-width: 720px) and (orientation: portrait)").matches;
  const { hoveredObjectId, hoverCard, clearHover, showAnchoredCardPreview, clearAnchoredCardPreview } = useHover();
  const targetControlsRef = useRef(null);
  const keyboardPreviewRef = useRef(false);
  const handleAimTarget = useCallback((target, button) => {
    keyboardPreviewRef.current = true;
    const objectId = targetObjectId(target);
    const rect = (objectId != null ? getCardRect(objectId) : getPlayerTargetRect(target.player))
      || button.getBoundingClientRect();
    const point = centerOf(rect);
    updateDragArrow(point.x, point.y);
    handAim?.motion.set(point);
    if (objectId != null) {
      hoverCard(objectId);
      showAnchoredCardPreview(objectId, rect);
    } else {
      clearHover();
      clearAnchoredCardPreview();
    }
  }, [clearAnchoredCardPreview, clearHover, handAim, hoverCard, showAnchoredCardPreview, updateDragArrow]);
  useEffect(() => {
    if (!canAct || handCastTargetGestureActive) return undefined;
    const onKeyDown = event => {
      if (!castNavigationKeyAllowed(event) || !["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(event.key)) return;
      const buttons = [...(targetControlsRef.current?.querySelectorAll('[data-keyboard-target]:not(:disabled)') || [])]
        .filter(button => button.getClientRects().length > 0);
      if (!buttons.length) return;
      event.preventDefault();
      event.stopPropagation();
      const step = event.key === "ArrowLeft" || event.key === "ArrowUp" ? -1 : 1;
      const current = buttons.indexOf(document.activeElement);
      const index = current < 0 ? (step > 0 ? 0 : buttons.length - 1)
        : (current + step + buttons.length) % buttons.length;
      buttons[index].scrollIntoView({ block: "nearest", inline: "nearest" });
      buttons[index].focus({ preventScroll: true });
    };
    document.addEventListener("keydown", onKeyDown, true);
    return () => document.removeEventListener("keydown", onKeyDown, true);
  }, [canAct, handCastTargetGestureActive]);
  useEffect(() => {
    const resumePointer = () => {
      if (!keyboardPreviewRef.current) return;
      keyboardPreviewRef.current = false;
      clearAnchoredCardPreview();
      clearHover();
    };
    document.addEventListener("pointermove", resumePointer, true);
    return () => document.removeEventListener("pointermove", resumePointer, true);
  }, [clearAnchoredCardPreview, clearHover]);
  useEffect(() => () => {
    clearHover();
    clearAnchoredCardPreview();
  }, [clearAnchoredCardPreview, clearHover]);
  const inspectableObjectIds = useMemo(
    () => buildInspectableObjectIdSet(state),
    [state],
  );
  const objectControllerById = useMemo(
    () => buildObjectControllerById(state),
    [state],
  );
  const requirements = useMemo(() => decision.requirements || [], [decision.requirements]);
  const { objectNames: objectNamesById, playerNames: playerNamesById } = useMemo(
    () => buildTargetNameMaps(state),
    [state]
  );
  // Per-requirement selections (array of arrays) and the requirement being
  // filled live in one state value. They always change together, and a frame
  // rendered between the two shows the wrong rows and resizes the dock.
  const [targeting, setTargeting] = useState(() => ({
    selections: requirements.map(() => []),
    reqIdx: 0,
  }));
  const selectionsByReq = targeting.selections;
  const currentReqIdx = targeting.reqIdx;
  const setCurrentReqIdx = useCallback((reqIdx) => {
    setTargeting((prev) => (prev.reqIdx === reqIdx ? prev : { ...prev, reqIdx }));
  }, []);
  const gestureSubmitTimerRef = useRef(null);
  const [autoSubmitTarget, setAutoSubmitTarget] = useState(null);
  const liveTargetSourceId = useMemo(
    () => resolveTargetDecisionSourceId(state, decision),
    [state, decision]
  );
  const liveTargetColor = "#67c7ff";

  const currentReq = requirements[currentReqIdx];
  const allDone = currentReqIdx >= requirements.length;

  // A mandatory requirement whose legal targets only just cover its minimum is
  // not a choice: the lone opponent of a two-player game under "target
  // opponent", the only creature on the battlefield. Nothing is decided by
  // asking, so those are placed for the player. Fully forced decisions also submit.
  //
  // Requirements that do leave a choice keep an empty slot, and an optional
  // requirement ("up to one target") is a choice even at one legal target.
  const forcedTargetsByReq = useMemo(() => {
    if (requirements.length === 0) return null;
    const forced = requirements.map(() => []);
    let forcedAny = false;

    requirements.forEach((req, reqIdx) => {
      const legalTargets = req?.legal_targets || [];
      const reqMin = req?.min_targets ?? 1;
      if (reqMin < 1 || legalTargets.length !== reqMin) return;
      for (const candidate of legalTargets) {
        const targetInput = toDispatchTarget(candidate);
        if (targetInput.kind === "player" && !Number.isFinite(targetInput.player)) return;
        if (targetInput.kind === "object" && !Number.isFinite(targetInput.object)) return;
      }
      forced[reqIdx] = legalTargets;
      forcedAny = true;
    });

    // Two independent occurrences may legally name the same object.
    // Only the declared relationships can rule out a forced combination.
    return forcedAny && compatibleTargets(requirements, forced) ? forced : null;
  }, [requirements]);
  const autoPlacedRef = useRef(false);
  const forcedSubmittedRef = useRef(false);

  // Flat list of all selections for dispatch
  const allSelections = useMemo(
    () => selectionsByReq.flat(),
    [selectionsByReq]
  );

  // Check if current requirement has met its minimum
  const currentReqSelections = selectionsByReq[currentReqIdx] || [];
  const currentMin = currentReq?.min_targets ?? 1;
  const currentMet = currentReqSelections.length >= currentMin;

  // Overall: all requirements met their minimums
  const allMinsMet = requirements.every(
    (req, idx) => (selectionsByReq[idx] || []).length >= (req.min_targets ?? 1)
  );

  // Advancing past a requirement does not satisfy its minimum.
  const canSubmit = allMinsMet && compatibleTargets(requirements, selectionsByReq);
  const targetPoint = useRef(null);
  // Board, player and menu picks reach us through different handlers. Capture
  // the press before any of them can commit a selection or quick-submit it.
  useLayoutEffect(() => {
    if (!waiting || !canAct) return;
    const remember = event => {
      if (event.button === 0) targetPoint.current = { x: event.clientX, y: event.clientY };
    };
    const clear = () => { targetPoint.current = null; };
    document.addEventListener("pointerdown", remember, true);
    document.addEventListener("keydown", clear, true);
    return () => {
      document.removeEventListener("pointerdown", remember, true);
      document.removeEventListener("keydown", clear, true);
    };
  }, [waiting, canAct]);
  useLayoutEffect(() => {
    if (canAct && canSubmit) completeTargets?.(targetPoint.current);
  }, [canAct, canSubmit, completeTargets]);

  const optionsMaxHeight = useMemo(() => {
    const oracleHeight = Number(inspectorOracleTextHeight);
    if (!Number.isFinite(oracleHeight) || oracleHeight <= 0) return 360;
    const dynamicMax = Math.round(420 - (oracleHeight * 0.55));
    return Math.max(180, Math.min(360, dynamicMax));
  }, [inspectorOracleTextHeight]);

  const handleSelectTarget = useCallback((
    target,
    preferredReqIdx = currentReqIdx,
    { toggleExisting = false, strictRequirement = false } = {}
  ) => {
    setAutoSubmitTarget(null);
    const targetInput = toDispatchTarget(target);
    if (targetInput.kind === "player" && !Number.isFinite(targetInput.player)) return;
    if (targetInput.kind === "object" && !Number.isFinite(targetInput.object)) return;

    setTargeting((prevState) => {
      const prev = prevState.selections;
      const next = prev.map((arr) => [...arr]);
      const findReqSelectionIndex = (reqIdx) =>
        (next[reqIdx] || []).findIndex((selection) => targetsMatch(selection, targetInput));

      if (toggleExisting) {
        if (strictRequirement) {
          const removeIdx = findReqSelectionIndex(preferredReqIdx);
          if (removeIdx >= 0) {
            next[preferredReqIdx] = next[preferredReqIdx].filter((_, idx) => idx !== removeIdx);
            return { selections: next, reqIdx: preferredReqIdx };
          }
        } else {
          const selectedReqIdx = next.findIndex((_, reqIdx) => findReqSelectionIndex(reqIdx) >= 0);
          if (selectedReqIdx >= 0) {
            const removeIdx = findReqSelectionIndex(selectedReqIdx);
            next[selectedReqIdx] = next[selectedReqIdx].filter((_, idx) => idx !== removeIdx);
            return { selections: next, reqIdx: selectedReqIdx };
          }
        }
      }

      const reqCanAcceptTarget = (reqIdx) => {
        const req = requirements[reqIdx];
        if (!req) return false;
        const legal = (req.legal_targets || []).some((candidate) =>
          targetsMatch(candidate, targetInput)
        );
        if (!legal) return false;
        const reqMax = req?.max_targets ?? req?.legal_targets?.length ?? 1;
        if ((next[reqIdx] || []).length >= reqMax) return false;
        const proposed = next.map((selected,index) => index === reqIdx ? [...selected,targetInput] : selected);
        return compatibleTargets(requirements, proposed);
      };

      let reqIdx = preferredReqIdx;
      if (!reqCanAcceptTarget(reqIdx)) {
        if (strictRequirement) return prevState;
        reqIdx = requirements.findIndex((_, idx) => reqCanAcceptTarget(idx));
      }
      if (reqIdx < 0) return prevState;

      if (findReqSelectionIndex(reqIdx) >= 0) return prevState;

      const req = requirements[reqIdx];
      const legalMatch = (req?.legal_targets || []).find((candidate) =>
        targetsMatch(candidate, targetInput)
      );
      const selectedName = pickBestTargetName({
        target: targetInput,
        legalName: legalMatch?.name,
        targetName: target?.name,
        objectNames: objectNamesById,
        playerNames: playerNamesById,
      });
      const selectedTarget = {
        ...targetInput,
        name: selectedName,
      };
      next[reqIdx] = [...(next[reqIdx] || []), selectedTarget];

      // Auto-advance if we've hit max for this requirement
      const reqMax =
        requirements[reqIdx]?.max_targets
          ?? requirements[reqIdx]?.legal_targets?.length
          ?? 1;
      if (next[reqIdx].length >= reqMax) {
        // Find the next requirement that can still take a target. An
        // optional one ("up to one target creature") already meets its
        // minimum of zero, but it is still the player's choice, so it must
        // be offered rather than skipped.
        let nextIdx = reqIdx + 1;
        while (nextIdx < requirements.length) {
          const nextReq = requirements[nextIdx];
          const nextMax = nextReq.max_targets ?? nextReq.legal_targets?.length ?? 1;
          if ((next[nextIdx] || []).length < nextMax) break;
          nextIdx++;
        }
        return { selections: next, reqIdx: nextIdx };
      }
      return { selections: next, reqIdx };
    });
  }, [
    currentReqIdx,
    objectNamesById,
    playerNamesById,
    requirements,
  ]);

  // A pile of interchangeable copies is chosen by count: a click names the
  // next copy that is not chosen yet, and once no copy can be added it clears
  // the pile's picks. Returns whether the target belonged to such a pile.
  const selectionsRef = useRef(selectionsByReq);
  useEffect(() => { selectionsRef.current = selectionsByReq; }, [selectionsByReq]);
  const choosePileCopy = useCallback((target, { confirmsRelease = false } = {}) => {
    const objectId = target?.kind === "object" ? Number(target.object) : null;
    const pile = objectId != null ? battlefieldPileFor(objectId) : null;
    if (!pile) return false;
    const selections = selectionsRef.current || [];
    const legalIn = (id, req) => (req?.legal_targets || []).some((candidate) =>
      targetsMatch(candidate, { kind: "object", object: id }));
    const chosenIds = new Set(selections.flat()
      .filter((selection) => selection?.kind === "object")
      .map((selection) => String(selection.object)));
    const eligible = (id) => requirements.some((req) => legalIn(id, req));
    if (pile.ids.filter(eligible).length < 2) return false;
    const choice = pileChoice(pile.ids, {
      eligible,
      chosen: (id) => chosenIds.has(String(id)),
      canAdd: (id) => requirements.some((req, reqIdx) => legalIn(id, req)
        && (selections[reqIdx] || []).length < (req.max_targets ?? req.legal_targets?.length ?? 1)),
    });
    if (choice?.add != null) {
      const copy = { kind: "object", object: choice.add };
      handleSelectTarget(copy, currentReqIdx);
      if (confirmsRelease) setAutoSubmitTarget(copy);
      return true;
    }
    if (choice?.clear) {
      // A release over a full pile confirms the picks rather than undoing them.
      if (confirmsRelease) {
        setAutoSubmitTarget({ kind: "object", object: choice.clear[0] });
        return true;
      }
      for (const id of choice.clear) {
        handleSelectTarget({ kind: "object", object: id }, currentReqIdx, { toggleExisting: true });
      }
      return true;
    }
    return false;
  }, [currentReqIdx, handleSelectTarget, requirements]);

  useEffect(() => {
    publishChosenTargetIds(allSelections
      .filter((selection) => selection?.kind === "object")
      .map((selection) => selection.object));
  }, [allSelections]);
  useEffect(() => () => publishChosenTargetIds([]), []);

  useEffect(() => {
    const onExternalTargetChoice = (event) => {
      if (!canAct) return;
      const target = event?.detail?.target;
      if (!target || (target.kind !== "player" && target.kind !== "object")) return;
      if (gestureSubmitTimerRef.current) {
        clearTimeout(gestureSubmitTimerRef.current);
        gestureSubmitTimerRef.current = null;
      }
      // A gesture release names its target outright. The target may already
      // be selected -- a lone legal spell is placed the moment the decision
      // opens -- and releasing on it confirms that pick rather than undoing it.
      const confirmsRelease = event?.detail?.submitIfComplete === true;
      if (event.detail.fromHandDrag) targetPoint.current = event.detail.point;
      if (choosePileCopy(target, { confirmsRelease })) return;
      handleSelectTarget(target, currentReqIdx, { toggleExisting: !confirmsRelease });
      if (confirmsRelease) {
        setAutoSubmitTarget(target);
      }
    };

    window.addEventListener("ironsmith:target-choice", onExternalTargetChoice);
    return () => {
      window.removeEventListener("ironsmith:target-choice", onExternalTargetChoice);
    };
  }, [canAct, choosePileCopy, currentReqIdx, handleSelectTarget]);

  useEffect(() => () => {
    if (gestureSubmitTimerRef.current) {
      clearTimeout(gestureSubmitTimerRef.current);
      gestureSubmitTimerRef.current = null;
    }
  }, []);

  // A hand gesture ends with a pointerup, and the browser may follow that with
  // a click on whatever the release landed over. That click belongs to the
  // release, not to a fresh decision. Waiting it out rather than swallowing
  // the next click matters: the card being cast leaves the hand mid-gesture,
  // so the release often has no common element left to fire a click on at all,
  // and a swallowed click would be the player's real one.
  const gestureEndedAtRef = useRef(-Infinity);
  const gestureActiveRef = useRef(false);
  useEffect(() => {
    if (handCastTargetGestureActive) {
      gestureActiveRef.current = true;
    } else if (gestureActiveRef.current) {
      gestureActiveRef.current = false;
      gestureEndedAtRef.current = performance.now();
    }
  }, [handCastTargetGestureActive]);

  // Letting go over dead space keeps the arrow live; clicking dead space is
  // what abandons the cast. A click on a card, a player or a zone is left to
  // that thing's own handler, which is what picks a target.
  useEffect(() => {
    if (
      handCastTargetGestureActive
      || !canAct
      || requirements.length === 0
      || allDone
      || liveTargetSourceId == null
      || !state?.cancelable
    ) return undefined;

    const onClick = (event) => {
      if (event.button != null && event.button !== 0) return;
      if (performance.now() - gestureEndedAtRef.current < RELEASE_CLICK_GRACE_MS) return;
      const target = event.target;
      if (typeof target?.closest !== "function") return;
      if (!target.closest("[data-drop-zone]") || target.closest(TARGETING_CHROME)) return;
      if (castHoverTargetAtPoint(event.clientX, event.clientY)) return;
      cancelDecision();
    };

    document.addEventListener("click", onClick);
    return () => document.removeEventListener("click", onClick);
  }, [
    allDone,
    canAct,
    cancelDecision,
    handCastTargetGestureActive,
    liveTargetSourceId,
    requirements.length,
    state?.cancelable,
  ]);

  useLayoutEffect(() => {
    if (
      handCastTargetGestureActive
      || !canAct
      || requirements.length === 0
      || allDone
      || liveTargetSourceId == null
    ) {
      if (handAim) setHandAim(null);
      endDragArrow();
      return undefined;
    }

    const sourceRect = getCardRect(liveTargetSourceId);
    const sourceCenter = sourceRect
      ? centerOf(sourceRect)
      : { x: window.innerWidth * 0.5, y: window.innerHeight * 0.5 };

    // A fresh keyboard aim starts in dead space. A hand drag has already
    // aimed somewhere, so its tip stays at the release until the next move.
    const aim = handAim?.point || deadZoneAimPoint({ from: sourceCenter }) || sourceCenter;
    startDragArrow(liveTargetSourceId, aim.x, aim.y, liveTargetColor);

    const onPointerMove = (event) => {
      updateDragArrow(event.clientX, event.clientY);
      handAim?.motion.set({ x: event.clientX, y: event.clientY });
    };

    document.addEventListener("pointermove", onPointerMove);
    return () => {
      document.removeEventListener("pointermove", onPointerMove);
      endDragArrow();
    };
  }, [
    allDone,
    canAct,
    endDragArrow,
    handAim,
    setHandAim,
    handCastTargetGestureActive,
    liveTargetColor,
    liveTargetSourceId,
    requirements.length,
    startDragArrow,
    updateDragArrow,
  ]);

  useEffect(() => {
    if (!canAct || liveTargetSourceId == null || allSelections.length === 0) {
      clearArrows();
      return undefined;
    }

    updateArrows(allSelections.map((target, index) => (
      target.kind === "player"
        ? {
          fromId: liveTargetSourceId,
          toPlayerId: Number(target.player),
          color: liveTargetColor,
          key: `selected-target-player-${liveTargetSourceId}-${target.player}-${index}`,
        }
        : {
          fromId: liveTargetSourceId,
          toId: Number(target.object),
          color: liveTargetColor,
          key: `selected-target-object-${liveTargetSourceId}-${target.object}-${index}`,
        }
    )));

    return () => {
      clearArrows();
    };
  }, [
    allSelections,
    canAct,
    clearArrows,
    liveTargetColor,
    liveTargetSourceId,
    updateArrows,
  ]);

  const handleRemoveTarget = (reqIdx, selIdx) => {
    setAutoSubmitTarget(null);
    setTargeting((prev) => {
      const next = prev.selections.map((arr) => [...arr]);
      next[reqIdx] = next[reqIdx].filter((_, i) => i !== selIdx);
      // Jump back to this requirement if needed
      return { selections: next, reqIdx: Math.min(prev.reqIdx, reqIdx) };
    });
  };

  const handleSkipRequirement = () => {
    if (currentReqIdx + 1 <= requirements.length) {
      setCurrentReqIdx(currentReqIdx + 1);
    }
  };

  const submitSelections = useCallback(() => {
    if (!canAct || !canSubmit) return;
    clearTimeout(gestureSubmitTimerRef.current);
    gestureSubmitTimerRef.current = null;
    // Target-mode field hovers are allowed to open previews, but that hover
    // must not survive the decision transition and become a regular inspector
    // request when the target decision disappears.
    clearHover();
    clearAnchoredCardPreview();
    dispatch(
      { type: "select_targets", targets: allSelections.map(toDispatchTarget) },
      "Targets selected"
    );
  }, [dispatch, allSelections, canAct, canSubmit, clearHover, clearAnchoredCardPreview]);

  const handleSubmit = useCallback(() => {
    setAutoSubmitTarget(null);
    submitSelections();
  }, [submitSelections]);

  const handleSubmitTarget = (target, reqIdx) => {
    if (!canAct) return;
    const req = requirements[reqIdx];
    const selected = selectionsByReq[reqIdx] || [];
    const max = req?.max_targets ?? req?.legal_targets?.length ?? 1;
    if (selected.length !== max - 1) return;
    if (selected.some((entry) => targetsMatch(entry, target))) return;
    if (!req.legal_targets?.some((entry) => targetsMatch(entry, target))) return;
    const next = selectionsByReq.map((entries, idx) => idx === reqIdx ? [...entries, target] : entries);
    if (!requirements.every((entry, idx) => next[idx].length >= (entry.min_targets ?? 1))) return;
    if (!compatibleTargets(requirements, next)) return;
    completeTargets?.(targetPoint.current);
    clearTimeout(gestureSubmitTimerRef.current);
    gestureSubmitTimerRef.current = null;
    setAutoSubmitTarget(null);
    clearHover();
    clearAnchoredCardPreview();
    dispatch({ type: "select_targets", targets: next.flat().map(toDispatchTarget) }, "Targets selected");
  };

  // Placed through the very handler a click on the opponent runs, so a forced
  // target is indistinguishable from a manual pick: same selection state, same
  // requirement advance, same committed arrow, same "Submit Targets (1)".
  // The next effect submits once every requirement is forced and committed.
  //
  // The component is keyed per decision (see DecisionRouter), so this runs at
  // most once per targets decision; removing a placed target leaves it removed.
  useEffect(() => {
    if (!canAct || !forcedTargetsByReq || autoPlacedRef.current) return;
    if (allSelections.length > 0) return;
    autoPlacedRef.current = true;
    forcedTargetsByReq.forEach((reqTargets, reqIdx) => {
      for (const target of reqTargets) {
        handleSelectTarget(target, reqIdx, { toggleExisting: true, strictRequirement: true });
      }
    });
  }, [allSelections.length, canAct, forcedTargetsByReq, handleSelectTarget]);

  useEffect(() => {
    if (!canAct || !canSubmit || !autoPlacedRef.current || forcedSubmittedRef.current
        || !forcedTargetsByReq) return;
    const fullyForced = forcedTargetsByReq.every((targets, reqIdx) => {
      const selected = selectionsByReq[reqIdx] || [];
      return targets.length > 0
        && targets.length <= (requirements[reqIdx].max_targets ?? targets.length)
        && selected.length === targets.length
        && targets.every(target => selected.some(selection => targetsMatch(selection, target)));
    });
    if (!fullyForced) return;
    forcedSubmittedRef.current = true;
    submitSelections();
  }, [canAct, canSubmit, forcedTargetsByReq, selectionsByReq, requirements, submitSelections]);

  // Dragging only requests auto-submit. Submit the committed selection through
  // the same handler as the menu, and cancel if selection or legality changes.
  useEffect(() => {
    if (
      !autoSubmitTarget
      || !canAct
      || !canSubmit
      || !targetDropCompletesDecision(decision, autoSubmitTarget)
      || allSelections.length !== 1
      || !targetsMatch(allSelections[0], autoSubmitTarget)
    ) return undefined;
    gestureSubmitTimerRef.current = setTimeout(handleSubmit, 180);
    return () => {
      clearTimeout(gestureSubmitTimerRef.current);
      gestureSubmitTimerRef.current = null;
    };
  }, [autoSubmitTarget, canAct, canSubmit, decision, allSelections, handleSubmit]);

  useEffect(() => {
    if (!onSubmitActionChange) return undefined;
    onSubmitActionChange({
      label: `Submit Targets (${allSelections.length})`,
      disabled: !canAct || !canSubmit,
      onSubmit: handleSubmit,
    });
    return () => onSubmitActionChange(null);
  }, [onSubmitActionChange, allSelections.length, canAct, canSubmit, handleSubmit]);

  if (requirements.length === 0) return null;

  return (
    <div data-decision-menu ref={targetControlsRef} className={cn(
      "flex w-full min-w-0 flex-col gap-1.5",
      stripLayout && !compactStripLayout && "gap-1"
    )}>
      {((!stripLayout || showStripSummary) || compactStripLayout) && (
        <DecisionSummary
          decision={decision}
          hideDescription={hideDescription}
          layout={compactStripLayout ? "panel" : layout}
          className={stripLayout && !compactStripLayout ? "w-full" : ""}
        />
      )}
      <div className={cn(
        stripLayout && !compactStripLayout
          ? "decision-strip-scroll decision-strip-scroll--vertical-target-options min-w-0 overflow-x-hidden overflow-y-auto pb-1"
          : "grid gap-1.5"
      )}>
        <div className={cn(
          stripLayout && !compactStripLayout
            ? "decision-strip-options-row decision-strip-options-row--vertical-targets flex w-full min-w-0 flex-col items-stretch gap-1.5"
            : "grid gap-1.5"
        )}>
          {requirements.map((req, reqIdx) => {
            const isActive = reqIdx === currentReqIdx && !allDone;
            const reqSelections = selectionsByReq[reqIdx] || [];
            const reqMin = req.min_targets ?? 1;
            const reqMax = req.max_targets ?? req.legal_targets?.length ?? 1;
            const isOptional = reqMin === 0;
            const canSelectTarget = target => reqSelections.length < reqMax
              && compatibleTargets(requirements, selectionsByReq.map((selected, index) =>
                index === reqIdx ? [...selected, target] : selected
              ));
            const showCompletedOptions = allDone && reqSelections.length > 0;
            const shouldShowSelectedChips = reqSelections.length > 0 && !isActive && !showCompletedOptions;
            const shouldShowTargetOptions = isActive || showCompletedOptions;
            const requirementHeader = (
              <div className="decision-target-heading">
                <div className="decision-target-heading-label">
                  <span className="decision-target-heading-index">{ui("Target") + " "}{reqIdx + 1}:</span>{" "}
                  <SymbolText text={req.description || ui("Choose a target")} />
                </div>
                <span className="decision-target-heading-limit">
                  ({reqMin}-{req.max_targets ?? req.legal_targets?.length ?? "?"}{isOptional ? ui(", optional") : ""})
                </span>
              </div>
            );

            return (
              <div
                key={reqIdx}
                className={cn(
                  stripLayout && !compactStripLayout
                    ? "decision-strip-options-row decision-strip-options-row--vertical-targets flex w-full min-w-0 flex-col items-stretch gap-1.5"
                    : "decision-target-requirement px-1.5 py-1",
                  (!stripLayout || compactStripLayout) && isActive && "is-active"
                )}
              >
                {!shouldShowTargetOptions && (!stripLayout || compactStripLayout) && <div className="mb-1">{requirementHeader}</div>}
                {/* The strip otherwise hides requirements not reached yet, so
                    a later optional target would look like it doesn't exist. */}
                {!shouldShowTargetOptions && !shouldShowSelectedChips && stripLayout && !compactStripLayout && (
                  <div className={STRIP_META_ITEM_CLASS}>{requirementHeader}</div>
                )}

                {/* Show current selections for this requirement */}
                {shouldShowSelectedChips && (
                  <div className={cn(
                    "mb-1 flex",
                    stripLayout && !compactStripLayout ? "flex-col items-stretch gap-1.5 mb-0" : "flex-wrap gap-0.5"
                  )}>
                    {stripLayout && !compactStripLayout && (
                      <div className={STRIP_META_ITEM_CLASS}>
                        {requirementHeader}
                      </div>
                    )}
                    {reqSelections.map((sel, selIdx) => {
                      const selectedName = pickBestTargetName({
                        target: sel,
                        legalName: sel.name,
                        targetName: sel.name,
                        objectNames: objectNamesById,
                        playerNames: playerNamesById,
                      });
                      const label =
                        selectedName
                          || (sel.kind === "player"
                            ? `Player ${sel.player}`
                            : `Object ${sel.object}`);
                      return (
                        <Button
                          key={selIdx}
                          aria-label={ui("Remove target: {0}", { 0: label })}
                          variant="ghost"
                          size="sm"
                          className={cn(
                            stripLayout && !compactStripLayout
                              ? cn(STRIP_ITEM_BASE_CLASS, STRIP_ITEM_ACTIVE_CLASS)
                              : "decision-selected-chip h-5 px-1.5 text-[12px]"
                          )}
                          style={decisionOptionAccentVars(targetAccent(
                            state,
                            objectControllerById,
                            sel,
                            playerAccentOverrides,
                          ))}
                          disabled={!canAct}
                          onPointerDown={(event) => {
                            if (!canAct || !registerPointerDown(event)) return;
                            event.preventDefault();
                            handleRemoveTarget(reqIdx, selIdx);
                          }}
                          onClick={(event) => {
                            if (!canAct || !shouldHandleClick(event)) return;
                            handleRemoveTarget(reqIdx, selIdx);
                          }}
                        >
                          {ui(label)} <X className="size-3 inline ml-1" />
                        </Button>
                      );
                    })}
                  </div>
                )}

                {shouldShowTargetOptions && (
                  <ActiveRequirementTargets
                    req={req}
                    reqIdx={reqIdx}
                    header={requirementHeader}
                    optionsMaxHeight={optionsMaxHeight}
                    canAct={canAct}
                    isActive={isActive}
                    canSelectTarget={canSelectTarget}
                    selectedTargets={reqSelections}
                    hoveredObjectId={hoveredObjectId}
                    hoverCard={hoverCard}
                    clearHover={clearHover}
                    inspectableObjectIds={inspectableObjectIds}
                    onSelectTarget={handleSelectTarget}
                    onSelectPile={choosePileCopy}
                    onSubmitTarget={handleSubmitTarget}
                    // Only the genuinely last pick may submit in one click. A
                    // later optional requirement ("up to one target") still
                    // has to be offered, so it counts as pending until full.
                    canSubmitLastTarget={canAct && isActive
                      && reqSelections.length === reqMax - 1
                      && requirements.every((other, idx) => idx === reqIdx
                        || (selectionsByReq[idx] || []).length >= (idx > reqIdx
                          ? (other.max_targets ?? other.legal_targets?.length ?? 1)
                          : (other.min_targets ?? 1)))}
                    onAimTarget={handleAimTarget}
                    onSkipRequirement={handleSkipRequirement}
                    showSkip={isActive && (isOptional || currentMet) && !allDone}
                    skipLabel={isOptional ? ui("Skip (optional)") : <>{ui("Next requirement") + " "}<ArrowRight className="size-3 inline" /></>}
                    stripLayout={stripLayout && !compactStripLayout}
                    state={state}
                    objectControllerById={objectControllerById}
                    accentOverrides={playerAccentOverrides}
                  />
                )}
              </div>
            );
          })}
        </div>
      </div>

      {inlineSubmit && (
        <div className={cn("w-full shrink-0", stripLayout && !compactStripLayout ? "pt-0" : "pt-1")}>
          <Button
            variant="ghost"
            size="sm"
            className={cn(
              "decision-neon-button decision-submit-button h-6 rounded-none px-2 text-[13px] font-semibold uppercase",
              stripLayout && !compactStripLayout ? "w-auto ml-1" : "w-full"
            )}
            disabled={!canAct || !canSubmit}
            onPointerDown={(event) => {
              if (!canAct || !canSubmit || !registerPointerDown(event)) return;
              event.preventDefault();
              handleSubmit();
            }}
            onClick={(event) => {
              if (!canAct || !canSubmit || !shouldHandleClick(event)) return;
              handleSubmit();
            }}
          >{ui("Submit Targets (")}{allSelections.length})
          </Button>
        </div>
      )}
    </div>
  );
}
