import test from 'node:test';
import assert from 'node:assert/strict';
import {compileDraftInput,validateMechanic} from '../src/lib/custom-mechanics.js';
const definition=validateMechanic({keyword:'Relocate',template:'{Cost}',reminder:'You may cast this spell from the battlefield for {Cost} rather than pay its mana cost.'});
const compile=text=>compileDraftInput({faces:[{name:'Example',oracleText:text}]},[definition]).faces[0];
// Casting a permanent from the battlefield is wording the rules engine no longer reads.
test('a battlefield-origin replacement cost is rejected as unsupported wording',()=>{
 for(const text of ['Relocate {2}','Relocate—{1}{B}, Pay 4 life.'])assert.throws(()=>compile(text),/"Example"'s expanded text uses casting a permanent from the battlefield, which the rules engine doesn't read/);
});
test('references to it stay as written and never give the card that mechanic',()=>{
 for(const text of ['Nontoken creatures you control that have attacked this turn have relocate {2}.',"Enchanted permanent can't attack, block, or relocate.",'Whenever a creature you control enters, if it relocated, you gain 3 life.']){
  const face=compile(text);assert.equal(face.oracleText,text);assert.equal(face.customKeywordIdentities,undefined);
 }
});
