import { useLayoutEffect, useRef } from "react";
import { SymbolText } from "@/lib/mana-symbols";

// Tried in order until the text fits; the last one scrolls (see
// desktop-decision-strip.css).
const FITS = ["regular", "small", "wide", "wide-small", "scroll"];

/** Localize one printed sentence, keeping the full stop translation drops. */
function sentenceText(text, localize) {
  const localized = String(localize(text) || text);
  return /[.!?]$/.test(text) && !/[.!?)"”]$/.test(localized) ? `${localized}.` : localized;
}

/** A resolving card's whole text, its current sentence lit (resolvingText). */
export default function ResolvingDecisionText({ content, localize }) {
  const ref = useRef(null);
  const { lead, lines } = content;
  const contentKey = JSON.stringify(content);
  useLayoutEffect(() => {
    const node = ref.current;
    const strip = node?.closest(".desktop-decision-window");
    if (!strip) return undefined;
    const fit = () => {
      for (const size of FITS) {
        node.dataset.fit = size;
        if (node.scrollHeight <= node.clientHeight + 1) return;
      }
      const current = node.querySelector("[data-current]");
      if (current) node.scrollTop = current.offsetTop - node.offsetTop - 4;
    };
    fit();
    // The strip's own size does not depend on the fit, so this cannot loop.
    const observer = new ResizeObserver(fit);
    observer.observe(strip);
    let mounted = true;
    document.fonts?.ready.then(() => { if (mounted) fit(); });
    return () => { mounted = false; observer.disconnect(); };
  }, [contentKey, localize]);

  return (
    <div ref={ref} className="decision-resolving-text" aria-live="polite">
      {lead && (
        <p data-current="true"><SymbolText text={localize(lead)} style={{ whiteSpace: "inherit" }} /></p>
      )}
      {lines.map((line, index) => (
        <p key={index}>
          {line.map((sentence, position) => (
            <span key={position} data-current={sentence.current || undefined}>
              <SymbolText text={sentenceText(sentence.text, localize)} style={{ whiteSpace: "inherit" }} />
              {position < line.length - 1 ? " " : ""}
            </span>
          ))}
        </p>
      ))}
    </div>
  );
}
