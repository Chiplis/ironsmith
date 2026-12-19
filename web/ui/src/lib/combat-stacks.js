import { battlefieldObjectIds } from './battlefield-scene-layout.js';

const cellKey = (position) => `${position.row}:${position.column}`;

/**
 * Piles of interchangeable combat candidates on one battlefield.
 *
 * Declaring attackers or blockers splits every candidate out of its engine
 * group, and the scene allocator fans the split copies back into the cell
 * they came from. Such a fanned cell is one visual stack: only its top card
 * can be reached, so the combat UI counts copies instead of picking them.
 *
 * Returns one entry per stack with two or more candidates:
 *   { holderId, ids: candidate object ids (top card first), cardIds }
 */
export function combatStacksFromLayout(layout, candidates) {
  if (!candidates?.size) return [];
  return fannedPilesFromLayout(layout)
    .map((pile) => ({ ...pile, ids: pile.ids.filter((id) => candidates.has(id)) }))
    .filter((pile) => pile.ids.length >= 2);
}

/**
 * Every fanned cell of same-named copies, whatever split it: the object ids
 * (top card first), the rendered card ids, and the top card's id.
 */
export function fannedPilesFromLayout(layout) {
  if (!layout?.fanIndexById?.size) return [];
  const byCell = new Map();
  for (const card of layout.orderedCards || []) {
    const id = String(card.id);
    if (layout.attachmentDepthById?.has(id)) continue;
    const position = layout.gridPositionById?.get(id);
    if (!position) continue;
    const key = cellKey(position);
    if (!byCell.has(key)) byCell.set(key, []);
    byCell.get(key).push(card);
  }
  const fanIndex = (card) => layout.fanIndexById.get(String(card.id)) || 0;
  const piles = [];
  for (const cards of byCell.values()) {
    if (cards.length < 2 || !cards.some((card) => fanIndex(card) > 0)) continue;
    const ordered = [...cards].sort((left, right) => fanIndex(left) - fanIndex(right));
    const holder = ordered[0];
    const same = ordered.filter((card) => card.name === holder.name);
    const ids = same.flatMap(battlefieldObjectIds).map(Number);
    if (ids.length < 2) continue;
    piles.push({ holderId: Number(holder.id), ids, cardIds: same.map((card) => String(card.id)) });
  }
  return piles;
}

/** Map each rendered card id in a stack to that stack. */
export function combatStackByCardId(stacks) {
  const map = new Map();
  for (const stack of stacks) {
    for (const id of stack.cardIds) map.set(id, stack);
  }
  return map;
}

/**
 * The target a stack's stepper edits: the one picked last, else the first
 * target that already has copies, else the first legal target.
 */
export function activeStackTargetKey(targets, preferredKey) {
  if (!targets?.length) return null;
  if (preferredKey != null && targets.some((target) => target.key === preferredKey)) return preferredKey;
  return (targets.find((target) => target.count > 0) || targets[0]).key;
}
