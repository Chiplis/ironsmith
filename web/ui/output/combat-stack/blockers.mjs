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
const BLOCKERS = process.env.BLOCKERS === "1";
const AI = process.env.AI === "1";
const PUZZLE = AI ? encodePuzzlePayload({ version: 1, players: [
  { name: "Alice", life: 9, zones: { battlefield: ["Forest", "Grizzly Bears", "Grizzly Bears", "Grizzly Bears", "Grizzly Bears"], hand: ["Giant Growth"], library: lib } },
  { name: "Bob", life: 20, zones: { battlefield: ["Mountain", "Colossal Dreadmaw", "Colossal Dreadmaw"], library: lib } },
]}) : BLOCKERS ? encodePuzzlePayload({ version: 1, players: [
  { name: "Alice", life: 20, zones: { battlefield: ["Plains", "Hill Giant", "Gray Ogre"], library: lib } },
  { name: "Bob", life: 20, zones: { battlefield: ["Island"], library: lib } },
  { name: "Carol", life: 20, zones: { battlefield: ["Forest", "Grizzly Bears", "Grizzly Bears", "Grizzly Bears", "Grizzly Bears"], hand: ["Giant Growth"], library: lib } },
]}) : encodePuzzlePayload({ version: 1, players: [
  { name: "Alice", life: 20, zones: { battlefield: ["Plains", "Forest", "Grizzly Bears", "Grizzly Bears", "Grizzly Bears", "Grizzly Bears", "Llanowar Elves", "Llanowar Elves", "Llanowar Elves"], library: lib } },
  ...Array.from({ length: players - 1 }, (_, i) => ({ name: ["Bob", "Carol", "Dave"][i], life: 20, zones: { battlefield: i === 2 ? ["Island", "Ajani Goldmane"] : ["Island", "Island"], library: lib } })),
]});
const port = await new Promise((r) => { const s = net.createServer(); s.listen(0, "127.0.0.1", () => { const p = s.address().port; s.close(() => r(p)); }); });
process.env.VITE_E2E_TEST = "true";
const vite = await createViteServer({ root: UI_ROOT, configFile: path.join(UI_ROOT, "vite.config.js"), clearScreen: false, logLevel: "silent", server: { host: "127.0.0.1", port, strictPort: true, hmr: false, watch: null } });
await vite.listen();
const browser = await chromium.launch();
try {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  if (process.env.NOFOLLOW === "1") await page.addInitScript(() => { localStorage.setItem("ironsmith.followActivePlayer", "false"); localStorage.setItem("ironsmith.goldfishSeats", "[]"); });
  page.on("pageerror", (e) => console.log("PAGEERROR", String(e?.stack || e).slice(0, 400)));
  await page.goto(`http://127.0.0.1:${port}/?puzzle=${PUZZLE}`);
  await page.locator(".game-card[data-object-id]").first().waitFor({ timeout: 90000 });
  await page.keyboard.press("Escape");
  for (let step = 0; step < 16; step++) {
    const b = page.locator(".decision-main-button").first();
    if (await b.count() === 0) { await page.waitForTimeout(800); continue; }
    const label = (await b.textContent() || "").trim();
    console.log("label", label);
    if (AI ? /attacker/i.test(label) : (/attacker/i.test(label) || /blocker/i.test(label))) break;
    await b.click(); await page.waitForTimeout(1400);
  }
  await page.waitForTimeout(1500);
  await page.screenshot({ path: `${OUT}/${tag}-0-start.png` });
  const steps = process.env.STEPS ? JSON.parse(process.env.STEPS) : [];
  let i = 1;
  for (const s of steps) {
    if (s.text) await page.locator(s.text[0], { hasText: s.text[1] }).first().click({ force: true });
    if (s.advanceUntil) {
      for (let k = 0; k < 10; k++) {
        const label = (await page.locator(".decision-main-button").first().textContent().catch(() => "")) || "";
        console.log("adv", label.trim());
        if (new RegExp(s.advanceUntil, "i").test(label)) break;
        await page.locator(".decision-main-button").first().click({ force: true });
        await page.waitForTimeout(1500);
      }
    }
    if (s.untilJs) {
      for (let k = 0; k < 14; k++) {
        if (await page.evaluate(s.untilJs)) break;
        const label = (await page.locator(".decision-main-button").first().textContent().catch(() => "")) || "";
        console.log("untl", label.trim());
        await page.locator(".decision-main-button").first().click({ force: true });
        await page.waitForTimeout(1500);
      }
    }
    if (s.click) await page.locator(s.click).first().click({ force: true });
    if (s.clickNth) await page.locator(s.clickNth[0]).nth(s.clickNth[1]).click({ force: true });
    if (s.ajs) console.log("ajs", JSON.stringify(await page.evaluate(new Function(`return (async () => { ${s.ajs} })()`))));
    if (s.js) console.log("js", JSON.stringify(await page.evaluate(s.js)));
    await page.waitForTimeout(s.wait || 700);
    if (s.shot) await page.screenshot({ path: `${OUT}/${tag}-${i++}-${s.shot}.png`, ...(s.clip ? { clip: s.clip } : {}) });
  }
  console.log(await page.evaluate(() => [...document.querySelectorAll('.game-card[data-object-id]')].map(e => `${e.dataset.objectId}:${e.dataset.cardName}:${e.dataset.memberObjectIds}`).join(" | ")));
} finally { await browser.close(); await vite.close(); }
