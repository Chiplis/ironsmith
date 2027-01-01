import {readFile} from 'node:fs/promises';
import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';
test('Build searches into the editor and adds catalog cards or edited drafts', {timeout:60000}, async () => {
 const vite=await createServer({server:{host:'127.0.0.1',port:0,hmr:false},logLevel:'silent'});await vite.listen();const browser=await chromium.launch();
 try {
  const page=await browser.newPage({viewport:{width:1440,height:900}});
  // Renderer coverage lives in card-glint-build; keep editor tests independent of GPU startup.
  await page.route(/\/card-glint\/[^/]+\/(?:magic|local)\.css(?:\?|$)/,r=>r.abort());
  await page.route('https://**',r=>r.abort());
  await page.route(/\/cards\/[^/]+\.json(?:\?|$)/,r=>r.fulfill({status:404,body:''}));
  await page.route('**/cards/yavimaya-cradle-of-growth.json*',async r=>r.fulfill({json:JSON.parse(await readFile(new URL('../public/cards/yavimaya-cradle-of-growth.json',import.meta.url)))}));
  await page.route('**/cards/lightning-bolt.json*',async r=>r.fulfill({json:JSON.parse(await readFile(new URL('../public/cards/lightning-bolt.json',import.meta.url)))}));
  await page.route('https://api.scryfall.com/**',r=>r.fulfill({json:{name:'Lightning Bolt',type_line:'Instant',mana_cost:'{R}',oracle_text:'Lightning Bolt deals 3 damage to any target.',layout:'normal',games:['paper'],border_color:'black',set_type:'expansion'}}));
  await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/build-workspace.html`,{waitUntil:'domcontentloaded'});
  await page.getByRole('button',{name:'Build',exact:true}).click();
  const dialog=page.getByRole('dialog');
  const layoutPicker=dialog.getByRole('combobox',{name:'Layout',exact:true});
  await layoutPicker.click();
  const layoutOptions=page.getByRole('option');
  const labels=await layoutOptions.allTextContents();
  assert.equal(labels.length,11);
  assert.deepEqual(labels,[...labels].sort((a,b)=>a.localeCompare(b)));
  assert.equal(await layoutOptions.locator('.size-6').count(),11,'every layout retains its icon');
  await page.getByRole('option',{name:'Single',exact:true}).click();

  assert.equal(await dialog.getByText('Forge',{exact:true}).count(),0);
  assert.equal(await dialog.getByRole('tab',{name:'Search cards'}).count(),0);
  assert.equal(await dialog.getByText('Placement',{exact:true}).count(),0);
  const footer=dialog.locator('.build-card-toolbar-actions');
  await footer.getByRole('combobox',{name:'Zone',exact:true}).selectOption('hand');
  assert.equal(await footer.getByRole('combobox',{name:'Player',exact:true}).count(),1);
  const searchBounds=await dialog.getByRole('searchbox', { name: 'Search cards', exact: true }).boundingBox();
  const addBounds=await footer.getByRole('button',{name:'Add to game',exact:true}).boundingBox();
  assert.ok(searchBounds.y < 64, 'Card search is in the compact navigation row');
  assert.ok(addBounds.y > 830 && addBounds.y + addBounds.height <= 900, 'Add stays in the bottom bar');
  const slider = dialog.getByRole('slider', { name: 'Card fidelity threshold' });
  assert.equal(await slider.getAttribute('aria-valuenow'), '0');
  await slider.press('ArrowRight');
  assert.equal(await slider.getAttribute('aria-valuenow'), '1');
  await slider.press('Home');
  assert.equal(await slider.getAttribute('aria-valuenow'), '0');
  await dialog.getByRole('searchbox', { name: 'Search cards', exact: true }).fill('Yavimaya');
  await dialog.getByRole('button',{name:'Yavimaya, Cradle of Growth',exact:true}).click();
  await page.waitForFunction(()=>document.querySelector('.card-forge-inline-name')?.value==='Yavimaya, Cradle of Growth');
  await page.waitForTimeout(300);
  assert.equal(await dialog.getByRole('textbox',{name:'Card name',exact:true}).inputValue(),'Yavimaya, Cradle of Growth');
  assert.equal(await dialog.getByLabel('Power',{exact:true}).count(), 0);
  await dialog.getByRole('button',{name:'Type line',exact:true}).click();
  const allStats = page.getByRole('checkbox',{name:'Show all stats'});
  assert.equal(await page.getByRole('checkbox',{name:'Land',exact:true}).getAttribute('aria-checked'),'true');
  await allStats.check();
  for (const stat of ['Power', 'Toughness', 'Loyalty', 'Defense']) {
    assert.ok(await page.getByRole(/Power|Tough/.test(stat) ? 'textbox' : 'spinbutton',{name:stat,exact:true}).isVisible());
  }
  await allStats.uncheck();
  await page.keyboard.press('Escape');
  assert.equal(await dialog.getByLabel('Power',{exact:true}).count(), 0);
  assert.equal(await dialog.locator('.card-forge-status--error').count(),0);
  await dialog.getByRole('button',{name:'Add to game',exact:true}).click();
  assert.deepEqual(await page.evaluate(()=>window.lastAdded),{catalog:[0,'Yavimaya, Cradle of Growth','hand',false]});
  await page.getByRole('button',{name:'Build',exact:true}).click();
  await dialog.getByRole('searchbox', { name: 'Search cards', exact: true }).fill('Lightning');
  await dialog.getByRole('button',{name:'Lightning Bolt',exact:true}).click();
  await dialog.getByRole('button',{name:'Add to game',exact:true}).waitFor();
  await page.screenshot({path:'test-results/build-workspace.png'});
  await dialog.getByRole('button',{name:'Add to game',exact:true}).click();
  assert.deepEqual(await page.evaluate(()=>window.lastAdded),{catalog:[0,'Lightning Bolt','hand',false]});
  await page.getByRole('button',{name:'Build',exact:true}).click();
  await dialog.getByRole('textbox',{name:'Card name',exact:true}).fill('Edited Bolt');
  await dialog.getByRole('button',{name:'Add to game',exact:true}).click();
  await page.waitForFunction(() => window.lastAdded?.custom);
  assert.equal((await page.evaluate(()=>window.lastAdded)).custom.draft.faces[0].name,'Edited Bolt');
  assert.equal((await page.evaluate(()=>window.lastAdded)).custom.zoneName,'hand');
 } finally {await browser.close();await vite.close();}
});

test('Build edits and adds baked cards while art is stalled, and ignores stale selections', {timeout: 60000}, async () => {
 const vite=await createServer({server:{host:'127.0.0.1',port:0,hmr:false},logLevel:'silent'});
 await vite.listen();
 const browser=await chromium.launch();
 try {
  const page=await browser.newPage({viewport:{width:1440,height:900}});
  const sourceRequests=[];
  const artRequests=[];
  await page.route(/\/card-glint\/[^/]+\/(?:magic|local)\.css(?:\?|$)/,route=>{artRequests.push(route.request().url());});
  await page.route(/\/cards\/[^/]+\.json(?:\?|$)/,route=>{sourceRequests.push(route.request().url());return route.abort();});
  // Leave all third-party art, printing, font and frame requests pending.
  await page.route('https://**',route=>{artRequests.push(route.request().url());});
  await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/build-workspace.html`,{waitUntil:'domcontentloaded'});
  const payload=JSON.parse(await readFile(new URL('../public/cards/yavimaya-cradle-of-growth.json',import.meta.url)));
  await page.evaluate(async payload=>{
   const {installEmbeddedCardCatalog}=await import('/src/lib/embedded-card-catalog.js');
   window.holdBuildSource=false;
   installEmbeddedCardCatalog({ready:Promise.resolve(),getIndexJson:()=>({cards:[]}),getSourceJson:()=>{
    if(window.holdBuildSource)return new Promise(resolve=>{window.releaseBuildSource=()=>resolve(payload);});
    return payload;
   }});
  },payload);
  await page.getByRole('button',{name:'Build',exact:true}).click();
  const dialog=page.getByRole('dialog');
  const search=dialog.getByRole('searchbox', { name: 'Search cards', exact: true });
  const name=dialog.getByRole('textbox',{name:'Card name',exact:true});
  await search.fill('Yavimaya');
  await dialog.getByRole('button',{name:'Yavimaya, Cradle of Growth',exact:true}).click();
  await page.waitForFunction(()=>document.querySelector('.card-forge-inline-name')?.value==='Yavimaya, Cradle of Growth');
  await name.fill('Edited while art loads');
  await search.fill('Light');
  assert.equal(await name.inputValue(),'Edited while art loads');
  await dialog.getByRole('button',{name:'Add to game',exact:true}).click();
  await page.waitForFunction(() => window.lastAdded?.custom);
  assert.equal((await page.evaluate(()=>window.lastAdded)).custom.draft.faces[0].name,'Edited while art loads');
  assert.deepEqual(sourceRequests,[],'baked card rules never fetch card JSON');
  assert.ok(artRequests.length,'art dependencies remain pending during editing and adding');

  await page.getByRole('button',{name:'Build',exact:true}).click();
  await page.evaluate(()=>{window.holdBuildSource=true;});
  await search.fill('Yavimaya');
  await dialog.getByRole('button',{name:'Yavimaya, Cradle of Growth',exact:true}).click();
  await page.waitForFunction(()=>typeof window.releaseBuildSource==='function');
  await search.fill('Lightning');
  assert.equal(await search.inputValue(),'Lightning','search remains editable during a source lookup');
  await name.fill('Keep my newer edit');
  await page.evaluate(()=>window.releaseBuildSource());
  await page.waitForTimeout(250);
  assert.equal(await name.inputValue(),'Keep my newer edit','late selection cannot overwrite edits');
 } finally {await browser.close();await vite.close();}
});

test('Build shares its card search with Sets and keeps separate set and format drafts', { timeout: 60000 }, async t => {
 const vite = await createServer({ server: { host: '127.0.0.1', port: 0, hmr: false }, logLevel: 'silent' });
 await vite.listen(); t.after(() => vite.close());
 const browser = await chromium.launch(); t.after(() => browser.close());
 const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
 await page.route('https://**', r => r.abort());
 await page.addInitScript(() => {
   const request = indexedDB.open('ironsmith-custom-cards-v1', 3);
   request.onupgradeneeded = () => {
     for (const [name, keyPath] of [['cards', 'id'], ['mechanics', 'keyword'], ['tokens', 'key']]) {
       if (!request.result.objectStoreNames.contains(name)) request.result.createObjectStore(name, { keyPath });
     }
   };
   request.onsuccess = () => {
     const tx = request.result.transaction('cards', 'readwrite');
     tx.objectStore('cards').put({ id: 'saved:community mage', draft: { faces: [{ name: 'Community Mage' }] }, savedAt: 0 });
     tx.oncomplete = () => request.result.close();
   };
 });
 await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/build-workspace.html`, { waitUntil: 'domcontentloaded' });
 await page.getByRole('button', { name: 'Build', exact: true }).click();
 await page.getByRole('tab', { name: 'Sets', exact: true }).click();
 await page.getByLabel('Custom set name', { exact: true }).fill('Friday cards');
 await page.getByRole('searchbox', { name: 'Search cards', exact: true }).fill('Lightning');
 await page.getByRole('button', { name: 'Lightning Bolt', exact: true }).click();
 await page.getByRole('button', { name: 'Remove Lightning Bolt', exact: true }).waitFor();
 await page.getByRole('searchbox', { name: 'Search cards', exact: true }).fill('Community Mage');
 await page.getByRole('button', { name: 'Community Mage · Custom', exact: true }).click();
 await page.getByRole('button', { name: 'Save set', exact: true }).click();
 await page.getByRole('status').filter({ hasText: 'Set saved.' }).waitFor();
 await page.getByRole('tab', { name: 'Formats', exact: true }).click();
 await page.getByLabel('Community format name').fill('Friday format');
 await page.getByLabel('Add custom set', { exact: true }).selectOption('0');
 await page.getByRole('button', { name: 'Save format', exact: true }).click();
 await page.getByRole('status').filter({ hasText: 'Format saved.' }).waitFor();
 await page.screenshot({ path: '/tmp/build-formats.png' });
 await page.getByRole('tab', { name: 'Sets', exact: true }).click();
 assert.equal(await page.getByLabel('Custom set name', { exact: true }).inputValue(), 'Friday cards');
 await page.getByRole('button', { name: 'Remove Community Mage', exact: true }).waitFor();
 await page.screenshot({ path: '/tmp/build-sets.png' });
 await page.setViewportSize({ width: 390, height: 844 });
 await page.screenshot({ path: '/tmp/build-sets-mobile.png' });
 assert.equal(await page.locator('.community-format-editor:visible').evaluate(el => el.scrollWidth <= el.clientWidth), true);
});
