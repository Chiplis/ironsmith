import { useSyncExternalStore } from 'react';

/**
 * Fanned piles of interchangeable permanents, as each battlefield row lays
 * them out. A decision that splits a pile (legal targets, selectable objects,
 * combat candidates) leaves the copies stacked in one cell where only the top
 * card can be reached, so decisions choose "the next copy" of a pile instead
 * of a specific card.
 */
const rows = new Map();
const listeners = new Set();
let version = 0;
let pileByObject = new Map();

function rebuild() {
  pileByObject = new Map();
  for (const piles of rows.values()) {
    for (const pile of piles) {
      for (const id of pile.ids) pileByObject.set(String(id), pile);
    }
  }
  version += 1;
  for (const listener of listeners) listener();
}

const sameIds = (left, right) => left.length === right.length && left.every((id, index) => String(id) === String(right[index]));

export function publishBattlefieldPiles(rowKey, piles) {
  const previous = rows.get(rowKey) || [];
  const next = piles || [];
  if (previous.length === next.length && previous.every((pile, index) => sameIds(pile.ids, next[index].ids))) return;
  if (next.length) rows.set(rowKey, next);
  else rows.delete(rowKey);
  rebuild();
}

export function clearBattlefieldPiles(rowKey) {
  if (!rows.has(rowKey)) return;
  rows.delete(rowKey);
  rebuild();
}

/** The pile an object sits in, or null when it is on its own. */
export function battlefieldPileFor(objectId) {
  return objectId == null ? null : pileByObject.get(String(objectId)) || null;
}

const subscribe = (listener) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

/** Re-render when any row's piles change; returns the lookup. */
export function useBattlefieldPiles() {
  useSyncExternalStore(subscribe, () => version, () => version);
  return battlefieldPileFor;
}

/**
 * What a click on a pile means: choose the next eligible copy that is not yet
 * chosen while there is room for it, otherwise clear the pile's chosen copies.
 *   pileIds   - the pile's object ids, top card first
 *   eligible  - id => whether this decision can choose that copy
 *   chosen    - id => whether it is already chosen
 *   canAdd    - id => whether one more choice of that copy fits
 * Returns { add: id }, { clear: ids } or null.
 */
export function pileChoice(pileIds, { eligible, chosen, canAdd = () => true }) {
  const copies = (pileIds || []).filter((id) => eligible(id));
  const open = copies.find((id) => !chosen(id) && canAdd(id));
  if (open != null) return { add: open };
  const picked = copies.filter((id) => chosen(id));
  return picked.length ? { clear: picked } : null;
}

/** Collapse rows naming copies of one pile into a single row per pile. */
export function groupRowsByPile(items, objectIdOf, pileFor = battlefieldPileFor) {
  const groups = [];
  const byPile = new Map();
  for (const item of items) {
    const objectId = objectIdOf(item);
    const pile = objectId != null ? pileFor(objectId) : null;
    if (!pile) {
      groups.push({ items: [item], pile: null });
      continue;
    }
    let group = byPile.get(pile);
    if (!group) {
      group = { items: [], pile };
      byPile.set(pile, group);
      groups.push(group);
    }
    group.items.push(item);
  }
  return groups.map((group) => (group.items.length > 1 ? group : { items: group.items, pile: null }));
}

// The targets picked so far in the open targets decision. Card surfaces only
// see select_objects choices through ObjectSelectionContext; pile badges need
// target picks too.
let chosenTargets = Object.freeze([]);
const chosenListeners = new Set();
export function publishChosenTargetIds(ids) {
  const next = Object.freeze((ids || []).map(String));
  if (sameIds(next, chosenTargets)) return;
  chosenTargets = next;
  for (const listener of chosenListeners) listener();
}
const subscribeChosen = (listener) => {
  chosenListeners.add(listener);
  return () => chosenListeners.delete(listener);
};
export function useChosenTargetIds() {
  return useSyncExternalStore(subscribeChosen, () => chosenTargets, () => chosenTargets);
}
