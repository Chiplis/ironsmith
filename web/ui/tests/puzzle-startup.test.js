import assert from 'node:assert/strict';
import test from 'node:test';
import { applyPuzzleToGame } from '../src/lib/puzzles.js';

for (const life of [20, 13]) {
  test(`stage the starting board before life edits (20 / ${life})`, async () => {
    const calls = [];
    // Older browser engines advance to the first decision on setLife.
    const game = {
      resetEmpty(names, initial) { calls.push(['reset', names, initial]); },
      stagePuzzleCardsToZones(batch) { calls.push(['stage', batch.map(c => c.cardName)]); },
      setLife(seat, value) { calls.push(['life', seat, value]); },
      uiState() { calls.push(['read']); return { decision: { kind: 'priority' } }; },
      finishPuzzleSetup() { calls.push(['finish']); },
    };
    await applyPuzzleToGame(game, { players: [
      { name: 'A', life: 20, zones: { hand: ['Forest'] } },
      { name: 'B', life, zones: { battlefield: ['Island'] } },
    ] });
    assert.deepEqual(calls, [
      ['reset', ['A', 'B'], 20],
      ['stage', ['Forest', 'Island']],
      ...(life === 20 ? [['finish']] : [['life', 1, life], ['read']]),
    ]);
  });
}
