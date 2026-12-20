import test from "node:test";
import assert from "node:assert/strict";

import { allocateBattlefieldScene } from "../src/lib/battlefield-scene-layout.js";
import { activeStackTargetKey, combatStackByCardId, combatStacksFromLayout } from "../src/lib/combat-stacks.js";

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

test("the stepper edits the picked target, else one with copies, else the first", () => {
  const targets = [{ key: "a", count: 0 }, { key: "b", count: 2 }];
  assert.equal(activeStackTargetKey(targets, "a"), "a");
  assert.equal(activeStackTargetKey(targets, "gone"), "b");
  assert.equal(activeStackTargetKey([{ key: "a", count: 0 }, { key: "b", count: 0 }], null), "a");
  assert.equal(activeStackTargetKey([], "a"), null);
});
