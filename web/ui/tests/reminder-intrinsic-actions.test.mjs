import test from 'node:test';
import assert from 'node:assert/strict';
import {compileDraftInput,validateMechanic} from '../src/lib/custom-mechanics.js';

// Special actions are custom-only wording the rules engine no longer reads.
test('a card whose keyword expands into a special action is rejected with an Oracle-wording message',()=>{
 const reminder='You may cast this spell for {Cost} rather than pay its mana cost. If you cast this spell this way, it has base power and toughness 4/4.\nAny time you could cast a sorcery, you may pay {Cost} to take a special action. If you do, this permanent has base power and toughness 4/4.';
 const definition=validateMechanic({keyword:'Astral Poise {Cost}',reminder});
 assert.throws(()=>compileDraftInput({faces:[{name:'Performer',oracleText:'Astral Poise {2}'}]},[definition]),/"Performer"'s expanded text uses special actions, which the rules engine doesn't read/);
});
