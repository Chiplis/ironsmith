import { Users } from "lucide-react";
import { loadCommunityLibrary } from '@/lib/community-library';
import { CommunityFormatSummary } from "./CommunityFormatEditor";
import { normalizeCommunityFormat, validateCommunityDeck } from "@/lib/community-format";
import SaveLobbyDeck from "./SaveLobbyDeck";
import useUiText from "@/i18n/useUiText";
import PublicLobbySearch from './PublicLobbySearch';
import { PUBLIC_FORMATS, isLegalityFormat, relayBaseUrl, usesCommanders } from '@/lib/relay/formats';
import { validateFormatDeck, deckConfigurationProblems, formatCatalogDate, loadFormatCatalog } from '@/lib/relay/format-legality';
import { useEffect, useMemo, useState } from "react";
import { lobbyArtPlan, preloadArtPlan } from "@/lib/known-card-art";
import { readStoredPlayerName, sanitizeStoredPlayerName, writeStoredPlayerName } from "@/lib/player-name";
import LocalLobbySearch from "./LocalLobbySearch";
import TournamentPanel from "./TournamentPanel";
import DeckLoadingView from "@/components/board/DeckLoadingView";
import { listTournamentCertificates } from "@/lib/tournament/credentials";
import { readRelayOnlyPreference, writeRelayOnlyPreference } from "@/lib/relay/session";
import CompetitiveDeckPicker from "./CompetitiveDeckPicker";
import LobbyDeckEditor, { LobbyDeckCatalogPicker } from "./LobbyDeckEditor";
import {
  commanderDeckTarget,
  formatDeckRequirement,
  formatName,
  useLobbyDeckOptions,
} from "@/lib/lobby-deck";
import { useGame } from "@/context/GameContext";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import PreservingTextarea from "@/components/ui/PreservingTextarea";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetTitle,
} from "@/components/ui/sheet";
import { copyTextToClipboard } from "@/lib/clipboard";
import {
  COMMANDER_DECK_SIZE,
  LOBBY_DECK_SIZE,
  MATCH_FORMAT_COMMANDER,
  MATCH_FORMAT_NORMAL,
  MATCH_FORMAT_PLANECHASE,
  normalizeMatchFormat,
  parseCommanderList,
  parseDeckList,
  parseSideboardList,
  readDefaultLobbyDeck,
} from "@/lib/decklists";
import {
  MULTIPLAYER_SECURITY_TRUSTED,
  MULTIPLAYER_SECURITY_VERIFIED,
  normalizeMultiplayerSecurityMode,
} from "@/lib/multiplayer-security";

const pill =
  "stone-pill inline-flex items-center justify-center rounded-none px-3 py-2 text-[13px] font-semibold uppercase tracking-[0.18em] transition-all select-none";
const inputClass =
  "fantasy-field w-full px-3 py-2 text-[14px] text-foreground outline-none";
const labelClass =
  "grid gap-1 text-[12px] uppercase tracking-[0.18em] text-muted-foreground";
const textareaClass =
  "fantasy-field min-h-[220px] w-full p-3 text-[14px] text-foreground outline-none font-mono resize-none";
const commanderTextareaClass =
  "fantasy-field lobby-sheet-commander-input min-h-[108px] w-full p-3 text-[14px] text-foreground outline-none font-mono resize-none";
const startButtonClass =
  "stone-pill inline-flex w-full items-center justify-center rounded-none px-4 py-3 text-[13px] font-semibold uppercase tracking-[0.2em] transition-all disabled:cursor-not-allowed disabled:opacity-50";
const panelClass = "lobby-sheet-panel fantasy-sheet-section grid gap-4 p-4";
const infoTextClass = "grid gap-1 text-[13px] leading-6 text-muted-foreground";
const lobbyModes = [
  ["create", "New game"],
  ["join", "Join"],
  ["tournaments", "Tournaments"],

];
const securityModeOptions = [
  {
    value: MULTIPLAYER_SECURITY_TRUSTED,
    label: "Trusted",
    description: "Fast friend-table mode with open decklists and no cryptographic anticheat.",
  },
  {
    value: MULTIPLAYER_SECURITY_VERIFIED,
    label: "Verified",
    description: "Cryptographic deck, hidden-info, and action verification with more setup time.",
  },
];

function securityModeName(mode) {
  return normalizeMultiplayerSecurityMode(mode) === MULTIPLAYER_SECURITY_VERIFIED
    ? "Verified"
    : "Trusted";
}

function securityModeSummary(mode) {
  return normalizeMultiplayerSecurityMode(mode) === MULTIPLAYER_SECURITY_VERIFIED
    ? "Cryptographic anticheat and hidden-info proofs are enabled."
    : "Open decklists are used; cryptographic anticheat is off.";
}

function formatPlayerStatus(player, localPeerId, format) {
  if (player.connected === false) {
    const remainingMs = Number(player.disconnectRemainingMs ?? player.autoForfeitAtMs - Date.now());
    return `Offline ${formatCountdown(remainingMs)}`;
  }
  if (player.ready) return player.peerId === localPeerId ? "You / Ready" : "Ready";

  const normalizedFormat = normalizeMatchFormat(format);
  if (
    usesCommanders(normalizedFormat)
    || normalizedFormat === MATCH_FORMAT_PLANECHASE
  ) {
    const mainCount = Number(player.deckCount || 0);
    const commanderCount = Number(player.commanderCount || 0);
    const prefix = player.peerId === localPeerId ? "You / " : "";
    return `${prefix}${mainCount} + ${commanderCount}`;
  }

  const deckCount = Number(player.deckCount || 0);
  return player.peerId === localPeerId
    ? `You / ${deckCount}/${LOBBY_DECK_SIZE}+`
    : `${deckCount}/${LOBBY_DECK_SIZE}+`;
}

function formatCountdown(ms) {
  const totalSeconds = Math.max(0, Math.ceil(Number(ms || 0) / 1000));
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return `${minutes}:${String(seconds).padStart(2, "0")}`;
}

function offlinePlayerSummary(players) {
  const entries = Array.isArray(players) ? players : [];
  if (entries.length === 0) return "";
  return entries
    .map((player) => `${player.name} ${formatCountdown(player.remainingMs)}`)
    .join(", ");
}

// Re-renders once the card legality catalog has loaded, so format checks made
// during render stop reporting "not loaded".
function useFormatCatalogReady(enabled) {
  const [ready, setReady] = useState(() => Boolean(formatCatalogDate()));
  useEffect(() => {
    if (!enabled || ready) return undefined;
    let active = true;
    loadFormatCatalog().then(() => { if (active) setReady(true); }).catch(() => {});
    return () => { active = false; };
  }, [enabled, ready]);
  return ready;
}

// The local player's seat name inside an active lobby. It commits on blur or
// Enter and is remembered for later sessions.
function LobbyNameField({ name, disabled, title, onRename }) {
  const ui = useUiText();
  const [draft, setDraft] = useState(name || "");
  const [editingName, setEditingName] = useState(false);
  const value = editingName ? draft : name || "";
  const commit = () => {
    setEditingName(false);
    const next = sanitizeStoredPlayerName(draft);
    if (next && next !== name) onRename(next);
  };
  return (
    <label className={labelClass}>{ui("Your Name")}
      <input
        className={inputClass}
        value={value}
        disabled={disabled}
        title={title}
        maxLength={40}
        aria-label={ui("Your Name")}
        onFocus={() => { setDraft(name || ""); setEditingName(true); }}
        onChange={(event) => setDraft(event.target.value)}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === "Enter") event.currentTarget.blur();
          if (event.key === "Escape") { setDraft(name || ""); setEditingName(false); event.currentTarget.blur(); }
        }}
      />
    </label>
  );
}

export default function LobbyOverlay({
  onClose,
  onStartGoldfish,
  defaultName = "Player",
  defaultStartingLife = 20,
  initialMode = "create",
  initialCreateFormat = "",
  initialName = "",
  initialCreateDeckText = "",
  initialCreateDeckOptions = [],
  initialCreateCommanderText = "",
  initialCreateSecurityMode = MULTIPLAYER_SECURITY_TRUSTED,
  initialDesiredPlayers = 2,
  initialJoinCode = "",
  initialJoinDeckText = "",
  initialJoinCommanderText = "",
}) {
  const ui = useUiText();
  const {
    multiplayer,
    canStartHostedMatch,
    createLobby,
    joinLobby,
    leaveLobby,
    startHostedMatch,
    updateLobbyDeck,
    status,
    setStatus,
  } = useGame();
  const lobbyDeckDefault = useMemo(() => readDefaultLobbyDeck(), []);
  const shouldDefaultCreateDeck =
    !String(initialCreateDeckText || "").trim()
    && !String(initialCreateCommanderText || "").trim();
  // The host picks the format before anything else; only a prefilled
  // commander list (or an explicit format) preselects one.
  const resolvedInitialCreateFormat =
    shouldDefaultCreateDeck && String(lobbyDeckDefault.commanderText || "").trim()
      ? MATCH_FORMAT_COMMANDER
      : initialCreateFormat ? normalizeMatchFormat(initialCreateFormat) : "";
  const [communityFormat, setCommunityFormat] = useState(null);
  const [customFormats, setCustomFormats] = useState([]);
  const [customFormatsReady, setCustomFormatsReady] = useState(false);
  const [customFormatsError, setCustomFormatsError] = useState('');
  const isCustomFormat = Boolean(communityFormat);
  useEffect(() => {
    let active = true;
    loadCommunityLibrary().then(library => {
      if (active) { setCustomFormats(library.formats); setCustomFormatsReady(true); }
    }).catch(error => { if (active) setCustomFormatsError(error.message); });
    return () => { active = false; };
  }, []);
  const [transport, setTransport] = useState('peerjs');
  const [advertise, setAdvertise] = useState(true);
  const [relayOnly, setRelayOnly] = useState(() => readRelayOnlyPreference());
  const tournamentCertificates = useMemo(() => listTournamentCertificates(), []);
  const [createTournamentId, setCreateTournamentId] = useState(() => tournamentCertificates[0]?.tournamentId || "");
  const [step, setStep] = useState("setup");
  const [browseActive, setBrowseActive] = useState(false);
  const [mode, setMode] = useState(
    ["join", "tournaments", "goldfish", "ai"].includes(initialMode) ? initialMode : "create"
  );
  // Tournament matches ride the relay room in Verified mode.
  const relayTransport = transport === 'websocket' || transport === 'tournament';
  const [createFormat, setCreateFormat] = useState(
    resolvedInitialCreateFormat
  );
  const [playerName, setPlayerName] = useState(
    () => String(initialName || readStoredPlayerName() || defaultName)
  );
  const editPlayerName = (name) => {
    setPlayerName(name);
    writeStoredPlayerName(name);
  };
  const [allowUnreleased, setAllowUnreleased] = useState(false);
  const [joinCode, setJoinCode] = useState(String(initialJoinCode || ""));
  const [desiredPlayers, setDesiredPlayers] = useState(() => Math.max(2, Math.min(4, Number(initialDesiredPlayers) || 2)));
  const [createSecurityMode, setCreateSecurityMode] = useState(
    normalizeMultiplayerSecurityMode(
      initialCreateSecurityMode,
      MULTIPLAYER_SECURITY_TRUSTED
    )
  );
  const [startingLife, setStartingLife] = useState(() => {
    const initialLife = Math.max(1, Number(defaultStartingLife) || 20);
    const normalizedFormat = resolvedInitialCreateFormat;
    if (PUBLIC_FORMATS[normalizedFormat]) return PUBLIC_FORMATS[normalizedFormat].startingLife;
    if (normalizedFormat === MATCH_FORMAT_COMMANDER && initialLife === 20) {
      return 40;
    }
    if (normalizedFormat === MATCH_FORMAT_NORMAL && initialLife === 40) {
      return 20;
    }
    return initialLife;
  });
  const [createDeckText, setCreateDeckText] = useState(
    shouldDefaultCreateDeck
      ? String(lobbyDeckDefault.deckText || "")
      : String(initialCreateDeckText || "")
  );
  const [createCommanderText, setCreateCommanderText] = useState(
    shouldDefaultCreateDeck
      ? String(lobbyDeckDefault.commanderText || "")
      : String(initialCreateCommanderText || "")
  );
  // Guests pick a deck inside the lobby, once they know its format; only a
  // deck carried by an invite link travels with the join request.
  const joinDeckText = String(initialJoinDeckText || "");
  const joinCommanderText = String(initialJoinCommanderText || "");

  const lobbyActive = multiplayer.mode !== "idle";
  const editingHostDeck = !lobbyActive && mode === "create" && step === "edit";
  useEffect(() => {
    if (!editingHostDeck) return;
    const timer = setTimeout(() => preloadArtPlan(lobbyArtPlan({
      localDeckText: createDeckText, localCommanderText: createCommanderText,
    }), { knownOnly: true }), 400);
    return () => clearTimeout(timer);
  }, [editingHostDeck, createDeckText, createCommanderText]);
  const playerCount = multiplayer.players.length;
  const readyPlayers = multiplayer.players.filter(
    (player) => player.connected !== false && player.ready
  ).length;
  const activeFormat = normalizeMatchFormat(multiplayer.format);

  const createDeckCount = useMemo(
    () => parseDeckList(createDeckText).length,
    [createDeckText]
  );
  const createCommanderCount = useMemo(
    () => parseCommanderList(createCommanderText).length,
    [createCommanderText]
  );
  const localPlayer = multiplayer.players.find(
    (player) => player.peerId === multiplayer.localPeerId
  );
  const localReady = Boolean(localPlayer?.ready);
  const deckOptions = useLobbyDeckOptions(
    Array.isArray(multiplayer.deckOptions) && multiplayer.deckOptions.length > 0
      ? multiplayer.deckOptions
      : initialCreateDeckOptions
  );
  const startPending = !multiplayer.matchStarted && multiplayer.mode === "starting";
  const createCommanderTarget = commanderDeckTarget(createCommanderCount);
  const showLobbyStatus = Boolean(
    status?.msg
    && (
      status.isError
      || lobbyActive
      || /(lobby|peerjs|peer connection|signaling)/i.test(status.msg)
    )
  );
  const connectionWarnings = multiplayer.connectionWarnings || [];
  const offlinePlayers = connectionWarnings.filter((warning) => !warning.local);
  const shareLobbyCode = multiplayer.lobbyId || multiplayer.hostPeerId || "";
  const inviteLink = useMemo(
    () => buildLobbyInviteLink({ lobbyId: shareLobbyCode }),
    [shareLobbyCode]
  );

  const createFormatChosen = Boolean(createFormat) || isCustomFormat;
  const newGame = ["create", "goldfish", "ai"].includes(mode);
  const canBrowse = !multiplayer.matchStarted && !startPending
    && !multiplayer.communityFormat && activeFormat !== MATCH_FORMAT_PLANECHASE;
  const lobbyChecksLegality = lobbyActive && (isLegalityFormat(activeFormat) || Boolean(multiplayer.communityFormat));
  // Any deck being edited also needs the catalog: it tells which legal cards
  // still need deck-list configuration (circled colors), in every format.
  const catalogReady = useFormatCatalogReady(
    lobbyActive || (editingHostDeck && createDeckCount > 0)
  );
  const lobbyAllowsUnreleased = multiplayer.allowUnreleased === true;
  // The local seat's deck against the lobby format, card by card; the host
  // runs the same check on every seat and shares the problems with the table.
  const localDeckStatus = multiplayer.communityFormat && !multiplayer.matchStarted
    ? validateCommunityDeck(multiplayer.communityFormat, parseDeckList(multiplayer.localDeckText || ''), parseCommanderList(multiplayer.localCommanderText || ''), parseSideboardList(multiplayer.localDeckText || ''))
    : lobbyChecksLegality && catalogReady && !multiplayer.matchStarted ? validateFormatDeck(activeFormat,
    parseDeckList(multiplayer.localDeckText || ''), parseCommanderList(multiplayer.localCommanderText || ''),
    parseSideboardList(multiplayer.localDeckText || ''), undefined, { allowUnreleased: lobbyAllowsUnreleased }) : null;
  // Missing circled colors never make a deck illegal; they are shown as an
  // error to fix before the match can start.
  const localDeckConfiguration = lobbyActive && catalogReady && !multiplayer.matchStarted
    ? deckConfigurationProblems(parseDeckList(multiplayer.localDeckText || ''),
      parseCommanderList(multiplayer.localCommanderText || ''), parseSideboardList(multiplayer.localDeckText || ''))
    : null;
  const createDeckConfiguration = editingHostDeck && catalogReady && createDeckCount > 0
    ? deckConfigurationProblems(parseDeckList(createDeckText), parseCommanderList(createCommanderText),
      parseSideboardList(createDeckText))
    : null;
  const createDeckStatus = editingHostDeck && isCustomFormat && createDeckCount > 0
    ? validateCommunityDeck(communityFormat, parseDeckList(createDeckText), [], parseSideboardList(createDeckText))
    : editingHostDeck && isLegalityFormat(createFormat) && catalogReady && createDeckCount > 0
    ? validateFormatDeck(createFormat, parseDeckList(createDeckText), parseCommanderList(createCommanderText),
      parseSideboardList(createDeckText), undefined, { allowUnreleased })
    : null;
  const illegalSeats = lobbyChecksLegality && !multiplayer.matchStarted
    ? multiplayer.players.filter((player) => Array.isArray(player.formatErrors) && player.formatErrors.length > 0)
    : [];
  const localNameLocked = Boolean(multiplayer.tournament?.tournamentId) || multiplayer.matchStarted || startPending;
  const handleRename = (nextName) => {
    editPlayerName(nextName);
    void updateLobbyDeck({ name: nextName });
  };

  const handleCreateFormatChange = (nextFormat) => {
    if (!nextFormat) return;
    const normalized = normalizeMatchFormat(nextFormat);
    setCommunityFormat(null);
    setCreateFormat(normalized);
    if (PUBLIC_FORMATS[normalized]) {
      setStartingLife(PUBLIC_FORMATS[normalized].startingLife);
      if (relayTransport || PUBLIC_FORMATS[normalized].maxPlayers === 2) {
        setDesiredPlayers(PUBLIC_FORMATS[normalized].maxPlayers === 2 ? 2 : desiredPlayers);
      }
      return;
    }
    if (normalized === MATCH_FORMAT_PLANECHASE) {
      setCreateSecurityMode(MULTIPLAYER_SECURITY_TRUSTED);
    }
    setStartingLife((prev) => {
      if (normalized === MATCH_FORMAT_COMMANDER && prev === 20) return 40;
      if (normalized !== MATCH_FORMAT_COMMANDER && prev === 40) return 20;
      return prev;
    });
  };

  const handleCreate = () => {
    if (!createFormatChosen) {
      setStatus("Choose a format before creating the lobby", true);
      return;
    }
    if (import.meta.env.VITE_LAN_LOBBY === "true"
      && createSecurityMode === MULTIPLAYER_SECURITY_VERIFIED && !globalThis.crypto?.subtle) {
      setStatus("Verified mode requires the LAN server's trusted HTTPS address. Use Trusted mode at this HTTP address.", true);
      return;
    }
    if (transport === 'tournament' && !createTournamentId) {
      setStatus("Redeem a tournament invite in the Tournaments tab first", true);
      return;
    }
    if (isCustomFormat) {
      try { normalizeCommunityFormat(communityFormat); }
      catch (error) { setStatus(error.message, true); return; }
    }
    if (transport !== 'tournament') writeStoredPlayerName(playerName);
    createLobby({
      communityFormat: isCustomFormat ? communityFormat : null,
      transport: isCustomFormat ? 'peerjs' : relayTransport ? 'websocket' : transport,
      advertise,
      allowUnreleased: isLegalityFormat(createFormat) && allowUnreleased,
      ...(transport === 'tournament' ? { tournamentId: createTournamentId } : {}),
      name: playerName,
      desiredPlayers,
      startingLife,
      format: isCustomFormat ? MATCH_FORMAT_NORMAL : createFormat,
      securityMode:
        (isCustomFormat || createFormat === MATCH_FORMAT_PLANECHASE)
          ? MULTIPLAYER_SECURITY_TRUSTED
          : createSecurityMode,
      deckText: createDeckText,
      commanderText: isCustomFormat ? "" : createCommanderText,
      deckOptions: initialCreateDeckOptions,
    });
  };

  const handleJoin = () => {
    writeStoredPlayerName(playerName);
    joinLobby({
      name: playerName,
      lobbyId: joinCode,
      deckText: joinDeckText,
      commanderText: joinCommanderText,
    });
  };

  const handleCopyInviteLink = async () => {
    if (!inviteLink) {
      setStatus("Lobby link is not available yet", true);
      return;
    }

    const copied = await copyTextToClipboard(inviteLink);
    if (copied) {
      setStatus("Copied invite link");
    } else {
      setStatus("Could not copy invite link", true);
    }
  };

  const handleClose = () => {
    // Closing an unfinished lobby must release the multiplayer lock. Once a
    // match has started, closing only hides the sheet so the match can continue.
    if (lobbyActive && !multiplayer.matchStarted) {
      leaveLobby("Lobby closed");
    }
    onClose();
  };

  return (
    <Sheet open onOpenChange={(open) => {
      if (!open) handleClose();
    }}>
      <SheetContent
        side="center"
        className={`fantasy-sheet lobby-sheet play-workspace flex flex-col gap-0 p-0${(mode === "goldfish" || mode === "ai") ? " lobby-sheet-goldfish" : ""}${lobbyActive ? " lobby-sheet-active" : ""}`}
        data-play-mode={lobbyActive ? "active" : mode}
        style={{ width: "100dvw", maxWidth: "none", height: "100dvh", maxHeight: "100dvh" }}
      >
        <header className="workspace-header">
          <SheetTitle><Users aria-hidden="true" />{ui(lobbyActive ? "Multiplayer Lobby" : "Lobby")}</SheetTitle>
          {!lobbyActive && (
            <nav aria-label={ui("Play")} className="workspace-nav">
              {lobbyModes.map(([id, label]) => (
                <button type="button" key={id} aria-pressed={id === "create" ? newGame : mode === id} onClick={() => { setMode(id); setStep("setup"); }}>
                  {ui(label)}
                </button>
              ))}
            </nav>
          )}

          <SheetDescription className="sr-only">{mode === "ai" && !lobbyActive
            ? ui("Play a local duel against IronSmith. Both decklists are known to the AI. Your hand stays hidden.")
            : mode === "goldfish" && !lobbyActive
            ? ui("Practice locally: load decks for each seat and start the game right away.")
            : ui("Host or join a multiplayer table, submit decks, and manage invite links from one place.")}</SheetDescription>
        </header>

        <div className="lobby-sheet-body grid min-h-0 gap-4 p-4">
              {lobbyChecksLegality && !multiplayer.matchStarted && <div className={`${panelClass} lobby-sheet-legality${illegalSeats.length ? " is-error" : ""}`} role="status">
                {illegalSeats.length ? (
                  <span className="text-[#f0a9a0]">
                    {ui("The match cannot start until every deck is legal in {0}:", { 0: multiplayer.communityFormat?.name || ui(formatName(activeFormat)) }) + " "}
                    {illegalSeats.map((player) => (player.peerId === multiplayer.localPeerId ? ui("your deck") : player.name)).join(", ")}
                  </span>
                ) : (
                  <span>{localDeckStatus?.ready ? ui('Your deck meets the format restrictions.') : localDeckStatus ? localDeckStatus.errors.slice(0, 5).join(' ') : ui("Checking decks against the format…")}</span>
                )}
                <small hidden={Boolean(multiplayer.communityFormat)}>{ui("Card legality snapshot:") + " "}{formatCatalogDate()?.slice(0, 10) || ui('loading')}{lobbyAllowsUnreleased ? " · " + ui("Unreleased cards allowed") : ""}</small>
              </div>}
          {!lobbyActive ? (
            <div className="lobby-sheet-setup grid gap-4">
              {newGame && <div className="game-setup-nav">
                <label>{ui("Game type")}
                  <select aria-label={ui("Game type")} value={mode} onChange={event => { setMode(event.target.value); setStep("setup"); }}>
                    <option value="create">{ui("Multiplayer")}</option>
                    <option value="goldfish">{ui("Goldfish")}</option>
                    <option value="ai">{ui("Play vs AI")}</option>
                  </select>
                </label>
                {mode === "create" && step !== "setup" && <>
                  <Button variant="secondary" onClick={() => setStep("setup")}>{ui("Game settings")}</Button>
                  {!isCustomFormat && <Button key={step} variant="secondary" onClick={() => setStep(step === "browse" ? "edit" : "browse")}>
                    {ui(step === "browse" ? "Edit deck" : "Browse decks")}
                  </Button>}
                </>}
              </div>}
              {mode === "goldfish" || mode === "ai" ? (
                <DeckLoadingView key={mode} embedded vsAi={mode === "ai"} onTestDecks={onStartGoldfish} onCancel={handleClose} />
              ) : mode === "tournaments" ? <TournamentPanel /> : mode === "create" ? (
                <div className="play-setup-grid new-game" data-step={step}>
                  {step === "setup" && <div className="play-session-controls">
                    <div className="lobby-sheet-setup-fields grid gap-4 md:grid-cols-2 lg:grid-cols-4">
                      <label className={`${labelClass} col-span-full`}>{ui("Format")}<select
                          className={inputClass}
                          aria-label={ui("Format")}
                          aria-invalid={!createFormatChosen}
                          value={isCustomFormat ? "" : createFormat}
                          onChange={(event) => handleCreateFormatChange(event.target.value)}
                        >
                          <option value="" disabled>{ui("Choose an official format…")}</option>
                          {Object.values(PUBLIC_FORMATS).map(f => <option key={f.id} value={f.id}>{ui(f.label)}</option>)}
                          {!relayTransport ? <>
                            <option value={MATCH_FORMAT_NORMAL}>{ui("Freeform (no card legality)")}</option>
                            <option value={MATCH_FORMAT_PLANECHASE}>{ui("Planechase")}</option>
                          </> : null}
                        </select>
                      </label>
                      {(customFormats.length > 0 || isCustomFormat) && <label className={`${labelClass} col-span-full`}>{ui("Custom")}<select
                        className={inputClass} aria-label={ui("Custom")} value={communityFormat?.name || ""}
                        disabled={!customFormatsReady || !customFormats.length}
                        onChange={event => {
                          const selected = customFormats.find(format => format.name === event.target.value);
                          if (!selected) return;
                          setCommunityFormat(structuredClone(selected)); setCreateFormat(MATCH_FORMAT_NORMAL);
                          setTransport('peerjs'); setCreateSecurityMode(MULTIPLAYER_SECURITY_TRUSTED);
                          setStartingLife(20); setCreateCommanderText('');
                        }}>
                        <option value="" disabled>{ui(customFormatsError ? "Library unavailable" : !customFormatsReady ? "Loading formats…" : customFormats.length ? "Choose a custom format…" : "No saved custom formats")}</option>
                        {customFormats.map(format => <option key={format.name} value={format.name}>{format.name}</option>)}
                      </select></label>}
                      {customFormatsError && <p role="alert" className="text-sm text-red-300 col-span-full">{customFormatsError}</p>}
                      <label className={labelClass}>{ui("Your Name")}<input
                          className={inputClass}
                          disabled={transport === 'tournament'}
                          title={transport === 'tournament' ? ui("Tournament seats use the name on your invite") : undefined}
                          value={transport === 'tournament'
                            ? (tournamentCertificates.find(entry => entry.tournamentId === createTournamentId)?.playerName || playerName)
                            : playerName}
                          onChange={(event) => editPlayerName(event.target.value)}
                          placeholder={ui("Host name")}
                        />
                      </label>
                      <label className={labelClass}>{ui("Starting Life")}<input
                          className={inputClass}
                          type="number"
                          min={1}
                          value={startingLife}
                          disabled={relayTransport || !createFormatChosen}
                          onChange={(event) => setStartingLife(Number(event.target.value) || 20)}
                        />
                      </label>
                      <label className={labelClass}>{ui("Players")}<select
                          className={inputClass}
                          aria-label={ui("Players")}
                          value={desiredPlayers}
                          disabled={PUBLIC_FORMATS[createFormat]?.maxPlayers === 2}
                          onChange={(event) => setDesiredPlayers(Number(event.target.value) || 2)}
                        >
                          <option value={2}>{ui("2 Players")}</option>
                          <option value={3}>{ui("3 Players")}</option>
                          <option value={4}>{ui("4 Players")}</option>
                        </select>
                      </label>
                      {isLegalityFormat(createFormat) ? (
                        <label className="lobby-sheet-unreleased flex items-center gap-2 text-sm col-span-full"
                          title={ui("Cards previewed on Scryfall that no format lists yet. Every other format rule still applies.")}>
                          <input type="checkbox" checked={allowUnreleased} onChange={(event) => setAllowUnreleased(event.target.checked)} />
                          {ui("Allow unreleased cards")}
                        </label>
                      ) : null}
                    </div>
              <details className="game-connection">
                <summary>{ui("Connection")} · {ui(transport === "peerjs" ? "Peer-to-peer" : transport === "websocket" ? "WebSocket lobby" : "Tournament match")} · {ui(securityModeName(createSecurityMode))}</summary>
              <div className={`${panelClass} lobby-sheet-connection-panel`}>
                <label className={labelClass}>{ui("Connection")}<select disabled={isCustomFormat} aria-label={ui("Connection")} className={inputClass} value={transport} onChange={event => {
                    const value = event.target.value;
                    setTransport(value);
                    if (value === 'websocket' || value === 'tournament') {
                      // Relay tables only host public formats; an unchosen format stays unchosen.
                      if (createFormat && !PUBLIC_FORMATS[createFormat]) setCreateFormat('');
                      if (PUBLIC_FORMATS[createFormat]) {
                        setStartingLife(PUBLIC_FORMATS[createFormat].startingLife);
                        setDesiredPlayers(PUBLIC_FORMATS[createFormat].maxPlayers === 2 ? 2 : desiredPlayers);
                      }
                      setCreateSecurityMode(MULTIPLAYER_SECURITY_TRUSTED);
                    }
                  }}>
                    <option value="peerjs">{import.meta.env.VITE_LAN_LOBBY === 'true' ? ui('Local network') : ui('Peer-to-peer')}</option>
                    <option value="websocket" disabled={!relayBaseUrl()}>{ui("WebSocket lobby")}{!relayBaseUrl() ? ui(' (not configured)') : ''}</option>
                    <option value="tournament" disabled={!relayBaseUrl()}>{ui("Tournament match")}{!relayBaseUrl() ? ui(' (not configured)') : ''}</option>
                  </select>
                </label>
                {transport === 'tournament' && (tournamentCertificates.length
                  ? <label className={labelClass}>{ui("Tournament")}<select aria-label={ui("Tournament")} className={inputClass}
                      value={createTournamentId} onChange={event => setCreateTournamentId(event.target.value)}>
                      {tournamentCertificates.map(entry => <option key={entry.tournamentId} value={entry.tournamentId}>{entry.tournamentName + " · " + entry.playerName}</option>)}
                    </select></label>
                  : <p className="text-sm text-muted-foreground">{ui("Redeem your organizer's invite in the Tournaments tab first.")}</p>)}
                {transport === 'tournament' && <p className="text-sm text-muted-foreground">{ui("Verified mode with the tournament witness: seats are certified by your organizer's invites, and a player who stops answering the witness forfeits. Share the lobby code with your opponent directly; tournament tables are not listed publicly.")}</p>}
                {relayTransport && <label className="flex items-center gap-2 text-sm">
                  <input type="checkbox" checked={relayOnly} onChange={e => { setRelayOnly(e.target.checked); writeRelayOnlyPreference(e.target.checked); }} />{ui("Hide my IP address (relay only, slower)")}</label>}
                {transport === 'websocket' && <label className="flex items-center gap-2 text-sm">
                  <input type="checkbox" checked={advertise} onChange={e => setAdvertise(e.target.checked)} />{ui("Advertise in public lobby search")}</label>}
                {transport === 'websocket' && <p className="text-sm text-muted-foreground">{ui("Format rules are enforced. Open decklists are shared with the table. Reopen this lobby link in the same browser to recover your seat. Play waits while the host is offline.")}</p>}
                {transport !== 'tournament' && <fieldset className="lobby-sheet-mode-panel grid gap-2">
                  <legend className="text-[12px] uppercase tracking-[0.18em] text-muted-foreground">{ui("Multiplayer Mode")}</legend>
                  <div className="grid gap-2 md:grid-cols-2">
                    {securityModeOptions.map((option) => {
                      if (isCustomFormat && option.value === MULTIPLAYER_SECURITY_VERIFIED) return null;
                      if (transport === 'websocket' && option.value === MULTIPLAYER_SECURITY_VERIFIED) return null;
                      if (
                        createFormat === MATCH_FORMAT_PLANECHASE
                        && option.value === MULTIPLAYER_SECURITY_VERIFIED
                      ) {
                        return null;
                      }
                      const selected = createSecurityMode === option.value;
                      const needsHttps = import.meta.env.VITE_LAN_LOBBY === "true"
                        && option.value === MULTIPLAYER_SECURITY_VERIFIED && !globalThis.crypto?.subtle;
                      return (
                        <label
                          key={option.value}
                          className={`lobby-sheet-panel fantasy-sheet-section grid cursor-pointer gap-2 p-3 transition-all ${
                            selected ? "brightness-125" : "opacity-75"
                          }`}
                        >
                          <input
                            type="radio"
                            className="sr-only"
                            name="create-security-mode"
                            value={option.value}
                            checked={selected}
                            disabled={needsHttps}
                            onChange={() => setCreateSecurityMode(option.value)}
                          />
                          <span className="text-[13px] font-semibold uppercase tracking-[0.18em] text-foreground">
                            {ui(option.label)}
                          </span>
                          <span className="text-[13px] leading-5 text-muted-foreground">
                            {needsHttps ? ui("Open the LAN server's trusted HTTPS address to use Verified mode.") : option.description}
                          </span>
                        </label>
                      );
                    })}
                  </div>
                </fieldset>}
              </div>
              </details>
                    <p className="text-sm text-muted-foreground">{ui(securityModeSummary(createSecurityMode))}</p>
                    {isCustomFormat && <CommunityFormatSummary format={communityFormat} />}
                    {createDeckCount > 0 && <span>{ui("Main deck:")} {createDeckCount}</span>}
                    <div className="flex flex-wrap gap-2">
                      <Button disabled={!createFormatChosen} onClick={handleCreate}>{ui("Create Lobby")}</Button>
                      {!isCustomFormat && <Button variant="secondary" disabled={!createFormatChosen} onClick={() => setStep("browse")}>{ui("Browse decks")}</Button>}
                      <Button variant="secondary" disabled={!createFormatChosen} onClick={() => setStep("edit")}>
                        {ui(createDeckCount ? "Edit deck" : "Paste deck")}
                      </Button>
                    </div>
                  </div>}
                  {step === "browse" && <div className="play-deck-discovery">
                      <CompetitiveDeckPicker
                        format={createFormat === MATCH_FORMAT_NORMAL || createFormat === MATCH_FORMAT_PLANECHASE ? "modern" : createFormat}
                        lockFormat={isLegalityFormat(createFormat)}
                        allowUnreleased={allowUnreleased}
                        onApply={({ deckText, commanderText }) => {
                          setCreateDeckText(deckText);
                          setCreateCommanderText(commanderText);
                          setStep("edit");
                        }}
                      />
                  </div>}
                  {step === "edit" && <div className="play-deck-sidebar">
                    <label className={`${labelClass} lobby-sheet-main-deck-field`}>{ui("Main Deck")}<PreservingTextarea
                        className={`${textareaClass} lobby-sheet-main-deck`}
                        value={createDeckText}
                        onChange={(event) => setCreateDeckText(event.target.value)}
                        placeholder={
                          ui(usesCommanders(createFormat)
                            ? `Paste a ${COMMANDER_DECK_SIZE}-card Commander main deck...\n\n1 Sol Ring\n1 Swords to Plowshares\n35 Plains`
                            : `Paste a main deck with at least ${LOBBY_DECK_SIZE} cards...\n\n4 Lightning Bolt\n4 Counterspell\n24 Island`)
                        }
                      />
                    </label>
                    {usesCommanders(createFormat)
                    || createFormat === MATCH_FORMAT_PLANECHASE ? (
                      <label className={labelClass}>
                        {createFormat === MATCH_FORMAT_PLANECHASE
                          ? ui("Planar Deck")
                          : ui("Commander(s)")}
                        <PreservingTextarea
                          className={commanderTextareaClass}
                          value={createCommanderText}
                          onChange={(event) => setCreateCommanderText(event.target.value)}
                          placeholder={
                            ui(createFormat === MATCH_FORMAT_PLANECHASE
                              ? "1 The Aether Flues\n1 Spatial Merging\n1 The Great Forest\n..."
                              : "1 Atraxa, Praetors' Voice\nor\nTymna the Weaver\nKraum, Ludevic's Opus")
                          }
                        />
                      </label>
                    ) : null}
                    <div className={panelClass}>
                    <div className={infoTextClass}>
                      <span>{ui("Format:") + " "}{isCustomFormat ? communityFormat.name || ui("Community constructed") : createFormatChosen ? ui(formatName(createFormat)) : ui("not chosen")}</span>
                      {createDeckStatus ? (
                        <span className={createDeckStatus.ready ? "" : "text-[#f0a9a0]"}>
                          {createDeckStatus.ready ? ui("Your deck meets the format restrictions.") : createDeckStatus.errors.slice(0, 4).join(" ")}
                        </span>
                      ) : null}
                      {createDeckConfiguration?.errors.length ? (
                        <span className="text-[#f0a9a0]" role="status">{createDeckConfiguration.errors.slice(0, 3).join(" ")}</span>
                      ) : null}
                      {isLegalityFormat(createFormat) && allowUnreleased ? <span>{ui("Unreleased cards are allowed.")}</span> : null}
                      <span>{ui("Main deck:")}{" "}
                        {usesCommanders(createFormat)
                          ? `${createDeckCount}/${createCommanderTarget}`
                          : `${createDeckCount}/${LOBBY_DECK_SIZE}+`}
                      </span>
                      {usesCommanders(createFormat) ? (
                        <span>{ui("Commander(s):") + " "}{createCommanderCount}/1-2</span>
                      ) : createFormat === MATCH_FORMAT_PLANECHASE ? (
                        <span>{ui("Planar deck:") + " "}{createCommanderCount}/10+</span>
                      ) : null}
                      <span>{ui("Mode:") + " "}{ui(securityModeName(createSecurityMode))}</span>
                      <span>{ui(securityModeSummary(createSecurityMode))}</span>
                      {createFormatChosen ? <span>{ui(formatDeckRequirement(createFormat))}</span> : null}
                    </div>
                    <div className="flex flex-wrap items-center gap-2">
                      <SaveLobbyDeck deckText={createDeckText} commanderText={usesCommanders(createFormat) || createFormat === MATCH_FORMAT_PLANECHASE ? createCommanderText : ""} format={createFormat} playerName={playerName} />
                      <Button
                        variant="secondary"
                        className={`${pill} ui-primary-action`}
                        disabled={!createFormatChosen}
                        title={createFormatChosen ? undefined : ui("Choose a format first")}
                        onClick={handleCreate}
                      >{ui("Create Lobby")}</Button>
                    </div>
                  </div>
                  </div>}
                </div>
              ) : (
                <div className="play-setup-grid is-join">
                  <div className="play-session-controls">
                    <div className="grid gap-4 md:grid-cols-2">
                      <label className={labelClass}>{ui("Your Name")}<input
                          className={inputClass}
                          value={playerName}
                          onChange={(event) => editPlayerName(event.target.value)}
                          placeholder={ui("Guest name")}
                        />
                      </label>
                      <label className={labelClass}>{ui("Lobby Code")}<input
                          className={inputClass}
                          value={joinCode}
                          onChange={(event) => setJoinCode(event.target.value)}
                          placeholder={ui("Host lobby code")}
                        />
                      </label>
                    </div>
                    {relayBaseUrl() && <PublicLobbySearch onSelect={setJoinCode} />}
                    {relayBaseUrl() && <label className="flex items-center gap-2 text-sm">
                      <input type="checkbox" checked={relayOnly} onChange={e => { setRelayOnly(e.target.checked); writeRelayOnlyPreference(e.target.checked); }} />{ui("Hide my IP address in WebSocket and tournament lobbies (relay only, slower)")}</label>}
                    {import.meta.env.VITE_LAN_LOBBY === "true" && <LocalLobbySearch onSelect={setJoinCode} />}
                  </div>
                  <div className="play-deck-sidebar">
                  <div className={panelClass}>
                    <div className={infoTextClass}>
                      <span>{ui("The host has already chosen this lobby's format.")}</span>
                      <span>{ui("After you join, pick a deck for that format: browse the catalog, choose a saved deck, or paste your own list.")}</span>
                      <span>{ui("Every seat's deck is checked against the format, and the match starts only when all of them are legal.")}</span>
                      {joinDeckText.trim() ? <span>{ui("Your invite link carries a deck; you can change it inside the lobby.")}</span> : null}
                    </div>
                    <Button
                      variant="secondary"
                      className={`${pill} ui-primary-action`}
                      disabled={!joinCode.trim()}
                      onClick={handleJoin}
                    >{ui("Join Lobby")}</Button>
                  </div>
                  </div>
                </div>
              )}
            </div>
          ) : (
            <div className="lobby-sheet-active-grid">
              {canBrowse && <Button key={String(browseActive)} className="self-start" variant="secondary" onClick={() => setBrowseActive(value => !value)}>
                {ui(browseActive ? "Back to lobby" : "Browse decks")}
              </Button>}
              {canBrowse && browseActive ? <div className="lobby-sheet-discovery">
                {/* A player who already joined can still swap to a catalog
                    deck, to one the host prepared, or to their own list. */}
                <LobbyDeckCatalogPicker
                  format={activeFormat}
                  allowUnreleased={lobbyAllowsUnreleased}
                  disabled={multiplayer.matchStarted || startPending}
                  onChange={deck => { setBrowseActive(false); return updateLobbyDeck(deck); }}
                />
              </div> : <div className="lobby-sheet-sidebar">
                {!multiplayer.matchStarted ? (
                  <div className="lobby-sheet-name lobby-sheet-panel fantasy-sheet-section grid gap-2 p-4">
                    <LobbyNameField
                      name={multiplayer.localName}
                      disabled={localNameLocked}
                      title={multiplayer.tournament?.tournamentId ? ui("Tournament seats use the name on your invite") : undefined}
                      onRename={handleRename}
                    />
                  </div>
                ) : null}

                {multiplayer.communityFormat && <CommunityFormatSummary format={multiplayer.communityFormat} />}
                {!multiplayer.matchStarted ? (
                  <LobbyDeckEditor
                    format={activeFormat}
                    cardProblems={{ ...(localDeckConfiguration?.cardProblems || {}), ...(localDeckStatus?.cardProblems || {}) }}
                    legalityText={localDeckStatus && !localDeckStatus.ready ? localDeckStatus.errors.slice(0, 3).join(" ") : ""}
                    configurationText={localDeckConfiguration?.errors.slice(0, 3).join(" ") || ""}
                    deckText={multiplayer.localDeckText}
                    commanderText={multiplayer.localCommanderText}
                    deckCount={multiplayer.localDeckCount}
                    commanderCount={multiplayer.localCommanderCount}
                    deckOptions={deckOptions}
                    disabled={startPending}
                    readyText={localReady ? "Ready. The host has your current deck submission." : ""}
                    onChange={updateLobbyDeck}
                  />
                ) : null}

                <div className="lobby-sheet-players lobby-sheet-panel fantasy-sheet-section grid gap-2 p-4">
                  <div className="flex items-center justify-between">
                    <span className="text-[10px] font-bold uppercase tracking-[0.16em] text-[#d8bf7a]">{ui("Players")}</span>
                    <span className="text-[13px] text-muted-foreground">
                      {playerCount}/{multiplayer.desiredPlayers}{" " + ui("seats,") + " "}{readyPlayers}{" " + ui("ready")}</span>
                  </div>
                  {multiplayer.players.map((player) => {
                    const formatErrors = !multiplayer.matchStarted && Array.isArray(player.formatErrors) ? player.formatErrors : [];
                    return (
                      <div
                        key={player.peerId}
                        className={`lobby-sheet-player-row fantasy-sheet-stat grid gap-1 px-3 py-2 ${
                          player.connected === false ? "bg-[#2b1114]" : ""
                        }`}
                      >
                        <div className="flex items-center justify-between">
                          <span className="text-[14px] text-foreground">
                            {player.index + 1}. {player.name}
                          </span>
                          <span
                            className={`text-[12px] uppercase tracking-[0.18em] ${
                              player.connected === false || formatErrors.length ? "text-[#f0a9a0]" : "text-muted-foreground"
                            }`}
                          >
                            {formatErrors.length ? ui("Deck not legal") : ui(formatPlayerStatus(player, multiplayer.localPeerId, activeFormat))}
                          </span>
                        </div>
                        {formatErrors.length ? (
                          <ul className="lobby-sheet-player-problems grid gap-0.5 text-[12px] leading-5 text-[#f0a9a0]">
                            {formatErrors.slice(0, 4).map((error) => <li key={error}>{error}</li>)}
                            {formatErrors.length > 4 ? <li>{ui("…and {0} more", { 0: formatErrors.length - 4 })}</li> : null}
                          </ul>
                        ) : null}
                      </div>
                    );
                  })}
                </div>

                {multiplayer.matchStarted && offlinePlayers.length > 0 ? (
                  <div className="lobby-sheet-status bg-[#2b1114] px-3 py-2 text-[13px] leading-5 text-[#f0a9a0]">
                    {offlinePlayers.length === 1
                      ? ui("{0} is disconnected. Wait {1} for the timeout policy.", { 0: offlinePlayers[0].name, 1: formatCountdown(offlinePlayers[0].remainingMs) })
                      : ui("{0} are disconnected. Wait for reconnects or timeout policy timers.", { 0: offlinePlayerSummary(offlinePlayers) })}
                  </div>
                ) : null}

                {!multiplayer.matchStarted ? (
                  <div className="lobby-sheet-actions">
                    <div className="lobby-sheet-invite">
                      <label className={labelClass}>{ui("Invite Link")}
                        <input className={inputClass} readOnly value={inviteLink} />
                      </label>
                      <button type="button" disabled={!inviteLink}
                        className={pill} onClick={() => { void handleCopyInviteLink(); }}>
                        {ui("Copy Link")}
                      </button>
                    </div>
                    {multiplayer.role === "host" ? (
                      <button
                        type="button"
                        disabled={!canStartHostedMatch || startPending}
                        className={`${startButtonClass} lobby-sheet-start ui-primary-action`}
                        onClick={() => {
                          void startHostedMatch();
                        }}
                      >
                        {startPending ? ui("Starting...") : ui("Start game")}
                      </button>
                    ) : null}

                  </div>
                ) : null}

                <div className="lobby-sheet-footer flex items-center justify-between gap-2">
                  <span className="text-[13px] text-muted-foreground">
                    {ui(formatName(activeFormat))}{" " + ui("• Starting life:") + " "}{multiplayer.startingLife}
                    {lobbyAllowsUnreleased ? " • " + ui("Unreleased cards allowed") : ""}
                  </span>
                  <Button
                    variant="secondary"
                    className={pill}
                    onClick={() => leaveLobby("Lobby closed")}
                  >{ui("Leave Lobby")}</Button>
                </div>
              </div>}
            </div>
          )}

          {showLobbyStatus ? (
            <div
              className={`lobby-sheet-status mt-4 border px-3 py-2 text-[13px] ${
                status.isError
                  ? "is-error text-[#f0a9a0]"
                  : "text-muted-foreground"
              }`}
            >
              {ui(status.msg)}
            </div>
          ) : null}
        </div>
      </SheetContent>
    </Sheet>
  );
}

function encodeBase64Utf8(text) {
  const value = String(text || "");
  if (!value || typeof window === "undefined") return "";

  try {
    const bytes = new TextEncoder().encode(value);
    let binary = "";
    for (const byte of bytes) {
      binary += String.fromCharCode(byte);
    }
    return window.btoa(binary)
      .replace(/\+/g, "-")
      .replace(/\//g, "_")
      .replace(/=+$/g, "");
  } catch {
    return "";
  }
}

function buildLobbyInviteLink({
  lobbyId = "",
  name = "",
  deckText = "",
  commanderText = "",
}) {
  if (typeof window === "undefined") return "";

  const trimmedLobbyId = String(lobbyId || "").trim();
  if (!trimmedLobbyId) return "";

  const url = new URL(import.meta.env.BASE_URL || "/", window.location.origin);
  url.searchParams.set("lobby", trimmedLobbyId);

  const trimmedName = String(name || "").trim();
  const trimmedDeckText = String(deckText || "").trim();
  const trimmedCommanderText = String(commanderText || "").trim();

  if (trimmedName) {
    url.searchParams.set("name", trimmedName);
  }
  if (trimmedDeckText) {
    url.searchParams.set("deck", encodeBase64Utf8(trimmedDeckText));
  }
  if (trimmedCommanderText) {
    url.searchParams.set("commander", encodeBase64Utf8(trimmedCommanderText));
  }

  return url.toString();
}
