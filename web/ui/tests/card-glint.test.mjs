import test from 'node:test';
import assert from 'node:assert/strict';
import {cardGlintFace} from '../src/lib/card-glint/card.mjs';
import {cardFrameSnapshot} from '../src/lib/card-frame-snapshot.mjs';
import {matchedRegions,measuredRegions,cardGlintActionsCovered} from '../src/lib/card-glint/interactions.mjs';

test('live text, colors and stats override physical printing metadata', () => {
  const face = cardGlintFace({name:'Changed',oracle_text:'Draw two cards.',mana_cost:'{2}{U}',type_line:'Creature — Wizard',
    colors:['R'],power:'5',toughness:'6'}, {printing:{oracle_text:'Old text',colors:['U'],set:'lea',frame:'1993',artist:'Artist'},
    imageUrl:'https://cards.scryfall.io/normal/front/a/b/id.jpg'});
  assert.equal(face.rulesText,'Draw two cards.'); assert.deepEqual(face.colors,['U']);
  assert.deepEqual(face.currentColors,['R']); assert.deepEqual(face.frameColors,['R']);
  assert.deepEqual(face.manaSymbols,['2','U']); assert.equal(face.power,'5');
  assert.equal(face.frameStyle,'retro'); assert.equal(face.artist,'Artist');
  assert.equal(face.illustration,'https://cards.scryfall.io/art/front/a/b/id.webp');
});
test('promo frames retain their collector code and print ability words and reminders in italics', () => {
  const text = 'Flurry — Draw a card. (Then discard it.)\nEquip — Pay 2 life.';
  const face = cardGlintFace({name:'Test', compiled_text:text}, {printing:{set:'ptdm', printingSymbol:{set:'ptdm',code:'tdm',url:'https://svgs.scryfall.io/sets/tdm.svg'}, rarity:'rare'}});
  assert.equal(face.setCode,'ptdm');
  assert.equal(face.printingSymbol.code,'tdm');
  assert.equal(face.rarity,'rare');
  assert.equal(face.rulesText,text);
  assert.deepEqual(face.rulesParagraphs.map(p => p.runs), [
    [{text:'Flurry', italic:true}, {text:' — Draw a card. '}, {text:'(Then discard it.)', italic:true}],
    [{text:'Equip — Pay 2 life.'}],
  ]);
});

test('custom ability and modal flavor headings share emphasis without styling costs or chapters', () => {
  const text = "River's blessing — Draw a card.\nChoose one —\n• Start a Brawl — Creatures you control get +2/+2.\nI, II — Add {G}.\nBoast — {T}: Draw a card.";
  const {rulesParagraphs} = cardGlintFace({compiled_text:text});
  assert.deepEqual(rulesParagraphs.flatMap(p => p.runs.filter(r => r.italic).map(r => r.text)), ["River's blessing", 'Start a Brawl']);
  assert.equal(rulesParagraphs.map(p => p.runs.map(r => r.text).join('')).join('\n'), text);
});

test('faces, split cards, land identity and colorless changes survive adaptation', () => {
  assert.equal(cardGlintFace({card_faces:[{name:'Front'},{name:'Back',oracle_text:'Back rules'}]},{faceIndex:1}).name,'Back');
  const split=cardGlintFace({layout:'split',card_faces:[{name:'Left'},{name:'Right'}]});
  assert.deepEqual(split.faces.map(face=>face.name),['Left','Right']);
  assert.deepEqual(cardGlintFace({type_line:'Land',color_identity:['U'],intrinsic_mana:['G']}).frameColors,['U','G']);
  const colorless=cardGlintFace({colors:[],mana_cost:'{U}'});
  assert.deepEqual([colorless.colors,colorless.currentColors,colorless.frameColors],[['U'],[],[]]);
});
test('measured wrapped text creates targets and never claims missing actions are covered', () => {
  const context={measureText:text=>({width:text.length*5})};
  const run=text=>({text,width:text.length*5,size:10,ascent:8,descent:2});
  const lines=[{role:'rules',runs:[run('Draw ')],baseline:20},{role:'rules',runs:[run('two cards.')],baseline:30}];
  const view={lines:['Draw two cards.','Missing ability'],actions:new Map([[0,[{id:1}]],[1,[{id:2}]]])};
  const regions=measuredRegions([{x:10,lines}],context,()=>'',view);
  assert.equal(regions.length,2); assert.equal(regions[0].left,10); assert.equal(regions[0].top,12);
  assert.equal(cardGlintActionsCovered(regions,view),false);
  view.actions.delete(1); assert.equal(cardGlintActionsCovered(regions,view),true);
});


test('a rule on a two-part frame is never matched inside the other part', () => {
  const chars=['gainsflying','flying'].flatMap((text,lineId)=>[...text].map((letter,index)=>({letter,lineId,left:index,top:lineId*10,width:1,height:8})));
  const view={lines:['Flying'],actions:new Map([[0,[{id:1}]]])};
  assert.equal(matchedRegions(chars,view)[0].top,0);
  assert.deepEqual(matchedRegions(chars,view,{wholeLines:true}).map(({left,top,width,fitted})=>({left,top,width,fitted})),[{left:0,top:10,width:6,fitted:true}]);
  // The second part's rule comes first when only that part is in effect, and
  // both parts may print the same words.
  const doors=['uunlock','rules','uunlock'].flatMap((text,lineId)=>[...text].map((letter,index)=>({letter,lineId,left:index,top:lineId*10,width:1,height:8})));
  const lines=['Rules','{U}: Unlock.','{U}: Unlock.'];
  assert.deepEqual(matchedRegions(doors,{lines,actions:new Map()},{wholeLines:true}).map(region=>region.top),[10,0,20]);
});

test('unmatched cards use explicit modern defaults and their own characteristics', () => {
  const face = cardGlintFace({name:'Custom Sentinel',set:'lea',card_types:['artifact','creature'],
    supertypes:['legendary'],subtypes:['Golem'],colors:[],power_toughness:'3/7',oracle_text:'Vigilance'}, {printing:null});
  assert.equal(face.frameStyle,'modern');
  assert.equal(face.borderColor,'black');
  assert.equal(face.securityStamp,'none');
  assert.equal(face.layout,'normal');
  assert.equal(face.typeLine,'Legendary Artifact Creature — Golem');
  assert.equal(face.artifact,true); assert.equal(face.creature,true); assert.equal(face.legendary,true);
  assert.deepEqual(face.colors,[]); assert.equal(face.power,'3'); assert.equal(face.toughness,'7');
  assert.equal(face.illustration,null); assert.equal(face.artist,undefined);
  assert.equal(cardGlintFace({type_line:'Battle — Siege',defense:4}).frameTemplate,'battle');
  const split=cardGlintFace({layout:'split',card_faces:[{name:'Left'},{name:'Right'}]});
  assert.ok(split.faces.every(face=>face.layout==='normal' && face.frameStyle==='modern'));
  const printed=cardGlintFace({name:'Printed'},{printing:{frame:'1997',border_color:'white'}});
  assert.equal(printed.frameStyle,'retro'); assert.equal(printed.borderColor,'white');
});

test('custom source URLs are not printed as flavor while actual flavor is preserved',()=>{
  const card={name:'Custom Island',type_line:'Basic Land — Island',oracle_text:'',flavor_text:'https://www.reddit.com/r/custommagic/comments/ch910l/bob_ross_basic_lands/'};
  assert.deepEqual(cardGlintFace(card,{printing:null}).rulesParagraphs,[]);
  const flavor='A quiet shore beneath an endless sky.';
  assert.deepEqual(cardGlintFace({...card,flavor_text:flavor}).rulesParagraphs,[{role:'flavor',runs:[{text:flavor,italic:true}]}]);
});

test('background frames preserve type casing and subtypes from lightweight snapshots',()=>{
  const face=cardGlintFace({name:'Myr Moonvessel',card_types:['artifact','creature'],characteristic_signature:'types:artifact,creature\nsupertypes:\nsubtypes:Myr'});
  assert.equal(face.typeLine,'Artifact Creature — Myr');
  assert.equal(face.artifact,true);
  assert.equal(face.creature,true);
});
test('Build drafts carry their printing style, border and rarity to the painter', async () => {
  const {cardGlintDraftFace,draftTypeLine} = await import('../src/lib/card-glint/draft.mjs');
  const face = {name:'Forge Adept',manaCost:'{1}{R}',colorIndicator:[],supertypes:['Legendary'],cardTypes:['Creature'],
    subtypes:['Human','Wizard'],oracleText:'Haste',artUrl:'https://example.test/art.webp',power:'2',toughness:'1',loyalty:'',defense:''};
  assert.equal(draftTypeLine(face),'Legendary Creature — Human Wizard');
  const painted = cardGlintDraftFace({layout:'single',faces:[face],
    presentation:{finish:'cold',printEffects:false,style:'fut',frame:'futureshifted',borderColor:'white',rarity:'mythic'}});
  assert.deepEqual(painted.colors,['R']); assert.deepEqual(painted.manaSymbols,['1','R']);
  assert.equal(painted.illustration,'https://example.test/art.webp');
  assert.equal(painted.rarity,'mythic'); assert.equal(painted.legendary,true);
  assert.deepEqual(painted.printingChoice,{style:'fut',frame:'futureshifted',borderColor:'white'});
  // "Current printing" keeps the card's own set, art and frame.
  const current = cardGlintDraftFace({layout:'single',faces:[{...face,artUrl:''}]},0,
    {printing:{set:'m21',rarity:'uncommon',frame:'2015',artist:'Printed Artist'},imageUrl:'https://cards.scryfall.io/normal/front/a/b/id.jpg'});
  assert.equal(current.printingChoice,undefined); assert.equal(current.setCode,'m21'); assert.equal(current.rarity,'uncommon');
  assert.equal(current.illustration,'https://cards.scryfall.io/art/front/a/b/id.webp');
  const split = cardGlintDraftFace({layout:'split',faces:[face,{...face,name:'Other Half'}],presentation:{style:'8ed'}});
  assert.deepEqual(split.printingChoice,{style:'8ed'});
  assert.deepEqual(split.faces.map(part => [part.name,part.printingChoice]),[['Forge Adept',undefined],['Other Half',undefined]]);
});
test('printing choices default to shiny with print effects and reject unknown values', async () => {
  const {normalizeCardPresentation,isDefaultCardPresentation} = await import('../src/lib/card-glint/printing-choices.mjs');
  assert.deepEqual(normalizeCardPresentation(undefined),{finish:'gloss',printEffects:true,style:'match',frame:null,borderColor:null,rarity:null,
    artist:'',setCode:'',collectorNumber:''});
  assert.deepEqual(normalizeCardPresentation({finish:'chrome',style:'Bad Style!',frame:'x',borderColor:'gold',rarity:'legendary',printEffects:'yes'}),
    normalizeCardPresentation());
  assert.equal(isDefaultCardPresentation({finish:'gloss'}),true);
  assert.equal(isDefaultCardPresentation({printEffects:false}),false);
  // Credits print only: the set code stays a painter-safe token and never replaces the symbol's set.
  const credits = normalizeCardPresentation({artist:'  John   Avon ',setCode:'x y!z1234',collectorNumber:'12a ★'});
  assert.deepEqual([credits.artist,credits.setCode,credits.collectorNumber],['John Avon','XYZ123','12a★']);
  const face = cardGlintFace({name:'Custom',type_line:'Instant',mana_cost:'{R}'},{printing:{set:'m21'},presentation:credits});
  assert.deepEqual([face.artist,face.collectorSetCode,face.collectorNumber,face.setCode],['John Avon','XYZ123','12a★','m21']);
});
test('in-game faces use printing choices only for the copy added from Build', async () => {
  const {setCardPresentation,clearCardPresentations,snapshotStableIds} = await import('../src/lib/card-glint/printing-choices.mjs');
  const choice = {finish:'opal',style:'4ed',borderColor:'white',rarity:'uncommon'};
  setCardPresentation(41,['Lightning Bolt'],choice);
  const bolt = stable => cardGlintFace({name:'Lightning Bolt',stable_id:stable,type_line:'Instant',mana_cost:'{R}'},{printing:{frame:'2015'}});
  assert.deepEqual(bolt(41).printingChoice,{style:'4ed',borderColor:'white'}); assert.equal(bolt(41).rarity,'uncommon');
  assert.equal(bolt(42).printingChoice,undefined,'other copies keep their own printing');
  // A rewound or reused ID on another card never inherits the choice.
  assert.equal(cardGlintFace({name:'Shock',stable_id:41},{printing:{frame:'2015'}}).printingChoice,undefined);
  clearCardPresentations();
  assert.equal(bolt(41).printingChoice,undefined,'a new match forgets the choice');
  // Additions waiting on a decision bind to the first new copy with that name.
  const existing = snapshotStableIds({players:[{hand_cards:[{stable_id:7,name:'Lightning Bolt'}]}]});
  setCardPresentation(0,['Lightning Bolt'],choice,{existing});
  assert.equal(bolt(7).printingChoice,undefined,'an existing copy is not bound');
  assert.deepEqual(bolt(90).printingChoice,{style:'4ed',borderColor:'white'});
  assert.equal(bolt(91).printingChoice,undefined,'only one copy is bound');
  clearCardPresentations();
});
test('painted faces opt into automatic calibration when the renderer supports it', async () => {
  const {presentCardGlintFace} = await import('../src/lib/card-glint/printing-choices.mjs');
  const calls = [];
  const api = {printingCalibrationApiVersion:1,printingStyles:[{id:'match'},{id:'4ed'}],
    resolvePrintingStyle:(source,style,choice) => {calls.push([style.id,choice]); return {face:{...source,calibration:choice.overrides?.calibration}};}};
  assert.deepEqual(presentCardGlintFace(api,{name:'Plain'}),{name:'Plain',calibration:'auto'});
  assert.deepEqual(calls.at(-1),['match',{overrides:{calibration:'auto'}}],'unstyled cards resolve as their own printing');
  const styled = presentCardGlintFace(api,{name:'Styled',printingChoice:{style:'4ed',borderColor:'white'}});
  assert.deepEqual(calls.at(-1),['4ed',{overrides:{calibration:'auto',borderColor:'white'}}]);
  assert.equal(styled.calibration,'auto'); assert.equal('printingChoice' in styled,false);
  assert.deepEqual(presentCardGlintFace({...api,printingCalibrationApiVersion:undefined},{name:'Legacy'}),{name:'Legacy'},
    'older renderers keep legacy colors');
  assert.deepEqual(presentCardGlintFace({...api,resolvePrintingStyle:() => {throw Error('unsupported layout');}},{name:'Saga'}),{name:'Saga'},
    'unsupported layouts keep their legacy painting');
});

test('a new Build card with no real printing behind it still paints', async () => {
  const {cardGlintDraftFace} = await import('../src/lib/card-glint/draft.mjs');
  // CardPrintingStage passes null until a real card's printing resolves.
  const face = cardGlintDraftFace({layout:'single',faces:[{name:'Custom Card',cardTypes:['Creature'],power:'2',toughness:'2'}]},0,null);
  assert.equal(face.name,'Custom Card');
});

test('hand snapshots take supertypes and subtypes from their printing', () => {
  const ring = cardGlintFace({name:'The One Ring',card_types:['Artifact'],mana_cost:'{4}'},
    {printing:{type_line:'Legendary Artifact',set:'ltr'}});
  assert.equal(ring.typeLine,'Legendary Artifact');
  assert.equal(ring.legendary,true);
  const karn = cardGlintFace({name:'Karn, the Great Creator',card_types:['Planeswalker'],mana_cost:'{4}'},
    {printing:{type_line:'Legendary Planeswalker — Karn',set:'war'}});
  assert.equal(karn.typeLine,'Legendary Planeswalker — Karn');
  // An effect changed the card's types: the live line wins over the printing.
  const animated = cardGlintFace({name:'Mishra\'s Factory',card_types:['Artifact','Creature'],mana_cost:''},
    {printing:{type_line:'Land',set:'atq'}});
  assert.equal(animated.typeLine,'Artifact Creature');
});

test('loyalty abilities retain their layout when live types become creature',()=>{
  const card={name:'Animated walker',type_line:'Legendary Creature — Ninja',power:'3',toughness:'4',
    oracle_text:'Hexproof\n+1: Draw a card.\n0: Surveil 2.\n−2: Tap target creature.'};
  const face=cardGlintFace(card);
  assert.equal(face.layout,'planeswalker');
  assert.equal(face.typeLine,card.type_line);
  assert.equal(face.creature,true);
  assert.equal(face.power,'3');assert.equal(face.toughness,'4');
  assert.equal(face.rulesText,card.oracle_text);
  assert.equal(cardGlintFace({...card,oracle_text:'{0}: Draw a card.'}).layout,'normal');
  assert.equal(cardGlintFace({...card,oracle_text:'Pay 2 life: Draw a card.'}).layout,'normal');
  assert.equal(cardGlintFace({...card,layout:'adventure'}).layout,'adventure');
  assert.equal(cardGlintFace({...card,oracle_text:'[-X]: Draw X cards.'}).layout,'planeswalker');
});


test('basic land frames retain their palette before and after printing metadata arrives',()=>{
  for (const [subtype,color] of [['Plains','W'],['Island','U'],['Swamp','B'],['Mountain','R'],['Forest','G']]) {
    const type_line=`Basic Land — ${subtype}`;
    // Hand/zone snapshots may only acquire their subtype from the printing.
    const lightweight=JSON.parse(cardFrameSnapshot({name:subtype,card_types:['land'],colors:[]}));
    const printed=cardGlintFace(lightweight,{printing:{type_line}});
    assert.deepEqual(printed.frameColors,[color]);
    assert.deepEqual(printed.colors,[]);
    const full={...lightweight,type_line};
    assert.deepEqual(cardGlintFace(full).frameColors,[color]);
    assert.deepEqual(cardGlintFace({...full,color_identity:[]}).frameColors,[color]);
    assert.deepEqual(cardGlintFace({...lightweight,color_identity:[color]}).frameColors,[color]);
    assert.deepEqual(cardGlintFace(lightweight,{printing:{type_line:'Land',color_identity:[color]}}).frameColors,[color]);
  }
  assert.deepEqual(cardGlintFace({type_line:'Land',color_identity:[]},{printing:{color_identity:['G']}}).frameColors,[]);
  assert.deepEqual(cardGlintFace({type_line:'Basic Land',name:'Wastes'}).frameColors,[]);
  assert.deepEqual(cardGlintFace({type_line:'Land — Forest',intrinsic_mana:[]}).frameColors,[]);
});

test('Adventure and Aftermath keep both panels and their outer frame when selecting the spell', async () => {
  const {cardFrameFaceIndex} = await import('../src/lib/card-frame-snapshot.mjs');
  const {cardGlintDraftFace} = await import('../src/lib/card-glint/draft.mjs');
  for (const layout of ['adventure','aftermath','split']) {
    const card={layout,card_faces:[
      {name:'Guardian',type_line:'Creature — Human',mana_cost:'{2}{G}',oracle_text:'Vigilance',power:'4',toughness:'5'},
      {name:'Journey',type_line:layout==='adventure'?'Instant — Adventure':'Sorcery',mana_cost:'{U}',oracle_text:layout==='adventure'?'Draw two cards.':'Aftermath\nDraw two cards.'},
    ]};
    const face=cardGlintFace(card,{faceIndex:1});
    assert.equal(face.layout,layout==='split'?'aftermath':layout);
    assert.equal(face.name,'Guardian');
    assert.equal(face.power,'4');
    assert.deepEqual(face.faces.map(f=>f.rulesText),card.card_faces.map(f=>f.oracle_text));
    assert.deepEqual(face.faces.map(f=>f.colors),[['G'],['U']]);
    assert.equal(cardFrameFaceIndex({...card,name:'Journey'},'/back/image.jpg'),0);
  }
  const draft={layout:'transform_like',faces:[
    {name:'Guardian',cardTypes:['Creature'],oracleText:'Vigilance'},
    {name:'Journey',cardTypes:['Instant'],subtypes:['Adventure'],oracleText:'Draw two cards.'},
  ]};
  assert.equal(cardGlintDraftFace(draft,1).layout,'adventure');
  assert.equal(cardGlintDraftFace(draft,1).faces[1].rulesText,'Draw two cards.');
});

test('special layout imports preserve physical frames and compiler-compatible layouts', async()=>{
  const {cardBuildDraft}=await import('../src/lib/card-build-draft.js');
  const {normalizeDraftForApi}=await import('../src/lib/custom-card-draft.js');
  const {cardGlintDraftFace}=await import('../src/lib/card-glint/draft.mjs');
  const {specialLayoutCard}=await import('./card-glint-special-layouts-fixture.mjs');
  for(const [layout,compiler] of [['prepare','prepare'],['room','room'],['flip','flip'],['modal_dfc','modal_dfc'],['aftermath','aftermath'],['battle','transform']]) {
    const card=specialLayoutCard(layout),draft=cardBuildDraft(card);
    assert.equal(draft.frameLayout,layout);
    assert.equal(normalizeDraftForApi(draft).layout,compiler);
    const face=cardGlintDraftFace(draft);
    assert.equal(face.layout,layout==='room'?'split':layout);
    if(['prepare','room','flip','aftermath'].includes(layout)) {
      assert.equal(face.faces.length,2);
      assert.deepEqual(face.faces.map(f=>f.rulesText),card.card_faces.map(f=>f.oracle_text));
    } else assert.equal(cardGlintDraftFace(draft,1).name,'Journey');
    if(layout==='battle') {
      assert.deepEqual(face.reverseStats,{power:'5',toughness:'6'});
      assert.equal(face.frameTemplate,'battle');
      assert.equal(cardGlintDraftFace(draft,1).frameTemplate,undefined);
      assert.equal(cardGlintDraftFace(draft,1).reverseStats,undefined);
    }
  }
});

test('frame audit retains printing treatments, canonical types, Saga stats, stamps and Fuse',async()=>{
  const {frameAuditCases}=await import('./card-glint-frame-audit-fixture.mjs');
  const faces=Object.fromEntries(frameAuditCases().map(({id,card})=>[id,cardGlintFace(card)]));
  assert.equal(faces.eighth.frameAssetFamily,'eighth');
  assert.equal(faces.colorshifted.frameTreatment,'colorshifted');
  assert.equal(faces.retro.frameStyle,'retro');
  assert.equal(faces.future.frameTemplate,'future');
  assert.equal(faces.class.canonicalTypeLine,'Enchantment — Class');
  assert.equal(faces.class.typeLine,'Encantamiento — Clase');
  assert.deepEqual(faces['transforming-saga'].reverseStats,{power:'4',toughness:'5'});
  assert.match(faces.fuse.rulesText,/\nFuse$/);
  const {cardBuildDraft}=await import('../src/lib/card-build-draft.js');
  const {cardGlintDraftFace}=await import('../src/lib/card-glint/draft.mjs');
  assert.match(cardGlintDraftFace(cardBuildDraft(frameAuditCases().find(c=>c.id==='fuse').card)).rulesText,/\nFuse$/);
  const card={layout:'modal_dfc',card_faces:[{name:'Front'},{name:'Back'}]};
  assert.equal(cardGlintFace(card,{faceIndex:1,printing:{security_stamp:'oval',frame:'2003'}}).securityStamp,'none');
  assert.equal(cardGlintFace(card,{faceIndex:1,printing:{frame:'2003'}}).frameAssetFamily,undefined);
  assert.equal(cardGlintFace({...card,card_faces:[{type_line:'Enchantment — Saga'}, {type_line:'Land'}]}).reverseStats,undefined);
});

test('Omen renders both panels using the inset spell frame', () => {
 const face = cardGlintFace({layout:'omen', card_faces:[{name:'Dragon',type_line:'Creature — Dragon'}, {name:'Omen',type_line:'Instant — Omen',oracle_text:'Draw a card.'}]}, {faceIndex:1});
 assert.equal(face.name,'Dragon'); assert.equal(face.layout,'adventure'); assert.equal(face.faces.length,2);
});

test('live colors go to Card Glint as current colors against the printed base', () => {
  // March of the Machines + Neurok Transmuter: a typeless Sol Ring made blue.
  const sol = cardGlintFace({name:'Sol Ring',mana_cost:'{1}',type_line:'Permanent',colors:['U']});
  assert.deepEqual([sol.colors,sol.currentColors,sol.frameColors],[[],['U'],['U']]);
  const rograkh = cardGlintFace({mana_cost:'{0}',type_line:'Legendary Creature',colors:['R'],color_indicator:['R']});
  assert.deepEqual([rograkh.colors,rograkh.colorIndicator,rograkh.currentColors,rograkh.frameColors],[['R'],['R'],['R'],undefined]);
  assert.deepEqual(cardGlintFace({mana_cost:'{1}',type_line:'Artifact',colors:['green','white','blue']}).currentColors,['G','W','U']);
  const devoid = cardGlintFace({mana_cost:'{1}{U}',oracle_text:'Devoid',type_line:'Creature',colors:[]});
  assert.deepEqual([devoid.colors,devoid.frameColors],[[],undefined]);
  const token = cardGlintFace({type_line:'Creature — Spirit',colors:['W'],token:true});
  assert.deepEqual([token.colors,token.currentColors,token.frameColors],[['W'],undefined,undefined]);
});
