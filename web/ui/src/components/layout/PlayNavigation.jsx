import { useSyncExternalStore } from "react";
import { BookOpen, Users } from "lucide-react";
import { closeTutorial, getTutorial, openTutorialPrompt, subscribeTutorial } from "@/lib/tutorial";
import useUiText from "@/i18n/useUiText";
import CardCreationControls from "./CardCreationControls";

export default function PlayNavigation({ onOpenLobby, onAddCardNotice }) {
  const ui = useUiText();
  return <nav className="home-navigation" aria-label={ui("Game menu")}>
    <button type="button" className="home-action home-action-play" onClick={onOpenLobby} aria-label={ui("Lobby")} title={ui("Lobby")}>
      <Users size={16} aria-hidden="true" /><span className="home-action-label">{ui("Lobby")}</span>
    </button>
    <CardCreationControls navigation onAddCardNotice={onAddCardNotice} />
  </nav>;
}

// Opens the tutorial prompt in the phase strip, where the stops legend sits.
export function LearnButton({ iconOnly = false }) {
  const ui = useUiText();
  const tutorial = useSyncExternalStore(subscribeTutorial, getTutorial);
  const toggle = () => {
    if (tutorial.mode === "prompt") { closeTutorial(); return; }
    if (tutorial.mode !== "idle") return;
    // The empty static resource is a no-op; count requests in hosting logs.
    // A unique URL also avoids CDN cache hits hiding repeat clicks.
    const clickId = `${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`;
    const url = `${import.meta.env.BASE_URL}events/learn-click.txt?click=${clickId}`;
    void fetch(url, { cache: "no-store", keepalive: true, credentials: "omit" }).catch(() => {});
    openTutorialPrompt();
  };
  return <button type="button" className="home-action home-action-learn" onClick={toggle}
    aria-label={ui("Tutorial")} aria-pressed={tutorial.mode !== "idle"} title={iconOnly ? ui("Tutorial") : undefined}>
    <BookOpen size={14} aria-hidden="true" />{iconOnly ? null : ui("Tutorial")}
  </button>;
}
