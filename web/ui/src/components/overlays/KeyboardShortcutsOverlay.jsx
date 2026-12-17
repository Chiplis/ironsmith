import { useCallback, useEffect, useState, useSyncExternalStore } from "react";
import { BookOpen, Bot, Globe, Keyboard, Layers, MousePointer2, Timer, X } from "lucide-react";
import { useGame } from "@/context/GameContext";
import useUiText from "@/i18n/useUiText";
import useModalFocus from "@/hooks/useModalFocus";
import { Checkbox } from "@/components/ui/checkbox";
import { OPEN_SHORTCUTS_EVENT, useShowShortcutsOnStart } from "@/lib/shortcuts-overlay";
import { readShortcutPreset, subscribeShortcutPreset } from "@/lib/keyboard-preferences";
import { getTutorial, startTutorial, subscribeTutorial } from "@/lib/tutorial";
import "./keyboard-shortcuts.css";

const GROUPS = [
  {
    title: "Essentials", icon: <MousePointer2 size={18} aria-hidden="true" />,
    rows: [
      [["Space", "Enter"], "Pass priority or confirm the main action"],
      [["Esc"], "Cancel a play or close a menu"],
      [["0"], "Mulligan your opening hand"],
      [["1"], "Keep your hand or confirm the main action"],
      [["3", "4"], "Answer yes (3) or no (4)"],
      [["Tab"], "Move focus between controls"],
      [["?"], "Open or close this guide"],
    ],
    tip: "In local games the table follows the active player, so you can play both sides. Turn this off in Settings.",
  },
  {
    title: "Hand and casting", icon: <Layers size={18} aria-hidden="true" />,
    rows: [
      [["H", "."], "Open or close your numbered hand"],
      [["←", "↑"], "Previous card in your open hand"],
      [["→", "↓"], "Next card in your open hand"],
      [["1–9"], "Select a card by position"],
      [["Enter"], "Play the selected card or open its play menu"],
      [["1–9"], "Choose an option in the play menu"],
      [["Double-click"], "Play a hand card and make any required choices"],
    ],
    tip: "Both presets use numbers with your hand open. For card 10 and up, type the digits within 700 ms.",
  },
  {
    title: "Priority and yields", icon: <Timer size={18} aria-hidden="true" />,
    rows: [
      [["Ctrl"], "Hold to keep priority as you cast or activate"],
      [["2"], "Pass until a response is needed this turn"],
      [["5"], "Clear yields and automatic choices. Keep stops."],
      [["6"], "Yield this turn except for required choices"],
      [["7"], "Resolve matching triggers or automatically order identical triggers without targets"],
      [["8"], "Yield when you have no play this game"],
      [["Click"], "Toggle a phase stop. Right-click for conditions and yields."],
    ],
    tip: "With your hand closed, use numbers for priority in MTGO or Alt + number in Classic.",
  },
];

// The welcome guide's ways into a game: the tutorial, the bot table that is
// already set up behind the guide, or the online lobby.
function PlayActions({ close, onOpenLobby }) {
  const ui = useUiText();
  const { state, multiplayer } = useGame();
  const tutorial = useSyncExternalStore(subscribeTutorial, getTutorial);
  const active = tutorial.mode === "active";
  const loading = tutorial.mode === "loading";
  const inLobby = multiplayer?.mode && multiplayer.mode !== "idle";
  const note = inLobby ? "Leave the lobby to start the tutorial." : !active && tutorial.error;
  const begin = async () => {
    if (!active) await startTutorial(state?.players?.[0]?.name, state?.players?.[1]?.name);
    if (getTutorial().mode === "active") close();
  };
  return (
    <div className="keyboard-shortcuts-tutorial">
      {note && <span id="shortcuts-tutorial-note" role={tutorial.error ? "alert" : undefined}>{ui(note)}</span>}
      <button type="button" className="keyboard-shortcuts-play" data-variant="secondary" onClick={begin}
        disabled={loading || inLobby} aria-describedby={note ? "shortcuts-tutorial-note" : undefined}>
        <BookOpen size={18} aria-hidden="true" />
        {ui(active ? "Resume tutorial" : loading ? "Loading" : "Play tutorial")}
      </button>
      <button type="button" className="keyboard-shortcuts-play" data-variant="primary" onClick={close}>
        <Bot size={18} aria-hidden="true" />
        {ui("Play vs bot")}
      </button>
      {onOpenLobby && (
        <button type="button" className="keyboard-shortcuts-play" data-variant="secondary"
          onClick={() => { close(); onOpenLobby(); }}>
          <Globe size={18} aria-hidden="true" />
          {ui("Play online")}
        </button>
      )}
    </div>
  );
}

function ShortcutGroups() {
  const ui = useUiText();
  const [selected, setSelected] = useState(0);
  const classic = useSyncExternalStore(subscribeShortcutPreset, readShortcutPreset) === "classic";
  const keyLabel = key => {
    if (classic && /^\d$/.test(key)) return "Alt+" + key;
    return key.length === 1 ? key : ui(key);
  };
  return (
    <div className="keyboard-shortcuts-content">
      <div className="keyboard-shortcuts-picker">
        {GROUPS.map(({ title }, index) => (
          <button type="button" key={title} aria-pressed={index === selected}
            onClick={() => setSelected(index)}>{ui(title)}</button>
        ))}
      </div>
      <div className="keyboard-shortcuts-groups">
        {GROUPS.map(({ title, icon, rows, tip }, index) => (
          <section key={title} aria-label={ui(title)} data-selected={index === selected}>
            <h3>{icon}{ui(title)}</h3>
            <dl>
              {rows.map(([keys, action]) => (
                <div key={action} className="keyboard-shortcuts-row">
                  <dt aria-label={keys.map(keyLabel).join(` ${ui("or")} `)}>
                    {keys.map(key => (
                      <kbd key={key}>{keyLabel(key)}</kbd>
                    ))}
                  </dt>
                  <dd>{ui(action)}</dd>
                </div>
              ))}
            </dl>
            <p>{ui(tip)}</p>
          </section>
        ))}
      </div>
    </div>
  );
}

function isTypingTarget(target) {
  return Boolean(target?.closest?.('input, textarea, select, [contenteditable]:not([contenteditable="false"]), [role="textbox"], [role="combobox"]'));
}

// Pointer-and-keyboard devices only: a touch tablet has no use for the list.
function hasKeyboardPointer() {
  try { return window.matchMedia("(hover: hover) and (pointer: fine)").matches; }
  catch { return true; }
}

export default function KeyboardShortcutsOverlay({ onOpenLobby }) {
  const { state } = useGame();
  const ui = useUiText();
  const [showOnStart, setShowOnStart] = useShowShortcutsOnStart();
  const [open, setOpen] = useState(false);
  // Lobby links skip the automatic offer, even if joining later changes the URL.
  const [startChecked, setStartChecked] = useState(() => (
    typeof window !== "undefined"
    && (new URLSearchParams(window.location.search).has("lobby") || new URLSearchParams(window.location.search).get("showcase") === "custom")
  ));
  const close = useCallback(() => setOpen(false), []);
  const rootRef = useModalFocus(close, open);
  const gameReady = Boolean(state?.players?.length);

  // Offer the list once per page load, when the first table is ready.
  if (gameReady && !startChecked) {
    setStartChecked(true);
    if (showOnStart && hasKeyboardPointer()) setOpen(true);
  }

  useEffect(() => {
    const openOverlay = () => setOpen(true);
    const onKeyDown = (event) => {
      if (event.key !== "?" || event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey
          || isTypingTarget(event.target)) return;
      event.preventDefault();
      setOpen(current => !current);
    };
    window.addEventListener(OPEN_SHORTCUTS_EVENT, openOverlay);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener(OPEN_SHORTCUTS_EVENT, openOverlay);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, []);

  if (!open) return null;
  return (
    <div ref={rootRef} className="keyboard-shortcuts-panel" role="dialog" aria-modal="true"
      aria-labelledby="keyboard-shortcuts-title" tabIndex={-1}>
      <header className="keyboard-shortcuts-header">
        <div className="keyboard-shortcuts-titlebar">
          <h2 id="keyboard-shortcuts-title"><Keyboard size={26} aria-hidden="true" />{ui("Welcome to IronSmith")}</h2>
          <button type="button" className="keyboard-shortcuts-close" aria-label={ui("Close keyboard shortcuts")}
            onClick={close}>
            <X size={20} aria-hidden="true" />
          </button>
          <PlayActions close={close} onOpenLobby={onOpenLobby} />
        </div>
        <div className="keyboard-shortcuts-preference">
          <label>
            <Checkbox checked={!showOnStart} onCheckedChange={(value) => setShowOnStart(!value)} />
            {ui("Don't show this when a game starts")}
          </label>
          <span>{ui("You can change this in Settings, or press ? any time.")}</span>
        </div>
      </header>
      <ShortcutGroups />
    </div>
  );
}
