import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import useUiText from "@/i18n/useUiText";
import { isHandOpen } from "@/lib/hand-open";
import { useShortcutHints } from "@/lib/shortcuts-overlay";

// Reuse the active control's badge so Classic modifiers, numbered menus and
// decisions that yield their keys to the open hand stay in sync.
function shortcutFor(control, ui) {
  if (control.matches(":disabled, [aria-disabled=true]")) return null;
  if (control.matches(".hand-card")) {
    return [ui(isHandOpen() ? "Close hand" : "Open hand"), "H"];
  }
  if (control.matches(".phase-track-player-stop")) return [ui("Toggle stop"), ui("Right-click for options")];
  if (control.matches(".topbar-brand-menu-trigger, .topbar-menu-trigger")) return [ui("Keyboard shortcuts"), "?"];
  const key = control.querySelector(".priority-shortcut-hint")?.textContent
    || control.closest(".action-strip-main-region")?.querySelector(":scope > .action-strip-main-text-stack .priority-shortcut-hint")?.textContent
    || control.getAttribute("aria-keyshortcuts")
    || (control.matches(".decision-cancel-button") && "Esc")
    || (control.matches("[data-space-primary-action], [data-hand-primary-action], .decision-main-button:not([data-shortcut-secondary], [data-secondary-priority-action])") && ui("Space"));
  if (!key) return null;
  const label = control.getAttribute("aria-label") || control.innerText.split("\n")[0];
  return [label, key];
}

export default function ShortcutHints() {
  const ui = useUiText();
  const [enabled] = useShortcutHints();
  const [hint, setHint] = useState(null);
  const tooltipRef = useRef(null);

  useLayoutEffect(() => {
    const card = hint?.handCard;
    const tooltip = tooltipRef.current;
    if (!card || !tooltip) return;
    const hand = card.closest(".hand-zone-surface") || document;
    let frame;
    // Focus can arrive before the lift starts, and a neighbor may still be settling.
    function position() {
      if (!card.isConnected || !card.getClientRects().length) {
        setHint(null);
        return;
      }
      const rect = card.getBoundingClientRect();
      let top = rect.top;
      for (const sibling of hand.querySelectorAll(".hand-card")) {
        const bounds = sibling.getBoundingClientRect();
        if (bounds.width && bounds.right > 0 && bounds.left < window.innerWidth) {
          top = Math.min(top, bounds.top);
        }
      }
      const x = (rect.left + rect.right) / 2;
      const bottom = top - 9;
      tooltip.style.visibility = bottom >= tooltip.offsetHeight ? "visible" : "hidden";
      tooltip.style.setProperty("--x", `${x}px`);
      tooltip.style.top = `${bottom}px`;
      frame = requestAnimationFrame(position);
    }
    position();
    return () => cancelAnimationFrame(frame);
  }, [hint, enabled]);

  useEffect(() => {
    if (!enabled) return;
    let timer;
    let target;
    function hide() {
      window.removeEventListener("pointermove", hide);
      clearTimeout(timer);
      target = null;
      setHint(null);
    }
    function show(event) {
      if (event.pointerType === "touch" || event.buttons) return;
      const control = event.target.closest?.("button, [role=button], [aria-keyshortcuts], .hand-card");
      if (!control || control === target || !control.closest(".app-shell, [data-action-popover], .table-shell, [data-bottom-dock]") || control.closest("[role=dialog], [inert]")) return;
      if (event.type === "focusin" && !control.matches(":focus-visible")) return;
      hide();
      target = control;
      timer = setTimeout(() => {
        if (!control.isConnected || !control.getClientRects().length) return;
        const content = shortcutFor(control, ui);
        if (!content) return;
        const rect = control.getBoundingClientRect();
        const handCard = control.matches(".hand-card") ? control : null;
        const above = handCard || rect.top > 60;
        setHint({ content, handCard, style: {
          left: "var(--x)",
          top: above ? rect.top - 9 : rect.bottom + 9,
          transform: `translate(clamp(calc(10px - var(--x)), -50%, calc(100vw - var(--x) - 100% - 10px)), ${above ? "-100%" : "0"})`,
          "--x": `${(rect.left + rect.right) / 2}px`,
        } });
      }, event.type === "focusin" ? 0 : 340);
    }
    function leave(event) {
      if (!target || (event.relatedTarget instanceof Node && target.contains(event.relatedTarget))) return;
      // Hovering lifts a hand card out from under a stationary pointer.
      if (event.type === "pointerout" && target.matches(".hand-card:focus") && event.relatedTarget) {
        window.addEventListener("pointermove", hide, { once: true });
        return;
      }
      hide();
    }
    const handlers = { pointerover: show, focusin: show, pointerout: leave, focusout: leave,
      pointerdown: hide, keydown: hide, scroll: hide, resize: hide, blur: hide };
    for (const [type, handler] of Object.entries(handlers)) window.addEventListener(type, handler, true);
    return () => {
      window.removeEventListener("pointermove", hide);
      clearTimeout(timer);
      for (const [type, handler] of Object.entries(handlers)) window.removeEventListener(type, handler, true);
    };
  }, [enabled, ui]);
  if (!enabled || !hint) return null;
  return createPortal(<div ref={tooltipRef} className="shortcut-hint" role="tooltip" style={hint.style}>
    <span>{hint.content[0]}</span><kbd>{hint.content[1]}</kbd>
  </div>, document.body);
}
