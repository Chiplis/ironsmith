import test from 'node:test';
import assert from 'node:assert/strict';
import {validateMechanic,compileDraftInput} from './custom-mechanics.js';

// Real-card creation is custom-only wording the rules engine no longer reads.
// The declaration itself is accepted; a card whose text would expand into a
// real-card creation is rejected with an Oracle-wording message.
test('a supplied real-card creation is rejected with an Oracle-wording message',()=>{
 const definition=validateMechanic({keyword:'Conjure',declarationKind:'card-creation',reminder:'Create real cards from supplied definitions in the declared zone.'});
 const pool=[{name:'Fatigue',text:'Type: Sorcery\nDraw a card.'}];
 const draft={suppliedCardDefinitions:pool,faces:[{name:'Caller',oracleText:'Conjure a card named Fatigue into your hand.'}]};
 assert.throws(()=>compileDraftInput(draft,[definition]),/"Caller"'s expanded text uses real-card creation, which the rules engine doesn't read/);
});
