import { resolveAssetUrl } from "./card-art-url.js";
import { currentCardImageUrl } from "./card-image-variants.js";

const imported = new Map();
const typeLine = face => [...(face.supertypes || []), ...(face.cardTypes || []), ...(face.subtypes?.length ? ['—', ...face.subtypes] : [])].join(' ');
const printedFace = face => ({
  name: face.name, type_line: typeLine(face), mana_cost: face.manaCost,
  oracle_text: face.displayOracleText ?? face.oracleText, flavor_text: face.flavorText,
  power: face.power || undefined, toughness: face.toughness || undefined,
  loyalty: face.loyalty || undefined, defense: face.defense || undefined,
  ...(face.colorIndicator?.length ? { color_indicator: face.colorIndicator } : {}),
  ...(face.artUrl ? { own_art: resolveAssetUrl(currentCardImageUrl(face.artUrl)) } : {}),
});
export function registerCustomCardAssets(cards) {
  for (const card of cards || []) for (const face of card.draft.faces) {
    // Lets a hand card print both halves of an Adventure or similar design.
    const printed = card.draft.faces.length < 2 ? {} : { layout: card.draft.layout, card_faces: card.draft.faces.map(printedFace) };
    if (!face.imageUrl && !face.attribution && !card.draft.attribution) continue;
    const meta = face.attribution || card.draft.attribution || {};
    imported.set(face.name.trim().toLowerCase(), {
      full: currentCardImageUrl(face.imageUrl || face.artUrl), art: currentCardImageUrl(face.artUrl),
      typeLine: typeLine(face),
      displayOracleText: face.displayOracleText ?? face.oracleText,
      manaCost: face.manaCost, flavorText: face.flavorText, power: face.power, toughness: face.toughness,
      loyalty: face.loyalty, defense: face.defense, colorIndicator: face.colorIndicator,
      artist: meta.artist, set: meta.setCode, setName: meta.setName, collectorNumber: meta.collectorNumber,
      sourceUrl: meta.sourceUrl, customMechanics: card.draft.customMechanics || [], printed,
    });
  }
}

// Callers restrict this catalog to names registered as custom cards, because
// a few designs intentionally reuse names of official cards.
export function customCardAssets(name) {
  const key = String(name || "").trim().toLowerCase();
  return imported.get(key) || null;
}

export function customCardImageUrl(name, version = "normal") {
  const entry = customCardAssets(name);
  return entry ? resolveAssetUrl(version === "art_crop" ? entry.art : entry.full) : "";
}
