import test from "node:test";
import assert from "node:assert/strict";

import { allocateBattlefieldScene } from "../src/lib/battlefield-scene-layout.js";
import { combatLayout, planBlocks, toggleCombatSelection, combatStackByCardId, combatStacksFromLayout } from "../src/lib/combat-stacks.js";

const bear = (id, extra = {}) => ({ id, stable_id: 100 + id, name: "Grizzly Bears", lane: "creature", card_types: ["Creature"], ...extra });
const pile = { id: 3, stable_id: 103, name: "Grizzly Bears", lane: "creature", card_types: ["Creature"], count: 4,
  member_ids: [3, 4, 5, 6], member_stable_ids: [103, 104, 105, 106] };

// The engine splits combat candidates out of their pile; the allocator fans
// the split copies back into the pile's cell.
function splitAfterPile(cards) {
  const before = allocateBattlefieldScene([pile], null, { columns: 6 });
  return allocateBattlefieldScene(cards, before, { columns: 6 });
}

test("a fanned pile of candidates is one combat stack, top card first", () => {
  const layout = splitAfterPile([bear(3), bear(4), bear(5), bear(6)]);
  const stacks = combatStacksFromLayout(layout, new Set([3, 4, 5, 6]));
  assert.equal(stacks.length, 1);
  assert.equal(stacks[0].holderId, 3);
  assert.deepEqual([...stacks[0].ids].sort(), [3, 4, 5, 6]);
  assert.equal(combatStackByCardId(stacks).get("5"), stacks[0]);
});

test("copies that cannot attack are not counted, and one candidate is no stack", () => {
  const layout = splitAfterPile([bear(3), bear(4), bear(5), bear(6)]);
  assert.deepEqual(combatStacksFromLayout(layout, new Set([3, 4]))[0].ids.sort(), [3, 4]);
  assert.deepEqual(combatStacksFromLayout(layout, new Set([3])), []);
});

test("cards laid out in their own cells are not stacked", () => {
  const layout = allocateBattlefieldScene([bear(3), bear(4)], null, { columns: 6 });
  assert.deepEqual(combatStacksFromLayout(layout, new Set([3, 4])), []);
});

test("selecting a pile completes partial selections and preserves other piles", () => {
  assert.deepEqual(toggleCombatSelection([9, 3], [3, 4]), [9, 3, 4]);
  assert.deepEqual(toggleCombatSelection([9, 3, 4], [3, 4]), [9]);
});

test("attacking copies leave the remaining pile and rejoin on undo", () => {
  const base = allocateBattlefieldScene([pile], null);
  const mode = { mode: "attackers", candidates: new Set([3, 4, 5, 6]), declarations: [{ creature: 3 }] };
  const draft = combatLayout(base, mode);
  assert.equal(draft.extraCombatCells, 1);
  assert.deepEqual(combatStacksFromLayout(draft, mode.candidates)[0].ids, [4, 5, 6]);
  const restored = combatLayout(base, { ...mode, declarations: [] });
  assert.deepEqual(combatStacksFromLayout(restored, mode.candidates)[0].ids, [3, 4, 5, 6]);
});

test("one-to-one assignment reserves legal matches and leaves excess blockers free", () => {
  const legal = { 1: new Set([7, 8]), 2: new Set([7]), 3: new Set([8]) };
  assert.deepEqual(planBlocks([1, 2, 3], [7, 8], legal, true), [
    { blocker: 2, blocking: 7 }, { blocker: 1, blocking: 8 },
  ]);
  assert.deepEqual(planBlocks([1, 2, 3], [7], legal, false), [
    { blocker: 1, blocking: 7 }, { blocker: 2, blocking: 7 },
  ]);
});

test("draft blocks separate both sides, leave unassigned copies together and undo cleanly", () => {
  const base = splitAfterPile([bear(3), bear(4), bear(5), bear(6)]);
  const mode = { candidates: new Set([3, 4, 5, 6]), attackers: new Set([7]),
    declarations: [{ blocker: 3, blocking: 7 }, { blocker: 4, blocking: 7 }] };
  const draft = combatLayout(base, mode);
  assert.equal(draft.extraCombatCells, 2);
  assert.deepEqual(combatStacksFromLayout(draft, mode.candidates)[0].ids, [5, 6]);
  const restored = combatLayout(base, { ...mode, declarations: [] });
  assert.equal(restored.extraCombatCells, 0);
  assert.deepEqual(combatStacksFromLayout(restored, mode.candidates)[0].ids, [3, 4, 5, 6]);
});
