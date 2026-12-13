import test from 'node:test';
import assert from 'node:assert/strict';
import { allocateBattlefieldScene } from '../src/lib/battlefield-scene-layout.js';
import { pileTransfers } from '../src/components/board/scene/pile-motion.js';
import { advanceTilt } from '../src/lib/motion/held-card.js';

const pile = (tapped, ...ids) => ({
  id: ids[0], name: 'Forest', lane: 'lands', tapped, count: ids.length,
  member_ids: ids, member_stable_ids: ids,
});
const key = (layout, id) => layout.visualKeyById.get(String(id));
const cell = (layout, id) => layout.gridPositionById.get(String(id));

test('the first land peels off without moving the remaining copies or stealing their key', () => {
  const start = allocateBattlefieldScene([pile(false, 1, 2, 3)]);
  for (const reversed of [false, true]) {
    const cards = [pile(true, 1), pile(false, 2, 3)];
    const split = allocateBattlefieldScene(reversed ? cards.reverse() : cards, start);
    const standing = key(start, 1), tapped = key(split, 1);
    assert.equal(key(split, 2), standing);
    assert.deepEqual(cell(split, 2), cell(start, 1));
    assert.notEqual(standing, tapped);
    assert.deepEqual(pileTransfers(start, split), [{ from: standing, to: tapped, tapping: true }]);

    const next = allocateBattlefieldScene([pile(true, 1, 2), pile(false, 3)], split);
    assert.equal(key(next, 3), standing);
    assert.equal(key(next, 1), tapped);
    assert.deepEqual(pileTransfers(split, next), [{ from: standing, to: tapped, tapping: true }]);

    const all = allocateBattlefieldScene([pile(true, 1, 2, 3)], next);
    assert.equal(key(all, 1), tapped);
    assert.deepEqual(pileTransfers(next, all), [{ from: standing, to: tapped, tapping: true }]);
    const undo = allocateBattlefieldScene([pile(false, 1), pile(true, 2, 3)], all);
    assert.equal(key(undo, 2), tapped);
    assert.deepEqual(pileTransfers(all, undo), [{ from: tapped, to: key(undo, 1), tapping: false }]);
  }
});

test('whole pile rotations, blinks and unrelated copies do not trigger a transfer', () => {
  const start = allocateBattlefieldScene([pile(false, 1, 2)]);
  const rotated = allocateBattlefieldScene([pile(true, 1, 2)], start);
  assert.deepEqual(pileTransfers(start, rotated), []);
  const blink = allocateBattlefieldScene([pile(false, 8), { ...pile(false, 9), member_stable_ids: [1] }], rotated);
  assert.deepEqual(pileTransfers(rotated, blink), []);
});

test('held card settles consistently at different frame rates, including after a pause', () => {
  const initial = { offset: -76, speed: 120 };
  const step = advanceTilt(initial, .1);
  let smooth = initial;
  for (let i = 0; i < 12; i++) smooth = advanceTilt(smooth, 1 / 120);
  assert.ok(Math.abs(smooth.offset - step.offset) < 1e-8);
  assert.ok(step.offset > initial.offset && step.offset < 0);
  assert.ok(Math.abs(advanceTilt(initial, .4).offset) < .02);
  assert.equal(Math.abs(advanceTilt(initial, 60).offset), 0);
});
