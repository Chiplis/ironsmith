import { useEffect, useState } from "react";
import { loadHandSource, peekHandSource } from "@/lib/card-glint/hand.mjs";
import { combinedFaceLayout } from "@/lib/hand-oracle-text";

// The printed source of a card with two parts on one side (Adventure, split,
// Room, flip...): null for any other card, undefined until that is known.
export default function useCombinedFaceSource(name) {
  const [loaded, setLoaded] = useState(null);
  const source = !name ? null : peekHandSource(name)
    ?? (loaded?.name === name ? loaded.source : undefined);
  useEffect(() => {
    if (source !== undefined) return undefined;
    let cancelled = false;
    loadHandSource(name).catch(() => null).then((value) => {
      if (!cancelled) setLoaded({ name, source: value ?? null });
    });
    return () => { cancelled = true; };
  }, [name, source]);
  return source && !combinedFaceLayout(source) ? null : source;
}
