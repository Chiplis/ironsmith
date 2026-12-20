import test from 'node:test';
import assert from 'node:assert/strict';
import { buildGameRecord, recordFinishedGame, readGameRecordConsent, storeGameRecordConsent } from '../src/lib/game-records.js';

const memory = () => { const m = new Map(); return { getItem: k => m.get(k) ?? null, setItem: (k, v) => m.set(k, String(v)) }; };
const entry = (seq, method, args = [{}]) => ({ seq, method, runtimeBranch: null, args, after: `fp${seq}`, argsOmitted: false, error: null });
const journal = (entries, extra = {}) => ({ version: 2, policy: 'full', overflowed: false, entries, ...extra });
const seats = { 0: 'human', 1: 'ai:guide-long' };
const match = () => [entry(1, 'reset'), entry(2, 'startMatch', [{ seed: 9 }]), entry(3, 'enableDuelAi', [1, 'guide-long']), entry(4, 'dispatch', [{ kind: 'pass' }])];

test('a finished local match becomes a record from its last startMatch', () => {
  const { record, skip } = buildGameRecord(journal(match()), { seats, gameOver: { winner: 0 } });
  assert.equal(skip, undefined);
  assert.deepEqual(record.entries.map(e => e.method), ['startMatch', 'enableDuelAi', 'dispatch']);
  assert.equal(record.entries[0].args[0].seed, 9);
  assert.equal(record.entries[2].after, 'fp4');
  assert.deepEqual(record.seats, seats);
  assert.deepEqual(record.result, { winner: 0 });
  assert.deepEqual(record.unvettedMethods, []);
});

test('redacted, overflowing, edited, puzzle and AI-only games are not recorded', () => {
  const cases = [
    [journal(match(), { policy: 'redacted' }), seats, 'journal is redacted'],
    [journal(match(), { overflowed: true }), seats, 'journal overflowed'],
    [journal([entry(1, 'resetEmpty'), entry(2, 'addCardsToZones')]), seats, 'not a match'],
    [journal([...match(), entry(5, 'addCardToZone')]), seats, 'board edited during play'],
    [journal([...match(), { ...entry(5, 'dispatch'), argsOmitted: true }]), seats, 'incomplete journal'],
    [journal(match()), { 0: 'ai:guide-long', 1: 'auto-pass' }, 'no human seat'],
  ];
  for (const [j, s, reason] of cases) assert.equal(buildGameRecord(j, { seats: s }).skip, reason);
});

test('nothing is saved or uploaded without consent', async () => {
  const storage = memory();
  let posted = 0;
  const fetchImpl = async () => { posted += 1; };
  assert.equal(readGameRecordConsent(storage), false);
  const out = await recordFinishedGame({ seats, gameOver: {}, journal: journal(match()), storage, endpoint: 'https://example.test/records', fetchImpl });
  assert.deepEqual(out, { skip: 'no consent' });
  assert.equal(posted, 0);
  storeGameRecordConsent(true, storage);
  assert.equal(readGameRecordConsent(storage), true);
});
