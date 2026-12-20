import test from 'node:test';
import assert from 'node:assert/strict';
import {chromium} from 'playwright';
import {createServer} from 'vite';

test('destruction uses stack embers and a smooth fade, then cleans up', async()=>{
  const vite=await createServer({optimizeDeps:{entries:['tests/death-stack-style.html']},server:{host:'127.0.0.1',port:0},logLevel:'silent'});await vite.listen();
  const browser=await chromium.launch();
  try {
    const page=await browser.newPage({viewport:{width:700,height:500}}), errors=[];
    page.on('pageerror',e=>errors.push(e.message));
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/death-stack-style.html`);
    await page.waitForTimeout(300);
    await page.evaluate(() => {
      const other = document.createElement('div');
      other.className = 'game-card';
      other.id = 'other-card';
      other.innerHTML = '<span>Unaffected card</span>';
      document.body.append(other);
    });
    const fire=(collapseVariant)=>page.evaluate(variant=>window.dispatchEvent(new CustomEvent('ironsmith:zone-move-effects',{detail:{effects:[{
      id:crypto.randomUUID(),kind:'death-collapse',rect:{left:260,top:120,width:160,height:220},
      collapseVariant:variant,
      sourceCloneHtml:'<div style="width:100%;height:100%;border:3px solid #b79cff;border-radius:10px;background:linear-gradient(140deg,#7054a0,#151121);color:white;padding:18px">Destroyed creature</div>',
    }]}})),collapseVariant);
    await fire('destroyed');
    await page.locator('.zone-death-card').waitFor();
    const sample=await page.waitForFunction(()=>{
      const n=document.querySelector('.zone-death-card');
      const animation=n?.getAnimations()[0];
      if (!animation) return false;
      animation.pause(); animation.currentTime=300;
      return {opacity:Number(getComputedStyle(n).opacity),clip:getComputedStyle(n).clipPath};
    }).then(handle=>handle.jsonValue());
    assert.ok(sample.opacity>0 && sample.opacity<1);
    assert.equal(sample.clip,'none');
    assert.equal(await page.locator('.zone-death-effect').evaluate(el => el.inert), true);
    assert.equal(await page.locator('#other-card span').evaluate(el => getComputedStyle(el).pointerEvents), 'auto');
    assert.equal(await page.locator('.zone-death-ash,.zone-death-soul').count(),0);
    assert.ok(await page.locator('.stack-fx-canvas').evaluate(async canvas=>{
      const gl=canvas.getContext('webgl2');
      // Read in the next rAF, after the renderer's queued frame, before the
      // browser discards the default framebuffer for presentation.
      await new Promise(requestAnimationFrame);
      const pixels=new Uint8Array(canvas.width*canvas.height*4);
      gl.readPixels(0,0,canvas.width,canvas.height,gl.RGBA,gl.UNSIGNED_BYTE,pixels);
      return pixels.some((value,index)=>index%4===3 && value>0);
    }));
    await page.screenshot({path:'/tmp/death-stack-style.png'});
    const clone = await page.locator('.zone-death-source-clone > div').elementHandle();
    await fire('sacrificed');
    await page.locator('.zone-death-effect--sacrificed').waitFor();
    assert.ok(await clone.evaluate(node => node.isConnected), 'a second effect preserves the first fading card');
    assert.equal(await page.locator('#other-card span').evaluate(el => getComputedStyle(el).pointerEvents), 'auto');
    await page.locator('.zone-death-effect').first().waitFor({state:'detached'});
    await page.waitForFunction(()=>getComputedStyle(document.querySelector('.stack-fx-canvas')).display==='none');
    await page.emulateMedia({reducedMotion:'reduce'});
    await fire('sacrificed');
    await page.waitForTimeout(100);
    assert.equal(await page.locator('#other-card span').evaluate(el => getComputedStyle(el).pointerEvents), 'auto');
    assert.equal(await page.locator('.stack-fx-canvas').evaluate(n=>getComputedStyle(n).display),'none');
    assert.deepEqual(errors,[]);
  }finally{await browser.close();await vite.close();}
});
