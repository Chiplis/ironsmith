import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {compileDraftInput,validateMechanic} from '../src/lib/custom-mechanics.js';
import {materializeCard} from '../../../scripts/custom-mechanics/cohort-input.mjs';
import {executableDefinitions} from '../../../scripts/custom-mechanics/source-definitions.mjs';
const fixture=JSON.parse(readFileSync(new URL('../../../fixtures/custom_mechanics/revolution-integrate-complete.json',import.meta.url)));
// Integrate links cards under a relationship, custom-only wording the rules
// engine no longer reads.
test('all exact physical sources preserve evidence and are rejected as unsupported wording',()=>{
 const keys=new Set();
 for(const row of fixture.mechanics)for(const card of row.representative_cards){
  const before=JSON.stringify(card.source_faces);
  assert.throws(()=>materializeCard(card,executableDefinitions(row),'revolution'),/uses object links and relationships, which the rules engine doesn't read/,card.name);
  assert.equal(JSON.stringify(card.source_faces),before);
  keys.add(card.source_card_key);
 }
 assert.equal(keys.size,25);
});
test('collective object declaration is explicit and cannot alter arbitrary templates',()=>{
 assert.throws(()=>validateMechanic({keyword:'Amalgamate',template:'{Player}',reminder:'Draw a card.',actionProgram:true,collectiveObject:true}),/collectiveObject/);
});
