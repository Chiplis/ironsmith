import { cachedBackFace } from "./card-back-faces.js";

export const PAPER_FRONT_LANES = ["creatures", "enchantments", "planeswalkers", "battles"];
export const PAPER_BACK_LANES = ["artifacts", "lands", "other"];
export const ALL_PAPER_LANES = [...PAPER_FRONT_LANES, ...PAPER_BACK_LANES];

export function normalizeBattlefieldLane(lane) {
  const normalized = String(lane || "").toLowerCase();
  return ALL_PAPER_LANES.includes(normalized) ? normalized : "other";
}

function normalizedCardTypes(card) {
  const explicitTypes = Array.isArray(card?.card_types)
    ? card.card_types.map((type) => String(type || "").trim().toLowerCase()).filter(Boolean)
    : [];
  if (explicitTypes.length > 0) return new Set(explicitTypes);

  const typeLine = String(card?.type_line || "")
    .split(/[—-]/, 1)[0]
    .toLowerCase();
  return new Set(
    ["artifact", "battle", "creature", "enchantment", "land", "planeswalker"]
      .filter((type) => new RegExp(`\\b${type}\\b`).test(typeLine))
  );
}

/** Mirrors the engine's BattlefieldLane precedence for a card not on the battlefield yet. */
export function battlefieldLaneForCard(card) {
  const types = normalizedCardTypes(card);
  // Resource permanents stay with lands even when they are also enchantments.
  if (types.has("land") && types.has("enchantment") && !types.has("creature")) return "lands";
  if (types.has("enchantment")) return "enchantments";
  if (types.has("creature")) return "creatures";
  if (types.has("artifact")) return "artifacts";
  if (types.has("land")) return "lands";
  if (types.has("planeswalker")) return "planeswalkers";
  if (types.has("battle")) return "battles";
  return "other";
}

export function isPermanentCard(card) {
  const types = normalizedCardTypes(card);
  return ["artifact", "battle", "creature", "enchantment", "land", "planeswalker"]
    .some((type) => types.has(type));
}

function actionKind(action) {
  return String(action?.kind || action?.action_ref?.kind || "").trim().toLowerCase();
}

/** Returns the future battlefield lane only when the held action can put a permanent there. */
export function battlefieldPlacementForDrag(dragState) {
  if (!dragState || !Array.isArray(dragState.actions)) return null;
  const kinds = new Set(dragState.actions.map(actionKind));
  const card = dragState.card || null;

  if (kinds.has("move_battlefield")) {
    return { lane: battlefieldLaneForCard(card), kind: "move_battlefield" };
  }
  if (kinds.has("play_land")) {
    return { lane: battlefieldLaneForCard(card) === "other" ? "lands" : battlefieldLaneForCard(card), kind: "play_land" };
  }
  if (!kinds.has("cast_spell")) return null;
  // Every way to cast it here is its back face: that face is what enters.
  const casts = dragState.actions.filter((action) => actionKind(action) === "cast_spell");
  const backFace = casts.every((action) => action?.action_ref?.back_face) ? cachedBackFace(card?.name) : null;
  if (backFace) {
    const face = backFaceCard(card, backFace);
    return isPermanentCard(face) ? { lane: battlefieldLaneForCard(face), kind: "cast_spell", backFace: true } : null;
  }
  if (!isPermanentCard(card)) return null;
  return { lane: battlefieldLaneForCard(card), kind: "cast_spell" };
}

/**
 * The card a placement preview or reservation stands in for. A hand card only
 * carries its front face, so playing the land face of a modal double-faced
 * card (Shatterskull Smashing // Shatterskull, the Hammer Pass) would
 * otherwise be laid out, outlined and reserved as a sorcery.
 */
function backFaceCard(card, face) {
  return {
    ...card,
    name: face.name || card.name,
    type_line: face.type_line,
    card_types: undefined,
    power_toughness: face.power != null && face.toughness != null ? `${face.power}/${face.toughness}` : null,
    loyalty: face.loyalty ?? null,
    defense: face.defense ?? null,
    oracle_text: face.oracle_text || "",
    abilities: undefined,
  };
}

export function battlefieldPlacementCard(card, placement) {
  if (!card || !placement || placement.kind === "move_battlefield") return card;
  const backFace = placement.backFace ? cachedBackFace(card.name) : null;
  if (backFace) return { ...backFaceCard(card, backFace), lane: placement.lane };
  if (placement.kind === "play_land" && !normalizedCardTypes(card).has("land")) {
    return {
      ...card,
      lane: "lands",
      card_types: ["land"],
      type_line: "Land",
      power_toughness: null,
      loyalty: null,
      defense: null,
      // The front face's text says nothing about the land. Every printed
      // modal double-faced land taps for mana, so its tile gets the mana strip.
      oracle_text: "",
      abilities: undefined,
      produced_mana: ["C"],
    };
  }
  return { ...card, lane: placement.lane };
}

/** Content box shared by drop targeting and its arrow, excluding reserved rails. */
export function battlefieldGridContentBounds(element, styles) {
  const rect = element.getBoundingClientRect();
  const paddingLeft = Number.parseFloat(styles.paddingLeft) || 0;
  const paddingRight = Number.parseFloat(styles.paddingRight) || 0;
  return {
    left: rect.left + element.clientLeft + paddingLeft,
    top: rect.top + element.clientTop + (Number.parseFloat(styles.paddingTop) || 0),
    width: Math.max(0, element.clientWidth - paddingLeft - paddingRight),
    alignStart: styles.justifyContent === "start" || styles.justifyContent === "flex-start",
  };
}

/** Resolve a viewport pointer to the visual grid cell used by the battlefield. */
export function battlefieldGridSlotAtPoint({
  x,
  y,
  left,
  top,
  width,
  rows,
  columns,
  cardWidth,
  cardHeight,
  gap = 0,
  rowGap = gap,
  overlap = 0,
  alignStart = false,
  scrollLeft = 0,
  scrollTop = 0,
}) {
  const numeric = [
    x,
    y,
    left,
    top,
    width,
    rows,
    columns,
    cardWidth,
    cardHeight,
    gap,
    rowGap,
    overlap,
    scrollLeft,
    scrollTop,
  ]
    .map(Number);
  if (numeric.some((value) => !Number.isFinite(value))) return null;
  const rowCount = Math.max(1, Math.floor(Number(rows)));
  const columnCount = Math.max(1, Math.floor(Number(columns)));
  const trackWidth = Math.max(1, Number(cardWidth) - Math.max(0, Number(overlap)));
  const rowHeight = Math.max(1, Number(cardHeight));
  const columnStride = trackWidth + Math.max(0, Number(gap));
  const rowStride = rowHeight + Math.max(0, Number(rowGap));
  const gridWidth = (columnCount * trackWidth) + ((columnCount - 1) * Math.max(0, Number(gap)));
  const gridLeft = Number(left) + (alignStart ? 0 : Math.max(0, (Number(width) - gridWidth) / 2));
  // x/y are viewport coordinates. Add the scroller offset so a drop over a
  // row that has been vertically scrolled still resolves to the same logical
  // cell that CSS grid is showing at that point.
  const relativeX = Number(x) - gridLeft + Math.max(0, Number(scrollLeft));
  const relativeY = Number(y) - Number(top) + Math.max(0, Number(scrollTop));
  if (relativeX < 0 || relativeY < 0) return null;

  const column = Math.floor((relativeX + (Math.max(0, Number(gap)) / 2)) / columnStride) + 1;
  const row = Math.floor((relativeY + (Math.max(0, Number(rowGap)) / 2)) / rowStride) + 1;
  if (column < 1 || column > columnCount || row < 1 || row > rowCount) return null;
  return { row, column };
}

export function partitionBattlefieldCards(cards = []) {
  const frontCards = [];
  const backCards = [];

  for (const card of cards) {
    const lane = normalizeBattlefieldLane(card?.lane);
    if (PAPER_FRONT_LANES.includes(lane)) {
      frontCards.push(card);
    } else {
      backCards.push(card);
    }
  }

  return {
    frontCards,
    backCards,
    frontCount: frontCards.length,
    backCount: backCards.length,
  };
}

/** Keep surviving objects in their cells; only arrivals consume vacant cells. */
export function retainBattlefieldSlots(
  cards,
  previousLayout,
  { columns = 6, singleRow = false, dense = false } = {}
) {
  const maxCols = Math.max(1, Math.floor(columns), dense ? 0 : previousLayout?.maxCols || 0);
  const previous = dense ? null : previousLayout;
  const gridPositionById = new Map();
  const occupied = new Set();
  const centerColumns = Array.from({ length: maxCols }, (_, index) => index + 1)
    .sort((a, b) => Math.abs(a - (maxCols + 1) / 2) - Math.abs(b - (maxCols + 1) / 2) || a - b);
  const key = (position) => `${position.row}:${position.column}`;
  const groupFor = (card) => singleRow ? "main"
    : PAPER_FRONT_LANES.includes(normalizeBattlefieldLane(card.lane)) ? "front" : "back";
  const previousByIdentity = new Map();
  const identities = (card) => (card.member_stable_ids?.length
    ? card.member_stable_ids : [card.stable_id ?? card.id]).map(String);
  for (const card of previous?.orderedCards || []) {
    const position = previous.gridPositionById.get(String(card.id));
    if (position) for (const id of identities(card)) previousByIdentity.set(id, position);
  }
  for (const card of cards) {
    const position = identities(card).map((id) => previousByIdentity.get(id)).find(Boolean);
    if (!position || occupied.has(key(position))) continue;
    gridPositionById.set(String(card.id), { ...position });
    occupied.add(key(position));
  }
  for (const card of cards) {
    if (gridPositionById.has(String(card.id))) continue;
    const groupId = groupFor(card);
    // Dense boards are a continuous scrollable matrix. The regular paper
    // layout keeps a spacer row between front/back lanes, but carrying that
    // convention into a large battlefield creates a huge, unusable vertical
    // rhythm (every other row is empty). Start dense layouts at row one and
    // advance one row at a time instead.
    let row = dense ? 1 : (groupId === "back" ? 2 : 1);
    let column = centerColumns.find((candidate) => !occupied.has(`${row}:${candidate}`));
    while (column == null) {
      if (singleRow) {
        column = maxCols + 1;
        while (occupied.has(`${row}:${column}`)) column += 1;
      } else {
        row += dense ? 1 : 2;
        column = centerColumns.find((candidate) => !occupied.has(`${row}:${candidate}`));
      }
    }
    const position = { row, column, groupId };
    gridPositionById.set(String(card.id), position);
    occupied.add(key(position));
  }
  const positions = [...gridPositionById.values()];
  const rowCounts = new Map();
  for (const position of positions) rowCounts.set(position.row, (rowCounts.get(position.row) || 0) + 1);
  return {
    orderedCards: cards,
    gridPositionById,
    rowCount: Math.max(singleRow || dense ? 1 : 2, previous?.rowCount || 0, ...positions.map((p) => p.row)),
    maxCols: Math.max(maxCols, previous?.maxCols || 0, ...positions.map((p) => p.column),
      ...[...rowCounts.values()].map((count) => count + 1)),
    signature: positions.map((p) => key(p)).join("|"),
  };
}
