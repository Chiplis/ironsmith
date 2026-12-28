import test from 'node:test';
import assert from 'node:assert/strict';
import { handCardPriorityActions, handPriorityAction } from '../src/lib/hand-priority-action.js';
const state = {
  perspective: 0, players: [{ id: 0, hand_cards: [{ id: 7, name: 'Cycling spell' }] }],
  decision: { kind: 'priority', player: 0, analysis_complete: false, actions: [
    { kind: 'cast_spell', object_id: 7, payment_proven: false },
    { kind: 'activate_ability', object_id: 7, payment_proven: false },
    { kind: 'activate_ability', object_id: 99, payment_proven: true },
  ] },
};
test('pending payment keeps both options; completed analysis keeps only payable actions', () => {
  assert.equal(handPriorityAction(state, true, 7).label, 'Play/Activate');
  for (const [play, activate, expected] of [[true, false, 'Play'], [false, true, 'Activate'], [true, true, 'Play/Activate'], [false, false, 'No available action']]) {
    const next = structuredClone(state);
    next.decision.analysis_complete = true;
    next.decision.actions[0].payment_proven = play;
    next.decision.actions[1].payment_proven = activate;
    const result = handPriorityAction(next, true, 7);
    assert.equal(result.label, expected);
    assert.equal(result.actions.length, Number(play) + Number(activate));
  }
});
test('the hand action requires local priority and a selected card actually in hand', () => {
  assert.equal(handPriorityAction(state, false, 7).active, false);
  assert.equal(handPriorityAction(state, true, 99).label, 'Select a hand card');
  assert.equal(handPriorityAction({ ...state, decision: { ...state.decision, player: 1 } }, true, 7).active, false);
  const pregame = { ...state, decision: { ...state.decision, actions: [{ kind: 'pass_priority', label: 'Keep hand' }] } };
  assert.equal(handPriorityAction(pregame, true, 7).active, false);
});
test('a pseudo-hand card playable from another zone is selectable like a hand card', () => {
  const next = structuredClone(state);
  next.players.push({ id: 1, hand_cards: [], exile_cards: [{ id: 12, name: 'Stolen spell' }] });
  next.players[0].graveyard_cards = [{ id: 13, name: 'Dead spell' }];
  next.decision.actions.push({ kind: 'cast_spell', object_id: 12, payment_proven: true });
  const result = handPriorityAction(next, true, 12);
  assert.equal(result.card.name, 'Stolen spell');
  assert.equal(result.label, 'Play');
  assert.equal(handPriorityAction(next, true, 13).label, 'Select a hand card');
});

test('a special action stays offered without the mana, unlike a spell', () => {
  const decision = {
    kind: 'priority', player: 0, analysis_complete: true,
    actions: [
      { index: 0, kind: 'cast_spell', object_id: 7, payment_proven: false },
      { index: 1, kind: 'special_action', object_id: 7, payment_proven: false },
    ],
  };
  assert.deepEqual(handCardPriorityActions(decision, 7).map(action => action.kind), ['special_action']);
});
