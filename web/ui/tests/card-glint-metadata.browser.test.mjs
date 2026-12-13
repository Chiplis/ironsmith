import test from 'node:test';
import assert from 'node:assert/strict';
import {chromium} from 'playwright';
import {createServer} from 'vite';

function watchFrame(node) {
  window.originalCanvas=node;
  window.frameRegressions=[];
  const surface=node.parentElement;
  window.frameObserver=new MutationObserver(records=>{
    for(const record of records){
      if(record.target===surface && surface.style.display==='none')
        window.frameRegressions.push('hidden canvas');
      for(const added of record.addedNodes){
        if(added.matches?.('.simple-card-frame') || added.querySelector?.('.simple-card-frame'))
          window.frameRegressions.push('remounted fallback');
      }
    }
  });
  window.frameObserver.observe(document.getElementById('root'),{subtree:true,childList:true,attributes:true,attributeFilter:['style']});
}

test('modern fallback keeps the art, short rules and stats in their final positions', {timeout:60000}, async()=>{
  const vite=await createServer({server:{host:'127.0.0.1',port:0},logLevel:'error'});
  await vite.listen();
  const browser=await chromium.launch();
  try {
    const page=await browser.newPage();
    await page.route('**/card-glint/**/magic-presentation.js',route=>route.abort());
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/card-glint.html?warm`);
    await page.evaluate(()=>{
      const lines=['Flash','Flying','Can block only creatures with flying.'];
      window.changeGlintCard({name:'Brazen Borrower',mana_cost:'{1}{U}{U}',card_types:['Creature'],
        oracle_text:lines.join('\n'),power:'3',toughness:'1',
        printing:{type_line:'Creature — Faerie Rogue',set:'soc',collector_number:'190',artist:'Eric Deschamps',security_stamp:'oval'}});
      window.setGlintRules({lines,actions:new Map()});
      window.showGlintFrame();
    });
    const frame=page.locator('[data-frame-mode="baked"]');
    await frame.waitFor();
    await page.evaluate(()=>document.fonts.ready);
    assert.equal(await frame.locator('.simple-card-frame__type').innerText(),'Creature — Faerie Rogue');
    assert.match(await frame.locator('.simple-card-frame__credit').textContent(),/Eric Deschamps/);
    const box=await frame.boundingBox();
    const art=await frame.locator('.simple-card-frame__art').boundingBox();
    const rules=await frame.locator('.card-frame-rules').boundingBox();
    const stats=await frame.locator('footer strong').boundingBox();
    const y=rect=>(rect.y-box.y)/box.height;
    assert.ok(Math.abs(y(art)-.114)<.005 && Math.abs(art.height/box.height-.443)<.005);
    assert.ok(Math.abs(y(rules)+rules.height/box.height/2-.773)<.01);
    assert.ok(Math.abs(y(stats)-.89)<.01 && rules.y+rules.height<stats.y);
    await page.evaluate(()=>{
      const lines=Array.from({length:14},(_,i)=>`Draw ${i+1} cards.`);
      window.changeGlintCard(card=>({...card,name:'A particularly long card name that has to fit beside the cost',oracle_text:lines.join('\n')}));
      window.setGlintRules({lines,actions:new Map([[13,[{id:'last'}]]])});
    });
    const last=frame.getByRole('button',{name:/Draw 14 cards/});
    await last.waitFor();
    assert.ok(await frame.locator('.simple-card-frame__rules').evaluate(node=>
      node.scrollHeight<=node.clientHeight && node.scrollWidth<=node.clientWidth));
    const end=await last.boundingBox();
    assert.ok(end.y+end.height<=stats.y,'last action clears the stats badge');
    await last.click();
    assert.equal(await page.evaluate(()=>window.glintActivated),'last');
  } finally {await browser.close();await vite.close();}
});

test('immediate field hover reveals one complete printing including flavor', {timeout:60000},async()=>{
  const vite=await createServer({server:{host:'127.0.0.1',port:0},logLevel:'error'});
  await vite.listen();
  const browser=await chromium.launch();
  let release;
  const gate=new Promise(resolve=>{release=resolve;});
  try {
    const page=await browser.newPage({reducedMotion:'no-preference'});
    let requests=0;
    await page.route('https://api.scryfall.com/cards/**',async route=>{
      requests++;
      await gate;
      await route.fulfill({json:{frame:'2015',rarity:'rare',flavor_text:'The first pages were still blank.'}});
    });
    await page.route('https://cards.scryfall.io/**',route=>route.fulfill({
      contentType:'image/svg+xml',body:'<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"/>',
    }));
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/card-preview-source.html`);
    const requested=page.waitForRequest('https://api.scryfall.com/cards/**');
    await page.getByAltText('Field card 1').hover();
    await requested;
    const preview=page.locator('[data-card-hover-preview][data-visible="true"]');
    await preview.locator('.simple-card-frame').waitFor();
    await preview.evaluate(node=>{
      window.reveals=[];
      new MutationObserver(records=>{
        for(const {target} of records) if(target.dataset.cardGlintFrame==='ready')
          window.reveals.push({fallback:!!node.querySelector('.card-frame-fallback, .simple-card-frame__rules > *')});
      }).observe(node,{subtree:true,attributes:true,attributeFilter:['data-card-glint-frame']});
    });
    // Cross the former two-second provisional paint deadline.
    await page.waitForTimeout(2300);
    assert.equal(await preview.locator('[data-card-glint-frame="ready"]').count(),0);
    release();
    await preview.locator('[data-card-glint-frame="ready"]').waitFor();
    await preview.locator('.simple-card-frame').waitFor({state:'detached'});
    assert.equal(requests,1,'the preview shares the frame printing lookup');
    const reveals=await page.evaluate(()=>window.reveals);
    assert.deepEqual(reveals,[{fallback:false}],'the first ready frame immediately replaces the fallback rules');
    const hasFlavor=await preview.locator('[data-card-glint-frame="ready"]').evaluate(canvas=>{
      // This card has only one short keyword. The lower half of the rules
      // window has ink only when the printing supplied its flavor text.
      const pixels=canvas.getContext('2d').getImageData(canvas.width*.12,canvas.height*.80,
        canvas.width*.7,canvas.height*.08).data;
      for(let i=0;i<pixels.length;i+=4)if(pixels[i]<90&&pixels[i+1]<90&&pixels[i+2]<90&&pixels[i+3]>200)return true;
      return false;
    });
    assert.ok(hasFlavor,'the first painted face includes flavor text');
  } finally {release();await browser.close();await vite.close();}
});

test('a hand frame survives late art, the printing timeout and a held upgrade', {timeout:90000}, async()=>{
  const vite=await createServer({server:{host:'127.0.0.1',port:0},logLevel:'error'});
  await vite.listen();
  const browser=await chromium.launch();
  let release;
  const printing=new Promise(resolve=>{release=resolve;});
  try {
    const page=await browser.newPage();
    const id='22222222-2222-2222-2222-222222222222';
    await page.route('https://api.scryfall.com/cards/'+id,async route=>{
      await printing;
      await route.fulfill({json:{id,frame:'1997',type_line:'Creature — Human Wizard',rarity:'rare'}});
    });
    await page.route('https://cards.scryfall.io/**',route=>route.fulfill({
      contentType:'image/svg+xml',body:'<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect width="100" height="100" fill="blue"/></svg>',
    }));
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/card-glint.html?warm&hand`);
    await page.evaluate(()=>{
      window.changeGlintCard(card=>({...card,id:1,type_line:undefined,card_types:['Creature']}));
      window.showGlintFrame();
    });
    const canvas=page.locator('[data-card-glint-frame="ready"]');
    await canvas.waitFor();
    await page.locator('.simple-card-frame').waitFor({state:'detached'});
    await canvas.evaluate(watchFrame);
    const original=await canvas.evaluate(node=>node.toDataURL());
    await page.evaluate(id=>window.setGlintArt(`https://cards.scryfall.io/normal/front/2/2/${id}.jpg`),id);
    await page.waitForTimeout(2300);
    assert.equal(await canvas.evaluate(node=>node.toDataURL()),original,'no interim undecorated paint');
    await page.evaluate(()=>window.holdGlintUpgrade(true));
    release();
    await page.waitForFunction(()=>window.isGlintPrintingReady());
    assert.equal(await canvas.evaluate(node=>node.toDataURL()),original);
    await page.evaluate(()=>window.holdGlintUpgrade(false));
    await page.waitForFunction(()=>{
      const node=window.originalCanvas;
      const [r,g,b]=node.getContext('2d').getImageData(node.width/2,node.height/3,1,1).data;
      return r<50 && g<50 && b>200;
    });
    assert.equal(await canvas.evaluate(node=>node===window.originalCanvas),true);
    assert.match(await canvas.getAttribute('aria-label'),/Human Wizard/);
    assert.deepEqual(await page.evaluate(()=>window.frameRegressions),[]);
  } finally {
    release();
    await browser.close();
    await vite.close();
  }
});

test('card-glint renders and activates while printing metadata is pending', {timeout:60000}, async () => {
  const vite = await createServer({server:{host:'127.0.0.1',port:0},logLevel:'error'});
  await vite.listen();
  const browser = await chromium.launch();
  let releaseMetadata;
  const gate = new Promise(resolve => { releaseMetadata = resolve; });
  try {
    const page = await browser.newPage();
    const id = '11111111-1111-1111-1111-111111111111';
    let requested = false;
    await page.route('https://api.scryfall.com/sets/tmp',route=>route.fulfill({json:{}}));
    await page.route(`https://api.scryfall.com/cards/${id}`, async route => {
      requested = true;
      await gate;
      await route.fulfill({json:{id,frame:'1997',rarity:'rare',set:'tmp'}});
    });
    await page.route('https://cards.scryfall.io/**', route => route.fulfill({
      contentType:'image/svg+xml',body:'<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect width="100" height="100" fill="blue"/></svg>',
    }));
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/card-glint.html?warm`);
    await page.waitForFunction(() => window.setGlintArt);
    await page.evaluate(id => {
      window.setGlintArt(`https://cards.scryfall.io/normal/front/1/1/${id}.jpg`);
      window.showGlintFrame();
    }, id);
    await page.locator('[data-card-glint-frame="ready"]').waitFor({timeout:45000});
    assert.ok(requested, 'metadata request is still pending');
    await page.getByRole('button',{name:'Glint Test Adept: {T}: Draw a card.'}).click();
    assert.equal(await page.evaluate(() => window.glintActivated), 'draw');
    const frame = page.locator('canvas[data-card-glint-frame]');
    const before = await frame.evaluate(canvas => canvas.toDataURL());
    await page.locator('.card-frame-fallback').waitFor({state:'detached'});
    await frame.evaluate(watchFrame);
    await page.evaluate(()=>window.holdGlintUpgrade(true));
    releaseMetadata();
    await page.waitForFunction(()=>window.isGlintPrintingReady());
    assert.equal(await frame.evaluate(canvas=>canvas.toDataURL()),before,'interaction holds the completed cosmetic upgrade');
    assert.deepEqual(await page.evaluate(()=>window.frameRegressions),[]);
    await page.evaluate(()=>window.holdGlintUpgrade(false));
    await page.waitForFunction(before => {
      const canvas = document.querySelector('[data-card-glint-frame="ready"]');
      return canvas && canvas.toDataURL() !== before;
    }, before);
    assert.deepEqual(await page.evaluate(()=>window.frameRegressions),[],'metadata never hides the existing frame or remounts its fallback');
    await page.evaluate(()=>{
      window.frameObserver.disconnect();
      window.holdGlintUpgrade(true);
      window.changeGlintCard(card=>({...card,oracle_text:'{T}: Gain 2 life.',power:'5'}));
    });
    await page.getByRole('img',{name:/Gain 2 life/}).waitFor();
    await page.getByRole('button',{name:'Glint Test Adept: {T}: Gain 2 life.'}).waitFor();
    assert.equal(await page.getByRole('button',{name:'Glint Test Adept: {T}: Draw a card.'}).count(),0,'old hit targets do not survive a rules update');
  } finally {
    releaseMetadata();
    await browser.close();
    await vite.close();
  }
});

test('cold cards defer text motion during interaction and skip it for reduced motion and cache hits', {timeout:60000}, async()=>{
  const vite=await createServer({server:{host:'127.0.0.1',port:0},logLevel:'error'});
  await vite.listen();const browser=await chromium.launch();
  try{
    for(const reducedMotion of ['no-preference','reduce']){
      const page=await browser.newPage({reducedMotion});
      let release;
      const gate=new Promise(resolve=>{release=resolve;});
      await page.route('**/card-glint/**/magic-presentation.js',async route=>{await gate;await route.continue();});
      try{
        await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/card-glint.html`);
        await page.locator('.card-frame-fallback').waitFor();
        await page.evaluate(()=>{
          window.holdGlintUpgrade(true);
          window.originalFallback=document.querySelector('.card-frame-fallback');
          const surface=document.querySelector('[data-card-glint-frame]');
          new MutationObserver(()=>{
            if(surface.dataset.cardGlintFrame==='ready')
              window.readyObservation={fallback:window.originalFallback.isConnected,
                paper:!!document.querySelector('.card-frame-old-paper[inert]'),
                moving:!!document.querySelector('.card-frame-text-motion')};
          }).observe(surface,{attributes:true,attributeFilter:['data-card-glint-frame']});
        });
        release();
        await page.evaluate(()=>window.warmGlintFrame());
        assert.equal(await page.locator('[data-card-glint-frame="ready"]').count(),0,'initial cosmetic upgrade waits while held');
        assert.equal(await page.evaluate(()=>document.querySelector('.card-frame-fallback')===window.originalFallback),true);
        await page.evaluate(()=>window.holdGlintUpgrade(false));
        await page.locator('[data-card-glint-frame="ready"]').waitFor();
        assert.deepEqual(await page.evaluate(()=>window.readyObservation),
          {fallback:false,paper:reducedMotion!=='reduce',moving:reducedMotion!=='reduce'});
        await page.getByRole('button',{name:'Glint Test Adept: {T}: Draw a card.'}).click();
        assert.equal(await page.evaluate(()=>window.glintActivated),'draw');
        await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/card-glint.html?warm`);
        await page.waitForFunction(()=>window.warmGlintFrame);
        await page.evaluate(()=>window.warmGlintFrame());
        await page.evaluate(()=>{window.holdGlintUpgrade(true);window.showGlintFrame();});
        await page.locator('[data-card-glint-frame="ready"]').waitFor();
        assert.equal(await page.locator('.card-frame-fallback,.card-frame-old-paper,.card-frame-text-motion').count(),0,'cached first paint bypasses the fallback and motion');
      }finally{release();await page.close();}
    }
  }finally{await browser.close();await vite.close();}
});

for(const rewrap of [false,true])test(`paragraph motion ${rewrap?'localizes changed line breaks':'preserves matching line breaks'} before revealing flavor`,{timeout:60000},async()=>{
  const vite=await createServer({server:{host:'127.0.0.1',port:0,watch:null},logLevel:'error'});
  await vite.listen();
  const browser=await chromium.launch();
  try {
    const page=await browser.newPage({reducedMotion:'no-preference'});
    const now=Date.now();
    await page.clock.install({time:now});
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/card-glint.html?warm`);
    await page.evaluate(rewrap=>{
      const lines=['{1}{U}, {T}: Draw a card, then discard a card unless you control an Island.',
        'Whenever you draw your second card each turn, this creature gains flying until end of turn.'];
      const flavor_text='Every book opens a different door.'+(rewrap
        ?' Some reveal forgotten paths across the sea, while others lead us deeper into the unknown.':'');
      window.changeGlintCard(card=>({...card,oracle_text:lines.join('\n'),printing:{flavor_text}}));
      window.setGlintRules({lines,actions:new Map([[0,[{id:'draw'}]]])});
      window.holdGlintUpgrade(true);
      window.showGlintFrame();
      // Observe actual draw calls, including transforms, without replacing
      // the renderer or depending on a screenshot at a particular time.
      window.inkFrames=[];
      const proto=CanvasRenderingContext2D.prototype;
      const draw=proto.drawImage,fill=proto.fillText,divider=proto.fillRect,rect=proto.rect;
      proto.fillRect=function(...args){
        if(this.canvas.className==='card-frame-text-motion')window.inkFrames.at(-1).divider=this.globalAlpha;
        return divider.apply(this,args);
      };
      proto.rect=function(...args){
        if(this.canvas.className==='card-frame-text-motion')window.inkFrames.at(-1).mask=args[3];
        return rect.apply(this,args);
      };
      proto.drawImage=function(...args){
        if(this.canvas.className==='card-frame-text-motion'){
          if(args.length===3)window.inkFrames.push({words:[],symbols:[],paper:this.globalAlpha,mode:this.globalCompositeOperation});
          else window.inkFrames.at(-1).symbols.push(this.globalAlpha);
        }
        return draw.apply(this,args);
      };
      proto.fillText=function(word,...rest){
        if(this.canvas.className==='card-frame-text-motion'){
          const {a,d,e,f}=this.getTransform();
          const frame=window.inkFrames.at(-1);
          if(this.font.includes('italic'))frame.flavor=this.globalAlpha;
          else frame.words.push({word,x:e,y:f,width:a,scale:d,alpha:this.globalAlpha});
        }
        return fill.call(this,word,...rest);
      };
    },rewrap);
    await page.locator('.simple-card-frame').waitFor();
    await page.evaluate(()=>document.fonts.ready);
    await page.locator('#root>div').evaluate(node=>{node.style.transform='rotate(-7deg) scale(.65)';});
    await page.clock.pauseAt(now+60000);
    await page.evaluate(()=>window.holdGlintUpgrade(false));
    await page.locator('[data-card-glint-frame=ready]').waitFor();
    await page.clock.runFor(336);
    await page.clock.resume();
    assert.equal(await page.locator('.card-frame-text-motion').count(),0);
    const frames=await page.evaluate(()=>window.inkFrames);
    assert.ok(frames.length>=20,'flavor reveal extends the transition to 320ms');
    assert.equal(frames[0].paper,0);
    assert.ok(frames.some(({paper})=>paper>0 && paper<1),'new paper fades in behind the words');
    assert.ok(frames.every(({paper,mode},i)=>mode==='copy' && (!i || paper>=frames[i-1].paper)));
    assert.equal(await page.locator('.card-frame-old-paper').count(),0);
    const repeated=word=>/^card,?$/.test(word.word);
    for(const {words,symbols} of frames){
      assert.deepEqual(symbols,[1,1,1]);
      assert.equal(words.filter(repeated).length,3);
      assert.ok(words.every(w=>w.alpha===1 && w.width>0 && w.scale>0));
    }
    const first=frames[0].words.filter(repeated);
    const last=frames.at(-1).words.filter(repeated);
    const xs=frames.map(frame=>frame.words.filter(repeated)[1].x);
    assert.equal(xs.filter((x,i)=>i && Math.abs(x-xs[i-1])>100).length,rewrap?1:0,
      'no individual word flies across the card');
    assert.ok(first[0].y>last[0].y,'rules lift to make room');
    if(!rewrap){
      const relative=([a,b])=>[(b.x-a.x)/a.width,(b.y-a.y)/a.scale];
      const expected=relative(first);
      for(const {words} of frames){
        const offsets=relative(words.filter(repeated));
        assert.ok(offsets.every((value,i)=>Math.abs(value-expected[i])<.001),'paragraph moves as one block');
      }
    }
    assert.ok(frames.some(frame=>frame.divider>0 && frame.divider<1 && !frame.flavor));
    const reveal=frames.filter(frame=>frame.flavor>0);
    assert.ok(reveal.length>1 && reveal[0].flavor<.1 && reveal.at(-1).flavor>.9);
    assert.ok(reveal[0].mask<reveal.at(-1).mask,'mask expands downwards');
    for(const frame of reveal)assert.deepEqual(frame.words,frames.at(-1).words,'rules settle before flavor');
    assert.equal(frames.at(-1).paper,1);
    await page.getByRole('button',{name:/Glint Test Adept: .*Draw a card/}).first().click();
    assert.equal(await page.evaluate(()=>window.glintActivated),'draw');
  } finally {await browser.close();await vite.close();}
});

test('a new card interrupts a retro hand reveal without leaving the previous ink on top',{timeout:60000},async()=>{
  const vite=await createServer({server:{host:'127.0.0.1',port:0,watch:null},logLevel:'error'});
  await vite.listen();
  const browser=await chromium.launch();
  try {
    const page=await browser.newPage({reducedMotion:'no-preference'});
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/card-glint.html?warm&hand`);
    await page.evaluate(()=>{
      window.changeGlintCard(card=>({...card,printing:{frame:'1997',set:'tmp'}}));
      const root=document.getElementById('root');
      const observer=new MutationObserver(()=>{
        const layer=root.querySelector('.card-frame-text-motion');
        if(!window.oldLayer && layer){
          window.oldLayer=layer;
          window.holdGlintUpgrade(true);
          window.changeGlintCard(card=>({...card,id:2,name:'Another Card',oracle_text:'Flying'}));
        }
        if(window.oldLayer && root.querySelector('[aria-label="Another Card"]')){
          window.interrupted=!window.oldLayer.isConnected && !root.querySelector('.card-frame-old-paper');
          observer.disconnect();
        }
      });
      observer.observe(root,{childList:true,subtree:true});
      window.showGlintFrame();
    });
    await page.waitForFunction(()=>window.interrupted!=null);
    assert.ok(await page.evaluate(()=>window.interrupted));
  } finally {await browser.close();await vite.close();}
});

test('lands use prepared paper in hand and on hover, including large symbols and textless retro frames',{timeout:90000},async()=>{
  const vite=await createServer({server:{host:'127.0.0.1',port:0,watch:null},logLevel:'error'});
  await vite.listen();
  const browser=await chromium.launch();
  try {
    for(const mode of ['hand','inspector']){
      const page=await browser.newPage({reducedMotion:'no-preference'});
      const errors=[];
      page.on('pageerror',error=>errors.push(error.message));
      page.on('console',message=>{if(message.text().includes('Text motion unavailable'))errors.push(message.text());});
      await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/card-glint.html?warm&${mode}`);
      await page.evaluate(()=>{
        const proto=CanvasRenderingContext2D.prototype;
        const draw=proto.drawImage,fill=proto.fillText;
        proto.drawImage=function(...args){
          if(this.canvas.className==='card-frame-text-motion' && args.length===3)
            window.landFrames.push({alpha:this.globalAlpha,text:[]});
          return draw.apply(this,args);
        };
        proto.fillText=function(text,...args){
          if(this.canvas.className==='card-frame-text-motion')window.landFrames.at(-1).text.push(text);
          return fill.call(this,text,...args);
        };
      });
      for(const card of [
        {name:'Wasteland',type_line:'Land',oracle_text:'{T}: Add {C}.\n{T}, Sacrifice this land: Destroy target nonbasic land.',printing:{set:'ema',frame:'2015'}},
        {name:'Forest',type_line:'Basic Land — Forest',oracle_text:'({T}: Add {G}.)',printing:{set:'m21',frame:'2015'}},
        {name:'Mountain',type_line:'Basic Land — Mountain',oracle_text:'',printing:{set:'tmp',frame:'1997'}},
      ]){
        await page.evaluate(card=>{
          window.landFrames=[];
          window.holdGlintUpgrade(true);
          window.changeGlintCard(card);
          const lines=card.oracle_text.split('\n').filter(Boolean);
          window.setGlintRules({lines,actions:new Map()});
          window.showGlintFrame();
        },card);
        const fallback=page.locator('.card-frame-fallback');
        await fallback.waitFor();
        await page.evaluate(()=>window.holdGlintUpgrade(false));
        await fallback.waitFor({state:'detached'});
        await page.locator('[data-card-glint-frame=ready]').waitFor();
        await page.locator('.card-frame-text-motion').waitFor({state:'detached'});
        const frames=await page.evaluate(()=>window.landFrames);
        assert.deepEqual(errors,[]);
        assert.equal(frames[0]?.alpha,0,`${card.name} should transition in ${mode}`);
        assert.ok(frames.some(({alpha})=>alpha>0 && alpha<1));
        if(card.name==='Wasteland')assert.ok(frames.every(({text})=>text.includes('Destroy')));
        if(card.name==='Forest')assert.ok(frames.every(({text})=>!text.includes('Add')));
        assert.equal(await page.locator('.card-frame-old-paper').count(),0);
      }
      await page.close();
    }
  } finally {await browser.close();await vite.close();}
});
