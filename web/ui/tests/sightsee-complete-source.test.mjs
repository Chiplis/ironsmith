import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { compileDraftInput, validateMechanic } from '../src/lib/custom-mechanics.js';
const fixture = JSON.parse(readFileSync(new URL('../../../fixtures/custom_mechanics/msem-sightsee-complete-source.json', import.meta.url)));
const row = fixture.mechanics[0];
const definition = validateMechanic(row.executable_definitions[0]);
test('Sightsee full sources preserve a catalog-derived basic domain including snow colorless', () => {
 assert.equal(row.representative_cards.length, 18);
 for (const card of row.representative_cards) {
  assert.equal(card.original_text, card.source_faces[0].original_text);
  const pool = card.supplied_card_definitions;
  assert.equal(new Set(pool.map(entry => entry.name)).size, 12);
  for (const entry of pool) {
   assert.match(entry.text, /Type: Basic(?: Snow)? Land/);
   assert.ok(definition.reminder.includes(JSON.stringify(entry.name)));
  }
  assert.ok(pool.some(entry => entry.name === 'Snow-Covered Wastes'));
 }
});
// Creating a real card is custom-only wording the rules engine no longer reads.
test('Sightsee itself is rejected as unsupported wording', () => {
 assert.throws(() => compileDraftInput({ faces: [{ name: 'Independent traveler', oracleText: 'When this creature enters, sightsee three times.' }] }, [definition]),
  /"Independent traveler"'s expanded text uses real-card creation, which the rules engine doesn't read/);
});
test('a counted named action repeats its whole choose-and-create program', () => {
 const program = validateMechanic({ ...definition, expansion: undefined, reminder: 'Choose a creature you control. Create a token that\'s a copy of that creature.' });
 const text = compileDraftInput({ faces: [{ name: 'Independent traveler', oracleText: 'When this creature enters, sightsee three times.' }] }, [program]).faces[0].oracleText;
 const blocks = text.split('Perform the sightsee action as follows: ');
 assert.equal(blocks.shift(), 'When this creature enters, ');
 assert.equal(blocks.length, 3, 'three independently completed operations, not one bulk creation');
 for (const block of blocks) assert.match(block, /^Choose a creature you control; Create a token that's a copy of that creature\./);
});
