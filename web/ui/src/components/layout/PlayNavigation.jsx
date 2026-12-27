import { useSyncExternalStore } from "react";
import { BookOpen } from "lucide-react";
import { closeTutorial, getTutorial, openTutorialPrompt, subscribeTutorial } from "@/lib/tutorial";
import useUiText from "@/i18n/useUiText";
// Opens the tutorial prompt in the phase strip, where the stops legend sits.
export function LearnButton({ onOpen }) {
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
    onOpen?.();
    openTutorialPrompt();
  };
  return <button type="button" className="settings-button flex items-center gap-2" onClick={toggle}
    aria-label={ui("Tutorial")} aria-pressed={tutorial.mode !== "idle"}>
    <BookOpen size={14} aria-hidden="true" />{ui("Tutorial")}
  </button>;
}
