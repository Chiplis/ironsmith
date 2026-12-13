import useUiText from "@/i18n/useUiText";
import PlayerZonePiles from "./PlayerZonePiles";
import { PILE_ZONES, pileZonesFor } from "@/lib/zone-piles";
import ZoneCountIcon from "./ZoneCountIcon";
import PriorityHoldControl from "@/components/decisions/PriorityHoldControl";
import RollingPanel from "./RollingPanel";
import { useCastPlayerHovered, useCastTargeting } from "@/context/DragContext";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useGame } from "@/context/GameContext";
import BattlefieldRow from "./BattlefieldRow";
import HandZone from "./HandZone";
import ManaPool from "@/components/left-rail/ManaPool";
import StackTimelineRail from "@/components/right-rail/StackTimelineRail";
import useCardStackMode from "@/hooks/useCardStackMode";
import { useHoverActions } from "@/context/HoverContext";
import { DEFAULT_PLAYER_ACCENT, getPlayerAccent } from "@/lib/player-colors";
import { getVisibleStackObjects } from "@/lib/stack-targets";
import { isEffectOrderingDecision } from "@/lib/effect-ordering";
import { cn } from "@/lib/utils";
import { usePointerClickGuard } from "@/lib/usePointerClickGuard";
import { playerDisplayName, samePlayerId } from "@/lib/player-display";

const ZONE_ORDER = ["battlefield", "hand", "graveyard", "library", "exile", "command", "ante"];
const ZONE_LABELS = {
  battlefield: "Battlefield",
  hand: "Hand",
  graveyard: "GY",
  library: "Deck",
  exile: "Exile",
  command: "CZ",
  ante: "Ante",
};
const MY_ZONE_HEADER_HEIGHT = 44;

function normalizeZoneViews(zoneViews) {
  const normalized = Array.isArray(zoneViews)
    ? zoneViews.filter((zone) => ZONE_ORDER.includes(zone))
    : [];
  return Array.from(new Set(["battlefield", ...normalized]));
}

function getZoneCards(player, zone) {
  switch (zone) {
    case "hand": return player.hand_cards || [];
    case "graveyard": return player.graveyard_cards || [];
    case "library": return [];
    case "exile": return player.exile_cards || [];
    case "command": return player.command_cards || [];
    case "ante": return player.ante_cards || [];
    default: return player.battlefield || [];
  }
}

function getZoneCount(player, zone) {
  switch (zone) {
    case "hand":
      return player.hand_size ?? 0;
    case "graveyard":
      return player.graveyard_size ?? 0;
    case "library":
      return player.library_size ?? 0;
    case "exile":
      return Array.isArray(player.exile_cards) ? player.exile_cards.length : 0;
    case "command":
      return player.command_size ?? (Array.isArray(player.command_cards) ? player.command_cards.length : 0);
    case "ante":
      return player.ante_size ?? (Array.isArray(player.ante_cards) ? player.ante_cards.length : 0);
    default:
      return (player.battlefield || []).reduce((total, card) => {
        const count = Number(card.count);
        return total + (Number.isFinite(count) && count > 1 ? count : 1);
      }, 0);
  }
}

function buildZoneEntries(player, zoneViews) {
  const activeZones = normalizeZoneViews(zoneViews);
  return ZONE_ORDER.map((zone) => ({
    zone,
    label: ZONE_LABELS[zone] || zone,
    cards: getZoneCards(player, zone),
    count: getZoneCount(player, zone),
    active: activeZones.includes(zone),
  }));
}

function shouldShowZoneBody(player, entry, activity = null, pileZones = PILE_ZONES) {
  if (!entry?.active) return false;
  // Piled zones (graveyard, exile, and command on a commander table) open as
  // pile strips, never as an inline zone body.
  if (pileZones.includes(entry.zone)) return false;
  if (entry.zone === "library") return false;
  if (activity) return true;
  if (entry.zone === "battlefield") return true;
  if (entry.zone === "hand") {
    return Boolean(player?.can_view_hand) || (entry.cards || []).length > 0;
  }
  if (entry.zone === "graveyard" || entry.zone === "exile") return true;
  return entry.count > 0 || (entry.cards || []).length > 0;
}

function zoneCounts(player) {
  const exileCards = Array.isArray(player.exile_cards) ? player.exile_cards : [];
  const commandCards = Array.isArray(player.command_cards) ? player.command_cards : [];
  const anteCards = Array.isArray(player.ante_cards) ? player.ante_cards : [];
  const battlefieldCount = (player.battlefield || []).reduce((total, card) => {
    const count = Number(card.count);
    return total + (Number.isFinite(count) && count > 1 ? count : 1);
  }, 0);

  return [
    { title: "Battlefield", zone: "battlefield", count: battlefieldCount },
    { title: "Hand", zone: "hand", count: player.hand_size ?? 0 },
    { title: "Graveyard", zone: "graveyard", count: player.graveyard_size ?? 0 },
    { title: "Library", zone: "library", count: player.library_size ?? 0 },
    { title: "Exile", zone: "exile", count: exileCards.length },
    { title: "Command Zone", zone: "command", count: player.command_size ?? commandCards.length },
    { title: "Ante", zone: "ante", count: player.ante_size ?? anteCards.length },
  ];
}

function isBaseVisibleZone(zone, zoneViews, count) {
  const baseViews = normalizeZoneViews(zoneViews);
  if (!baseViews.includes(zone)) return false;
  return zone === "battlefield" || count > 0;
}

function formatZoneActivityClass(direction) {
  return direction === "left"
    ? "zone-auto-reveal zone-auto-reveal-leave"
    : "zone-auto-reveal zone-auto-reveal-enter";
}

function collectCardObjectIds(card) {
  const ids = [Number(card?.id)];
  if (Array.isArray(card?.member_ids)) {
    for (const memberId of card.member_ids) {
      ids.push(Number(memberId));
    }
  }
  return ids.filter((id) => Number.isFinite(id));
}

function buildActivatableMap(decision, perspective) {
  const activatableMap = new Map();
  if (
    decision?.kind !== "priority"
    || !samePlayerId(decision.player, perspective)
    || !Array.isArray(decision.actions)
  ) {
    return activatableMap;
  }

  for (const action of decision.actions) {
    if (
      (action.kind === "activate_ability"
        || action.kind === "activate_mana_ability"
        || action.kind === "untap_land"
        || action.kind === "turn_face_up")
      && action.object_id != null
    ) {
      const objId = Number(action.object_id);
      if (!activatableMap.has(objId)) activatableMap.set(objId, []);
      activatableMap.get(objId).push(action);
    }
  }

  return activatableMap;
}

export function ZoneCountInline({ player, onOpenDecklist = null, includeZones = null }) {
  const ui = useUiText();
  const counts = zoneCounts(player).filter((entry) => (
    !Array.isArray(includeZones) || includeZones.includes(entry.zone)
  ));
  const libraryTopName = player?.can_view_library_top ? String(player?.library_top || "Empty") : "";
  return (
    <div className="battlefield-counts flex items-center gap-2 text-[11px] uppercase tracking-wide text-[#8ea8c8] whitespace-nowrap">
      {counts.map((entry) => {
        const showLibraryTop = entry.zone === "library" && libraryTopName;
        const deckEntry = entry.zone === "library" && typeof onOpenDecklist === "function";
        const content = (
          <>
            <ZoneCountIcon zone={entry.zone} className="battlefield-count-icon" />
            <span className="text-[#d6e6fb] font-semibold">{entry.count}</span>
            {showLibraryTop && (
              <span className="battlefield-count-top text-[#f0dfba] font-semibold">({libraryTopName})</span>
            )}
          </>
        );
        if (deckEntry) {
          return (
            <button
              key={entry.zone}
              type="button"
              className={cn(
                "battlefield-count-item cursor-pointer text-left transition-colors hover:border-[#6d8ead] hover:text-[#e5f2ff]",
                showLibraryTop && "battlefield-count-item--with-top"
              )}
              title={ui("Open decklist")}
              aria-label={`${ui(entry.title)}: ${entry.count}. ${ui("Open decklist")}`}
              data-zone-anchor={entry.zone}
              data-zone-anchor-player={String(player?.id ?? player?.index ?? "")}
              onClick={(event) => {
                event.preventDefault();
                event.stopPropagation();
                onOpenDecklist(player);
              }}
            >
              {content}
            </button>
          );
        }
        return (
          <span
            key={entry.zone}
            className={cn("battlefield-count-item", showLibraryTop && "battlefield-count-item--with-top")}
            title={ui(showLibraryTop ? `Top card: ${libraryTopName}` : entry.title)}
            data-zone-anchor={entry.zone}
            data-zone-anchor-player={String(player?.id ?? player?.index ?? "")}
          >
            {content}
          </span>
        );
      })}
    </div>
  );
}

function ZoneCardNameRows({
  cards = [],
  selectedObjectId = null,
  onCardClick,
  onCardPointerDown,
}) {
  const ui = useUiText();
  if (!Array.isArray(cards) || cards.length === 0) {
    return (
      <div className="zone-card-name-list zone-card-name-list--empty">
        <div className="zone-card-name-empty">{ui("Empty")}</div>
      </div>
    );
  }

  return (
    <div className="zone-card-name-list">
      {cards.map((card) => {
        const objectIds = collectCardObjectIds(card).map((id) => String(id));
        const selected = selectedObjectId != null && objectIds.includes(String(selectedObjectId));
        return (
          <button
            key={card.id}
            type="button"
            className={cn("zone-card-name-row", selected && "is-selected")}
            onPointerDown={(event) => onCardPointerDown?.(event, card)}
            onClick={(event) => onCardClick?.(event, card)}
            title={String(card?.name || ui("Card"))}
          >
            <span>{card?.name || ui("Card")}</span>
          </button>
        );
      })}
    </div>
  );
}

export default function MyZone({
  player,
  selectedObjectId,
  onInspect,
  zoneViews = ["battlefield"],
  zoneActivity = {},
  legalTargetPlayerIds = new Set(),
  legalTargetObjectIds = new Set(),
  headerControls = null,
  headerInspectorDock = null,
  embeddedActionBar = null,
  headerActionBar = null,
  zoneActionControls = null,
  zoneActionControlsOpen = false,
  zoneActionRailOffset = 0,
  dockStackRail = false,
  stackAdjacentControls = null,
  zonePriorityControls = null,
  hidePriorityHold = false,
  hideHeader = false,
  mobileBattleScene = false,
  hideMobileHandRail = false,
  playerAccent: explicitPlayerAccent = null,
  onOpenDecklist = null,
  onMobileCardActionMenu = null,
  onMobileCardLongPress = null,
  tableGridRow = null,
  battlefieldTopInset = 0,
}) {
  const ui = useUiText();
  const { registerPointerDown, shouldHandleClick } = usePointerClickGuard();
  const { clearAnchoredCardPreview, clearHover } = useHoverActions();
  const { state, playerAccentOverrides } = useGame();
  const castIntent = useCastTargeting();
  const mobileZoneRef = useRef(null);
  const mobileHandRef = useRef(null);
  const mobileHandMeasureRafRef = useRef(null);
  const [mobileHandViewportBounds, setMobileHandViewportBounds] = useState(null);
  const [mobileHandOcclusionViewportTop, setMobileHandOcclusionViewportTop] = useState(null);
  const playerAccent = explicitPlayerAccent || getPlayerAccent(
    state?.players || [],
    player?.id,
    state?.perspective,
    playerAccentOverrides
  );
  const visibleStackObjects = getVisibleStackObjects(state);
  const stackPreviewCount = Array.isArray(state?.stack_preview) ? state.stack_preview.length : 0;
  const effectOrderingCount = isEffectOrderingDecision(state?.decision)
    ? (state?.decision?.options || []).length
    : 0;
  const mergedMobileHeader = Boolean(embeddedActionBar);
  const headerActionBarElement = embeddedActionBar || headerActionBar;
  const hasHeaderActionBar = Boolean(headerActionBarElement);
  const showHeader = !hideHeader;
  const cardStackMode = useCardStackMode();
  const showBodyStackRail = !mergedMobileHeader
    && dockStackRail
    && (
      visibleStackObjects.length > 0
      || stackPreviewCount > 0
      || effectOrderingCount > 0
    );

  const transientZoneViews = Object.keys(zoneActivity || {});
  const zoneEntries = buildZoneEntries(player, [...zoneViews, ...transientZoneViews]);
  const activeZoneEntries = zoneEntries.filter((entry) => entry.active);
  const mobileHandRailVisible = mergedMobileHeader && !hideMobileHandRail && Boolean(player?.can_view_hand);
  const pileZones = pileZonesFor(state);
  const displayZoneEntries = activeZoneEntries.filter((entry) =>
    shouldShowZoneBody(player, entry, zoneActivity?.[entry.zone] || null, pileZones)
  );
  const supportZoneEntries = displayZoneEntries.filter((entry) =>
    entry.zone !== "battlefield" && entry.zone !== "hand"
  );
  const denseSupportLayout = supportZoneEntries.length > 0;
  const boardZoneEntries = displayZoneEntries.filter((entry) => entry.zone === "battlefield");
  const overlayZoneEntries = [];
  const battlefieldZoneEntry = boardZoneEntries.find((entry) => entry.zone === "battlefield");
  const shelfZoneEntries = denseSupportLayout
    ? supportZoneEntries
    : [];
  const visibleZones = new Set(
    boardZoneEntries
      .filter((entry) =>
        entry.zone === "battlefield"
        || entry.count > 0
        || Boolean(zoneActivity?.[entry.zone])
      )
      .map((entry) => entry.zone)
  );
  if (visibleZones.size === 0 && boardZoneEntries.length > 0) {
    visibleZones.add(boardZoneEntries[0].zone);
  }
  const zoneName = boardZoneEntries.length === 1
    ? (boardZoneEntries[0].zone === "battlefield" ? "" : ` — ${boardZoneEntries[0].label}`)
    : "";
  const showZoneHeaders = visibleZones.size > 1;
  const isActivePlayer = Number(state?.active_player) === Number(player?.id);
  const isPriorityPlayer = state?.decision?.kind === "priority"
    && Number(state.decision.player) === Number(player?.id);
  const castPlayerHovered = useCastPlayerHovered(player?.id);
  const isPlayerLegalTarget =
    legalTargetPlayerIds.has(Number(player.id)) || legalTargetPlayerIds.has(Number(player.index));
  const targetDecision = state?.decision?.kind === "targets"
    ? state.decision
    : castIntent?.targetDecision;
  const targetModeActive = Boolean(castIntent) || state?.decision?.kind === "targets";
  const canPickTargetFromBoard = targetDecision?.kind === "targets"
    && samePlayerId(targetDecision.player, state?.perspective);

  // Build activatable map from decision actions (activate_ability + activate_mana_ability)
  const activatableMap = buildActivatableMap(state?.decision, state?.perspective);

  const handleCardClick = (_e, card) => {
    if (canPickTargetFromBoard && !shouldHandleClick(_e)) return;
    const candidateObjectIds = collectCardObjectIds(card);

    if (targetModeActive) {
      clearAnchoredCardPreview();
      clearHover();
      const matchedTargetId = canPickTargetFromBoard
        ? candidateObjectIds.find((id) => legalTargetObjectIds.has(id))
        : null;
      if (matchedTargetId != null) {
        window.dispatchEvent(
          new CustomEvent("ironsmith:target-choice", {
            detail: { target: { kind: "object", object: matchedTargetId } },
          })
        );
      }
      return;
    }

    onInspect?.(card.id, { candidateObjectIds });
  };

  const handleCardPointerDown = useCallback((event, card) => {
    if (!canPickTargetFromBoard || !registerPointerDown(event)) return;
    const candidateObjectIds = collectCardObjectIds(card);
    const matchedTargetId = candidateObjectIds.find((id) => legalTargetObjectIds.has(id));
    if (matchedTargetId == null) return;
    clearAnchoredCardPreview();
    clearHover();
    event.preventDefault();
    event.stopPropagation();
    window.dispatchEvent(
      new CustomEvent("ironsmith:target-choice", {
        detail: { target: { kind: "object", object: matchedTargetId } },
      })
    );
  }, [canPickTargetFromBoard, clearAnchoredCardPreview, clearHover, legalTargetObjectIds, registerPointerDown]);

  const dispatchPlayerTargetChoice = useCallback(() => {
    if (!canPickTargetFromBoard || !isPlayerLegalTarget) return;
    clearAnchoredCardPreview();
    clearHover();
    const targetPlayer = legalTargetPlayerIds.has(Number(player.id))
      ? Number(player.id)
      : Number(player.index);
    if (!Number.isFinite(targetPlayer)) return;
    window.dispatchEvent(
      new CustomEvent("ironsmith:target-choice", {
        detail: { target: { kind: "player", player: targetPlayer } },
      })
    );
  }, [
    canPickTargetFromBoard,
    clearAnchoredCardPreview,
    clearHover,
    isPlayerLegalTarget,
    legalTargetPlayerIds,
    player.id,
    player.index,
  ]);

  const handlePlayerTargetPointerDown = useCallback((event) => {
    if (!registerPointerDown(event)) return;
    event.preventDefault();
    event.stopPropagation();
    dispatchPlayerTargetChoice();
  }, [dispatchPlayerTargetChoice, registerPointerDown]);

  const handlePlayerTargetClick = useCallback((event) => {
    if (!shouldHandleClick(event)) return;
    event.preventDefault();
    event.stopPropagation();
    dispatchPlayerTargetChoice();
  }, [dispatchPlayerTargetChoice, shouldHandleClick]);

  const measureMobileHandOcclusion = useCallback(() => {
    const handEl = mobileHandRef.current;
    if (!handEl) {
      setMobileHandViewportBounds(null);
      setMobileHandOcclusionViewportTop(null);
      return;
    }

    const handRect = handEl.getBoundingClientRect();
    let nextTop = handRect.top;
    let nextLeft = handRect.left;
    let nextRight = handRect.right;
    let nextBottom = handRect.bottom;
    const stableCards = Array.from(
      handEl.querySelectorAll(".game-card.hand-card:not(.hovered):not(.inspected)")
    );
    const measuredCards = stableCards.length > 0
      ? stableCards
      : Array.from(handEl.querySelectorAll(".game-card.hand-card"));

    for (const cardEl of measuredCards) {
      const rect = cardEl.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) continue;
      nextTop = Math.min(nextTop, rect.top);
      nextLeft = Math.min(nextLeft, rect.left);
      nextRight = Math.max(nextRight, rect.right);
      nextBottom = Math.max(nextBottom, rect.bottom);
    }

    setMobileHandViewportBounds((currentBounds) => {
      if (
        currentBounds
        && Math.abs(currentBounds.top - nextTop) < 1
        && Math.abs(currentBounds.left - nextLeft) < 1
        && Math.abs(currentBounds.right - nextRight) < 1
        && Math.abs(currentBounds.bottom - nextBottom) < 1
      ) {
        return currentBounds;
      }
      return {
        top: nextTop,
        left: nextLeft,
        right: nextRight,
        bottom: nextBottom,
      };
    });
    setMobileHandOcclusionViewportTop((currentTop) => (
      currentTop != null && Math.abs(currentTop - nextTop) < 1
        ? currentTop
        : nextTop
    ));
  }, []);

  const scheduleMobileHandMeasure = useCallback(() => {
    if (mobileHandMeasureRafRef.current != null) return;
    mobileHandMeasureRafRef.current = window.requestAnimationFrame(() => {
      mobileHandMeasureRafRef.current = null;
      measureMobileHandOcclusion();
    });
  }, [measureMobileHandOcclusion]);

  useLayoutEffect(() => {
    if (!mobileBattleScene) return undefined;
    scheduleMobileHandMeasure();
    return undefined;
  }, [
    mobileBattleScene,
    player?.hand_size,
    player?.hand_cards?.length,
    selectedObjectId,
    scheduleMobileHandMeasure,
    state?.snapshot_id,
  ]);

  useEffect(() => {
    if (!mobileBattleScene) return undefined;

    const zoneEl = mobileZoneRef.current;
    const handEl = mobileHandRef.current;
    if (!zoneEl || !handEl) return undefined;

    const observer = new ResizeObserver(() => {
      scheduleMobileHandMeasure();
    });
    observer.observe(zoneEl);
    observer.observe(handEl);
    const onResize = () => scheduleMobileHandMeasure();
    window.addEventListener("resize", onResize);

    return () => {
      observer.disconnect();
      window.removeEventListener("resize", onResize);
    };
  }, [mobileBattleScene, scheduleMobileHandMeasure]);

  useEffect(() => {
    if (typeof document === "undefined") return undefined;
    const root = document.documentElement;
    if (!mobileBattleScene || !mobileHandViewportBounds) {
      root.style.removeProperty("--mobile-battle-hand-top");
      root.style.removeProperty("--mobile-battle-hand-left");
      root.style.removeProperty("--mobile-battle-hand-right");
      root.style.removeProperty("--mobile-battle-hand-bottom");
      return undefined;
    }

    root.style.setProperty("--mobile-battle-hand-top", `${mobileHandViewportBounds.top}px`);
    root.style.setProperty("--mobile-battle-hand-left", `${mobileHandViewportBounds.left}px`);
    root.style.setProperty("--mobile-battle-hand-right", `${mobileHandViewportBounds.right}px`);
    root.style.setProperty("--mobile-battle-hand-bottom", `${mobileHandViewportBounds.bottom}px`);
    window.dispatchEvent(new CustomEvent("ironsmith:mobile-hand-bounds-change"));

    return () => {
      root.style.removeProperty("--mobile-battle-hand-top");
      root.style.removeProperty("--mobile-battle-hand-left");
      root.style.removeProperty("--mobile-battle-hand-right");
      root.style.removeProperty("--mobile-battle-hand-bottom");
      window.dispatchEvent(new CustomEvent("ironsmith:mobile-hand-bounds-change"));
    };
  }, [mobileBattleScene, mobileHandViewportBounds]);

  useEffect(() => () => {
    if (mobileHandMeasureRafRef.current != null) {
      cancelAnimationFrame(mobileHandMeasureRafRef.current);
      mobileHandMeasureRafRef.current = null;
    }
  }, []);

  if (mobileBattleScene) {
    const battlefieldEntry = boardZoneEntries.find((entry) => entry.zone === "battlefield");
    const battlefieldCards = battlefieldEntry?.cards || [];
    const graveyardCount = getZoneCount(player, "graveyard");
    const libraryCount = getZoneCount(player, "library");
    const handCount = getZoneCount(player, "hand");
    const exileCount = getZoneCount(player, "exile");

    return (
      <section
        ref={mobileZoneRef}
        className="mobile-battle-my-zone board-zone-bg battlefield-panel battlefield-panel--self relative z-[28] min-h-0 h-full overflow-visible"
        style={{
          "--player-accent": (playerAccent || DEFAULT_PLAYER_ACCENT).hex,
          "--panel-accent": (playerAccent || DEFAULT_PLAYER_ACCENT).hex,
          "--player-accent-rgb": (playerAccent || DEFAULT_PLAYER_ACCENT).rgb,
        }}
        data-my-zone
        data-player-drop-target={player.id}
      >
        {overlayZoneEntries.length > 0 ? (
          <div className="mobile-battle-inline-overlays">
            {overlayZoneEntries.map((entry) => {
              const activity = zoneActivity?.[entry.zone] || null;
              const displayCount = Number.isFinite(activity?.displayCount) ? activity.displayCount : entry.count;
              return (
                <div
                  key={entry.zone}
                  className={cn(
                    "mobile-battle-overlay-pill",
                    activity && formatZoneActivityClass(activity.direction)
                  )}
                >
                  <span>{ui(entry.label)}</span>
                  <span>{displayCount}</span>
                </div>
              );
            })}
          </div>
        ) : null}

        <div
          className="mobile-battle-my-zone-stage"
          data-turn-active={isActivePlayer ? "true" : "false"}
          data-mobile-hand-drop-target="board"
        >
          <div className="mobile-battle-my-zone-battlefield has-zone-piles">
            <PlayerZonePiles player={player} onCardClick={handleCardClick} legalTargetObjectIds={legalTargetObjectIds} />
            <BattlefieldRow
              cards={battlefieldCards}
              battlefieldSide="bottom"
              paperLayoutMode="mobile-battle-bottom"
              paperMinSlotsPerRow={7}
              selectedObjectId={selectedObjectId}
              onInspect={onInspect}
              onCardClick={handleCardClick}
              onCardPointerDown={handleCardPointerDown}
              onMobileCardActionMenu={onMobileCardActionMenu}
              onMobileCardLongPress={onMobileCardLongPress}
              activatableMap={activatableMap}
              legalTargetObjectIds={legalTargetObjectIds}
              bottomSafeInset={84}
              bottomOcclusionViewportTop={mobileHandOcclusionViewportTop}
              enablePlacementPreview
            />
          </div>
        </div>

        <div className="mobile-battle-self-identity-shell">
          <button
            type="button"
            className={cn(
              "mobile-battle-self-identity",
              isPlayerLegalTarget && canPickTargetFromBoard && "is-targetable"
            )}
            onPointerDown={handlePlayerTargetPointerDown}
            onClick={handlePlayerTargetClick}
          >
            <span className="mobile-battle-self-copy">
              <span className="mobile-battle-self-meta">{ui("H") + " "}{handCount}{" " + ui("G") + " "}{graveyardCount}{" " + ui("X") + " "}{exileCount}{" " + ui("D") + " "}{libraryCount}
              </span>
            </span>
            <span className="mobile-battle-inline-life" aria-hidden="true">
              {player.life}
            </span>
          </button>
        </div>

        <div className="mobile-battle-self-hud">
          <div ref={mobileHandRef} className="mobile-battle-self-hand">
            <HandZone
              player={player}
              selectedObjectId={selectedObjectId}
              onInspect={onInspect}
              isExpanded
              layout="mobile-fan"
            />
          </div>
        </div>
      </section>
    );
  }

  return (
    <section
      className="board-zone-bg battlefield-panel battlefield-panel--self relative z-[28] min-h-0 h-full overflow-visible grid p-0"
      style={{
        gridRow: tableGridRow || undefined,
        gridTemplateRows: hasHeaderActionBar
          ? "auto minmax(0,1fr)"
          : (showHeader ? `${MY_ZONE_HEADER_HEIGHT}px minmax(0,1fr)` : "minmax(0,1fr)"),
        alignContent: "stretch",
        "--player-accent": (playerAccent || DEFAULT_PLAYER_ACCENT).hex,
        "--panel-accent": (playerAccent || DEFAULT_PLAYER_ACCENT).hex,
        "--player-accent-rgb": (playerAccent || DEFAULT_PLAYER_ACCENT).rgb,
      }}
      data-my-zone
      data-player-drop-target={player.id}
      data-header-hidden={showHeader ? "false" : "true"}
      data-tools-expanded={zoneActionControls && zoneActionControlsOpen ? "true" : "false"}
    >
      {showHeader ? (
        <div className="relative min-h-0 overflow-visible">
          <div className={cn("my-zone-header-row relative min-h-0 overflow-visible", !hasHeaderActionBar && "h-full")}>
            <div
              className={cn(
                "battlefield-panel-header relative min-w-0 overflow-visible pr-2",
                mergedMobileHeader
                  ? "z-[1] battlefield-panel-header--merged flex min-h-[44px] items-stretch gap-1.5"
                  : "z-[92] flex h-full items-center gap-2"
              )}
              data-turn-priority={isPriorityPlayer ? "true" : "false"}
            >
              <div
                className={cn(
                  mergedMobileHeader
                    ? "my-zone-header-meta flex min-w-0 shrink-0 items-center gap-2"
                    : "flex min-w-0 items-center gap-2"
                )}
                data-my-zone-header-content
              >
                <span
                  className={cn("player-identity-box inline-flex min-w-0 items-center gap-2", isPlayerLegalTarget && "player-target-box")}
                  data-cast-hovered={isPlayerLegalTarget && castPlayerHovered ? "true" : undefined}
                  data-player-target={player.id}
                  onPointerDown={(event) => { if (event.target === event.currentTarget) handlePlayerTargetPointerDown(event); }}
                  onClick={(event) => { if (event.target === event.currentTarget) handlePlayerTargetClick(event); }}
                >
                  <span
                    className={cn(
                      isActivePlayer && "turn-lit",
                      "battlefield-life text-[23px] font-bold leading-none text-[#f5d08b] tabular-nums"
                    )}
                    data-player-target={player.id}
                    onPointerDown={handlePlayerTargetPointerDown}
                    onClick={handlePlayerTargetClick}
                    style={{ cursor: isPlayerLegalTarget && canPickTargetFromBoard ? "pointer" : undefined }}
                  >
                    {player.life}
                  </span>
                  <span
                    className={cn(
                      "battlefield-name min-w-0 text-[16px] uppercase tracking-wider font-bold"
                    )}
                    data-player-target={player.id}
                    data-player-target-name={player.id}
                    onPointerDown={handlePlayerTargetPointerDown}
                    onClick={handlePlayerTargetClick}
                    style={{
                      cursor: isPlayerLegalTarget && canPickTargetFromBoard ? "pointer" : undefined,
                    }}
                  >
                    <span className={cn(isActivePlayer && "battlefield-name-text--active")} data-name-active={isActivePlayer} data-name-priority={isPriorityPlayer}>
                      {playerDisplayName(state?.players || [], player)}
                    </span>
                    {zoneName && <span className="text-muted-foreground">{ui(zoneName)}</span>}
                  </span>
                </span>
                {!hidePriorityHold ? <PriorityHoldControl /> : null}
                {!mergedMobileHeader && (
                  <ManaPool
                    pool={player.mana_pool}
                    player={player}
                    alwaysVisible
                    compact
                    className="player-name-mana battlefield-header-mana"
                  />
                )}
                <div
                  className={cn(
                    "battlefield-header-zone-counts ml-auto flex min-w-0 items-center gap-2",
                    !mergedMobileHeader && "flex-1 justify-end"
                  )}
                >
                  {mergedMobileHeader ? (
                    <div className="my-zone-merged-zone-meta flex items-center gap-1 text-[10px] uppercase tracking-[0.08em] text-[#bcae93] whitespace-nowrap">
                      <span className="font-bold text-[#d8cbb0]">{ui("Hand")}</span>
                      <span className="text-[#efe0bb]">{player.hand_size ?? 0}</span>
                      <span className="font-bold text-[#d8cbb0]">{ui("GY")}</span>
                      <span className="text-[#efe0bb]">{player.graveyard_size ?? 0}</span>
                    </div>
                  ) : (
                    <ZoneCountInline player={player} onOpenDecklist={onOpenDecklist} />
                  )}
                  {headerControls}
                </div>
              </div>
              {mergedMobileHeader ? null : showBodyStackRail ? null : (
                <StackTimelineRail
                  selectedObjectId={selectedObjectId}
                  onInspectObject={onInspect}
                  className="h-full flex-1 self-stretch pl-2"
                />
              )}
            </div>
            {headerInspectorDock ? (
              <div
                className="my-zone-header-inspector-dock pointer-events-none absolute inset-y-0 right-2 z-[110] flex items-end justify-end overflow-visible"
                style={{ width: "40vw" }}
                data-inspector-dock="middle"
              >
                {headerInspectorDock}
              </div>
            ) : null}
          </div>
          {hasHeaderActionBar ? (
            <div
              className={cn(
                "my-zone-action-strip-shell relative z-[2] flex min-w-0 w-full overflow-visible",
                mergedMobileHeader && "my-zone-merged-action-shell"
              )}
            >
              {headerActionBarElement}
              <div
                className="table-decision-submit-slot"
                data-decision-submit-portal-host="true"
              />
            </div>
          ) : null}
          {mergedMobileHeader ? (
            <StackTimelineRail
              selectedObjectId={selectedObjectId}
              onInspectObject={onInspect}
            />
          ) : null}
        </div>
      ) : null}
      <div
        className={cn(
          "battlefield-zones-shell relative min-h-0 h-full overflow-visible",
          mobileHandRailVisible && "my-zone-mobile-body-grid"
        )}
        data-turn-active={isActivePlayer ? "true" : "false"}
      >
        {overlayZoneEntries.length > 0 ? (
          <div className="battlefield-overlay-zones pointer-events-none absolute inset-x-2 top-2 z-[4] flex justify-end gap-3">
            {overlayZoneEntries.map((entry) => {
              const activity = zoneActivity?.[entry.zone] || null;
              const displayCards = Array.isArray(activity?.replayCards) && activity.replayCards.length > 0
                ? activity.replayCards
                : entry.cards;
              const displayCount = Number.isFinite(activity?.displayCount) ? activity.displayCount : entry.count;
              return (
                <div
                  key={entry.zone}
                  className={cn(
                    "battlefield-overlay-zone pointer-events-auto",
                    activity && formatZoneActivityClass(activity.direction)
                  )}
                >
                  <div className="battlefield-overlay-zone-label flex items-center gap-2">
                    <span>{ui(entry.label)}</span>
                    <span className="text-[#f1e2c0]">{displayCount}</span>
                    {activity ? (
                      <span
                        className={cn(
                          "zone-activity-badge ml-auto",
                          activity.direction === "left"
                            ? "zone-activity-badge-leave"
                            : "zone-activity-badge-enter"
                        )}
                      >
                        {ui(activity.label)}
                      </span>
                    ) : null}
                  </div>
                  <div className="battlefield-overlay-zone-body min-h-0">
                    <BattlefieldRow
                      cards={displayCards}
                      compact
                      battlefieldSide="bottom"
                      selectedObjectId={selectedObjectId}
                      onInspect={onInspect}
                      onCardClick={handleCardClick}
                      onCardPointerDown={handleCardPointerDown}
                      onMobileCardActionMenu={onMobileCardActionMenu}
                      onMobileCardLongPress={onMobileCardLongPress}
                      activatableMap={activatableMap}
                      legalTargetObjectIds={legalTargetObjectIds}
                      forceSingleColumn
                    />
                  </div>
                </div>
              );
            })}
          </div>
        ) : null}
        <div
          className={cn(
            mobileHandRailVisible
              ? "my-zone-mobile-board-shell min-h-0 h-full"
              : "my-zone-board-shell min-h-0 h-full",
            zoneActionControls && zoneActionControlsOpen && "my-zone-board-shell--with-actions",
            showBodyStackRail && "my-zone-board-shell--with-stack"
          )}
          style={{ "--my-zone-battlefield-top-inset": `${Math.max(0, Number(battlefieldTopInset) || 0)}px` }}
          data-mobile-hand-drop-target={mobileHandRailVisible ? "board" : undefined}
        >
        {zoneActionControls ? (
          <RollingPanel
            open={zoneActionControlsOpen}
            id="table-utility-actions"
            className="my-zone-action-rail min-h-0"
            style={{ transform: `translateY(-${Math.max(0, Number(zoneActionRailOffset) || 0)}px)` }}
          >
            {zoneActionControls}
          </RollingPanel>
        ) : null}
        {!mergedMobileHeader && dockStackRail && cardStackMode ? (
          // The card pile (CardStackPile) floats over this spot.
          <aside className="my-zone-stack-rail min-h-0" data-card-stack-anchor="true" aria-hidden="true" />
        ) : null}
        {!mergedMobileHeader && dockStackRail && !cardStackMode ? (
          <aside className="my-zone-stack-rail min-h-0">
            <StackTimelineRail
              selectedObjectId={selectedObjectId}
              onInspectObject={onInspect}
              inlineFlow
            />
          </aside>
        ) : null}
        {stackAdjacentControls ? (
          <aside className="my-zone-stack-controls" aria-label={ui("Priority controls")}>
            {stackAdjacentControls}
          </aside>
        ) : null}
        <div
          className={cn(
            "battlefield-zone-strip has-zone-piles min-h-0 h-full overflow-visible",
            denseSupportLayout ? "battlefield-zone-strip--shelf" : "flex gap-1"
          )}
          data-zone-layout={denseSupportLayout ? "shelf" : "lanes"}
          data-zone-anchor-player={String(player?.id ?? player?.index ?? "")}
        >
          <PlayerZonePiles
            player={player}
            onCardClick={handleCardClick}
            legalTargetObjectIds={legalTargetObjectIds}
            priorityControls={zonePriorityControls}
            leadingRail={(
              // Same vertical mana rail the opponents use, at the height of
              // Graveyard/Exile on the left edge. Only the focused desktop HUD
              // shows it; it hides the header's inline pool instead.
              <div className="my-zone-mana-rail opponent-battlefield-mana-rail">
                <ManaPool
                  pool={player.mana_pool}
                  player={player}
                  alwaysVisible
                  compact
                  className="opponent-battlefield-mana"
                />
              </div>
            )}
          />
        {(denseSupportLayout && battlefieldZoneEntry
          ? [battlefieldZoneEntry]
          : boardZoneEntries
        ).map((entry) => {
          const isVisible = entry.active && visibleZones.has(entry.zone);
          const isPrimaryBattlefield = entry.zone === "battlefield";
          const isCompactSideZone = entry.zone === "command" || entry.zone === "ante";
          const activity = zoneActivity?.[entry.zone] || null;
          const isTransientReveal = Boolean(activity)
            && !isBaseVisibleZone(entry.zone, zoneViews, entry.count);
          const displayCards = Array.isArray(activity?.replayCards) && activity.replayCards.length > 0
            ? activity.replayCards
            : entry.cards;
          const displayCount = Number.isFinite(activity?.displayCount) ? activity.displayCount : entry.count;
          return (
            <div
              key={entry.zone}
              data-zone-id={entry.zone}
              className={cn(
                "battlefield-zone-entry min-h-0 h-full",
                activity && formatZoneActivityClass(activity.direction)
              )}
              style={{
                flexGrow: isVisible ? (isPrimaryBattlefield ? 1 : 0) : 0,
                flexShrink: isPrimaryBattlefield ? 1 : 0,
                flexBasis: isVisible ? (
                  isPrimaryBattlefield
                    ? "0%"
                    : isCompactSideZone
                      ? "220px"
                      : "260px"
                ) : "0%",
                minWidth: isVisible ? "0px" : "0px",
                maxWidth: isVisible ? (isPrimaryBattlefield ? "100%" : (isCompactSideZone ? "240px" : "320px")) : "0px",
                opacity: isVisible ? 1 : 0,
                transform: isVisible ? "translateY(0)" : "translateY(4px)",
                pointerEvents: isVisible ? "auto" : "none",
                overflow: isVisible ? "visible" : "hidden",
                transition: isTransientReveal
                  ? "opacity 180ms ease, transform 220ms ease"
                  : "flex-grow 220ms ease, max-width 220ms ease, opacity 180ms ease, transform 220ms ease",
              }}
            >
              <div
                className={cn(
                  "grid gap-1 min-h-0 h-full",
                  isTransientReveal && "zone-reveal-content zone-reveal-content-enter"
                )}
                style={{ gridTemplateRows: showZoneHeaders || activity ? "auto minmax(0,1fr)" : "minmax(0,1fr)" }}
              >
                {(showZoneHeaders || activity) && (
                  <div className="battlefield-zone-label flex items-center gap-1 text-[11px] uppercase tracking-wide text-[#9cb8d8] px-0.5">
                    <span>{ui(entry.label)}</span>
                    <span className="text-[#d6e6fb]">{displayCount}</span>
                    {activity ? (
                      <span
                        className={cn(
                          "zone-activity-badge ml-auto",
                          activity.direction === "left"
                            ? "zone-activity-badge-leave"
                            : "zone-activity-badge-enter"
                        )}
                      >
                        {ui(activity.label)}
                      </span>
                    ) : null}
                  </div>
                )}
                <BattlefieldRow
                  cards={displayCards}
                  compact={entry.zone !== "battlefield"}
                  battlefieldSide="bottom"
                  topSafeInset={entry.zone === "battlefield" ? battlefieldTopInset : 0}
                  alignStart={mergedMobileHeader && entry.zone === "battlefield"}
                  bottomSafeInset={mergedMobileHeader && entry.zone === "battlefield" ? 0 : undefined}
                  selectedObjectId={selectedObjectId}
                  onInspect={onInspect}
                  onCardClick={handleCardClick}
                  onCardPointerDown={handleCardPointerDown}
                  onMobileCardActionMenu={mobileBattleScene && entry.zone === "battlefield" ? onMobileCardActionMenu : null}
                  onMobileCardLongPress={mobileBattleScene && entry.zone === "battlefield" ? onMobileCardLongPress : null}
                  activatableMap={activatableMap}
                  legalTargetObjectIds={legalTargetObjectIds}
                  allowVerticalScroll={entry.zone === "hand"}
                  enablePlacementPreview={entry.zone === "battlefield"}
                />
              </div>
            </div>
          );
        })}
        {denseSupportLayout && shelfZoneEntries.length > 0 ? (
          <div
            className="battlefield-zone-shelf min-h-0 h-full"
            style={{ "--zone-shelf-count": shelfZoneEntries.length }}
          >
            {shelfZoneEntries.map((entry) => {
              const activity = zoneActivity?.[entry.zone] || null;
              const isTransientReveal = Boolean(activity)
                && !isBaseVisibleZone(entry.zone, zoneViews, entry.count);
              const displayCards = Array.isArray(activity?.replayCards) && activity.replayCards.length > 0
                ? activity.replayCards
                : entry.cards;
              const displayCount = Number.isFinite(activity?.displayCount) ? activity.displayCount : entry.count;
              return (
                <div
                  key={entry.zone}
                  data-zone-id={entry.zone}
                  className={cn(
                    "battlefield-zone-entry battlefield-zone-entry--shelf min-h-0",
                    activity && formatZoneActivityClass(activity.direction)
                  )}
                >
                  <div
                    className={cn(
                      "grid gap-1 min-h-0 h-full",
                      isTransientReveal && "zone-reveal-content zone-reveal-content-enter"
                    )}
                    style={{ gridTemplateRows: "auto minmax(0,1fr)" }}
                  >
                    <div className="battlefield-zone-label flex items-center gap-1 text-[11px] uppercase tracking-wide text-[#9cb8d8] px-0.5">
                      <span>{ui(entry.label)}</span>
                      <span className="text-[#d6e6fb]">{displayCount}</span>
                      {activity ? (
                        <span
                          className={cn(
                            "zone-activity-badge ml-auto",
                            activity.direction === "left"
                              ? "zone-activity-badge-leave"
                              : "zone-activity-badge-enter"
                          )}
                        >
                          {ui(activity.label)}
                        </span>
                      ) : null}
                    </div>
                    <ZoneCardNameRows
                      cards={displayCards}
                      selectedObjectId={selectedObjectId}
                      onCardClick={handleCardClick}
                      onCardPointerDown={handleCardPointerDown}
                    />
                  </div>
                </div>
              );
            })}
          </div>
        ) : null}
        </div>
        </div>
        {mobileHandRailVisible ? (
          <aside className="my-zone-hand-rail">
            <div className="my-zone-hand-rail-body">
              <HandZone
                player={player}
                selectedObjectId={selectedObjectId}
                onInspect={onInspect}
                isExpanded
                layout="vertical-rail"
              />
            </div>
          </aside>
        ) : null}
      </div>

    </section>
  );
}
