import net from "node:net";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { createServer as createViteServer } from "vite";
import { encodePuzzlePayload } from "../../src/lib/puzzles.js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const UI_ROOT = path.resolve(__dirname, "../..");
const OUT = __dirname;
const players = Number(process.argv[2] || 2);
const tag = process.argv[3] || `p${players}`;
const lib = Array.from({ length: 8 }, () => "Plains");
const PUZZLE = encodePuzzlePayload({ version: 1, players: [
  { name: "Alice", life: 20, zones: { battlefield: ["Plains", "Forest", "Grizzly Bears", "Grizzly Bears", "Grizzly Bears", "Grizzly Bears", "Llanowar Elves", "Llanowar Elves", "Llanowar Elves"], library: lib } },
  ...Array.from({ length: players - 1 }, (_, i) => ({ name: ["Bob", "Carol", "Dave"][i], life: 20, zones: { battlefield: i === 2 ? ["Island", "Ajani Goldmane"] : ["Island", "Island"], library: lib } })),
]});
const port = await new Promise((r) => { const s = net.createServer(); s.listen(0, "127.0.0.1", () => { const p = s.address().port; s.close(() => r(p)); }); });
const vite = await createViteServer({ root: UI_ROOT, configFile: path.join(UI_ROOT, "vite.config.js"), clearScreen: false, logLevel: "silent", server: { host: "127.0.0.1", port, strictPort: true, hmr: false, watch: null } });
await vite.listen();
const browser = await chromium.launch();
try {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  page.on("pageerror", (e) => console.log("PAGEERROR", String(e?.stack || e).slice(0, 400)));
  await page.goto(`http://127.0.0.1:${port}/?puzzle=${PUZZLE}`);
  await page.locator(".game-card[data-object-id]").first().waitFor({ timeout: 90000 });
  await page.keyboard.press("Escape");
  for (let step = 0; step < 16; step++) {
    const b = page.locator(".decision-main-button").first();
    if (await b.count() === 0) { await page.waitForTimeout(800); continue; }
    const label = (await b.textContent() || "").trim();
    console.log("label", label);
    if (/attacker/i.test(label)) break;
    await b.click(); await page.waitForTimeout(1400);
  }
  await page.waitForTimeout(1500);
  await page.screenshot({ path: `${OUT}/${tag}-0-start.png` });
  const steps = process.env.STEPS ? JSON.parse(process.env.STEPS) : [];
  let i = 1;
  for (const s of steps) {
    if (s.click) await page.locator(s.click).first().click({ force: true });
    if (s.clickNth) await page.locator(s.clickNth[0]).nth(s.clickNth[1]).click({ force: true });
    if (s.js) console.log("js", JSON.stringify(await page.evaluate(s.js)));
    await page.waitForTimeout(s.wait || 700);
    if (s.shot) await page.screenshot({ path: `${OUT}/${tag}-${i++}-${s.shot}.png`, ...(s.clip ? { clip: s.clip } : {}) });
  }
  console.log(await page.evaluate(() => [...document.querySelectorAll('.game-card[data-object-id]')].map(e => `${e.dataset.objectId}:${e.dataset.cardName}:${e.dataset.memberObjectIds}`).join(" | ")));
} finally { await browser.close(); await vite.close(); }
