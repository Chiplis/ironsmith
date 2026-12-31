import { permanentManaColors } from './land-mana-colors.js';
import { compactLandOffsets } from './compact-land-layout.js';
import { arenaPermanentKind } from './mobile-arena.js';

export const BATTLEFIELD_GROW_DELAY = 400;
export const BATTLEFIELD_GROW_MARGIN = 1.1;
export const BATTLEFIELD_MIN_WIDTH = 44;
const ATTACHMENT_STEP_X = 22, ATTACHMENT_STEP_Y = 16;
// Match the horizontal left edges of the grouped battlefield face.
// Two steps stay within the reserved padding, so the renderer never clips them.
const FAN_STEP = 6, MAX_FAN_STEPS = 2;

const members = card => (card.member_stable_ids?.length ? card.member_stable_ids : [card.stable_id ?? card.id]).map(String);
export const battlefieldObjectIds = card => (card.member_ids?.length ? card.member_ids : [card.id]).map(String);
const cellKey = p => `${p.row}:${p.column}`;

function attachmentHosts(cards) {
  const byMember = new Map(cards.flatMap(card => battlefieldObjectIds(card).map(id => [id, String(card.id)])));
  const direct = new Map();
  for (const card of cards) {
    const targets = [...new Set((card.attached_to_ids || []).map(id => byMember.get(String(id))))];
    if (targets.length === 1 && targets[0] && targets[0] !== String(card.id)) direct.set(String(card.id), targets[0]);
  }
  const hosts = new Map();
  for (const [id, target] of direct) {
    const visited = new Set([id]);
    let host = target;
    while (direct.has(host) && !visited.has(host)) { visited.add(host); host = direct.get(host); }
    if (!visited.has(host)) hosts.set(id, host);
  }
  return hosts;
}

/** MTG Arena's battlefield regions, in its precedence order: creatures in the
 * centre of the front row; Sagas, planeswalkers and battles at its far right;
 * lands from the left of the back row; every other permanent from its right.
 * Live characteristics decide, so an animated land joins the creatures. */
export function arenaBattlefieldRegion(card = {}) {
  const kind = arenaPermanentKind(card);
  if (kind === 'creature') return 'creatures';
  const saga = /\bsaga\b/i.test(card.type_line || '')
    || (/enchantment/i.test((card.card_types || []).join(' ') || card.lane || '') && /^(?:I|II|III|IV|V|VI)\s*[—,]/m.test(card.oracle_text || ''));
  if (saga || kind === 'planeswalker' || kind === 'battle' || kind === 'saga') return 'showcase';
  return kind === 'land' ? 'lands' : 'others';
}
const FRONT_REGIONS = new Set(['creatures', 'showcase']);

/** Pure allocation: membership changes never repack surviving objects. Engine
 * groups remain authoritative: do not merge cards merely because names match. */
export function allocateBattlefieldScene(cards, previous, {
  columns = 6, singleRow = false, side = 'bottom', placementSlots = null, separateIds = null,
} = {}) {
  const survivingColumns = (previous?.orderedCards || []).filter(old => cards.some(card => members(card).some(id => members(old).includes(id))))
    .map(card => previous.gridPositionById.get(String(card.id))?.column || 1);
  const regionById = new Map(cards.map(card => [String(card.id), singleRow ? 'main' : arenaBattlefieldRegion(card)]));
  const region = card => regionById.get(String(card.id)) ?? (singleRow ? 'main' : arenaBattlefieldRegion(card));
  const hosts = attachmentHosts(cards);
  // Only interchangeable single copies may fan back into their old cell.
  // A distinct engine pile or a changed permanent needs its own hit area.
  const previousCellByObject = new Map();
  for (const old of previous?.orderedCards || []) {
    if (previous.attachmentDepthById?.has(String(old.id))) continue;
    const position = previous.gridPositionById.get(String(old.id));
    if (position) for (const id of battlefieldObjectIds(old)) previousCellByObject.set(id, cellKey(position));
  }
  const cellGroups = new Map();
  for (const card of cards) {
    if (hosts.has(String(card.id)) || separateIds?.has(Number(card.id))) continue;
    const ids = battlefieldObjectIds(card);
    if (ids.length > 1 || card.count > 1) continue;
    const key = previousCellByObject.get(ids[0]);
    if (!key) continue;
    if (!cellGroups.has(key)) cellGroups.set(key, []);
    cellGroups.get(key).push(card);
  }
  for (const [key, group] of cellGroups) {
    const first = group[0];
    if (group.some(card => card.name !== first.name || !!card.tapped !== !!first.tapped
      || !!card.summoning_sick !== !!first.summoning_sick || card.power !== first.power
      || card.toughness !== first.toughness || card.counter_signature !== first.counter_signature
      || card.power_toughness !== first.power_toughness || card.damage !== first.damage || region(card) !== region(first))) cellGroups.delete(key);
  }
  const placedCards = cards.filter(card => !hosts.has(String(card.id)));
  // Only exposed cells consume tracks, regardless of pile size.
  const hidden = new Set([...cellGroups.values()].flatMap(group => group.slice(1)));
  const visibleCards = placedCards.filter(card => !hidden.has(card));
  const frontCount = visibleCards.filter(card => FRONT_REGIONS.has(region(card))).length;
  // Expand tracks before introducing another rank. Bound capacity so a token
  // army eventually scrolls instead of forcing a screen-wide microscopic row.
  const desiredColumns = Math.min(12, Math.max(frontCount, visibleCards.length - frontCount));
  const maxCols = singleRow ? Math.max(1, visibleCards.length, ...survivingColumns)
    : Math.max(1, columns, desiredColumns, ...survivingColumns);
  const occupied = new Set(), gridPositionById = new Map(), visualKeyById = new Map();
  const fanIndexById = new Map(), visualKeys = new Set();
  const oldByMember = new Map();
  for (const card of previous?.orderedCards || []) {
    for (const id of members(card)) oldByMember.set(id, card);
  }
  const group = card => singleRow ? 'main' : FRONT_REGIONS.has(region(card)) ? 'front' : 'back';
  const firstRow = card => singleRow ? 1 : (group(card) === 'front') === (side !== 'top') ? 1 : 2;
  const claim = (card, position) => {
    if (!position || occupied.has(cellKey(position))) return false;
    gridPositionById.set(String(card.id), { row: position.row, column: position.column, groupId: group(card), region: region(card) });
    occupied.add(cellKey(position));
    return true;
  };
  // Explicit user placement has precedence, but cannot put two objects in one cell.
  for (const card of cards) {
    if (hosts.has(String(card.id))) continue;
    const remembered = [...members(card).map(id => `stable:${id}`), `object:${card.id}`]
      .map(id => placementSlots?.get?.(id)).find(Boolean);
    if (remembered && remembered.row >= 1 && remembered.column >= 1 && remembered.column <= maxCols) claim(card, remembered);
  }
  // A tap can change both piles' representatives at once. Give a pile
  // that kept its tap state first claim on its old cell and React key,
  // regardless of which member now sorts first in the engine snapshot.
  const oldByObject = new Map();
  for (const old of previous?.orderedCards || []) {
    for (const id of battlefieldObjectIds(old)) oldByObject.set(id, old);
  }
  const candidates = [];
  for (const card of cards) {
    const overlap = new Map();
    for (const id of battlefieldObjectIds(card)) {
      const old = oldByObject.get(id);
      if (old) overlap.set(old, (overlap.get(old) || 0) + 1);
    }
    for (const [old, count] of overlap) {
      candidates.push({ card, old, count, unchanged: !!card.tapped === !!old.tapped });
    }
  }
  candidates.sort((a, b) => Number(b.unchanged) - Number(a.unchanged) || b.count - a.count);
  function retainCell(card, old) {
    const id = String(card.id);
    const position = previous.gridPositionById.get(String(old.id));
    if (!hosts.has(id) && !gridPositionById.has(id) && (position?.region ?? position?.groupId) === region(card)) {
      claim(card, position);
    }
  }
  for (const { card, old } of candidates) {
    const key = previous.visualKeyById.get(String(old.id));
    if (visualKeys.has(key) || visualKeyById.has(String(card.id))) continue;
    retainCell(card, old);
    visualKeyById.set(String(card.id), key);
    visualKeys.add(key);
  }
  for (const card of cards) {
    if (visualKeyById.has(String(card.id))) continue;
    // A blink remembers its position but must get a new visual identity.
    const old = members(card).map(id => oldByMember.get(id)).find(Boolean);
    if (old) retainCell(card, old);
    let key = card.__battlefield_layout_hold_key || `object:${card.id}`;
    while (visualKeys.has(key)) key += ':split';
    visualKeys.add(key);
    visualKeyById.set(String(card.id), key);
  }
  // Cards still without a cell join whoever now holds the cell they came
  // from, if that holder came from it too and belongs to the same region.
  const holderByCell = new Map();
  for (const card of cards) {
    const position = gridPositionById.get(String(card.id));
    if (position && !hosts.has(String(card.id))) holderByCell.set(cellKey(position), card);
  }
  for (const [key, group] of cellGroups) {
    const holder = holderByCell.get(key);
    if (!group.includes(holder)) continue;
    let fan = 0;
    for (const card of group) {
      const id = String(card.id);
      if (card === holder || gridPositionById.has(id) || region(card) !== region(holder)) continue;
      gridPositionById.set(id, { ...gridPositionById.get(String(holder.id)) });
      fanIndexById.set(id, ++fan);
    }
  }
  const leftToRight = Array.from({ length: maxCols }, (_, i) => i + 1);
  const columnOrder = {
    main: leftToRight,
    creatures: [...leftToRight].sort((a, b) => Math.abs(a - (maxCols + 1) / 2) - Math.abs(b - (maxCols + 1) / 2) || a - b),
    showcase: [...leftToRight].reverse(),
    lands: leftToRight,
    others: [...leftToRight].reverse(),
  };
  // The edge regions claim first so creatures spreading from the centre never
  // take the far-right showcase seat or the lands' left edge.
  const claimOrder = ['showcase', 'lands', 'others', 'creatures', 'main'];
  const pending = cards.filter(card => !hosts.has(String(card.id)) && !gridPositionById.has(String(card.id)))
    .map((card, index) => ({ card, index }))
    .sort((a, b) => claimOrder.indexOf(region(a.card)) - claimOrder.indexOf(region(b.card)) || a.index - b.index);
  for (const { card } of pending) {
    const columns = columnOrder[region(card)];
    let row = firstRow(card);
    while (!columns.some(column => claim(card, { row, column }))) row += singleRow ? 1 : 2;
  }
  const depths = new Map(), attachmentDepthById = new Map();
  for (const [id, host] of hosts) {
    const depth = (depths.get(host) || 0) + 1;
    depths.set(host, depth);
    attachmentDepthById.set(id, depth);
    gridPositionById.set(id, { ...gridPositionById.get(host) });
  }
  const rowCount = Math.max(singleRow ? 1 : 2, ...[...gridPositionById.values()].map(p => p.row));
  const clusterDepthById = new Map();
  for (const [id, host] of hosts) {
    clusterDepthById.set(id, depths.get(host) || 0);
    clusterDepthById.set(host, depths.get(host) || 0);
  }
  return { orderedCards: cards, gridPositionById, visualKeyById, maxCols, rowCount,
    attachmentDepthById, clusterDepthById, fanIndexById, maxAttachmentDepth: Math.max(0, ...depths.values()),
    signature: cards.map(card => `${visualKeyById.get(String(card.id))}@${cellKey(gridPositionById.get(String(card.id)))}`).join('|') };
}

/** Solve in CSS pixels. No rendered card dimensions are inputs. */
export function fitBattlefieldScene(layout, viewport, options = {}) {
  const { baseWidth = 124, baseHeight = 108, gap = 18, top = 0, bottom = 0,
    preferredWidth = Infinity, minWidth = BATTLEFIELD_MIN_WIDTH, singleRow = false, alignStart = false } = options;
  const width = Math.max(1, viewport.width - (options.leftInset || 0)), height = Math.max(1, viewport.height - top - bottom);
  const preferred = Math.min(preferredWidth, width * (options.preferredWidthFraction ?? Infinity));
  const cols = layout.maxCols, rows = layout.rowCount;
  // Gaps compress before cards become unreadable. At the floor the board scrolls.
  const fittedGap = Math.max(2, Math.min(gap, (width - cols * minWidth) / Math.max(1, cols - 1)));
  // Attachments and split-off copies fan inside the reserved padding, so an
  // Aura resolving or a pile splitting never rescales the whole field.
  const clusterWidth = baseWidth + (options.paddingX || 0) * 2;
  const clusterHeight = baseHeight + (options.paddingY || 0) * 2;
  const widthLimit = (width - (cols - 1) * fittedGap) / cols * baseWidth / clusterWidth;
  const heightLimit = (height - (rows - 1) * fittedGap) / rows * baseWidth / clusterHeight;
  const cardWidth = Math.max(Math.min(minWidth, width), Math.min(preferred, widthLimit, singleRow ? Infinity : heightLimit));
  // Ease down slightly as combat pairs spread out, even on height-limited fields.
  const density = Math.min(0.09, (layout.extraCombatCells || 0) * 0.015);
  const scale = Math.max(Math.min(minWidth, width), cardWidth * (1 - density)) / baseWidth;
  return geometryForScale(layout, viewport, { ...options, baseWidth, baseHeight, gap: fittedGap, top, bottom, alignStart }, scale);
}

export function geometryForScale(layout, viewport, options, scale) {
  const { baseWidth = 124, baseHeight = 108, gap = 18, top = 0, bottom = 0, alignStart = false } = options;
  const cardWidth = baseWidth * scale, cardHeight = baseHeight * scale;
  const paddingX = (options.paddingX || 0) * scale, paddingY = (options.paddingY || 0) * scale;
  const trackWidth = cardWidth + paddingX * 2;
  const trackHeight = cardHeight + paddingY * 2;
  const gridWidth = layout.maxCols * trackWidth + (layout.maxCols - 1) * gap;
  const inset = Math.max(0, options.leftInset || 0);
  const left = inset + (alignStart ? 0 : Math.max(0, (viewport.width - inset - gridWidth) / 2));
  const gridHeight = layout.rowCount * trackHeight + (layout.rowCount - 1) * gap;
  const originTop = options.anchorBottom ? Math.max(top, viewport.height - bottom - gridHeight) : top;
  const cells = new Map(), poses = new Map();
  const landOffsets = options.compactLands ? compactLandOffsets(layout.orderedCards, layout.gridPositionById) : new Map();
  // Match the unscaled compact tile and optional closed mana strip.
  const landHeight = Math.max(28, Math.min(baseWidth * .8, baseHeight * .76));
  const landWidth = landHeight * 1.2;
  const stripHeight = Math.max(4, Math.min(baseHeight * .0425, 6));
  for (let row = 1; row <= layout.rowCount; row++) for (let column = 1; column <= layout.maxCols; column++) {
    cells.set(`${row}:${column}`, { x: left + paddingX + (column - 1) * (trackWidth + gap), y: originTop + paddingY + (row - 1) * (trackHeight + gap), scale, width: cardWidth, height: cardHeight });
  }
  for (const card of layout.orderedCards) {
    const position = layout.gridPositionById.get(String(card.id));
    const cell = cells.get(cellKey(position)), depth = layout.attachmentDepthById?.get(String(card.id)) || 0;
    // A cluster may spill into the gap by about the padding again; deeper
    // stacks compress their step instead of widening every track.
    const cluster = Math.max(1, layout.clusterDepthById?.get(String(card.id)) || 0);
    const stepX = Math.min(ATTACHMENT_STEP_X, ((options.paddingX || 0) + 10) / cluster);
    const stepY = Math.min(ATTACHMENT_STEP_Y, ((options.paddingY || 0) + 6) / cluster);
    const fan = Math.min(MAX_FAN_STEPS, layout.fanIndexById?.get(String(card.id)) || 0);
    const land = options.compactLands && arenaPermanentKind(card) === 'land';
    // Hand snapshots omit intrinsic mana and subtypes. Textless basics
    // still acquire the strip on entry, unlike lands with only a fetch ability.
    const hasStrip = land && (permanentManaColors(card).length > 0
      || (card.intrinsic_mana == null && !card.abilities
        && /^(?:Snow-Covered )?(?:Plains|Island|Swamp|Mountain|Forest|Wastes)$/i.test(card.name)));
    const offset = landOffsets.get(String(card.id));
    const landX = (offset?.widthUnits || 0) * (baseWidth + (options.paddingX || 0) * 2 - landWidth) * scale
      + (offset?.gapUnits || 0) * (gap - 6) + (land ? (baseWidth - landWidth) * scale / 2 : 0);
    poses.set(layout.visualKeyById.get(String(card.id)), { ...cell,
      x: cell.x + (depth * stepX - fan * FAN_STEP) * scale + landX,
      y: cell.y + depth * stepY * scale, depth, fan,
      faceWidth: land ? landWidth : baseWidth,
      faceHeight: land ? landHeight + (hasStrip ? stripHeight : 0) : baseHeight,
      row: position.row, column: position.column, id: String(card.id) });
  }
  return { poses, cells, scale, cardWidth, cardHeight, gap,
    // Floating-point residue at an exact fit must not create a one-pixel
    // scroll range (and, on classic-scrollbar systems, another resize).
    width: gridWidth + inset > viewport.width + .01 ? gridWidth + inset : viewport.width,
    height: top + gridHeight + bottom > viewport.height + .01 ? top + gridHeight + bottom : viewport.height };
}

/** Retarget from the current displayed pose, never the previous destination. */
export function advanceBattlefieldPose(current, target, elapsed, reduced = false) {
  if (!current || reduced) return { ...target };
  const alpha = 1 - Math.exp(-Math.min(64, Math.max(0, elapsed)) / 65);
  const next = { ...target };
  for (const key of ['x', 'y', 'scale']) next[key] = Math.abs(target[key] - current[key]) < (key === 'scale' ? .0005 : .1)
    ? target[key] : current[key] + (target[key] - current[key]) * alpha;
  return next;
}

export function battlefieldSceneCellAtPoint(geometry, x, y) {
  for (const [key, cell] of geometry?.cells || []) {
    if (x >= cell.x && x <= cell.x + cell.width && y >= cell.y && y <= cell.y + cell.height) {
      const [row, column] = key.split(':').map(Number);
      return { row, column };
    }
  }
  return null;
}

/** Outline the visible compact face, including its characteristic-specific inset. */
export function battlefieldPlacementOutline(pose, card, compact = false) {
  const scale = pose.scale;
  let x = pose.x, y = pose.y;
  let width = (pose.faceWidth == null ? pose.width : pose.faceWidth * scale);
  let height = (pose.faceHeight == null ? pose.height : pose.faceHeight * scale);
  let borderRadius = '0px';
  if (compact) {
    const kind = arenaPermanentKind(card);
    const insetX = kind === 'planeswalker' ? width * .17 : 2 * scale;
    const insetY = kind === 'battle' ? height * .15 : 2 * scale;
    x += insetX; y += insetY; width -= insetX * 2; height -= insetY * 2;
    borderRadius = card?.is_token || card?.token ? `48% 48% ${4 * scale}px ${4 * scale}px`
      : kind === 'planeswalker' ? `${13 * scale}px ${13 * scale}px ${3 * scale}px ${3 * scale}px`
      : `${(kind === 'land' ? 2 : 4) * scale}px`;
  }
  return { x, y, width, height, borderRadius };
}
