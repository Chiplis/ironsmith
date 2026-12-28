import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { forfeitClaimRank } from '../src/hooks/peer-lobby/shared.js';

const seats = (...connected) => connected.map((value, index) => ({ index, connected: value }));

test('exactly one remaining seat claims a forfeit first', () => {
  const players = seats(true, true, true, false);
  const ranks = [0, 1, 2].map(claimant => forfeitClaimRank({ players, target: 3, claimant }));
  assert.deepEqual(ranks, [0, 1, 2]);
});

test('disconnected, forfeited and accused seats never hold up the queue', () => {
  assert.equal(forfeitClaimRank({ players: seats(false, true, true), target: 1, claimant: 2 }), 0);
  assert.equal(forfeitClaimRank({ players: seats(true, true, true), forfeited: new Set([0]), target: 1, claimant: 2 }), 0);
});

test('a forfeit is never judged by whose decision it is', () => {
  for (const [file, check] of [['usePeerLobby.js', 'expectedActorBeforeApply !== null'], ['peer-lobby/validation.js', 'expectedActorBeforeApply !== null']]) {
    const source = readFileSync(new URL(`../src/hooks/${file}`, import.meta.url), 'utf8');
    assert.match(source.slice(0, source.indexOf(check)).slice(-220), /!isForfeitCommand\(/);
  }
});
