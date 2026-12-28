import test from 'node:test';
import assert from 'node:assert/strict';
import {compileDraftInput,validateMechanic} from '../src/lib/custom-mechanics.js';
const reminder='Exile the top card of your library face up. Give it the charted status while in exile. Register a persistent rule named "charted retrieval" for you with condition "You own a card in exile with the charted status" and ability "Whenever a creature you control deals combat damage to an opponent, put a card you own in exile with the charted status into your hand."';
// A persistent rule is custom-only wording the rules engine no longer reads.
const rejected=/uses persistent rules, which the rules engine doesn't read/;
test('a keyword that registers a persistent rule is rejected as unsupported wording',()=>{
 const definition=validateMechanic({keyword:'Exploreplace',reminder});
 const original="Put this card on top of its owner's library, then they exploreplace.\nWhenever you put a charted card into your hand, draw a card.";
 assert.throws(()=>compileDraftInput({faces:[{name:'Rale',oracleText:original}]},[definition]),rejected);
});
test('an inline player-counter rule is rejected with no custom keyword definitions',()=>{
 const original="Target player gets three restlessness counters. *(At your first main phase, for each restlessness counter on you, mill a card. If it's nonland, you lose 1 life and the counter.)*";
 assert.throws(()=>compileDraftInput({faces:[{name:'Tavo',oracleText:original}]},[]),rejected);
});
test('ordinary rule declarations never bypass official keyword collision rejection',()=>{
 assert.throws(()=>validateMechanic({keyword:'Flying',reminder}),/official keywords cannot be redefined/);
});

test('stripped reminder italics do not leave delimiters or erase characteristic stars',()=>{
 const original="Type: Creature\nPower/Toughness: */*\nWhen this creature enters, glimmer. *(Draw a card.)*";
 const face=compileDraftInput({faces:[{name:'Tavo',oracleText:original}]},[validateMechanic({keyword:'Glimmer',reminder:'Draw a card.'})]).faces[0];
 assert.equal(face.displayOracleText,"Type: Creature\nPower/Toughness: */*\nWhen this creature enters, glimmer.");
 assert.match(face.oracleText,/Power\/Toughness: \*\/\*/);
 assert.doesNotMatch(face.displayOracleText,/glimmer\. \*/);
});
