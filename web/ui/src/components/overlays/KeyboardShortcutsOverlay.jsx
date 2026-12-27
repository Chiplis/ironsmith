import { useCallback, useEffect, useState, useSyncExternalStore } from "react";
import { Keyboard, X } from "lucide-react";
import useUiText from "@/i18n/useUiText";
import useModalFocus from "@/hooks/useModalFocus";
import { OPEN_SHORTCUTS_EVENT } from "@/lib/shortcuts-overlay";
import { readShortcutPreset, subscribeShortcutPreset } from "@/lib/keyboard-preferences";
import "./keyboard-shortcuts.css";

const GROUPS = [
  {
    title: "Essentials",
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
    title: "Hand and casting",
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
    title: "Priority and yields",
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

function ShortcutGroups() {
  const ui = useUiText();
  const [selected, setSelected] = useState(0);
  const classic = useSyncExternalStore(subscribeShortcutPreset, readShortcutPreset) === "classic";
  const { title, rows, tip } = GROUPS[selected];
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
        <section aria-label={ui(title)}>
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
      </div>
    </div>
  );
}

function isTypingTarget(target) {
  return Boolean(target?.closest?.('input, textarea, select, [contenteditable]:not([contenteditable="false"]), [role="textbox"], [role="combobox"]'));
}

export default function KeyboardShortcutsOverlay() {
  const ui = useUiText();
  const [open, setOpen] = useState(false);
  const close = useCallback(() => setOpen(false), []);
  const rootRef = useModalFocus(close, open);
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
    <div className="shortcut-backdrop" onClick={event => { if (event.target === event.currentTarget) close(); }}>
      <div ref={rootRef} className="keyboard-shortcuts-panel" role="dialog" aria-modal="true"
        aria-labelledby="keyboard-shortcuts-title" tabIndex={-1}>
        <header className="keyboard-shortcuts-header">
          <div className="keyboard-shortcuts-titlebar">
            <h2 id="keyboard-shortcuts-title"><Keyboard size={26} aria-hidden="true" />{ui("Keyboard shortcuts")}</h2>
            <button type="button" className="keyboard-shortcuts-close" aria-label={ui("Close keyboard shortcuts")}
              onClick={close}>
              <X size={20} aria-hidden="true" />
            </button>
          </div>
        </header>
        <ShortcutGroups />
      </div>
    </div>
  );
}
