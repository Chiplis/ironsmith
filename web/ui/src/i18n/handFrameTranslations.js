import { loadTranslatedCardView } from "./cardTranslations.js";

export const withView = (face, view) => (view ? {
  ...face,
  name: view.name || face.name,
  ...(view.typeLine ? { type_line: view.typeLine } : {}),
  ...(view.rulesText ? { oracle_text: String(view.rulesText).replace(/\\n/g, "\n") } : {}),
} : face);

const warmedViews = new Map();
const viewKey = (locale, card) => JSON.stringify([locale, card.name, card.type_line, card.oracle_text]);

// Retain only the translated fields. The dealt card may have a different
// live price or stats from the original deck entry.
export async function warmLocalizedHandFrame(card, locale) {
  if (card.card_faces?.length) {
    const card_faces = await Promise.all(card.card_faces.map(face => warmLocalizedHandFrame(face, locale)));
    const top = card.card_faces.findIndex(face => face.name === card.name);
    return { ...card, card_faces, ...(top >= 0 ? { name: card_faces[top].name } : {}) };
  }
  const key = viewKey(locale, card);
  if (!warmedViews.has(key)) {
    const view = await loadTranslatedCardView(locale, {
      name: card.name, typeLine: card.type_line, rulesText: card.oracle_text,
    }).catch(() => null);
    warmedViews.set(key, view);
    if (warmedViews.size > 512) warmedViews.delete(warmedViews.keys().next().value);
  }
  return withView(card, warmedViews.get(key));
}

export function peekLocalizedHandFrame(card, locale) {
  return withView(card, warmedViews.get(viewKey(locale, card)));
}
