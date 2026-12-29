const combinedLayouts = new Set(['split', 'aftermath', 'adventure', 'omen', 'prepare', 'room', 'flip']);

// The layout of a card whose two parts are printed on one side, else null.
// Omens share the Adventure frame. Double-faced cards show one side at a time.
export function combinedFaceLayout(card) {
  if (!(card?.card_faces?.length > 1)) return null;
  if (card.card_faces.some(face => /\b(Adventure|Omen)\b/.test(face.type_line ?? ''))) return 'adventure';
  return !combinedLayouts.has(card.layout) ? null : card.layout === 'omen' ? 'adventure' : card.layout;
}

const PRINTED_FACE_FIELDS = ['name', 'mana_cost', 'type_line', 'oracle_text', 'flavor_text',
  'color_indicator', 'power', 'toughness', 'loyalty', 'defense'];
const LIVE_FACE_FIELDS = ['mana_cost', 'display_mana_cost', 'loyalty', 'defense'];
const pick = (value, fields) => Object.fromEntries(fields.filter(key => value[key] != null).map(key => [key, value[key]]));

// Hand snapshots carry only a card's first part. Restore the other part from
// the printed source, keeping the engine's live values on the part it sent.
// Printed face art is left out so both parts use the chosen printing; only a
// custom design supplies separate art for each part.
function withCombinedFaces(card, source) {
  const layout = combinedFaceLayout(source);
  if (!layout || !source.card_faces.some(face => face.name === card.name)) return null;
  return {
    ...card, layout,
    ...(source.keywords?.length ? {keywords: source.keywords} : {}),
    card_faces: source.card_faces.map(part => {
      const face = {...pick(part, PRINTED_FACE_FIELDS), ...(part.own_art ? {image_uris: {art_crop: part.own_art}} : {})};
      if (part.name !== card.name) return face;
      if (card.power_toughness) [face.power, face.toughness] = card.power_toughness.split('/');
      return {...face, ...pick(card, LIVE_FACE_FIELDS)};
    }),
  };
}

// Hand frames print a card's official Oracle text rather than the engine's
// rendering of its compiled abilities. Other zones keep the live text, which
// reflects granted and removed abilities.
export function withOfficialOracleText(card, source) {
  if (!card || !source) return card;
  const sourceFaces = Array.isArray(source.card_faces) ? source.card_faces : [];
  const faceText = name => sourceFaces.find(face => face.name === name)?.oracle_text;
  if (Array.isArray(card.card_faces) && card.card_faces.length) {
    return {...card, card_faces: card.card_faces.map(face => {
      const text = faceText(face.name);
      return text == null ? face : {...face, oracle_text: text};
    })};
  }
  const text = sourceFaces.length ? faceText(card.name) : source.oracle_text;
  const printed = text == null ? card : {...card, oracle_text: text};
  return withCombinedFaces(printed, source) ?? printed;
}
