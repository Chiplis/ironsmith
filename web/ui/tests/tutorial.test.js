import test from 'node:test';
import assert from 'node:assert/strict';
import { TUTORIAL_STEPS, tutorialPuzzle, tutorialSeats } from '../src/lib/tutorial.js';
import { normalizePuzzlePayload } from '../src/lib/puzzles.js';
import { localeCatalogs } from '../src/i18n/catalog.js';

const card = (name, extra = {}) => ({ name, ...extra });
function table({ hand = ['Forest', 'Runeclaw Bear', 'Lightning Bolt', 'Giant Growth'], bearsTapped = false, ...state } = {}) {
  return {
    turn_number: 1, active_player: 0, stack_objects: [], decision: { kind: 'priority', player: 0 },
    players: [
      { id: 0, battlefield: [card('Forest'), card('Mountain'), card('Grizzly Bears', { tapped: bearsTapped })], hand_cards: hand.map(name => card(name)) },
      { id: 1, battlefield: [card('Plains'), card('Elite Vanguard')], hand_cards: [] },
    ],
    ...state,
  };
}
const step = title => TUTORIAL_STEPS.find(entry => entry.title === title);
const done = (title, state, stops) => step(title).done(state, tutorialSeats(state), stops);

test('the practice table is a valid puzzle and is recognised only while it is on the table', () => {
  assert.equal(normalizePuzzlePayload(tutorialPuzzle('Ana', 'Ben')).players[1].name, 'Ben');
  assert.ok(tutorialSeats(table()));
  const other = table();
  other.players[0].battlefield.push(card('Omniscience'));
  assert.equal(tutorialSeats(other), null);
  assert.equal(tutorialSeats({ players: [...table().players, { id: 2 }] }), null);
});

test('action steps are ticked off by what the table shows', () => {
  assert.equal(done('Play a land', table()), false);
  assert.equal(done('Play a land', table({ hand: ['Runeclaw Bear'] })), true);
  const paying = table({ hand: ['Lightning Bolt'], decision: { kind: 'mana_payment', player: 0 } });
  assert.equal(done('Cast a creature', paying), false);
  assert.equal(done('Cast a creature', table({ hand: ['Lightning Bolt'] })), true);
  const onStack = table({ hand: [], stack_objects: [{ id: 9 }] });
  assert.equal(done('Aim a spell', onStack), true);
  assert.equal(done('The stack', onStack), false);
  assert.equal(done('The stack', table({ hand: [] })), true);
  assert.equal(done('Attack', table()), false);
  assert.equal(done('Attack', table({ bearsTapped: true })), true);
  assert.equal(done('Set a stop', table(), {}), false);
  assert.equal(done('Set a stop', table(), { 'player:1:phase:Draw': 'can_act' }), true);
  assert.equal(done('End your turn', table({ turn_number: 2, active_player: 1 })), true);
  assert.equal(done('A new turn', table({ turn_number: 2, active_player: 1 })), false);
  assert.equal(done('A new turn', table({ turn_number: 3 })), true);
});

test('every step is translated and short enough for the strip', () => {
  for (const { title, body } of TUTORIAL_STEPS) {
    assert.ok(body.length <= 185, `${title} is too long`);
    for (const locale of Object.keys(localeCatalogs)) {
      assert.ok(localeCatalogs[locale].ui[title] && localeCatalogs[locale].ui[body], `${locale}: ${title}`);
    }
  }
});
