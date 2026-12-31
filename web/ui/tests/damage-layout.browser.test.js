import test from 'node:test';
import assert from 'node:assert/strict';
import {chromium} from 'playwright';
import {createServer} from 'vite';
test('compact battlefield shows loyalty once and marked damage beside P/T on a three-copy pile',async()=>{
 const vite=await createServer({server:{host:'127.0.0.1',port:0},logLevel:'silent'});await vite.listen();const browser=await chromium.launch();
 try {const page=await browser.newPage({viewport:{width:1100,height:700}});await page.route('https://**/*',r=>r.fulfill({status:404,body:''}));
 await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/damage-layout.html`, { waitUntil: 'domcontentloaded', timeout: 90000 });
 const cards=page.locator('.game-card');await cards.nth(2).waitFor();
 assert.equal(await cards.nth(0).locator('.arena-permanent-stat').innerText(),'5');
 assert.equal(await cards.nth(0).locator('.battlefield-counter-rail').count(),0);
 assert.equal(await cards.nth(1).locator('.battlefield-damage-badge').innerText(),'1');
 assert.equal(await cards.nth(2).locator('.battlefield-damage-badge').count(),0);
 const creature = cards.nth(1);
 // An idle creature should not keep a filter surface or blur the backdrop
 // through its badges. Both kinds of flash must still work on demand.
 const filters = await creature.evaluate(async card => {
   const { animateEffect } = await import('/src/lib/motion/native-effects.js');
   const filter = () => getComputedStyle(card).filter;
   const badges = [...card.querySelectorAll('.battlefield-pt-badge, .battlefield-group-badge')];
   const idle = filter();
   card.classList.add('control-change-arrival');
   const arrival = filter();
   card.classList.remove('control-change-arrival');
   const flash = animateEffect(card, {
     '--card-flash-brightness': 1.5, '--card-flash-saturate': 1.4, duration: 200, ease: 'linear',
   });
   flash.pause();
   flash.currentTime = 100;
   const damage = filter();
   flash.cancel();
   return { idle, arrival, damage, after: filter(), blurred: badges.some(node => getComputedStyle(node).backdropFilter !== 'none') };
 });
 assert.deepEqual(filters, {
   idle: 'none', arrival: 'brightness(1.45) saturate(1)', damage: 'brightness(1.25) saturate(1.2)',
   after: 'none', blurred: false,
 });
 for (const width of [150, 90, 64]) {
  await creature.evaluate((card, width) => { card.style.width = card.style.minWidth = width + 'px'; }, width);
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  const art = await creature.locator('.arena-permanent-art').boundingBox();
  const badges = await creature.locator('.battlefield-group-badge, .battlefield-counter-chip, .battlefield-pt-badge')
    .evaluateAll(nodes => nodes.map(node => node.getBoundingClientRect().toJSON()));
  assert.equal(badges.length, 4);
  for (const [i, badge] of badges.entries()) {
   assert.ok(Math.abs(badge.y - badges[0].y) < 1, 'counter and stat badges align');
   assert.ok(Math.abs(badge.bottom - art.y - art.height) < 1, 'badges sit over the bottom edge of the art');
   assert.ok(badge.left >= art.x - 1 && badge.right <= art.x + art.width + 1, 'badges fit the face');
   if (i) assert.ok(badges[i - 1].right <= badge.left + 0.5, 'badges stay separate');
  }
 }
 await page.screenshot({path:'/tmp/ironsmith-damage-layout.png'});
 }finally{await browser.close();await vite.close();}
});
