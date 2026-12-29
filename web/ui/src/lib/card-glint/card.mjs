import {printedRulesRuns} from '../printed-rules-runs.js';
import {printedManaCost,printedTypeLine} from '../card-print-order.mjs';
import {cardFlavorSource} from '../card-flavor-source.js';
import {cardDisplayTypeLine} from '../card-display-type-line.js';
import {cardArtCropUrl, cardFaceArtUrl} from '../card-image-variants.js';
import {capitalizeSentences} from '../sentence-case.js';
import {cardIntrinsicManaColors} from '../land-mana-choices.js';
import {cardPresentation,cardPrintingChoice,isBuilderCreatedCard} from './printing-choices.mjs';

const rules = card => {
  const value = card.oracle_text ?? card.effect_text ?? card.ability_text ?? card.compiled_text ?? card.abilities ?? '';
  return capitalizeSentences(Array.isArray(value) ? value.join('\n') : String(value));
};
const colors = value => {
  const names = {white:'W',blue:'U',black:'B',red:'R',green:'G'};
  const values = Array.isArray(value) ? value : String(value ?? '').split(/[,\s]+/);
  return [...new Set(values.map(v => names[String(v).toLowerCase()] ?? String(v).toUpperCase()).filter(v => /^[WUBRG]$/.test(v)))];
};

const sameColors = (a, b) => a.length === b.length && a.every(color => b.includes(color));

// Missing printings use the standard modern component frames. Unlike scanned
// frame plates, these retain color-pair pinlines, legend crowns and special
// layouts without borrowing another card's printing or artwork.
export const CARD_GLINT_DEFAULT_FRAME = Object.freeze({
  frameStyle: 'modern', borderColor: 'black', securityStamp: 'none',
  wordingMode: 'oracle', symbolStyle: 'modern',
});

// Hand and zone snapshots carry only their card types; the printing knows the
// full printed line (supertypes such as Legendary, subtypes such as a
// planeswalker's name). It stands in only while it agrees with the engine's
// current types, so a card whose types an effect changed keeps the live line.
function matchingPrintingTypeLine(face, card, print) {
  // The stack adds a colors-only signature even before object details arrive.
  // It says nothing about subtypes, so keep the hand's printed line here.
  const signature = face.characteristic_signature ?? card.characteristic_signature;
  if (signature && !/^colors:[^\n]*$/.test(signature)) return null;
  if ((face.supertypes ?? card.supertypes)?.length || (face.subtypes ?? card.subtypes)?.length) return null;
  const printed = String(print?.type_line ?? '').trim();
  if (!printed || printed.includes('//')) return null;
  const types = (face.card_types ?? card.card_types ?? []).map(type => String(type).toLowerCase());
  const printedMain = printed.split(/\s+[—-]\s+/)[0].toLowerCase().split(/\s+/);
  return types.length && types.every(type => printedMain.includes(type)) ? printed : null;
}

function cardTypeLine(face, card, print) {
  if (face.type_line ?? card.type_line) return face.type_line ?? card.type_line;
  return matchingPrintingTypeLine(face, card, print) ?? cardDisplayTypeLine({...card,...face,type_line_display:undefined});
}

// Hand frames use the printing's em dash and string stats. An equivalent
// engine snapshot must produce the same paint request when the card moves.
const normalizeTypeSeparator = line => line?.replace(' - ', ' — ');
const printedStat = value => typeof value === 'number' ? String(value) : value;

// Live engine fields take precedence over printing metadata. Printing only supplies decoration.
// Cards added from Build carry their own printing choices.
export function cardGlintFace(card, {imageUrl, faceIndex = 0, printing, presentation, builderCreated = isBuilderCreatedCard(card)} = {}) {
  const print = printing ?? card.printing ?? card;
  const parts = card.card_faces;
  // Both panels share one physical face. Selecting the spell panel must not
  // turn an Adventure's outer frame into an instant/sorcery frame.
  let cardLayout = card.layout;
  if (parts?.length === 2) {
    if (parts.some(part => /\b(Adventure|Omen)\b/.test(part.type_line ?? ''))) cardLayout = 'adventure';
    else if (['split', 'aftermath'].includes(cardLayout) &&
      (card.keywords?.includes('Aftermath') || parts.some(part => /^\s*Aftermath\b/m.test(rules(part))))) cardLayout = 'aftermath';
  }
  const composite = ['split', 'aftermath', 'adventure', 'prepare', 'room', 'flip'].includes(cardLayout);
  const face = parts?.[composite ? 0 : faceIndex] ?? card;
  const type = normalizeTypeSeparator(cardTypeLine(face, card, print === card ? null : print));
  const displayType = normalizeTypeSeparator(face.type_line_display) ?? type;
  const signature = String(face.characteristic_signature ?? '').match(/^colors:([^\n]*)/m);
  const cost = face.mana_cost ?? card.mana_cost ?? '';
  const displayedCost = face.display_mana_cost ?? card.display_mana_cost ?? cost;
  const costColors = colors([...cost.matchAll(/[WUBRG]/g)].map(m => m[0]));
  const live = signature ? signature[1] : face.colors;
  const palette = colors(live ?? face.color_indicator ?? costColors);
  const text = rules(face);
  // Card Glint compares the live colors with the printed ones and draws the
  // color indicator itself (CR 204): Rograkh's printed dot, or a Sol Ring an
  // effect made blue. Base colors come from the printing, else the printed
  // indicator, else the mana cost (Devoid is colorless). Tokens have no
  // printing; their frame alone shows their colors.
  const token = card.token === true || card.kind === 'token' || face.layout === 'token' || card.layout === 'token';
  const printFace = print === card ? null : print.card_faces?.[composite ? 0 : faceIndex] ?? print;
  const printedIndicator = face.color_indicator ?? printFace?.color_indicator;
  const baseColors = token ? palette : colors(printFace?.colors ?? (printFace ? print.colors : null) ??
    printedIndicator ?? (/^Devoid\b/m.test(text) ? [] : costColors));
  // Becoming a creature does not remove loyalty abilities. Keep their roomy,
  // badged layout even when the live type line no longer says Planeswalker.
  // Do not replace explicit multi-face or other special layouts.
  const layout = composite ? cardLayout : face.layout ?? cardLayout ?? 'normal';
  const hasLoyaltyAbility = /^\s*\[?[+−-]?(?:\d+|X)\]?\s*:/im.test(text);
  // Imported custom-card catalogs may store a source URL as flavor text.
  // Attribution links are shown below the inspector and can overflow the painter's
  // unbroken-word layout, rejecting an otherwise valid default frame.
  const flavor = String(face.flavor_text ?? print.flavor_text ?? '').trim();
  const printableFlavor = cardFlavorSource(flavor) ? '' : flavor;
  const [power, toughness] = String(face.power_toughness ?? '').split('/');
  const result = {
    ...CARD_GLINT_DEFAULT_FRAME,
    name: face.name ?? card.name ?? '',
    canonicalTypeLine: type,
    typeLine: builderCreated ? printedTypeLine(displayType) : displayType,
    artifact: /\bArtifact\b/.test(type), land: /\bLand\b/.test(type),
    creature: /\bCreature\b/.test(type), legendary: /\bLegendary\b/.test(type),
    colors: baseColors,
    ...(printedIndicator?.length ? {colorIndicator: colors(printedIndicator)} : {}),
    ...(live != null && !token ? {currentColors: palette} : {}),
    // A color-changing effect also recolors the frame; artifact panels stay.
    ...(sameColors(palette, baseColors) ? {} : {frameColors: palette}),
    manaSymbols: [...(builderCreated ? printedManaCost(displayedCost) : displayedCost).matchAll(/\{([^{}]+)\}/g)].map(m => m[1]),
    rulesText: text,
    rulesParagraphs: [
      ...text.split('\n').filter(Boolean).map(text => ({role:'rules',runs:printedRulesRuns(text)})),
      ...(printableFlavor ? [{role:'flavor',runs:[{text:printableFlavor,italic:true}]}] : []),
    ],
    illustration: cardArtCropUrl(cardFaceArtUrl(face) || imageUrl) || null,
    power: printedStat(face.power ?? (power || undefined)), toughness: printedStat(face.toughness ?? toughness),
    loyalty: face.loyalty, defense: face.defense,
    setCode: print.set,
    ...(print.printingSymbol ? {printingSymbol:print.printingSymbol} : {}),
    rarity: print.rarity ?? card.rarity,
    artist: print.artist, collectorNumber: print.collector_number,
    borderColor: ['black','white','silver'].includes(print.border_color) ? print.border_color : CARD_GLINT_DEFAULT_FRAME.borderColor,
    securityStamp: print.security_stamp ?? 'none',
    frameStyle: print.frame ? (Number(print.frame) < 2003 ? 'retro' : 'modern') : CARD_GLINT_DEFAULT_FRAME.frameStyle,
    layout: layout === 'room' ? 'split' : layout === 'normal' && hasLoyaltyAbility ? 'planeswalker' : layout,
  };
  const chosen = presentation === undefined ? cardPresentation(card) : presentation;
  if (chosen?.rarity) result.rarity = chosen.rarity;
  // Typed credits fill the frame's own footer slots, like a printing's do.
  if (chosen?.artist) result.artist = chosen.artist;
  if (chosen?.collectorNumber) result.collectorNumber = chosen.collectorNumber;
  if (chosen?.setCode) result.collectorSetCode = chosen.setCode;
  if (result.land && !palette.length) {
    // Lightweight snapshots can lack identity and intrinsic-mana metadata.
    // Derive intrinsic mana from the resolved canonical type, too: passing an
    // empty frameColors array suppresses the painter's basic-land fallback.
    const intrinsic = cardIntrinsicManaColors({...card,...face,type_line:type});
    const identity = card.color_identity ?? card.colorIdentity ?? print.color_identity ?? print.colorIdentity ?? [];
    result.frameColors = colors([...colors(identity), ...intrinsic]);
  }
  const reverse = parts?.[1];
  if (faceIndex === 0 && reverse && (/\bBattle\b/.test(type) || (layout === 'transform' && /\bSaga\b/.test(type))) &&
    /\bCreature\b/.test(cardTypeLine(reverse, {}, null))) {
    const [power, toughness] = String(reverse.power_toughness ?? '').split('/');
    const stats = {power: reverse.power ?? power, toughness: reverse.toughness ?? toughness};
    if (stats.power != null && stats.power !== '' && stats.toughness != null && stats.toughness !== '') result.reverseStats = stats;
  }
  if (result.layout === 'flip') result.frameTemplate = 'flip';
  else if (/\bBattle\b/.test(type)) result.frameTemplate = 'battle';
  else if (print.frame === 'future') result.frameTemplate = 'future';
  if (['split','aftermath','adventure','prepare','flip'].includes(result.layout) && card.card_faces?.length > 1) {
    result.faces = card.card_faces.map((part, index) => cardGlintFace({...part, printing:print}, {
      imageUrl:cardFaceArtUrl(part) || imageUrl, printing:print, faceIndex:index, builderCreated, presentation:chosen && {rarity:chosen.rarity,artist:chosen.artist,setCode:chosen.setCode,collectorNumber:chosen.collectorNumber},
    }));
  }
  // Printing treatments are decoration; keep current rules and characteristics.
  const special = /\b(Saga|Class|Planeswalker|Battle)\b/.test(type) ||
    ['saga','class','leveler','planeswalker','adventure','prepare'].includes(result.layout) || /^Level up\b/m.test(text);
  if (!special && !result.frameTemplate && ['normal','token','split','aftermath'].includes(result.layout) && (print.frame === '2003' || print.frame_effects?.includes('colorshifted'))) {
    result.frameAssetFamily = 'eighth';
    if (print.frame_effects?.includes('colorshifted')) result.frameTreatment = 'colorshifted';
  }
  if (faceIndex > 0 && ['transform','modal_dfc','battle','double_faced_token'].includes(layout)) result.securityStamp = 'none';
  // Fuse can be stored as a card-level keyword rather than repeated on a half.
  if (result.layout === 'split' && card.keywords?.includes('Fuse') &&
    ![result, ...(result.faces ?? [])].some(part => /^Fuse\b/m.test(part.rulesText))) {
    result.rulesText += (result.rulesText ? '\n' : '') + 'Fuse';
    result.rulesParagraphs.push({role:'rules',runs:[{text:'Fuse'}]});
  }
  // The painter resolves this with card-glint's style catalog.
  const printingChoice = cardPrintingChoice(chosen);
  if (printingChoice) result.printingChoice = printingChoice;
  return result;
}
