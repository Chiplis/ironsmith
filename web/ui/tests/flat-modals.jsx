import React, { useState } from "react";
import { createRoot } from "react-dom/client";
import { GameContext } from "../src/context/GameContext.shared";
import { I18nProvider } from "../src/i18n/I18nContext";
import OpenDecklistModal from "../src/components/board/OpenDecklistModal";
import LogDrawer from "../src/components/overlays/LogDrawer";
import RandomGameSheet from "../src/components/layout/RandomGameSheet";
import AddCardSheet from "../src/components/layout/AddCardSheet";
import DiagnosticsSheet from "../src/components/layout/DiagnosticsSheet";
import VerifyMatchSheet from "../src/components/layout/VerifyMatchSheet";
import TopbarMenuSheet from "../src/components/layout/TopbarMenuSheet";
import { LoopShortcutDialogs } from "../src/components/decisions/LoopShortcutControls";
import PriorityPreferences from "../src/components/priority/PriorityPreferences";
import { createPriorityPolicy } from "../src/lib/priority-policy";
import LobbyOverlay from "../src/components/layout/LobbyOverlay";
import CreateCardForgeSheet from "../src/components/layout/CreateCardForgeSheet";
import DeckLoadingView from "../src/components/board/DeckLoadingView";
import KeyboardShortcutsOverlay from "../src/components/overlays/KeyboardShortcutsOverlay";
import { OPEN_SHORTCUTS_EVENT } from "../src/lib/shortcuts-overlay";
import { DEFAULT_UI_FONT, uiFontStack } from "../src/lib/ui-fonts";
import "../src/index.css";

// The shortcuts overlay opens itself when a game starts; here it opens on demand.
localStorage.setItem("ironsmith.showShortcutsOnStart", "false");

const players = [
  { id: 0, name: "Alice", life: 20, hand_size: 7, library_size: 53, battlefield: [], graveyard_cards: [], exile_cards: [] },
  { id: 1, name: "Bob", life: 20, hand_size: 7, library_size: 53, battlefield: [], graveyard_cards: [], exile_cards: [] },
];

const CLOCK = Object.freeze({ elapsedMs: 0, running: false, startedAt: 0 });
const clockStore = { subscribe: () => () => {}, getSnapshot: () => CLOCK };

const ctx = {
  priorityPolicy: createPriorityPolicy(),
  state: { players, perspective: 0, turn: 3, phase: "Main", decision: { kind: "priority", player: 0 } },
  game: { ziffleVerifyShuffle: () => ({}) },
  multiplayer: {
    mode: "idle", role: null, matchStarted: false, peers: [], players: [],
    connected: true, lastAppliedSequence: 0, signalingServer: "0.peerjs.com:443",
  },
  matchClockStore: clockStore,
  logEntries: [
    { time: "12:00:01", message: "Alice plays Island." },
    { time: "12:00:04", message: "Bob casts Counterspell." },
    { time: "12:00:09", message: "Illegal action rejected.", isError: true },
  ],
  setStatus: () => {},
  addCard: () => {},
  settings: {},
  perspectivePlayerIndex: 0,
  status: "",
  auditTranscript: null,
  canStartHostedMatch: false,
  createLobby: () => {}, joinLobby: () => {}, leaveLobby: () => {},
  startHostedMatch: () => {}, updateLobbyDeck: () => {},
  exportAuditTranscript: () => "", replayAuditTranscript: () => ({}),
  auditReplay: null,
  prepareAuditReplaySession: () => {}, beginAuditReplaySession: () => {},
  setAuditReplayPosition: () => {}, exitAuditReplaySession: () => {},
  runWasmInteraction: (fn) => fn?.(),
  updateSettings: () => {},
};

const DECKLIST = {
  playerName: "Alice",
  deck: ["Lightning Bolt", "Lightning Bolt", "Island", "Island", "Counterspell"],
  sideboard: ["Pyroblast", "Tormod's Crypt"],
  commanders: [],
};

export function Fixture() {
  const [which, setWhich] = useState("");
  const [uiFont, setUiFont] = useState(DEFAULT_UI_FONT);
  const [semanticThreshold, setSemanticThreshold] = useState(0);
  const [names, setNames] = useState("Alice,Bob");
  const [life, setLife] = useState(20);
  React.useEffect(() => {
    document.documentElement.style.setProperty("--ironsmith-ui-font", uiFontStack(uiFont));
  }, [uiFont]);
  const close = () => setWhich("");
  const trigger = (id, label) => (
    <button type="button" data-open={id} onClick={() => setWhich(id)}>{label}</button>
  );
  return (
    <I18nProvider>
      <GameContext.Provider value={{
        loopShortcut: which === "loop" ? { proposalDraft: { steps: [{}, {}] }, discardRecording: close, propose: close } : null,
        ...ctx, uiFont, setUiFont, semanticThreshold, setSemanticThreshold,
        wasmRegistryCount: 2, wasmRegistryTotal: 2, cardsMeetingThreshold: 2,
      }}>
        <div style={{ display: "flex", flexWrap: "wrap", gap: 8, padding: 12 }}>
          {trigger("decklist", "Decklist")}
          {trigger("log", "Log")}
          <RandomGameSheet trigger={<button type="button" data-open="random">Random</button>} onGenerate={() => {}} />
          <AddCardSheet trigger={<button type="button" data-open="addcard">Add Card</button>} />
          <DiagnosticsSheet trigger={<button type="button" data-open="diagnostics">Diagnostics</button>} />
          <VerifyMatchSheet trigger={<button type="button" data-open="verify" className="verify-trigger">Verify</button>} />
          <CreateCardForgeSheet players={players} trigger={<button type="button" data-open="forge">Forge</button>} />
          <button type="button" data-open="priority" onClick={() => window.dispatchEvent(new Event("ironsmith:priority-menu"))}>Priority</button>
          {trigger("loop", "Loop")}
          {trigger("lobby", "Lobby")}
          {trigger("loaddecks", "Load Decks")}
          <button type="button" data-open="shortcuts" onClick={() => window.dispatchEvent(new Event(OPEN_SHORTCUTS_EVENT))}>Shortcuts</button>
          <TopbarMenuSheet playerNames={names} setPlayerNames={setNames} startingLife={life}
            setStartingLife={setLife} onGenerateRandomGame={() => {}} />
        </div>
        {which === "decklist" ? <OpenDecklistModal decklist={DECKLIST} onClose={close} /> : null}
        <LogDrawer open={which === "log"} onOpenChange={(open) => setWhich(open ? "log" : "")} />
        {which === "lobby" ? <LobbyOverlay onClose={close} /> : null}
        {which === "loaddecks" ? (
          <div data-load-decks style={{ position: "fixed", inset: 0, zIndex: 50 }}>
            <DeckLoadingView onTestDecks={() => {}} onCancel={close} />
          </div>
        ) : null}
        <LoopShortcutDialogs />
        <PriorityPreferences />
        <KeyboardShortcutsOverlay onOpenLobby={() => { window.__openedLobby = true; }} />
      </GameContext.Provider>
    </I18nProvider>
  );
}

createRoot(document.getElementById("root")).render(<Fixture />);
