import { chromium } from 'playwright';
import { createServer } from 'vite';
const server = await createServer({ server: { host: '127.0.0.1', port: 0 }, logLevel: 'silent' });
await server.listen();
const browser = await chromium.launch();
for (const width of [1365, 1024]) {
  const page = await browser.newPage({ viewport: { width, height: 850 } });
  await page.route('https://**/*', r => r.abort());
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/tests/diagnostics-layout.html?kind=targets`);
  await page.locator('.desktop-decision-window').waitFor();
  await page.waitForTimeout(700);
  console.log(width, JSON.stringify(await page.evaluate(() => {
    const p = document.querySelector('.battlefield-human-decision-panel'); const b = p.getBoundingClientRect();
    const dock = document.querySelector('[data-human-action-dock]').getBoundingClientRect();
    return { panel: [b.left, b.right, b.height], dock: [dock.left, dock.right], buttons: [...p.querySelectorAll('button')].filter(x => x.offsetParent).map(x => { const r = x.getBoundingClientRect(); return [x.textContent.trim().slice(0, 18), Math.round(r.left), Math.round(r.right)]; }) };
  })));
  await page.screenshot({ path: `/private/tmp/claude-501/s/875728634963/scratchpad/dock-${width}.png`, clip: { x: width - 620, y: 850 - 110, width: 620, height: 110 } });
}
await browser.close(); await server.close();
