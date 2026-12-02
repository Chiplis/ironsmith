import { useEffect, useState } from "react";
import CardFramePresentation from "@/components/cards/CardFramePresentation";
import { useScryfallImage } from "@/hooks/useScryfallImageUrl";
import { fetchCardFaceSource } from "@/lib/scryfall";
import useUiText from "@/i18n/useUiText";

// A card this viewer knows only by name: the front face of a face-down
// permanent whose identity they know (its controller, or a player who looked
// at it), or a card remembered somewhere in a library. Only the identity
// reaches the client, so the printed characteristics are loaded by name.
// `label` captions the frame; a remembered library card needs none.
export default function FaceDownIdentityFrame({ name, label = "Face-down card" }) {
  const ui = useUiText();
  const [source, setSource] = useState(null);
  useEffect(() => {
    let active = true;
    setSource(null);
    fetchCardFaceSource(name).then(card => { if (active) setSource(card || null); }).catch(() => {});
    return () => { active = false; };
  }, [name]);
  const image = useScryfallImage(name, "art_crop");
  return <div className="face-down-identity-frame" data-face-down-identity={name}>
    {label ? <span className="face-down-identity-frame__label">{ui(label)}</span> : null}
    <CardFramePresentation card={source || { name }} imageUrl={image.url} />
  </div>;
}
