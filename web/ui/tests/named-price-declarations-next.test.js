import test from 'node:test';
import assert from 'node:assert/strict';
import {compileDraftInput,validateMechanic} from '../src/lib/custom-mechanics.js';
const definition=validateMechanic({keyword:'Collect support {Number}',costProgram:true,forms:{eventVerb:'collect support',eventLabel:'collect support'},reminder:'Choose {Number} untapped creatures you control or cards from your graveyard, each representing a different color it has. Tap the chosen creatures on the battlefield. Exile the chosen cards from your graveyard.'});
const expand=text=>compileDraftInput({faces:[{name:'Resource Source',oracleText:text}]},[definition]).faces[0];
test('activation and additional prices state every payment as ordinary costs',()=>{
 for(const text of ['{R}, Collect support 2: Draw a card.','As an additional cost to cast this spell, collect support X.\nDraw a card.','As an additional cost to cast this spell, you may collect support 2.\nDraw a card.','As an additional cost to cast this spell, you may collect support X.\nDraw a card.']){
  const face=expand(text);assert.match(face.oracleText,/choose (?:2|X) untapped creatures[^.:]*, tap the chosen creatures[^.:]*, (?:and )?exile the chosen cards from your graveyard/i);assert.equal(face.displayOracleText,text);assert.doesNotMatch(face.oracleText,/Choose any number|pay the cost|collect support/i);
 }
});
test('resolving optional declarations keep one offer for the whole payment',()=>{
 assert.match(expand('You may collect support X. If you do, scry X.').oracleText,/^You may choose any number of [^.]*, tap [^.]*, and exile [^.]*\. With X equal to the number of objects chosen this way, do the following: If you do, scry X/);
});
