import test from 'node:test';
import assert from 'node:assert/strict';
import {landManaColors, permanentManaColors} from '../src/lib/land-mana-colors.js';
const land = (overrides={})=>({type_line:'Land',...overrides});
test('all production colors are unique and ordered, including colorless',()=>{
 assert.deepEqual(landManaColors(land({produced_mana:['G','W','C','U','B','R','G']})),['W','U','B','R','G','C']);
});
test('tapped dual lands and animated lands retain their mana border',()=>{
 assert.deepEqual(landManaColors(land({type_line:'Land — Plains Island',tapped:true})),['W','U']);
 assert.deepEqual(landManaColors(land({type_line:'Land Creature',produced_mana:['G']})),['G']);
});
test('cost colors and fetch abilities are not mana production',()=>{
 assert.deepEqual(landManaColors(land({oracle_text:'{W}, {T}: Add {C}{C}.'})),['C']);
 assert.deepEqual(landManaColors(land({oracle_text:'{T}, Pay 1 life, Sacrifice this land: Search your library for a Forest card.'})),[]);
 assert.deepEqual(landManaColors(land({type_line:'Land — Forest',produced_mana:[]})),[]);
 assert.deepEqual(landManaColors({type_line:'Artifact',produced_mana:['C']}),[]);
});
test('rainbow mana is not truncated to two colors',()=>{
 assert.deepEqual(landManaColors(land({oracle_text:'{T}: Add one mana of any color.'})),['W','U','B','R','G']);
});

test('live permanent snapshots use lane and compiled abilities rather than type_line',()=>{
 assert.deepEqual(landManaColors({lane:'land',oracle_text:'{T}, Pay 1 life: Add {U} or {R}.',produced_mana:[]}),['U','R']);
 assert.deepEqual(landManaColors({lane:'lands',abilities:['{T}: Add {G}.']}),['G']);
 assert.deepEqual(landManaColors({lane:'land',oracle_text:'{T}, Pay 1 life, Sacrifice this land: Search your library for a Mountain or Plains card.'}),[]);
});

test('current basic land types add their color to printed production (Yavimaya, Cradle of Growth)',()=>{
 assert.deepEqual(landManaColors({lane:'land',produced_mana:['W'],intrinsic_mana:['W','G']}),['W','G']);
 assert.deepEqual(landManaColors({lane:'land',produced_mana:['R','W'],intrinsic_mana:['G']}),['W','R','G']);
 assert.deepEqual(landManaColors({lane:'land',produced_mana:[],intrinsic_mana:['G'],oracle_text:'{T}, Pay 1 life, Sacrifice this land: Search your library for an Island or Plains card.'}),['G']);
});

test('land creatures snapshot in the creature lane still get their mana strip (Dryad Arbor)',()=>{
  assert.deepEqual(landManaColors({lane:'creatures',card_types:['land','creature'],intrinsic_mana:['G'],produced_mana:['G']}),['G']);
  assert.deepEqual(landManaColors({lane:'creatures',card_types:['creature'],produced_mana:['G']}),[]);
});

test('an Island-converted Ramunap uses only current abilities, even with stale printed metadata', () => {
  const ramunap = { lane: 'lands', card_types: ['land'], intrinsic_mana: ['U'],
    produced_mana: ['R', 'C'], oracle_text: '{T}: Add {C}.\n{T}, Pay 1 life: Add {R}.' };
  for (const abilities of [[], ['{T}: Add {U}.']]) {
    for (const tapped of [false, true]) {
      assert.deepEqual(landManaColors({ ...ramunap, abilities, tapped }), ['U']);
    }
  }
});

test('additive land types preserve mana from surviving live abilities', () => {
  assert.deepEqual(landManaColors({ lane: 'lands', intrinsic_mana: ['G'], produced_mana: ['R', 'C'],
    abilities: ['{T}: Add {C}.', '{T}, Pay 1 life: Add {R}.'] }), ['R', 'G', 'C']);
  assert.deepEqual(landManaColors({ lane: 'lands', intrinsic_mana: [], produced_mana: ['R', 'C'],
    oracle_text: '{T}: Add {C}.', abilities: [] }), []);
});

test('compact battlefield snapshots keep mana strips even when no activation is legal', () => {
  const card = {member_ids:[1], abilities:[], tapped:true};
  assert.deepEqual(permanentManaColors({...card, oracle_text:'{T}, Pay 1 life: Add {U} or {R}.'}), ['U','R']);
  assert.deepEqual(permanentManaColors({...card, oracle_text:'{T}, Sacrifice this artifact: Add one mana of any color.'}), ['W','U','B','R','G']);
  assert.deepEqual(permanentManaColors({...card, oracle_text:'{T}: Add {C}{C}.'}), ['C']);
  assert.deepEqual(permanentManaColors({...card, oracle_text:'{T}: Add {G}.', characteristic_signature:'types:Creature\nabilities:-\nstatic:-'}), []);
});

test('live choices supplement passive colors without giving strips to triggers or granted text', () => {
  assert.deepEqual(permanentManaColors({abilities:[]}, [{symbols:['G','U']}]), ['U','G']);
  assert.deepEqual(permanentManaColors({produced_mana:['G']}, [{color:'C'}]), ['G','C']);
  assert.deepEqual(permanentManaColors({abilities:['Whenever you tap a land for mana, add {G}.']}), []);
  assert.deepEqual(permanentManaColors({oracle_text:'Creatures you control have “{T}: Add {W}.”'}), []);
});
