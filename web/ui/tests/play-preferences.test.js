import test from 'node:test';
import assert from 'node:assert/strict';
import { createPriorityPolicy } from '../src/lib/priority-policy.js';
import { SEAT_AI_OPTIONS, readAiSeat, readGoldfishSeats, readSeatAi, storeAiSeat, storeGoldfishSeats, storeSeatAi } from '../src/lib/play-preferences.js';
import { seatControlMode } from '../src/lib/hotseat-follow.js';
const memory = () => {
 const values = new Map();
 return { getItem: key => values.get(key) ?? null, setItem: (key, value) => values.set(key, value) };
};
const state = { perspective: 0, turn_number: 1 };
test('Countdown is the fresh default and chosen modes survive policy recreation and game resets', () => {
 const storage = memory();
 let policy = createPriorityPolicy({ storage });
 assert.equal(policy.status(state).stackMode, 'countdown');
 for (const mode of ['countdown', 'pass', 'hold']) {
  policy.setStackMode(mode, state);
  policy = createPriorityPolicy({ storage });
  assert.equal(policy.status(state).stackMode, mode);
  policy.reset();
  assert.equal(policy.status(state).stackMode, mode);
 }
 policy.setStackMode('pass', state);
 assert.equal(policy.status({ ...state, perspective: 1 }).stackMode, 'countdown');
});
test('goldfish seat toggles, including all off, survive a new session', () => {
 const storage = memory();
 assert.deepEqual([...readGoldfishSeats(storage)], [1]);
 for (const seats of [[], [1, 2], [2]]) {
  storeGoldfishSeats(new Set(seats), storage);
  assert.deepEqual([...readGoldfishSeats(storage)], seats);
 }
});
test('invalid or unavailable storage preserves defaults and usable controls', () => {
 for (const storage of [null, {getItem:()=>'{broken',setItem:()=>{throw Error('blocked');}},
  {getItem:()=>'{"0":"unknown"}',setItem:()=>{throw Error('blocked');}}]) {
  const policy = createPriorityPolicy({storage});
  assert.equal(policy.status(state).stackMode, 'countdown');
  policy.setStackMode('hold', state);
  assert.equal(policy.status(state).stackMode, 'hold');
  assert.deepEqual([...readGoldfishSeats(storage)], [1]);
  assert.doesNotThrow(()=>storeGoldfishSeats(new Set(), storage));
 }
});

test('Basilisk is the default opponent and saved seat choices are respected', () => {
 const storage = memory();
 assert.equal(readAiSeat(storage), 1);
 assert.equal(readSeatAi(storage), 'basilisk');
 assert.equal(readSeatAi(null), 'basilisk');
 assert.deepEqual(SEAT_AI_OPTIONS[0], { value: 'basilisk', label: 'Basilisk' });
 storeSeatAi('guide-long', storage);
 assert.equal(readSeatAi(storage), 'guide-long');
 storeSeatAi('basilisk', storage);
 assert.equal(readSeatAi(storage), 'basilisk');
 storeSeatAi('ace', storage);
 assert.equal(readSeatAi(storage), 'ace');
 storeSeatAi('forge', storage);
 assert.equal(readSeatAi(storage), 'forge');
 storeSeatAi('unknown', storage);
 assert.equal(readSeatAi(storage), 'basilisk');
 storeAiSeat(null, storage);
 assert.equal(readAiSeat(storage), null);
 storeAiSeat(0, storage);
 assert.equal(readAiSeat(storage), 0);
});

test('seat control mode reads the AI seat before the goldfish seats', () => {
 const automated = new Set([1]);
 assert.equal(seatControlMode({ duel_ai_seat: 1 }, automated, 1), 'ai');
 assert.equal(seatControlMode({ duel_ai_seat: null }, automated, 1), 'off');
 assert.equal(seatControlMode({ duel_ai_seat: 1 }, automated, 0), 'on');
});
