import { useEffect, useState } from "react";
import MiniatureCardFrame from "@/components/cards/MiniatureCardFrame";
import { useScryfallImage } from "@/hooks/useScryfallImageUrl";
import { fetchCardFaceSource } from "@/lib/scryfall";

// The same name-only frame the inspector uses for a known face-down card:
// printed characteristics are loaded by name, art from Scryfall.
export default function NamedCardFrame({ name }) {
  const [loaded, setLoaded] = useState({ name: "", card: null });
  useEffect(() => {
    let active = true;
    fetchCardFaceSource(name).then((card) => { if (active) setLoaded({ name, card: card || null }); }).catch(() => {});
    return () => { active = false; };
  }, [name]);
  const image = useScryfallImage(name, "art_crop");
  const source = loaded.name === name ? loaded.card : null;
  return <MiniatureCardFrame card={source || { name }} imageUrl={image.url} />;
}
