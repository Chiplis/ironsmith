import { useLayoutEffect, useRef } from "react";
import { HIDDEN_CARD_BACK_IMAGE_URL } from "@/lib/scryfall";
import "./library-stack.css";

// A single face and a striped edge keep even very large libraries inexpensive.
export default function LibraryStack({ count, children }) {
  const face = useRef(null);
  const previous = useRef(count);
  useLayoutEffect(() => {
    const delta = count - previous.current;
    previous.current = count;
    if (!delta || !count || Math.abs(delta) >= 20 || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const motion = face.current.animate([
      { translate: "0 0" },
      { translate: delta < 0 ? "-3px -4px" : "0 2px", offset: .3 },
      { translate: "0 0" },
    ], { duration: 280, delay: delta > 0 ? 385 : 0, easing: "ease-out" });
    return () => motion.cancel();
  }, [count]);
  return (
    <span className="library-stack" data-empty={!count} aria-hidden="true"
      style={{ "--deck-depth": Math.min(12, Math.sqrt(Math.max(0, count - 1)) * 1.25) + "px" }}>
      <span ref={face} className="library-stack__face">
        {count > 0 && (children || <img src={HIDDEN_CARD_BACK_IMAGE_URL} alt="" draggable={false} />)}
      </span>
    </span>
  );
}
