import test from 'node:test';
import assert from 'node:assert/strict';
import {validateMechanic,compileDraftInput} from '../src/lib/custom-mechanics.js';
test('explicit relationship references are rejected as unsupported wording',()=>{
 for(const keyword of ['overclock','tether']){
  const definition=validateMechanic({keyword,reminder:'When this creature enters, you gain 1 life.',permanentLinkRelation:'sample'});
  const participle=keyword==='overclock'?'Overclocked':'Tethered';
  // The link expansion is custom-only wording, so the card is rejected.
  assert.throws(()=>compileDraftInput({faces:[{name:'Source',oracleText:`${keyword}\n${participle} artifact has flying.`}]},[definition]),/uses object links and relationships, which the rules engine doesn't read/);
 }
});
test('quoted words and unconfigured relationships stay unchanged',()=>{
 const text='Overclocked artifact has flying.';assert.equal(compileDraftInput({faces:[{name:'Unknown',oracleText:text}]},[]).faces[0].oracleText,text);
 const definition=validateMechanic({keyword:'overclock',reminder:'You gain 1 life.',permanentLinkRelation:'sample'});
 const quoted='This creature has "Overclocked artifact has flying."';assert.equal(compileDraftInput({faces:[{name:'Quoted',oracleText:quoted}]},[definition]).faces[0].oracleText,quoted);
});
