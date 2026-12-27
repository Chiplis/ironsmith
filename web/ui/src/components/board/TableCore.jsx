import NextTurnButton from "@/components/decisions/NextTurnButton";
import PriorityShortcutHint from "@/components/decisions/PriorityShortcutHint";
import useUiText from "@/i18n/useUiText";
import PlayNavigation from "@/components/layout/PlayNavigation";
import PriorityHoldControl from "@/components/decisions/PriorityHoldControl";
import { useCastPlayerHovered } from "@/context/DragContext";
import { cloneElement, useCallback, useRef, useState } from "react";
import { useGame } from "@/context/GameContext";
import useDecisionControlMotion from "@/hooks/useDecisionControlMotion";
import useDecisionRollout from "@/hooks/useDecisionRollout";
import useBattlefieldAppearance from "@/hooks/useBattlefieldAppearance";
import useViewportLayout from "@/hooks/useViewportLayout";
import OpponentZone from "./OpponentZone";
import MyZone from "./MyZone";
import SoundToggle from "./SoundToggle";
import PhaseTrack from "./PhaseTrack";
import DeckLoadingView from "./DeckLoadingView";
import { LoopShortcutButton, LoopShortcutDialogs } from "@/components/decisions/LoopShortcutControls";
import OpenDecklistModal from "./OpenDecklistModal";
import PuzzleSetupView from "./PuzzleSetupView";
import DecisionPopupLayer from "@/components/overlays/DecisionPopupLayer";
import ManaPaymentDecision from "@/components/decisions/ManaPaymentDecision";
import DesktopManaPaymentStrip from "@/components/board/DesktopManaPaymentStrip";
import usePhaseStripBand from "@/hooks/usePhaseStripBand";
import MobileBattleScene from "./MobileBattleScene";
import PlanarZone from "./PlanarZone";
import ManaPool from "@/components/left-rail/ManaPool";
import LobbyChat from "@/components/right-rail/LobbyChat";
import PlayerPerspectiveMenu from "./PlayerPerspectiveMenu";
import StackTimelineRail from "@/components/right-rail/StackTimelineRail";
import { getDecisionButtonAccent } from "@/lib/decision-button-style";
import { DEFAULT_PLAYER_ACCENT, getPlayerAccent } from "@/lib/player-colors";
import { cn } from "@/lib/utils";
import { usePointerClickGuard } from "@/lib/usePointerClickGuard";
import { playerDisplayName, samePlayerId } from "@/lib/player-display";
import { useI18n } from "@/i18n/I18nContext";
import { canShowPhasePass } from "@/lib/opening-hand-actions";

function playerAccentStyle(accent) {
  const resolvedAccent = accent || DEFAULT_PLAYER_ACCENT;
  return {
    "--player-accent": resolvedAccent.hex,
    "--panel-accent": resolvedAccent.hex,
    "--player-accent-rgb": resolvedAccent.rgb,
  };
}

function sanitizeDeckCards(cards) {
  if (!Array.isArray(cards)) return [];
  return cards.map((card) => String(card || "").trim()).filter(Boolean);
}

export default function TableCore({
  onChangePerspective = null,
  selectedObjectId,
  onInspect,
  focusedStackObjectId = null,
  onFocusStackObject = null,
  zoneViews,
  zoneActivityByPlayer = {},
  deckLoadingMode,
  puzzleSetupMode = false,
  onTestDecks,
  onCancelDeckLoading,
  onLoadPuzzle,
  onCancelPuzzleSetup,
  legalTargetPlayerIds = new Set(),
  legalTargetObjectIds = new Set(),
  myZoneHeaderControls = null,
  mobileOpponentIndex = 0,
  setMobileOpponentIndex,
  mobileViewMode = "battlefield",
  setMobileViewMode,
  middleUtilityControls = null,
  middleTopbar = null,
  middleAddCardBar = null,
  zoneActionControls = null,
  middleInspectorDock = null,
}) {
  const ui = useUiText();
  const {
    state,
    playerAccentOverrides,
    multiplayer,
    surrenderRequested,
    phasePassing,
    togglePhasePassing,
  } = useGame();
  const { t } = useI18n();
  const { registerPointerDown, shouldHandleClick } = usePointerClickGuard();
  const tableRef = useRef(null);
  const phaseDividerRef = useRef(null);
  const decisionRolloutRef = useDecisionRollout([
    state?.decision?.kind, state?.decision?.player, state?.decision?.source_id,
    state?.decision?.reason, state?.decision?.description, state?.decision?.context_text,
    state?.decision?.source_name, surrenderRequested,
  ].join('|'));
  const [openDecklist, setOpenDecklist] = useState(null);
  const [paymentFooterHost, setPaymentFooterHost] = useState(null);
  // The middle strip's window for decision prompts (see DecisionPopupLayer).
  const [decisionStripHost, setDecisionStripHost] = useState(null);
  const [paymentActionsHost, setPaymentActionsHost] = useState(null);
  const {
    portraitCompactViewport,
    landscapeMobileViewport,
    nonDesktopViewport,
    tabletCompactViewport,
    smallDesktopViewport,
    largeDesktopViewport,
  } = useViewportLayout();
  const [battlefieldAppearance] = useBattlefieldAppearance();
  const focusedHudDesktop = !nonDesktopViewport && !tabletCompactViewport;
  const dockNavigationUtilities = focusedHudDesktop;
  const players = state?.players || [];
  const perspective = state?.perspective;

  const me = players.find((p) => p.id === perspective) || players[0] || null;
  const meIndex = me ? players.findIndex((p) => p.id === me.id) : -1;
  const ordered = me && meIndex >= 0 ? [...players.slice(meIndex), ...players.slice(0, meIndex)] : players;
  const opponents = me ? ordered.filter((p) => p.id !== me.id) : [];
  const playerAccent = me ? getPlayerAccent(players, me?.id, perspective, playerAccentOverrides) : null;
  const decision = state?.decision || null;
  const expandedActionBar = Boolean(
    state?.game_over
    || (decision && decision.kind !== "priority")
  );
  useDecisionControlMotion(tableRef);
  const compactPriorityBarHeight = portraitCompactViewport
    ? 188
    : (landscapeMobileViewport ? 44 : 58);
  const desktopDecisionBarHeight = largeDesktopViewport ? 138 : (smallDesktopViewport ? 112 : 128);
  // Keep a small breathing room below the shared controls on desktop. The
  // player's battlefield spans this track, so using the full toolbar height
  // here also becomes top padding on its card grid and leaves an oversized
  // empty band between the menu and the cards.
  const sharedMiddleBattlefieldInset = portraitCompactViewport || landscapeMobileViewport || tabletCompactViewport
    ? compactPriorityBarHeight
    : (expandedActionBar ? desktopDecisionBarHeight : 18);
  const mergeActionBarIntoMyZone = nonDesktopViewport || tabletCompactViewport;
  const dockStackRailInBoard = !mergeActionBarIntoMyZone && Boolean(zoneActionControls);
  const sharedMiddleControls = !mergeActionBarIntoMyZone
    && (focusedHudDesktop || Boolean(middleTopbar || middleAddCardBar));
  const isActivePlayer = Number(state?.active_player) === Number(me?.id);
  const isPriorityPlayer = state?.decision?.kind === "priority"
    && Number(state.decision.player) === Number(me?.id);
  const castPlayerHovered = useCastPlayerHovered(me?.id);
  const isPlayerLegalTarget =
    legalTargetPlayerIds.has(Number(me?.id)) || legalTargetPlayerIds.has(Number(me?.index));
  const canPickTargetFromBoard = state?.decision?.kind === "targets"
    && samePlayerId(state?.decision?.player, state?.perspective);
  const canTargetSelf = canPickTargetFromBoard && isPlayerLegalTarget;
  const dispatchPlayerTargetChoice = useCallback(() => {
    if (!canPickTargetFromBoard || !isPlayerLegalTarget) return;
    const targetPlayer = legalTargetPlayerIds.has(Number(me?.id))
      ? Number(me?.id)
      : Number(me?.index);
    if (!Number.isFinite(targetPlayer)) return;
    window.dispatchEvent(
      new CustomEvent("ironsmith:target-choice", {
        detail: { target: { kind: "player", player: targetPlayer } },
      })
    );
  }, [
    canPickTargetFromBoard,
    isPlayerLegalTarget,
    legalTargetPlayerIds,
    me?.id,
    me?.index,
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

  const handleOpenDecklist = useCallback((player) => {
    const seat = Number(player?.index ?? player?.id);
    const matchPlayer = (multiplayer?.players || []).find((candidate) =>
      Number(candidate?.index) === seat
      || samePlayerId(candidate?.index, player?.id)
    );
    const deck = sanitizeDeckCards(matchPlayer?.deck);
    const sideboard = sanitizeDeckCards(matchPlayer?.sideboard);
    const commanders = sanitizeDeckCards(matchPlayer?.commanders);
    // Verified matches keep decklists private: nothing to show but stickers.
    const available = Boolean(matchPlayer && Array.isArray(matchPlayer.deck) && deck.length > 0);
    // Chosen sticker sheets stay revealed all game (CR 123.2c).
    const stickerSheets = sanitizeDeckCards(
      (state?.sticker_sheets || []).find((entry) => samePlayerId(entry?.player, player?.id))?.sheets
    );
    setOpenDecklist({
      playerName: playerDisplayName(state?.players || [], player),
      deck,
      sideboard,
      commanders,
      stickerSheets,
      available: available || stickerSheets.length > 0,
    });
  }, [multiplayer?.players, state?.players, state?.sticker_sheets]);

  usePhaseStripBand(phaseDividerRef, focusedHudDesktop);

  if (!players.length) {
    return <main className="table-gradient table-shell rounded-none min-h-0" />;
  }

  if (deckLoadingMode) {
    return <DeckLoadingView onTestDecks={onTestDecks} onCancel={onCancelDeckLoading} />;
  }

  if (puzzleSetupMode) {
    return <PuzzleSetupView onLoadPuzzle={onLoadPuzzle} onCancel={onCancelPuzzleSetup} />;
  }
  const actionBarElement = (
    <div
      className="table-action-bar relative h-full w-full rounded-none border"
      data-expanded={expandedActionBar ? "true" : "false"}
    >
      <DecisionPopupLayer
        priorityInline
        replaceMiddleControls={expandedActionBar && sharedMiddleControls}
        selectedObjectId={selectedObjectId}
      />
    </div>
  );
  // Goldfish (local, non-multiplayer) games let the player switch seats.
  const canChoosePerspective = focusedHudDesktop
    && !multiplayer?.role
    && typeof onChangePerspective === "function"
    && players.length > 1;
  const humanQuickControlsElement = focusedHudDesktop ? (
    <div className="battlefield-human-quick-controls decision-quick-controls">
      {/* Keep the hidden placeholder inert. Toggling :disabled here also
          invalidates the decision dock's :has() rules on every stack change. */}
      {!isActivePlayer ? <NextTurnButton /> : canShowPhasePass(state) ? <button
        type="button"
        className="decision-phase-pass"
        aria-pressed={Boolean(phasePassing)}
        aria-label={ui("End turn")}
        title={ui("Yield through this turn without attacking; required choices stay manual")}
        disabled={Boolean(state?.game_over)}
        onClick={togglePhasePassing}
      >{ui("End turn")}<PriorityShortcutHint number="6" /></button> : <button
        type="button"
        className="decision-phase-pass decision-phase-pass--placeholder"
        aria-hidden="true"
        tabIndex={-1}
        inert
      >{ui("End turn")}<PriorityShortcutHint number="6" /></button>}

    </div>
  ) : null;
  const middleTopbarElement = focusedHudDesktop && middleTopbar
    ? cloneElement(middleTopbar, { hidePhaseTrack: true })
    : middleTopbar;
  const middleToolbarElement = middleTopbarElement || middleAddCardBar ? (
    <div className="table-middle-toolbars relative z-20 grid gap-2 min-h-0 overflow-visible">
      <div className="table-middle-toolbar-stack grid gap-2 min-h-0">
        {middleTopbarElement}
        {middleAddCardBar}
      </div>
    </div>
  ) : null;
  const middlePlayerHeaderElement = sharedMiddleControls ? (
    <div
      className="table-shared-player-header battlefield-panel-header relative z-[92] flex h-full min-w-0 items-center gap-2 overflow-visible pr-2"
      data-turn-priority={isPriorityPlayer ? "true" : "false"}
    >
      <div className="flex min-w-0 items-center gap-2" data-my-zone-header-content>
        <div
          className={cn("player-identity-box inline-flex min-w-0 items-center gap-2", isPlayerLegalTarget && "player-target-box")}
          data-cast-hovered={isPlayerLegalTarget && castPlayerHovered ? "true" : undefined}
          style={playerAccentStyle(playerAccent)}
          data-player-target={me.id}
          onPointerDown={(event) => { if (event.target === event.currentTarget) handlePlayerTargetPointerDown(event); }}
          onClick={(event) => { if (event.target === event.currentTarget) handlePlayerTargetClick(event); }}
        >
          <span
            className={cn(
              isActivePlayer && "turn-lit",
              "battlefield-life text-[23px] font-bold leading-none text-[#f5d08b] tabular-nums"
            )}
            data-player-target={me.id}
            onPointerDown={handlePlayerTargetPointerDown}
            onClick={handlePlayerTargetClick}
            role={isPlayerLegalTarget && canPickTargetFromBoard ? "button" : undefined}
            tabIndex={isPlayerLegalTarget && canPickTargetFromBoard ? 0 : undefined}
            aria-label={ui(isPlayerLegalTarget && canPickTargetFromBoard
              ? `Target ${playerDisplayName(state?.players || [], me)}`
              : undefined)}
            onKeyDown={(event) => {
              if (!isPlayerLegalTarget || !canPickTargetFromBoard) return;
              if (event.key !== "Enter" && event.key !== " ") return;
              event.preventDefault();
              dispatchPlayerTargetChoice();
            }}
            style={{ cursor: isPlayerLegalTarget && canPickTargetFromBoard ? "pointer" : undefined }}
          >
            {me.life}
          </span>
          <div className="player-header-name-stack">
            {canTargetSelf ? (
              <button
                type="button"
                className="battlefield-name min-w-0 cursor-pointer text-[16px] uppercase tracking-wider font-bold"
                data-player-target={me.id}
                data-player-target-name={me.id}
                onPointerDown={handlePlayerTargetPointerDown}
                onClick={handlePlayerTargetClick}
              >
                {playerDisplayName(players, me)}
              </button>
            ) : canChoosePerspective ? (
              <PlayerPerspectiveMenu
                label={t("action.playingAs")}
                currentId={state?.perspective ?? me?.id ?? 0}
                isActivePlayer={isActivePlayer}
                onSelect={onChangePerspective}
                players={players.map((player) => ({
                  id: player.id,
                  name: playerDisplayName(players, player),
                  accent: getPlayerAccent(players, player.id, state?.perspective, playerAccentOverrides)?.hex,
                }))}
              />
            ) : (
              <span className="battlefield-name min-w-0 text-[16px] uppercase tracking-wider font-bold" data-player-target-name={me.id}>
                <span className={cn(isActivePlayer && "battlefield-name-text--active")} data-name-active={isActivePlayer} data-name-priority={isPriorityPlayer}>
                  {playerDisplayName(state?.players || [], me)}
                </span>
              </span>
            )}
          </div>
        </div>
        {!focusedHudDesktop ? <><NextTurnButton /><PriorityHoldControl /></> : null}
        {!focusedHudDesktop && <div className="local-player-mana-dock">
        <ManaPool
          pool={me.mana_pool}
          player={me}
          alwaysVisible
          compact
          className="player-name-mana battlefield-header-mana"
        />
        </div>}
        {focusedHudDesktop ? (
          // Chat tab sits right after the player's name, between it and the
          // hand; the panel opens upward from there.
          <div className="player-header-chat-dock">
            <LobbyChat />
          </div>
        ) : null}
        {middleUtilityControls && !dockNavigationUtilities ? (
          <div className="player-header-utility-controls">
            {cloneElement(middleUtilityControls, { showBrand: focusedHudDesktop })}
          </div>
        ) : null}
      </div>
      {focusedHudDesktop ? (
        <div className="player-header-card-controls">
          <PlayNavigation onOpenLobby={zoneActionControls?.props?.onOpenLobby} onAddCardNotice={zoneActionControls?.props?.onAddCardNotice} />
        </div>
      ) : null}
      {!dockStackRailInBoard ? (
        <StackTimelineRail
          selectedObjectId={selectedObjectId}
          onInspectObject={onInspect}
          className="h-full flex-1 self-stretch pl-2"
        />
      ) : null}
    </div>
  ) : null;
  const sharedMiddleElement = sharedMiddleControls ? (
    <div
      className={cn(
        "table-shared-control-band relative min-h-0 overflow-visible",
        expandedActionBar ? "z-[90]" : (middleInspectorDock ? "z-[70]" : "z-20")
      )}
      data-inspector-open={middleInspectorDock && selectedObjectId != null ? "true" : "false"}
      data-expanded-decision={expandedActionBar ? "true" : "false"}
      style={{
        ...playerAccentStyle(playerAccent),
        "--middle-inspector-width": "clamp(460px, calc(100vw - 600px), 840px)",
      }}
    >
      {expandedActionBar && middleTopbar && !focusedHudDesktop ? (
        <div className="table-decision-turn-status">
          {cloneElement(middleTopbar, { statusOnly: true })}
        </div>
      ) : null}
      <div className="table-decision-strips relative min-w-0">
        {!expandedActionBar ? (
          <div
            className="table-shared-control-stack relative z-[1] grid min-h-0 gap-0 overflow-visible"
          >
            <div className="table-shared-toolbar-slot relative overflow-visible">
              {middleToolbarElement}
            </div>
            {!focusedHudDesktop && <div className="table-shared-player-slot relative overflow-visible">
              {middlePlayerHeaderElement}
            </div>}
          </div>
        ) : null}
        {expandedActionBar && !focusedHudDesktop ? (
          <div
            className="table-shared-action-slot table-decision-overlay-slot absolute inset-0 z-[115] overflow-visible"
          >
            {actionBarElement}
          </div>
        ) : null}
        {expandedActionBar && !focusedHudDesktop ? (
          <div
            className="table-decision-submit-slot"
            data-decision-submit-portal-host="true"
          />
        ) : null}
        {middleInspectorDock ? (
          <div
            className="table-shared-inspector-dock pointer-events-none absolute right-2 z-[110] flex items-start justify-end overflow-visible"
            style={{
              top: "2px",
              right: "20px",
              bottom: "0px",
              width: "var(--middle-inspector-width)",
            }}
            data-inspector-dock="middle"
          >
            {middleInspectorDock}
          </div>
        ) : null}
      </div>
      {/* The desktop header is fixed to the viewport. Keep its chat and
          controls mounted as the target picker replaces the toolbar. */}
      {focusedHudDesktop || expandedActionBar ? (
        <div className="table-decision-utility-row">
          {middlePlayerHeaderElement}
        </div>
      ) : null}
    </div>
  ) : null;
  const planarZoneElement = (
    <PlanarZone
      state={state}
      selectedObjectId={selectedObjectId}
      onInspect={onInspect}
    />
  );
  // Every decision's buttons stand here, in one column at the middle strip's
  // right end (action-column.css): the main action on top, the rest under it.
  const decisionAccent = getDecisionButtonAccent(state, decision, playerAccentOverrides);
  const humanActionDockElement = focusedHudDesktop ? (
    <div
      className="battlefield-human-action-dock"
      data-human-action-dock
      style={{ "--decision-main-accent": decisionAccent.hex, "--decision-main-rgb": decisionAccent.rgb }}
      data-mana-payment={decision?.kind === "mana_payment" && !surrenderRequested ? "true" : undefined}
    >
      <div className="battlefield-human-decision-dock">
        <div ref={decisionRolloutRef} className="table-action-bar battlefield-human-decision-panel">
          {decision?.kind === 'mana_payment' && !surrenderRequested ? (
            <>
              <div ref={setPaymentActionsHost} className="desktop-payment-actions-host" />
              <div ref={setPaymentFooterHost} className="desktop-mana-payment-actions" />
            </>
          ) : <DecisionPopupLayer
            priorityInline
            dockSubmitFooter
            quickControls={humanQuickControlsElement}
            selectedObjectId={selectedObjectId}
            stripHost={decisionStripHost}
          />}
        </div>
      </div>
      <div className="decision-mana-dock">
        <ManaPool pool={me.mana_pool} player={me} alwaysVisible compact activeScale={2} />
      </div>
    </div>
  ) : null;
  if (landscapeMobileViewport) {
    return (
      <div className="relative h-full min-h-0">
        <MobileBattleScene
          me={me}
          opponents={opponents}
          selectedObjectId={selectedObjectId}
          onInspect={onInspect}
          focusedStackObjectId={focusedStackObjectId}
          onFocusStackObject={onFocusStackObject}
          legalTargetPlayerIds={legalTargetPlayerIds}
          legalTargetObjectIds={legalTargetObjectIds}
          mobileOpponentIndex={mobileOpponentIndex}
          setMobileOpponentIndex={setMobileOpponentIndex}
          mobileViewMode={mobileViewMode}
          setMobileViewMode={setMobileViewMode}
          onOpenDecklist={handleOpenDecklist}
        />
        <OpenDecklistModal decklist={openDecklist} onClose={() => setOpenDecklist(null)} />
        <LoopShortcutDialogs />
        {planarZoneElement}
      </div>
    );
  }

  return (
    <main
      ref={tableRef}
      className="table-gradient table-shell relative rounded-none grid gap-0 p-0 min-h-0 h-full overflow-visible"
      data-drop-zone
      data-tablet-compact={tabletCompactViewport ? "true" : "false"}
      data-decision-strip-removed={sharedMiddleElement ? "true" : "false"}
      data-battlefield-style={battlefieldAppearance.compactCards ? "compact" : "full"}
      data-focused-hud={focusedHudDesktop ? "true" : "false"}
      data-multiplayer-board={opponents.length > 1 ? "true" : undefined}
      style={{
        "--opponent-board-share": opponents.length > 1 ? "1fr" : "0.86fr",
        "--local-board-share": opponents.length > 1 ? "1fr" : "1.14fr",
        // Keep in sync with the focused HUD split in design-system.css.
        gridTemplateRows: focusedHudDesktop
          ? "minmax(0,var(--opponent-board-share)) auto minmax(0,var(--local-board-share))"
          : mergeActionBarIntoMyZone
          ? (tabletCompactViewport
            ? "minmax(0,0.9fr) minmax(0,1.1fr)"
            : "minmax(0,1fr) minmax(0,1fr)")
          : sharedMiddleElement
            ? `minmax(0,1.09fr) auto ${sharedMiddleBattlefieldInset}px minmax(0,1fr)`
            : "minmax(0,1fr) minmax(0,1fr)",
      }}
    >
      <OpponentZone
        opponents={opponents}
        selectedObjectId={selectedObjectId}
        onInspect={onInspect}
        onOpenDecklist={handleOpenDecklist}
        zoneViews={zoneViews}
        zoneActivityByPlayer={zoneActivityByPlayer}
        legalTargetPlayerIds={legalTargetPlayerIds}
        legalTargetObjectIds={legalTargetObjectIds}
        mobileViewport={nonDesktopViewport}
        activeOpponentIndex={mobileOpponentIndex}
        setActiveOpponentIndex={setMobileOpponentIndex}
      />
      {focusedHudDesktop && (
        <div ref={phaseDividerRef} className="table-phase-divider">
          {/* Reserve both tracker rows so combat never resizes either field. */}
          <div className="topbar-phase-shell" inert={decision?.kind === "mana_payment" && !surrenderRequested}><PhaseTrack compact reserveCombatSpace /></div>
          {decision?.kind === 'mana_payment' && !surrenderRequested && (
            <DesktopManaPaymentStrip>
              <ManaPaymentDecision
                decision={decision}
                footerHost={paymentFooterHost}
                actionsHost={paymentActionsHost}
                quickControls={humanQuickControlsElement}
                canAct={samePlayerId(decision.player, perspective) && !multiplayer?.submittingAction && !multiplayer?.peerWait}
              />
            </DesktopManaPaymentStrip>
          )}
          <div ref={setDecisionStripHost} className="desktop-decision-strip" />
          {humanActionDockElement}
        </div>
      )}
      {planarZoneElement}
      {!mergeActionBarIntoMyZone && sharedMiddleElement}
      {!mergeActionBarIntoMyZone && !sharedMiddleElement && middleToolbarElement}
      <MyZone
        player={me}
        selectedObjectId={selectedObjectId}
        onInspect={onInspect}
        onOpenDecklist={handleOpenDecklist}
        zoneViews={zoneViews}
        zoneActivity={zoneActivityByPlayer[String(me?.id ?? me?.index ?? "")] || {}}
        legalTargetPlayerIds={legalTargetPlayerIds}
        legalTargetObjectIds={legalTargetObjectIds}
        headerControls={myZoneHeaderControls}
        stackAdjacentControls={null}
        zonePriorityControls={focusedHudDesktop ? (
          <div className="zone-priority-controls decision-quick-controls" role="group" aria-label={ui("Priority controls")}>
            <SoundToggle />
            <PriorityHoldControl battlefield />
            <LoopShortcutButton />
          </div>
        ) : null}
        hidePriorityHold={focusedHudDesktop}
        headerInspectorDock={!mergeActionBarIntoMyZone && !sharedMiddleElement ? middleInspectorDock : null}
        headerActionBar={!mergeActionBarIntoMyZone && !sharedMiddleElement ? actionBarElement : null}
        embeddedActionBar={mergeActionBarIntoMyZone ? actionBarElement : null}
        zoneActionControls={!mergeActionBarIntoMyZone && !sharedMiddleElement ? zoneActionControls : null}
        dockStackRail={dockStackRailInBoard}
        hideHeader={Boolean(sharedMiddleElement)}
        hideMobileHandRail={tabletCompactViewport}
        tableGridRow={sharedMiddleElement && !focusedHudDesktop ? "3 / span 2" : null}
        battlefieldTopInset={focusedHudDesktop
          ? 16
          : (sharedMiddleElement ? sharedMiddleBattlefieldInset : 0)}
      />
      {/* The brand opens the menu, with the site links under it. */}
      {focusedHudDesktop && middleUtilityControls ? (
        <div className="navigation-utility-controls" inert={decision?.kind === "mana_payment" && !surrenderRequested}>
          {cloneElement(middleUtilityControls, { brandMenu: true, showLearn: true })}
        </div>
      ) : null}
      <OpenDecklistModal
        decklist={openDecklist}
        onClose={() => setOpenDecklist(null)}
      />
      <LoopShortcutDialogs />
    </main>
  );
}
