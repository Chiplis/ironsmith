import {shortUnlockLine} from './inspector-ability-lines.js';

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

// These parts are both rules of one object, so the engine sends the rules of
// both under a single card. The others have only one part's rules at a time.
const sharedRulesLayouts = new Set(['split', 'aftermath', 'room']);
const LIVE_PART_FIELDS = ['name', 'mana_cost', 'display_mana_cost', 'type_line', 'type_line_display', 'oracle_text',
  'power', 'toughness', 'loyalty', 'defense', 'colors', 'characteristic_signature'];
export const isRoomSource = source => source?.card_faces?.length > 1
  && source.card_faces.every(face => /\bRoom\b/.test(face.type_line ?? ''));
const rulesLines = text => String(text ?? '').split('\n').map(line => line.trim()).filter(Boolean);
const isReminder = line => /^\(.*\)$/.test(line);

// Deal the engine's single list of rules back out to the parts in effect. The
// list is in printed order, so abilities the card gained follow at the end.
function dealSharedRules(faces, liveLines, active) {
  const texts = faces.map(face => rulesLines(face.oracle_text));
  const printed = active.reduce((sum, index) => sum + texts[index].filter(line => !isReminder(line)).length, 0);
  if (!active.length || liveLines.length < printed) return texts;
  let next = 0;
  for (const index of active) texts[index] = texts[index].map(line => isReminder(line) ? line : liveLines[next++]);
  texts[active[0]].push(...liveLines.slice(next));
  return texts;
}

// A card inspected in play, printed whole: the part the engine describes keeps
// its live characteristics and the other part comes from the printed source.
// `printed` is the source in the viewer's language. `unlockLines` are the
// Unlock actions on offer; on the battlefield every locked door of a Room shows
// its own cost. Null when the card has no second part on the same side.
export function withLiveCombinedFaces(card, source, {printed = source, unlockLines = [], battlefield = false} = {}) {
  let layout = combinedFaceLayout(source);
  if (!layout) return null;
  const names = source.card_faces.map(face => face.name);
  const current = names.indexOf(card.name);
  if (current < 0 && card.name !== names.join(' // ')) return null;
  if (isRoomSource(source)) layout = 'room';
  const shared = sharedRulesLayouts.has(layout);
  const parts = source.card_faces.map((part, index) => ({
    ...pick(part, PRINTED_FACE_FIELDS), ...pick(printed.card_faces[index], ['name', 'type_line', 'oracle_text']),
    ...(part.own_art ? {image_uris: {art_crop: part.own_art}} : {}),
  }));
  if (shared) {
    const live = rulesLines(card.oracle_text).filter(line => !unlockLines.includes(line));
    // A Room in play goes by its unlocked doors, and by both names while it has
    // none; then it has no rules either.
    const active = layout !== 'room' || !battlefield ? [0, 1] : current >= 0 ? [current] : live.length ? [0, 1] : [];
    dealSharedRules(parts, live, active).forEach((lines, index) => {
      if (layout === 'room' && battlefield) {
        lines = lines.filter(line => !isReminder(line));
        if (!active.includes(index)) lines.push(unlockLines.find(line => line.endsWith(`: Unlock ${names[index]}.`))
          ?? `${source.card_faces[index].mana_cost}: Unlock ${names[index]}.`);
        lines = lines.map(shortUnlockLine);
      }
      parts[index].oracle_text = lines.join('\n');
    });
  } else if (current >= 0) {
    const live = pick(card, LIVE_PART_FIELDS);
    if (live.power == null && card.power_toughness) [live.power, live.toughness] = card.power_toughness.split('/');
    Object.assign(parts[current], live, {name: parts[current].name, oracle_text: card.oracle_text ?? ''});
  }
  if (current >= 0 && card.display_mana_cost != null) parts[current].display_mana_cost = card.display_mana_cost;
  return {
    ...card, layout,
    // Card-level values would otherwise also describe the other part.
    ...Object.fromEntries([...LIVE_PART_FIELDS, 'power_toughness', 'flavor_text'].map(key => [key, undefined])),
    name: card.name,
    ...(source.keywords?.length ? {keywords: source.keywords} : {}),
    card_faces: parts,
  };
}
