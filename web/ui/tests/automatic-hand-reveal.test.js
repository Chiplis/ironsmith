import test from 'node:test';
import assert from 'node:assert/strict';
import { automaticHandRevealCommand, verifiedConsultPeekCommand, verifiedConsultRevealCommand } from '../src/lib/automatic-hand-reveal.js';

function fixture() {
  return { perspective: 1, decision: { kind: 'select_objects', player: 1,
    automatic_public_reveal: true, reveal_policy: 'public', min: 7, max: 7,
    candidates: Array.from({ length: 7 }, (_, i) => ({ id: i + 10, legal: true })) } };
}
test('a forced seven-card reveal submits the entire set in one ordinary command', () => {
  assert.deepEqual(automaticHandRevealCommand(fixture()), {
    type: 'select_objects', object_ids: [10, 11, 12, 13, 14, 15, 16],
  });
});
test('other seats, optional reveals, actual selections, and invalid sets stay manual', () => {
  for (const change of [
    s => { s.perspective = 0; },
    s => { s.perspective = null; },
    s => { s.decision.automatic_public_reveal = false; },
    s => { s.decision.min = 0; },
    s => { s.decision.max = 1; },
    s => { s.decision.allow_partial_completion = true; },
    s => { s.decision.reveal_policy = 'none'; },
    s => { s.decision.candidates[0].legal = false; },
    s => { s.decision.candidates[0].reveal_policy = 'none'; },
    s => { s.decision.candidates[0].id = 11; },
  ]) {
    const state = fixture(); change(state);
    assert.equal(automaticHandRevealCommand(state), null);
  }
});

function consultFixture() {
  return { perspective: 0,
    verified_consult: { step: 'reveal_prefix', suggested_count: 3, peeked: true },
    decision: { kind: 'select_objects', player: 0, automatic_public_reveal: false,
      reveal_policy: 'public', min: 1, max: 6,
      candidates: Array.from({ length: 6 }, (_, i) => ({ id: i + 20, legal: true })) } };
}
test('a batched consultation submits the suggested run from the top', () => {
  assert.deepEqual(verifiedConsultRevealCommand(consultFixture()), {
    type: 'select_objects', object_ids: [20, 21, 22],
  });
});
test('a consultation stays manual for other seats and malformed suggestions', () => {
  for (const change of [
    s => { s.perspective = 1; },
    s => { s.verified_consult = null; },
    s => { s.verified_consult.step = 'peek_offer'; },
    s => { s.verified_consult.suggested_count = 0; },
    s => { s.verified_consult.suggested_count = 7; },
    s => { s.decision.max = 2; },
    s => { s.decision.reveal_policy = 'none'; },
    s => { s.decision.candidates[1].id = 20; },
  ]) {
    const state = consultFixture(); change(state);
    assert.equal(verifiedConsultRevealCommand(state), null);
  }
});

test('the library owner accepts a consultation peek without a prompt', () => {
  const peek = () => ({ perspective: 0, verified_consult: { step: 'peek_offer', cards: 47 },
    decision: { kind: 'select_options', player: 0, options: [
      { index: 1, description: 'Yes', legal: true }, { index: 0, description: 'No', legal: true }] } });
  assert.deepEqual(verifiedConsultPeekCommand(peek()), { type: 'select_options', option_indices: [1] });
  const opponent = peek(); opponent.perspective = 1;
  assert.equal(verifiedConsultPeekCommand(opponent), null);
  const other = peek(); other.verified_consult = null;
  assert.equal(verifiedConsultPeekCommand(other), null);
});
