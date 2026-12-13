import { stackSpellFrameColors } from './stack-frame-preview.js';
import { selectMseStyle } from './mse/style-selection.mjs';
import { cardArtColors } from './card-art-colors.js';

const STANDARD_MSE_STYLE = "magic-m15-altered.mse-style";

function abilityKindLabel(entry) {
  const kind = String(entry?.ability_kind || "");
  return `${kind.charAt(0).toUpperCase()}${kind.slice(1).toLowerCase()} ability`;
}

const SPECIAL_LAYOUTS = new Set([
  "saga", "class", "case", "flip", "leveler", "prototype", "planar", "scheme",
  "battle", "split", "adventure", "meld", "mutate",
]);

// Sagas, planeswalkers, battles, adventures and their kin have frames of
// their own: an ability of one is shown on that frame, never re-dressed.
function usesSpecialFrame(card) {
  if (!card) return false;
  if (SPECIAL_LAYOUTS.has(String(card.layout || "").toLowerCase())) return true;
  return selectMseStyle(card) !== STANDARD_MSE_STYLE;
}

// Both preparation and the visible stack must compose the exact same face.
export function frameCardForEntry(entry, source) {
  const base = {
    ...(stackSpellFrameColors(entry, source) || {}),
    source_kind: entry.source_kind,
    name: entry.name || source?.name || "",
  };
  if (!entry.ability_kind) {
    return {
      ...base,
      mana_cost: entry.mana_cost ?? source?.mana_cost ?? null,
      oracle_text: source?.oracle_text ?? entry.effect_text ?? "",
    };
  }
  if (usesSpecialFrame(source)) return base;
  const typeLine = abilityKindLabel(entry);
  return {
    ...base,
    // Lightweight hand/graveyard snapshots lack current colors. Derive them
    // before removing the cost. A live colorless source still wins.
    colors: source?.colors ?? (/^Devoid\b/im.test(source?.oracle_text) ? [] : cardArtColors(source)),
    mana_cost: null,
    display_mana_cost: null,
    type_line: typeLine,
    type_line_display: typeLine,
    oracle_text: entry.source_ability_text || entry.ability_text || entry.effect_text || "",
    flavor_text: "",
    power: null,
    toughness: null,
    power_toughness: null,
    loyalty: null,
    defense: null,
    card_faces: undefined,
    abilities: undefined,
    compiled_text: undefined,
    ability_text: undefined,
    effect_text: undefined,
  };
}
