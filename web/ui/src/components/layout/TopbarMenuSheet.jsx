import SoundSettings from "./SoundSettings";
import usePrioritySettings from "@/hooks/usePrioritySettings";
import useGraphicsQuality from '@/hooks/useGraphicsQuality';
import useBattlefieldAppearance from '@/hooks/useBattlefieldAppearance';
import useUiText from "@/i18n/useUiText";
import { useEffect, useMemo, useState } from "react";
import { useGame } from "@/context/GameContext";
import { useSuppressCardPreview } from "@/context/HoverContext";
import { copyTextToClipboard } from "@/lib/clipboard";
import { buildPuzzleUrlFromGameState } from "@/lib/puzzles";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Slider } from "@/components/ui/slider";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetTitle,
  SheetTrigger,
} from "@/components/ui/sheet";
import { Activity, CircleHelp, ExternalLink, UserPlus, X, Github, Keyboard, Menu, Puzzle, RefreshCw, ScrollText, Settings2, Share2, ShieldCheck, Shuffle, Users } from "lucide-react";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import AddCardSheet from "./AddCardSheet";
import SurrenderButton from "./SurrenderButton";
import SocialLinks from "./SocialLinks";
import { LearnButton } from "./PlayNavigation";
import CardCreationControls from "./CardCreationControls";
import CreateCardForgeSheet from "./CreateCardForgeSheet";
import VerifyMatchSheet from "./VerifyMatchSheet";
import DiagnosticsSheet from "./DiagnosticsSheet";
import RandomGameSheet from "./RandomGameSheet";
import AuditReplayControls from "./AuditReplayControls";
import ExportMatchButton from "./ExportMatchButton";
import { playerDisplayName } from "@/lib/player-display";
import { getPlayerAccent } from "@/lib/player-colors";
import { UI_FONT_OPTIONS } from "@/lib/ui-fonts";
import { useI18n } from "@/i18n/I18nContext";
import { openKeyboardShortcuts, useShortcutHints } from "@/lib/shortcuts-overlay";
import { MAX_TABLE_SEATS, MIN_TABLE_SEATS, defaultSeatName } from "@/lib/table-setup";

const MENU_TABS = [
  { value: "play", label: "Play" },
  { value: "table", label: "Table" },
  { value: "settings", label: "Settings" },
  { value: "developer", label: "Developer" },
];
const MENU_TAB_STORAGE_KEY = "ironsmith.menuTab";

function readMenuTab() {
  try {
    const saved = localStorage.getItem(MENU_TAB_STORAGE_KEY);
    return MENU_TABS.some(entry => entry.value === saved) ? saved : "play";
  } catch {
    return "play";
  }
}

function MenuSection({ title, description, help, children }) {
  return (
    <section className="settings-group">
      <div className="settings-heading">
        <h2>{title}</h2>
        {help}
      </div>
      {description && <p>{description}</p>}
      {children}
    </section>
  );
}

export default function TopbarMenuSheet({
  playerNames,
  setPlayerNames,
  startingLife,
  setStartingLife,
  onReset,
  onRefresh,
  onToggleLog,
  onOpenPuzzleSetup,
  onOpenLobby,
  onGenerateRandomGame = null,
  puzzleSetupMode = false,
  onAddCardNotice,
  triggerIcon = "settings",
}) {
  const ui = useUiText();
  const [open, setOpen] = useState(false);
  const [tab, setTab] = useState(readMenuTab);
  const selectTab = (value) => {
    setTab(value);
    try { localStorage.setItem(MENU_TAB_STORAGE_KEY, value); } catch { /* Tab memory is a convenience. */ }
  };
  useSuppressCardPreview(open);
  const {
    state,
    wasmRegistryCount,
    wasmRegistryTotal,
    multiplayer,
    priorityPolicy,
    fixedStartingBoard,
    setFixedStartingBoard,
    inspectorDebug,
    setInspectorDebug,
    setStatus,
    semanticThreshold = 0,
    setSemanticThreshold,
    cardsMeetingThreshold,
    uiFont,
    setUiFont,
    playerAccentOverrides,
    setPlayerAccentOverride,
    followActivePlayer,
    setFollowActivePlayer,
  } = useGame();
  const priorityStatus = usePrioritySettings();
  const [shortcutHints, setShortcutHints] = useShortcutHints();
  const { locale, locales, setLocale, t } = useI18n();
  const [graphicsQuality, setGraphicsQuality] = useGraphicsQuality();
  const [battlefieldAppearance, setBattlefieldAppearance] = useBattlefieldAppearance();

  const players = useMemo(() => state?.players || [], [state?.players]);
  const perspective = state?.perspective;
  const me = players.find((player) => player.id === perspective) || players[0];
  const perspectiveAccent = getPlayerAccent(
    players,
    perspective,
    perspective ?? 0,
    playerAccentOverrides
  );
  // Raw slots keep a blank name editable; Reset gives it a default name.
  const playerNameSlots = useMemo(() => {
    const slots = String(playerNames ?? "").split(",").map((name) => name.trim()).slice(0, MAX_TABLE_SEATS);
    while (slots.length < MIN_TABLE_SEATS) slots.push("");
    return slots;
  }, [playerNames]);
  const seatCount = playerNameSlots.length;
  const commanderTable = seatCount >= 3;
  const lobbyBusy = multiplayer.mode !== "idle";
  const inMatch = Boolean(multiplayer.matchStarted || multiplayer.mode === "in_match");
  const addLocked = multiplayer.mode !== "idle" && !multiplayer.matchStarted;
  const compiledLabel = useMemo(() => {
    if (!Number.isFinite(wasmRegistryCount) || wasmRegistryCount < 0) return "-";
    if (wasmRegistryTotal > 0) {
      return `${wasmRegistryCount.toLocaleString()}/${wasmRegistryTotal.toLocaleString()}`;
    }
    return wasmRegistryCount.toLocaleString();
  }, [wasmRegistryCount, wasmRegistryTotal]);
  const lobbyLabel = lobbyBusy
    ? `Lobby ${multiplayer.players.length}/${multiplayer.desiredPlayers || 0}`
    : t("settings.noLobby");
  const connectionWarnings = multiplayer.connectionWarnings || [];
  const offlinePlayers = connectionWarnings.filter((warning) => !warning.local);
  const updatePlayerName = (index, value) => {
    const nextNames = [...playerNameSlots];
    // Commas separate seats in the saved setup, so they cannot be part of a name.
    nextNames[index] = value.replace(/,/g, "");
    setPlayerNames(nextNames.join(","));
  };
  const addPlayer = () => {
    if (seatCount >= MAX_TABLE_SEATS) return;
    setPlayerNames([...playerNameSlots, defaultSeatName(seatCount)].join(","));
  };
  const removePlayer = (index) => {
    if (seatCount <= MIN_TABLE_SEATS) return;
    setPlayerNames(playerNameSlots.filter((_, slot) => slot !== index).join(","));
  };

  const handleOpenLobby = () => {
    setOpen(false);
    onOpenLobby();
  };

  const handleRefresh = () => {
    setOpen(false);
    onRefresh();
  };
  const handleOpenPuzzleSetup = () => {
    setOpen(false);
    onOpenPuzzleSetup();
  };
  const handleShareCurrentTable = async () => {
    setOpen(false);
    const shareUrl = buildPuzzleUrlFromGameState(state);
    if (!shareUrl) {
      setStatus("Could not build a puzzle link from the current table", true);
      return;
    }

    const copied = await copyTextToClipboard(shareUrl);
    setStatus(copied ? "Copied current table puzzle link" : "Could not copy puzzle link", !copied);
  };
  const handleToggleLog = () => {
    setOpen(false);
    onToggleLog();
  };
  const triggerGlyph = triggerIcon === "menu"
    ? <Menu className="size-3.5" />
    : <Settings2 className="size-3.5" />;
  const selectedPlayer = perspective ?? players[0]?.id ?? 0;
  const [forgePlayer, setForgePlayer] = useState(selectedPlayer);
  const [forgeZone, setForgeZone] = useState("battlefield");
  const [forgeSkipTriggers, setForgeSkipTriggers] = useState(false);

  useEffect(() => {
    setForgePlayer(selectedPlayer);
  }, [selectedPlayer]);

  return (
    <Sheet open={open} onOpenChange={setOpen}>
      <SheetTrigger asChild>
        {triggerIcon === "brand" ? (
          <button type="button" className="topbar-brand-menu-trigger"
            aria-label={ui(t("app.openNavigationMenu"))} title={ui(t("app.menu"))}>
            <Menu size={17} aria-hidden="true" />
          </button>
        ) : <Button
          variant="secondary"
          size="icon-xs"
          className="stone-pill topbar-menu-trigger rounded-none text-[#d8c8a7] hover:text-[#fff1cd]"
          aria-label={ui(triggerIcon === "menu" ? t("app.openNavigationMenu") : t("app.openGameMenu"))}
          title={ui(triggerIcon === "menu" ? t("app.menu") : t("app.settings"))}
        >
          {triggerGlyph}
        </Button>}
      </SheetTrigger>
      <SheetContent side="center" className="settings-sheet workspace-sheet p-0">
        <SheetDescription className="sr-only">{t("settings.description")}</SheetDescription>
        <Tabs value={tab} onValueChange={selectTab} className="settings-sheet-tabs workspace-tabs">
          <header className="workspace-header">
            <SheetTitle aria-label={t("settings.table")}><Settings2 aria-hidden="true" />{t("app.menu")}</SheetTitle>
            <TabsList variant="line" aria-label={ui("Menu sections")}>
              {MENU_TABS.map(entry => (
                <TabsTrigger key={entry.value} value={entry.value} className="settings-sheet-tab">
                  {ui(entry.label)}
                </TabsTrigger>
              ))}
            </TabsList>
          </header>

          <TabsContent value="play" className="settings-panel">
            <MenuSection
              title={ui(inMatch ? "Current match" : "Start a game")}
              description={ui(inMatch
                ? "Concede the match in progress, or reopen its lobby."
                : "Host or join a multiplayer lobby, or set up a table to play on your own.")}
            >
              <div className="settings-actions">
                {inMatch ? <SurrenderButton className="settings-button" onClick={() => setOpen(false)} /> : null}
                <Button onClick={handleOpenLobby}>
                  <Users className="size-3.5" />
                  {ui("Lobby")}
                </Button>
                {!inMatch && <CardCreationControls onAddCardNotice={onAddCardNotice} />}
                {onGenerateRandomGame ? (
                  <RandomGameSheet
                    onGenerate={onGenerateRandomGame}
                    disabled={lobbyBusy}
                    trigger={(
                      <Button variant="secondary" size="sm" className="settings-button" disabled={lobbyBusy}>
                        <Shuffle className="size-3.5" />
                        {t("action.randomGame")}
                      </Button>
                    )}
                  />
                ) : null}
                <Button variant="secondary" size="sm" className="settings-button" disabled={lobbyBusy} onClick={handleOpenPuzzleSetup}>
                  <Puzzle className="size-3.5" />
                  {puzzleSetupMode ? t("action.closePuzzle") : t("action.puzzleSetup")}
                </Button>
                <div className="flex items-center gap-2">
                  <LearnButton onOpen={() => setOpen(false)} />
                  <SocialLinks />
                </div>
              </div>
            </MenuSection>
            <MenuSection title={t("settings.match.title")}>
              <div className="settings-pair">
                {playerNameSlots.map((playerName, index) => (
                  <label key={index} className="settings-field">
                    {`${t("settings.player")} ${index + 1}`}
                    <span className="settings-seat-row">
                      <input
                        className="settings-input"
                        value={playerName}
                        placeholder={defaultSeatName(index)}
                        disabled={lobbyBusy}
                        onChange={(event) => updatePlayerName(index, event.target.value)}
                      />
                      {seatCount > MIN_TABLE_SEATS ? (
                        <button
                          type="button"
                          className="settings-seat-remove"
                          aria-label={ui("Remove {0}", { 0: playerName || defaultSeatName(index) })}
                          title={ui("Remove player")}
                          disabled={lobbyBusy}
                          onClick={(event) => { event.preventDefault(); removePlayer(index); }}
                        >
                          <X className="size-3.5" aria-hidden="true" />
                        </button>
                      ) : null}
                    </span>
                  </label>
                ))}
                {seatCount < MAX_TABLE_SEATS ? (
                  <Button
                    variant="secondary"
                    size="sm"
                    className="self-end"
                    disabled={lobbyBusy}
                    onClick={addPlayer}
                  >
                    <UserPlus className="size-3.5" />
                    {ui("Add player")}
                  </Button>
                ) : null}
                <label className="settings-field">
                  {t("settings.startingLife")}
                  <input
                    className="settings-input"
                    type="number"
                    min={1}
                    value={startingLife}
                    disabled={lobbyBusy}
                    onChange={(event) => setStartingLife(Number(event.target.value) || 20)}
                  />
                </label>
              </div>
              <p>
                {ui(commanderTable
                  ? "Reset Match deals random Commander or Pauper EDH decks to {0} players, at that format's starting life."
                  : "Reset Match deals two random decks from Modern, Legacy, Pioneer, Standard, Vintage or Pauper. Add a third player for Commander.",
                { 0: seatCount })}
              </p>
              <div className="grid gap-2">
                <label className="settings-check">
                  <Checkbox
                    checked={fixedStartingBoard}
                    onCheckedChange={(value) => setFixedStartingBoard(value === true)}
                  />
                  {t("settings.fixedStartingBoard")}
                </label>
                <p>
                  {t("settings.fixedStartingBoard.description")}
                </p>
              </div>
              <Button
                variant="destructive"
                size="sm"
                className="settings-reset"
                disabled={lobbyBusy}
                onClick={onReset}
              >
                {t("action.resetMatch")}
              </Button>
            </MenuSection>
          </TabsContent>

          <TabsContent value="table" className="settings-panel">
            <MenuSection title={ui("This table")}>
              <div className="settings-actions">
                <Button variant="secondary" size="sm" className="settings-button" onClick={handleShareCurrentTable}>
                  <Share2 className="size-3.5" />
                  {t("action.shareTable")}
                </Button>
                <VerifyMatchSheet
                  trigger={(
                    <Button
                      variant="secondary"
                      size="sm"
                      className="settings-button"
                    >
                      <ShieldCheck className="size-3.5" />
                      {t("action.verifyMatch")}
                    </Button>
                  )}
                />
                <Button variant="secondary" size="sm" className="settings-button" onClick={handleToggleLog}>
                  <ScrollText className="size-3.5" />
                  {t("settings.openLog")}
                </Button>
                <Button variant="secondary" size="sm" className="settings-button" onClick={handleRefresh}>
                  <RefreshCw className="size-3.5" />
                  {t("action.refreshView")}
                </Button>
                <ExportMatchButton className="settings-button" />
              </div>
              <AuditReplayControls />
            </MenuSection>
            <MenuSection title={t("settings.info.title")}>
              <dl className="settings-stats">
                <div>
                  <dt>{t("settings.view")}</dt>
                  <dd>{me?.name || "–"}</dd>
                </div>
                <div>
                  <dt>{t("settings.lobby")}</dt>
                  <dd>{ui(lobbyLabel)}</dd>
                </div>
                {multiplayer.matchStarted && offlinePlayers.length > 0 && (
                  <div className="settings-disconnected">
                    <dt>{t("settings.disconnected")}</dt>
                    <dd>
                      {offlinePlayers.map((player) => {
                        const display = playerDisplayName(
                          state?.players || [],
                          player.playerIndex ?? player.index ?? player.id
                        );
                        return display === "?" ? player.name : display;
                      }).join(", ")}
                    </dd>
                  </div>
                )}
              </dl>
            </MenuSection>
          </TabsContent>

          <TabsContent value="settings" className="settings-panel">
            <div className="settings-column">
              <MenuSection title={t("settings.live.title")}>
                <label className="settings-check">
                  <Checkbox
                    checked={!!priorityStatus?.fullControl}
                    title={ui("Manually confirm every priority and choice.")}
                    onCheckedChange={(value) => priorityPolicy?.setFullControl(Boolean(value), state)}
                  />
                  {ui("Full control")}
                </label>
                <label className="settings-check">
                  <Checkbox
                    checked={followActivePlayer}
                    disabled={Boolean(multiplayer?.matchStarted)}
                    title={ui("In local games, switch the view to whichever player has to act, so one person can play every seat.")}
                    onCheckedChange={(value) => setFollowActivePlayer(Boolean(value))}
                  />
                  {ui("Follow active player")}
                </label>
                <label className="settings-check">
                  <Checkbox
                    checked={shortcutHints}
                    onCheckedChange={(value) => setShortcutHints(Boolean(value))}
                  />
                  {ui("Show shortcut hints")}
                </label>
                <Button variant="secondary" onClick={() => {
                  setOpen(false);
                  openKeyboardShortcuts();
                }}>
                  <Keyboard className="size-3.5" />
                  {ui("Keyboard shortcuts")}
                </Button>
              </MenuSection>
              <MenuSection title={ui("Interface")}>
                <label className="settings-field">
                  {t("settings.language.label")}
                  <select className="settings-input" value={locale} onChange={event => setLocale(event.target.value)}>
                    {locales.map(entry => (
                      <option key={entry.id} value={entry.id}>{ui(entry.label)}</option>
                    ))}
                  </select>
                </label>
                <label className="settings-field">
                  {t("settings.interfaceFont")}
                  <select
                    className="settings-input"
                    value={uiFont}
                    onChange={(event) => setUiFont(event.target.value)}
                  >
                    {UI_FONT_OPTIONS.map((font) => (
                      <option key={font.name} value={font.name}>{font.name}</option>
                    ))}
                  </select>
                </label>
                <label className="settings-field">
                  {t("settings.playerAccent")}
                  <span className="settings-color">
                    <input
                      className="settings-input"
                      type="color"
                      value={perspectiveAccent.hex}
                      onChange={event => setPlayerAccentOverride(perspective ?? 0, event.target.value)}
                      aria-label={t("settings.playerAccent")}
                    />
                    <span aria-hidden="true">{perspectiveAccent.hex.toUpperCase()}</span>
                  </span>
                </label>
              </MenuSection>
            </div>
            <div className="settings-column">
              <MenuSection title={t("settings.appearance.eyebrow")} help={(
                <Popover>
                  <PopoverTrigger asChild>
                    <button type="button" className="settings-info" aria-label={ui("About graphics and card finishes")}>
                      <CircleHelp size={16} />
                    </button>
                  </PopoverTrigger>
                  <PopoverContent data-ui-layer="tooltip" className="workspace-help grid gap-2" collisionPadding={12}>
                    <p>{ui("Off: static board. Low: simple scenery. High: full effects. Card and text clarity stays the same.")}</p>
                    <p>{ui("Live effects animate custom card finishes in the inspector and use more graphics resources.")}</p>
                  </PopoverContent>
                </Popover>
              )}>
                <label className="settings-field">
                  {ui("Graphics")}
                  <select className="settings-input" aria-label={ui("Graphics")}
                    value={graphicsQuality} onChange={event => setGraphicsQuality(event.target.value)}>
                    <option value="off">{ui("Off")}</option>
                    <option value="low">{ui("Low")}</option>
                    <option value="high">{ui("High")}</option>
                  </select>
                </label>
                <label className="settings-field">
                  {ui("Battlefield cards")}
                  <select className="settings-input" aria-label={ui("Battlefield cards")}
                    value={battlefieldAppearance.compactCards ? "compact" : "full"}
                    onChange={event => setBattlefieldAppearance("compactCards", event.target.value === "compact")}>
                    <option value="compact">{ui("Compact artwork")}</option>
                    <option value="full">{ui("Full cards")}</option>
                  </select>
                </label>
                <label className="settings-field">
                  {ui("Noncreature lands")}
                  <select className="settings-input" aria-label={ui("Noncreature lands")}
                    value={battlefieldAppearance.compactLands ? "compact" : "standard"}
                    onChange={event => setBattlefieldAppearance("compactLands", event.target.value === "compact")}>
                    <option value="compact">{ui("Small artwork tiles")}</option>
                    <option value="standard">{ui("Match battlefield cards")}</option>
                  </select>
                </label>
                <label className="settings-field">
                  {ui("Card finishes")}
                  <select className="settings-input" aria-label={ui("Card finishes")}
                    value={battlefieldAppearance.cardFinishEffects ? "live" : "static"}
                    onChange={event => setBattlefieldAppearance("cardFinishEffects", event.target.value === "live")}>
                    <option value="static">{ui("Static")}</option>
                    <option value="live">{ui("Live foil and print effects")}</option>
                  </select>
                </label>
              </MenuSection>
              <SoundSettings inputClass="settings-input" />
            </div>
          </TabsContent>

          <TabsContent value="developer" className="settings-panel">
            <div className="settings-column">
              <MenuSection title={ui("Cards")}>
                {inMatch ? (
                  <p>
                    {ui("Card tools are unavailable during a multiplayer match.")}
                  </p>
                ) : (
                  <div className="settings-pair">
                    <AddCardSheet
                      onAddCardNotice={onAddCardNotice}
                      trigger={(
                        <Button
                          variant="secondary"
                          size="sm"
                          className="settings-button"
                          disabled={addLocked}
                        >
                          {t("action.addCard")}
                        </Button>
                      )}
                    />
                    <CreateCardForgeSheet
                      disabled={addLocked}
                      players={players}
                      selectedPlayer={forgePlayer}
                      onSelectPlayer={setForgePlayer}
                      zone={forgeZone}
                      onZoneChange={setForgeZone}
                      skipTriggers={forgeSkipTriggers}
                      onSkipTriggersChange={setForgeSkipTriggers}
                      trigger={(
                        <button
                          type="button"
                          className="settings-button"
                          disabled={addLocked}
                        >
                          {t("action.compileCard")}
                        </button>
                      )}
                    />
                  </div>
                )}
              </MenuSection>
              <MenuSection title={ui("Debugging")}>
                <label className="settings-check">
                  <Checkbox
                    checked={inspectorDebug}
                    onCheckedChange={(value) => setInspectorDebug(Boolean(value))}
                  />
                  {t("settings.debug")}
                </label>
                <div className="settings-pair">
                  <DiagnosticsSheet
                    trigger={(
                      <Button variant="secondary" size="sm" className="settings-button">
                        <Activity className="size-3.5" />
                        {t("action.diagnostics")}
                      </Button>
                    )}
                  />
                  <Button variant="secondary" asChild>
                    <a
                      href="https://github.com/Chiplis/ironsmith"
                      target="_blank"
                      rel="noopener noreferrer"
                    >
                      <Github className="size-3.5" />
                      {t("settings.repository")}
                      <ExternalLink className="size-3" />
                    </a>
                  </Button>
                </div>
              </MenuSection>
            </div>
            <MenuSection title={ui("Card pool")}
              description={ui("Cards are only offered when their compiled rules match the printed text at least this closely.")}>
              <div className="settings-stat">
                <span>{t("settings.fidelityThreshold")}</span>
                <strong className="settings-fidelity-value">{Math.round(semanticThreshold)}%</strong>
              </div>
              <Slider aria-label={ui("Card fidelity threshold")} min={0} max={100} step={1}
                value={[Math.round(semanticThreshold)]}
                onValueChange={([value]) => setSemanticThreshold(value)} />
              <dl className="settings-stats">
                <div><dt>{ui("Cards meeting threshold")}</dt><dd>{cardsMeetingThreshold?.toLocaleString()}</dd></div>
                <div><dt>{t("settings.cardsCompiled")}</dt><dd>{compiledLabel}</dd></div>
              </dl>
            </MenuSection>
          </TabsContent>
        </Tabs>
      </SheetContent>
    </Sheet>
  );
}
