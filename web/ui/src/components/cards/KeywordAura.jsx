import { useContext, useLayoutEffect, useRef } from "react";
import { TableCoveredContext } from "@/context/TableCoveredContext";
import { FX, BACK_FX, animateFlyingCard, registerKeywordAura, setKeywordFxQuality } from "@/lib/keyword-fx/keyword-fx";
import useGraphicsQuality from "@/hooks/useGraphicsQuality";

// GPU keyword aura for one battlefield card. The canvases are filled by the
// shared keyword-fx renderer; this component only owns their DOM slots.
export default function KeywordAura({ flags, seed = 0, protection = null }) {
  const [quality] = useGraphicsQuality();
  const back = useRef(null), front = useRef(null), handle = useRef(null);
  const covered = useContext(TableCoveredContext);
  const shadow = useRef(null);
  const enabled = quality !== "off" && !covered;
  const flying = enabled && Boolean(flags & FX.flying);
  const shaderFlags = enabled ? flags & ~FX.flying : 0;
  const hasBack = Boolean(shaderFlags & BACK_FX);
  const hasShader = Boolean(shaderFlags);
  setKeywordFxQuality(quality);

  useLayoutEffect(() => {
    if (flying) return animateFlyingCard(shadow.current, seed);
  }, [flying, seed]);

  useLayoutEffect(() => {
    if (!hasShader) return undefined;
    const card = front.current?.closest(".game-card");
    handle.current = registerKeywordAura({
      card, back: back.current, front: front.current, spec: { flags: shaderFlags, seed, protection },
    });
    return () => { handle.current?.dispose(); handle.current = null; };
    // Re-register only when a canvas slot appears or disappears.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [hasShader, hasBack]);

  useLayoutEffect(() => {
    handle.current?.update({ flags: shaderFlags, seed, protection });
  }, [shaderFlags, seed, protection, quality]);

  if (!enabled) return null;
  return (
    <>
      {flying && <span ref={shadow} className="keyword-aura keyword-aura--back keyword-aura--shadow" aria-hidden="true" />}
      {hasBack && <canvas ref={back} className="keyword-aura keyword-aura--back" aria-hidden="true" />}
      {hasShader && <canvas ref={front} className="keyword-aura keyword-aura--front" aria-hidden="true" data-keyword-aura={flags} />}
    </>
  );
}
