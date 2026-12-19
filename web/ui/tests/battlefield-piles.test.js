import test from "node:test";
import assert from "node:assert/strict";

import {
  battlefieldPileFor, clearBattlefieldPiles, groupRowsByPile, pileChoice, publishBattlefieldPiles,
} from "../src/lib/battlefield-piles.js";

const all = () => true;

test("a pile click chooses the next copy that is not chosen yet", () => {
  assert.deepEqual(pileChoice([3, 4, 5], { eligible: all, chosen: (id) => id === 3 }), { add: 4 });
});

test("ineligible copies are skipped, and a full selection clears the pile's picks", () => {
  assert.deepEqual(pileChoice([3, 4, 5], { eligible: (id) => id !== 4, chosen: (id) => id === 3 }), { add: 5 });
  assert.deepEqual(
    pileChoice([3, 4, 5], { eligible: all, chosen: (id) => id !== 5, canAdd: () => false }),
    { clear: [3, 4] },
  );
  assert.equal(pileChoice([3, 4], { eligible: all, chosen: () => false, canAdd: () => false }), null);
});

test("rows naming copies of one pile collapse into one row; lone rows stay", () => {
  publishBattlefieldPiles("row-a", [{ holderId: 3, ids: [3, 4], cardIds: ["3", "4"] }]);
  try {
    assert.deepEqual(battlefieldPileFor(4).ids, [3, 4]);
    const rows = [{ object: 3 }, { object: 9 }, { object: 4 }];
    const groups = groupRowsByPile(rows, (row) => row.object);
    assert.equal(groups.length, 2);
    assert.deepEqual(groups[0].items.map((row) => row.object), [3, 4]);
    assert.ok(groups[0].pile);
    assert.equal(groups[1].pile, null);
    // A pile with only one listed copy is an ordinary row.
    assert.equal(groupRowsByPile([{ object: 3 }], (row) => row.object)[0].pile, null);
  } finally {
    clearBattlefieldPiles("row-a");
  }
  assert.equal(battlefieldPileFor(4), null);
});
