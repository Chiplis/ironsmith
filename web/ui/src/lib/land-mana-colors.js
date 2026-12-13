import { cardIntrinsicManaColors, permanentAbilityLines } from './land-mana-choices.js';

const ORDER = ['W', 'U', 'B', 'R', 'G', 'C'];
export const LAND_MANA_COLORS = {
  W: { name: 'White', background: '#e5dcb3' },
  U: { name: 'Blue', background: '#448aba' },
  B: { name: 'Black', background: '#777080' },
  R: { name: 'Red', background: '#bd6252' },
  G: { name: 'Green', background: '#568868' },
  C: { name: 'Colorless', background: '#a0a7aa' },
  X: { name: 'Variable', background: '#877555' },
};
export function landManaColors(card) {
  const types = card?.card_types?.length ? card.card_types.join(' ') : card?.type_line || card?.lane || '';
  return /land/i.test(types) ? permanentManaColors(card) : [];
}

export function permanentManaColors(card, choices = []) {
  // Current basic land types supply intrinsic mana. Live abilities determine
  // which printed mana abilities survive type-changing effects.
  const produced = new Set((choices || []).flatMap(choice => choice.symbols || [choice.color]));
  for (const color of card.intrinsic_mana || []) produced.add(String(color).toUpperCase());
  const hasLiveAbilities = Array.isArray(card.abilities);
  // Printed production is a fallback only: it can describe removed abilities.
  // Production metadata includes conditional mana and stays visible when tapped.
  // Empty metadata may be a missing Scryfall field; live ability text still applies.
  if (!hasLiveAbilities && Array.isArray(card.produced_mana) && card.produced_mana.length > 0) {
    for (const color of card.produced_mana) produced.add(String(color).toUpperCase());
    return ORDER.filter(color => produced.has(color));
  }
  const text = permanentAbilityLines(card).flatMap(line => String(line).split('\n'))
    .filter(line => /^[^:"“]+:/.test(line) && !/^(?:when|whenever|at)\b/i.test(line))
    .join('\n');
  for (const match of text.matchAll(/\badd\s+([^.;\n]+)/gi)) {
    const output = match[1];
    if (/any (?:one )?colou?r|any combination of colou?rs/i.test(output)) ORDER.slice(0,5).forEach(color => produced.add(color));
    for (const symbol of output.matchAll(/\{([WUBRGC])\}/gi)) produced.add(symbol[1].toUpperCase());
  }
  if (!hasLiveAbilities && !Array.isArray(card.produced_mana)) {
    for (const color of cardIntrinsicManaColors(card)) produced.add(color);
  }
  const colors = ORDER.filter(color => produced.has(color));
  if (!colors.length && (produced.has('X') || /\badd\b[^.\n]*\bmana\b/i.test(text))) return ['X'];
  return colors;
}
