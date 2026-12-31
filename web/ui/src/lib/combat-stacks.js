import { allocateBattlefieldScene, battlefieldObjectIds } from './battlefield-scene-layout.js';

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

// Selecting a partially selected pile completes it. A second click clears
// only this pile, keeping selections from other piles intact.
export function toggleCombatSelection(selected, ids) {
  const current = new Set(selected);
  const remove = ids.every(id => current.has(id));
  for (const id of ids) {
    if (remove) current.delete(id);
    else current.add(id);
  }
  return [...current];
}

// Prefer top-to-top pairs. If a restricted blocker needs an occupied attacker,
// try moving its current blocker to another legal attacker first.
export function planBlocks(blockers, attackers, legal, distribute) {
  if (!distribute) {
    return blockers.filter(id => legal[id]?.has(attackers[0]))
      .map(blocker => ({ blocker, blocking: attackers[0] }));
  }
  const pairs = new Map();
  function place(id, visited) {
    const available = attacker => !visited.has(attacker) && legal[id]?.has(attacker);
    for (const attacker of attackers) {
      if (available(attacker) && !pairs.has(attacker)) {
        pairs.set(attacker, id);
        return true;
      }
    }
    for (const attacker of attackers) {
      if (!available(attacker)) continue;
      visited.add(attacker);
      if (place(pairs.get(attacker), visited)) {
        pairs.set(attacker, id);
        return true;
      }
    }
    return false;
  }
  for (const id of blockers) {
    if (pairs.size === attackers.length) break;
    place(id, new Set());
  }
  return Array.from(pairs, ([blocking, blocker]) => ({ blocker, blocking }));
}

// Project draft combat assignments from the retained layout every time. Undo therefore
// restores the original pile even after its top card has moved away.
export function combatLayout(base, mode, options) {
  const separateIds = new Set(mode.mode === "attackers"
    ? mode.declarations.map(d => d.creature)
    : mode.declarations.flatMap(d => [d.blocker, d.blocking]));
  const inCombat = id => mode.candidates.has(Number(id)) || mode.attackers?.has(Number(id));
  return splitPileLayout(base, inCombat, separateIds, options);
}

// Use the same projection for selecting objects and targets. Never store
// temporary choices in the retained layout, so undo can reconstruct the pile.
export function splitPileLayout(base, eligible, separateIds, options) {
  if (!base.orderedCards.some(card => battlefieldObjectIds(card).some(eligible))) return base;
  const cards = base.orderedCards.flatMap(card => {
    const ids = battlefieldObjectIds(card);
    if (ids.length < 2 || !ids.some(eligible)) return [card];
    return ids.map((id, i) => ({
      ...card, id: Number(id), stable_id: card.member_stable_ids?.[i] ?? Number(id),
      member_ids: [Number(id)], member_stable_ids: [card.member_stable_ids?.[i] ?? Number(id)], count: 1,
    }));
  });
  // Give the remaining pile first claim on its old cell.
  cards.sort((a, b) => Number(separateIds.has(Number(a.id))) - Number(separateIds.has(Number(b.id))));
  const layout = allocateBattlefieldScene(cards, base, { ...options, separateIds });
  const cells = scene => new Set([...scene.gridPositionById.values()].map(cellKey)).size;
  layout.extraCombatCells = Math.max(0, cells(layout) - cells(base));
  return layout;
}
