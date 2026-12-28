import { useState } from "react";
import useScryfallImageUrl from "@/hooks/useScryfallImageUrl";
import { isHiddenCardName } from "@/lib/scryfall";

// The art of the card asking for the decision, behind a desktop strip prompt.
// The strip is far wider than any art crop, so one copy stays sharp near its
// own size and a blurred copy carries its colors to both ends.
export default function DecisionStripArt({ name }) {
  const url = useScryfallImageUrl(name && !isHiddenCardName(name) ? name : "", "art_crop");
  const [loadedUrl, setLoadedUrl] = useState("");
  if (!url) return null;
  return (
    <div className="decision-strip-art" data-loaded={loadedUrl === url} aria-hidden="true">
      <img className="decision-strip-art__spread" src={url} alt="" draggable={false} />
      <img className="decision-strip-art__focus" src={url} alt="" draggable={false}
        onLoad={() => setLoadedUrl(url)} />
    </div>
  );
}
