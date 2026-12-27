import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';


test('single picks and multi-pick shortcuts cover grouped searches, required choices, modes, and legality', {timeout:120000}, async()=>{
  const vite=await createServer({server:{host:'127.0.0.1',port:0},logLevel:'silent'});
  await vite.listen(); const browser=await chromium.launch();
  try {
    const page=await browser.newPage({viewport:{width:1200,height:900},deviceScaleFactor:2});
    const errors=[]; page.on('pageerror',e=>errors.push(e.message));
    await page.route('**/api.scryfall.com/**',r=>r.abort());
    const open=async query=>{
      await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/choice-submit.html?${query}`);
      await page.locator('.decision-option-row').first().waitFor();
    };
    const commands=()=>page.evaluate(()=>window.__commands);
    for(const min of [0,1]) {
      await open(`max=1&min=${min}`);
      const forest=page.locator('[data-decision-option-object="10"]');
      await forest.hover();
      assert.deepEqual(await commands(),[]);
      assert.equal(await page.getByRole('button',{name:/submit/i}).count(),0);
      assert.equal(await page.getByRole('button',{name:/^skip$/i}).count(),1-min);
      await forest.click();
      assert.deepEqual(await commands(),[{type:'select_objects',object_ids:[10]}]);
    }
    for (const kind of ['options','objects']) {
      await open(`kind=${kind}&max=1&min=0`);
      await page.getByRole('button',{name:/^skip$/i}).click();
      assert.deepEqual(await commands(),[kind==='options'
        ? {type:'select_options',option_indices:[]} : {type:'select_objects',object_ids:[]}]);
    }
    await open('max=2');
    assert.equal(await page.locator('.decision-target-quick-submit').count(),0);
    await page.locator('[data-decision-option-object="10"]').click();
    await page.getByRole('button',{name:'Select Forest and submit',exact:true}).click();
    assert.deepEqual(await commands(),[{type:'select_objects',object_ids:[10,20]}]);
    await open('restricted=1');
    assert.equal(await page.getByRole('button',{name:'Select Forest and submit',exact:true}).count(),0);
    assert.equal(await page.locator('[data-decision-option-object="10"]').isDisabled(),true);
    await page.locator('[data-decision-option-object="40"]').focus();
    await page.keyboard.press('Enter');
    assert.deepEqual(await commands(),[{type:'select_objects',object_ids:[40]}]);
    for(const min of [0,1]) {
      await open(`kind=options&max=1&min=${min}`);
      await page.locator('.decision-option-row').filter({hasText:'Draw a card'}).hover();
      assert.equal(await page.getByRole('button',{name:/submit/i}).count(),0);
      assert.equal(await page.getByRole('button',{name:/^skip$/i}).count(),1-min);
      await page.locator('.decision-option-row').filter({hasText:'Draw a card'}).click();
      assert.deepEqual(await commands(),[{type:'select_options',option_indices:[0]}]);
    }
    await open('kind=options&max=2');
    assert.equal(await page.locator('.decision-target-quick-submit').count(),0);
    const gain=page.locator('.decision-option-row').filter({hasText:'Gain 3 life'});
    const reserved=await gain.evaluate(row=>getComputedStyle(row).paddingLeft);
    await page.locator('.decision-option-row').filter({hasText:'Draw a card'}).click();
    assert.equal(await page.getByRole('button',{name:'Select Unavailable mode and submit',exact:true}).count(),0);
    await gain.hover();
    assert.equal(await gain.evaluate(row=>getComputedStyle(row).paddingLeft),reserved);
    assert.ok(parseFloat(reserved) >= (await page.locator('.decision-target-quick-submit').first().boundingBox()).width);
    await page.getByRole('button',{name:'Select Gain 3 life and submit',exact:true}).click();
    assert.deepEqual(await commands(),[{type:'select_options',option_indices:[0,1]}]);
    await open('strip&min=1');
    const body=page.locator('.desktop-decision-window__body');
    await body.locator('.battlefield-prepared-frame').first().waitFor();
    await page.waitForTimeout(450);
    const assertCentered = async () => {
      const offset = await page.locator('.desktop-decision-strip').evaluate(strip => {
        const style = getComputedStyle(strip);
        const middle = parseFloat(style.getPropertyValue('--phase-strip-top'))
          + (parseFloat(style.getPropertyValue('--phase-strip-height')) || 57) / 2;
        const rect = strip.getBoundingClientRect();
        return rect.top + rect.height / 2 - strip.offsetParent.getBoundingClientRect().top - middle;
      });
      assert.ok(Math.abs(offset) < 1, 'choice window is centered on the phase track');
    };
    await assertCentered();
    const fitted = () => body.locator('.decision-name-fit').evaluateAll(nodes => nodes.map(node => ({
      fits: node.scrollWidth <= node.clientWidth && getComputedStyle(node.firstChild).whiteSpace === 'nowrap',
      size: parseFloat(getComputedStyle(node.firstChild).fontSize),
    })));
    const sizes = await fitted();
    assert.ok(sizes.length >= 2 && sizes.every(item => item.fits));
    assert.ok(sizes[1].size < sizes[0].size, 'longer names shrink to fit a single line');
    await page.setViewportSize({width:1200,height:640});
    await page.waitForTimeout(120);
    await assertCentered();
    const narrow = await fitted();
    assert.ok(narrow.every(item => item.fits) && narrow[1].size < sizes[1].size);
    assert.ok(await body.evaluate(node=>node.scrollWidth>node.clientWidth && node.scrollHeight<=node.clientHeight+1));
    await body.hover();
    await page.mouse.wheel(0,320);
    await page.waitForFunction(()=>document.querySelector('.desktop-decision-window__body').scrollLeft>0);
    await body.locator('.decision-option-row').last().click();
    assert.deepEqual(await commands(),[{type:'select_objects',object_ids:[57]}]);
    assert.deepEqual(errors,[]);
  } finally {await browser.close();await vite.close();}
});
