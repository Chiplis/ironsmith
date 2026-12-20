import test from 'node:test';
import assert from 'node:assert/strict';
import {CardGlintRenderQueue} from '../src/lib/card-glint/render-queue.mjs';
import {CardGlintImageCache} from '../src/lib/card-glint/image-cache.mjs';
import {CardGlintPreparer,cardGlintZoneCards,cardGlintPreparationCards,prepareCardGlintFace} from '../src/lib/card-glint/preparation.mjs';
import {cardGlintFace} from '../src/lib/card-glint/card.mjs';
import {cardFrameSnapshot} from '../src/lib/card-frame-snapshot.mjs';
import {handFrameFace} from '../src/lib/card-glint/hand.mjs';
import {frameCardForEntry} from '../src/lib/stack-entry-frame.js';
import {peekLocalizedHandFrame,warmLocalizedHandFrame} from '../src/i18n/handFrameTranslations.js';
const flush=()=>new Promise(resolve=>setImmediate(resolve));
const card=name=>({name,type_line:'Creature',oracle_text:'Draw a card.'});
const raster=()=>({canvas:{width:10,height:10}});

test('a spell reuses its hand paint before and after details arrive, unless the visible card changes', async () => {
  const source = {name:'Test Golem', card_types:['artifact','creature'], power_toughness:'0/2', mana_cost:'{0}'};
  const options = {printing:{type_line:'Artifact Creature — Golem', colors:[], frame:'2003'}};
  const entry = {name:source.name, colors:[]};
  const details = {...source, type_line:'Artifact Creature - Golem', power:0, toughness:2};
  const queue = new CardGlintRenderQueue(async () => raster());
  const hand = await queue.render(cardGlintFace(source, options));
  const stack = (card, spell = entry) => queue.peek(cardGlintFace(frameCardForEntry(spell, card), options));
  assert.equal(stack(source), hand);
  assert.equal(stack(details), hand);
  assert.equal(stack({...details, power:1}), undefined);
  assert.equal(stack({...details, type_line:'Creature - Bird'}), undefined);
  assert.equal(stack({...details, oracle_text:'Flying'}), undefined);
  assert.equal(stack(details, {...entry, colors:['blue']}), undefined);
});

test('a deck and duplicate hand cards share one paint, while a changed cost or printing repaints',async()=>{
  const source={name:'Test',oracle_text:'Flying',card_types:['creature'],mana_cost:'{1}{U}',power_toughness:'2/1'};
  const live={...source,oracle_text:'Compiled wording',color_identity:['U'],id:1,stable_id:10};
  const face=(card,set='abc')=>handFrameFace(card,{source,imageUrl:'test.jpg',printing:{type_line:'Creature — Bird',set,colors:['U']}});
  let paints=0;
  const queue=new CardGlintRenderQueue(async()=>{paints++;return raster();});
  const deck=queue.render(face(source),{background:true,speculative:true});
  assert.equal(queue.render(face(live)),deck);
  assert.equal(queue.render(face({...live,id:2,stable_id:11})),deck);
  await deck;
  assert.equal(queue.peek(face(live)),await deck);
  assert.equal(paints,1);
  await queue.render(face({...live,display_mana_cost:'{U}'}));
  await queue.render(face(live,'xyz'));
  assert.equal(paints,3);
});

test('a long deck cannot evict visible canvases or keep painting beyond the frame budget',async()=>{
  const painted=[];
  const queue=new CardGlintRenderQueue(async face=>{painted.push(face.name);return raster();},{maxBytes:800});
  const prepaint=name=>queue.render(card(name),{background:true,speculative:true});
  await prepaint('dealt');
  const dealt=queue.peek(card('dealt'));
  await prepaint('later');
  await prepaint('beyond budget');
  assert.deepEqual(painted,['dealt','later']);
  await queue.render(card('new draw'));
  assert.equal(queue.peek(card('dealt')),dealt);
  assert.equal(queue.has(card('later')),false);
  assert.equal(queue.bytes,800);
});

test('a warmed translation changes only printed fields on the dealt hand card',async t=>{
  const original=globalThis.fetch;
  t.after(()=>{globalThis.fetch=original;});
  globalThis.fetch=async()=>Response.json({
    'test-bird':{name:'Ave',typeLine:'Criatura — Ave',oracleText:'Vuela.'},
  });
  const source={name:'Test Bird',oracle_text:'Flying',mana_cost:'{1}{U}'};
  const prepared=await warmLocalizedHandFrame(source,'es');
  assert.equal(prepared.name,'Ave');
  const live={...source,id:47,display_mana_cost:'{U}'};
  assert.deepEqual(peekLocalizedHandFrame(live,'es'),{...prepared,id:47,display_mana_cost:'{U}'});
  assert.equal(peekLocalizedHandFrame(live,'en'),live);
});

test('initial and updated board preparations include our hand first, every battlefield, and no hidden identities',()=>{
  const state={perspective:1,players:[{id:0,hand_cards:[card('Opponent secret')],battlefield:[card('Enemy field'),{...card('Face down'),face_down:true}]},
    {id:1,hand_cards:[card('Our hand'),card('Hidden card')],battlefield:[card('Our field')]}]};
  assert.deepEqual(cardGlintZoneCards(state).map(c=>c.name),['Our hand','Enemy field','Our field']);
  assert.deepEqual(cardGlintZoneCards({...state,perspective:null}).map(c=>c.name),['Enemy field','Our field']);
  assert.deepEqual(cardGlintZoneCards(null),[]);
});
test('public zone frames warm for every player and follow zone changes without hidden cards',()=>{
  const state={perspective:1,players:[
    {id:0,command_cards:[card('Enemy commander')],exile_cards:[card('Enemy exile'),{...card('Secret exile'),face_down:true}],graveyard_cards:[card('Enemy graveyard')]},
    {id:1,hand_cards:[card('Our hand')],battlefield:[card('Our field')],command_cards:[card('Our commander')],exile_cards:[card('Our exile'),card('Hidden card')],graveyard_cards:[card('Our graveyard')]},
  ]};
  assert.deepEqual(cardGlintZoneCards(state).map(c=>c.name),[
    'Our hand','Our field','Enemy commander','Our commander','Enemy exile','Our exile','Enemy graveyard','Our graveyard',
  ]);
  state.players[1].graveyard_cards.push(state.players[1].battlefield.pop());
  assert.deepEqual(cardGlintZoneCards(state).map(c=>c.name),[
    'Our hand','Enemy commander','Our commander','Enemy exile','Our exile','Enemy graveyard','Our graveyard','Our field',
  ]);
});
test('warming builds the exact foreground face, including the displayed reverse face and live snapshot',async()=>{
  const source={name:'Back',layout:'transform',card_faces:[{name:'Front'}, {...card('Back'),power:'3',toughness:'4'}]};
  const imageUrl='https://cards.scryfall.io/normal/back/a/b/test.jpg', printing={set:'isd',frame:'2003'};
  const actual=await prepareCardGlintFace(source,{resolveImage:async()=>imageUrl,resolvePrinting:async()=>printing});
  assert.deepEqual(actual,cardGlintFace(JSON.parse(cardFrameSnapshot(source)),{imageUrl,printing,faceIndex:1}));
});
test('foreground bypasses pending background work and joins an existing warm render',async()=>{
  const started=[],finish=new Map();
  const queue=new CardGlintRenderQueue(face=>new Promise(resolve=>{started.push(face.name);finish.set(face.name,()=>resolve(raster()));}));
  const a=queue.render(card('a'),{background:true}), b=queue.render(card('b'),{background:true});
  await flush();assert.deepEqual(started,['a']);
  const foreground=queue.render(card('visible'));await flush();assert.deepEqual(started,['a','visible']);
  assert.equal(queue.render(card('a')),a,'foreground joins in-flight background promise');
  finish.get('visible')();await foreground;await flush();assert.deepEqual(started,['a','visible']);
  finish.get('a')();await a;await flush();assert.deepEqual(started,['a','visible','b']);
  finish.get('b')();await b;
  assert.equal(queue.render(card('b')),b,'completed warming is reused');
});
test('failed renders retry and in-flight jobs survive completed-frame eviction',async()=>{
  let attempts=0;
  const queue=new CardGlintRenderQueue(async()=>{if(!attempts++)throw Error('temporary');return raster();},{maxBytes:400});
  await assert.rejects(queue.render(card('a')));await queue.render(card('a'));
  await queue.render(card('b'));assert.equal(queue.has(card('a')),false);assert.equal(queue.has(card('b')),true);
});
test('a crowded table does not cycle evicted frames back through the painter as priority passes',async()=>{
  const scheduled=[],painted=[];
  // Two full-size frames fit. The visible hand and its live spell take precedence.
  const queue=new CardGlintRenderQueue(async face=>{painted.push(face.name);return raster();},{maxBytes:800});
  const hand=card('Hand'), spell={...hand,stackSpell:true};
  const field=Array.from({length:24},(_,i)=>card('Permanent '+i));
  const preparer=new CardGlintPreparer({
    schedule:callback=>scheduled.push(callback),concurrency:1,
    prepare:async source=>source.stackSpell ? card('Live spell') : source,
    render:(face,options)=>queue.render(face,options),
  });
  const update=async cards=>{
    preparer.update(cards);
    while(scheduled.length)await scheduled.shift()();
  };
  await queue.render(hand);
  await update([hand,spell,...field]);
  assert.deepEqual(painted,['Hand','Live spell']);
  assert.ok(queue.peek(hand));
  // An explicit inspection still works, even when it evicts a prepared face.
  await queue.render(field[0]);
  await queue.render(field[1]);
  assert.equal(queue.has(card('Live spell')),false);
  for(let i=0;i<3;i++){
    await update([hand,...field]);
    await update([hand,spell,...field]);
  }
  assert.deepEqual(painted,['Hand','Live spell','Permanent 0','Permanent 1']);
  await queue.render(card('Live spell'));
  assert.ok(queue.peek(card('Live spell')));
  assert.equal(queue.bytes,800);
});

test('preparer replaces stale work, skips unchanged cards, warms live changes, and stops on disposal',async()=>{
  const scheduled=[],rendered=[];let release;
  const value=new CardGlintPreparer({concurrency:1,schedule:callback=>scheduled.push(callback),
    prepare:async card=>card.name==='slow'?await new Promise(resolve=>{release=()=>resolve(card);}):card,
    render:async(face,options)=>{assert.equal(options.background,true);rendered.push(face);}});
  value.update([card('a'),card('b')]);await scheduled.shift()();
  value.update([card('a'),card('c')]);await scheduled.shift()(); // stale b is discarded
  await scheduled.shift()();assert.deepEqual(rendered.map(c=>c.name),['a','c']);
  value.update([card('a'),card('c')]);assert.equal(scheduled.length,0);
  value.update([{...card('a'),power:'5'}]);await scheduled.shift()();assert.equal(rendered.at(-1).power,'5');
  value.update([card('slow')]);const running=scheduled.shift()();await flush();
  value.update([card('new board')]);release();await running;await scheduled.shift()();
  assert.equal(rendered.some(c=>c.name==='slow'),false);
  value.update([card('after dispose')]);value.dispose();await scheduled.shift()();
  assert.equal(rendered.some(c=>c.name==='after dispose'),false);
});
test('shared decoded assets retain upstream aliases and stay alive until all painters release them',async()=>{
  const loaded=[],closed=[];
  const cache=new CardGlintImageCache(async urls=>{
    const url=urls[0];loaded.push(url);const bitmap={width:4,height:4};
    return {images:new Map([[url,bitmap],[url+'-historical-detail',bitmap]]),dispose:()=>closed.push(url)};
  },{maxBytes:64});
  const signal=new AbortController().signal;
  const [a,b]=await Promise.all([cache.images(['frame'],signal),cache.images(['frame'],signal)]);
  assert.deepEqual(loaded,['frame']);assert.equal(a.images.get('frame'),b.images.get('frame'));
  assert.ok(a.images.has('frame-historical-detail'));
  const c=await cache.images(['art'],signal);c.dispose();
  assert.deepEqual(closed,['art'],'leased frame cannot be evicted');a.dispose();b.dispose();
  const d=await cache.images(['new'],signal);d.dispose();assert.ok(closed.includes('frame'));
});


test('failed printing lookups still prepare custom cards with default frames', async () => {
  const card={name:'Custom Golem',card_types:['artifact','creature'],power_toughness:'4/4'};
  const missing=await prepareCardGlintFace(card,{resolveImage:async()=>{throw new Error('not found');}});
  assert.equal(missing.frameStyle,'modern'); assert.equal(missing.artifact,true);
  const art='data:image/png;base64,custom-art';
  const noPrinting=await prepareCardGlintFace(card,{resolveImage:async()=>art,resolvePrinting:async()=>{throw new Error('offline');}});
  assert.equal(noPrinting.frameStyle,'modern'); assert.equal(noPrinting.illustration,art);
});

test('warming uses live inspector details, including explicitly removed abilities',async()=>{
  const snapshot={id:7,name:'Live land',card_types:['land'],oracle_text:'Printed ability'};
  const details={type_line:'Legendary Land — Mountain',compiled_text:[],abilities:[],flavor_text:'A quiet mountain.'};
  const face=await prepareCardGlintFace(snapshot,{resolveDetails:async()=>details,resolveImage:async()=>null});
  assert.equal(face.rulesText,'');
  assert.equal(face.typeLine,details.type_line);
  assert.deepEqual(face.frameColors,['R']);
  assert.equal(face.rulesParagraphs[0].runs[0].text,details.flavor_text);
});

test('superseded queued frames are skipped without delaying the latest frame',async()=>{
  let release;
  const painted=[];
  const queue=new CardGlintRenderQueue(async face=>{
    painted.push(face.name);
    if(face.name==='busy')await new Promise(resolve=>{release=resolve;});
    return raster();
  },{concurrency:1});
  const busy=queue.render(card('busy'));await flush();
  const controller=new AbortController();
  const stale=queue.render(card('intermediate'),{signal:controller.signal});
  const rejected=assert.rejects(stale,{name:'AbortError'});
  controller.abort();
  const latest=queue.render(card('final'));
  release();await Promise.all([busy,rejected,latest]);
  assert.deepEqual(painted,['busy','final']);
  assert.equal(queue.has(card('intermediate')),false);
});

test('cancelling one consumer preserves another consumer of the same frame',async()=>{
  const queue=new CardGlintRenderQueue(async()=>raster());
  const controller=new AbortController();
  const first=queue.render(card('shared'),{signal:controller.signal});
  const second=queue.render(card('shared'));
  controller.abort();
  assert.equal(first,second);
  assert.ok((await second).canvas);
});

test('superseded frames skip composition after the renderer library loads',async()=>{
  let loaded, composed=0;
  const queue=new CardGlintRenderQueue(async(_face,{throwIfObsolete})=>{
    await new Promise(resolve=>{loaded=resolve;});
    throwIfObsolete();composed++;return raster();
  });
  const controller=new AbortController();
  const pending=queue.render(card('old'),{signal:controller.signal});
  const rejected=assert.rejects(pending,{name:'AbortError'});
  await flush();controller.abort();loaded();await rejected;
  assert.equal(composed,0);
});


test('cache shares a printed color match but keeps live changes, indicators and rules distinct', async()=>{
  const queue=new CardGlintRenderQueue(async()=>raster());
  const printed=cardGlintFace({...card('Lórien Revealed'),type_line:'Sorcery',mana_cost:'{3}{U}{U}'});
  const live={...printed,currentColors:['U']};
  const warming=queue.render(printed,{background:true});
  assert.equal(queue.render(live),warming);
  const completed=await warming;
  assert.equal(queue.peek(live),completed);
  assert.deepEqual(live.currentColors,['U']);
  for(const changes of [{currentColors:[]},{currentColors:['R']},{frameColors:['R']},
    {colorIndicator:['U']},{rulesText:'Draw two cards.'},{illustration:'different'}]){
    assert.equal(queue.peek({...live,...changes}),undefined);
  }
  const pair={...printed,colors:['W','U']};
  assert.equal(queue.key(pair),queue.key({...pair,currentColors:['U','W']}));
  const colorless={...printed,colors:[]};
  assert.equal(queue.key(colorless),queue.key({...colorless,currentColors:[]}));
});

test('spell warming includes a single live version only for castable cards in our hand', () => {
  const source = {...card('Spell'),id:1};
  const other = {...card('Other'),id:2};
  const cast = object_id => ({kind:'cast_spell',object_id});
  const state = {perspective:0,players:[{id:0,hand_cards:[source,other]}, {id:1,hand_cards:[{...other,id:3}]}],
    decision:{kind:'priority',actions:[cast(1),cast(1),{...cast(2),payment_proven:false},cast(3)]}};
  assert.deepEqual(cardGlintPreparationCards(state),[source,{...source,stackSpell:true},other]);
});

test('activation warming uses the offered ability index and only visible, payable sources',async()=>{
  const source={...card('Test Wizard'),id:10};
  const activate={kind:'activate_ability',object_id:10,ability_index:1,label:'Activate Test Wizard: Draw'};
  const state={perspective:0,players:[{id:0,hand_cards:[source]},{id:1,hand_cards:[{...source,id:11}]}],
    decision:{kind:'priority',actions:[activate,{...activate,object_id:11},{...activate,kind:'activate_mana_ability'},
      {...activate,ability_index:0,payment_proven:false}]}};
  const pending=cardGlintPreparationCards(state);
  assert.equal(pending.length,2);
  assert.equal(pending[0],source);
  const face=await prepareCardGlintFace(pending[1],{resolveImage:async()=>null,
    resolveDetails:async()=>({ability_lines:[
      {kind:'activated',ability_index:0,text:'{T}: Mill a card.'},
      {kind:'activated',ability_index:1,text:'{T}: Draw a card.'},
    ]})});
  assert.equal(face.typeLine,'Activated ability');
  assert.equal(face.rulesText,'{T}: Draw a card.');
  assert.deepEqual(face.manaSymbols,[]);
});
