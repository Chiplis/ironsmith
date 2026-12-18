import { chromium } from "playwright";
const puzzle = process.argv[2];
const out = new URL(".", import.meta.url).pathname;
const browser = await chromium.launch({ channel: "chromium", headless: true,
  args: ["--use-angle=metal", "--enable-gpu", "--ignore-gpu-blocklist"] });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
page.on("console", (m) => console.log("console:", m.type(), m.text().slice(0, 200)));
page.on("pageerror", (e) => console.log("pageerror:", e.message));
await page.goto(`http://localhost:5174/?puzzle=${puzzle}`);
await page.waitForSelector(".game-card[data-battlefield-layout][data-object-id]", { timeout: 90000 });
await page.waitForTimeout(3000);
await page.keyboard.press("Escape");
const cards = await page.evaluate(() => [...document.querySelectorAll(".game-card[data-battlefield-layout][data-object-id]")]
  .map((n) => { const r = n.getBoundingClientRect(); return [n.dataset.objectId, Math.round(r.left), Math.round(r.top), Math.round(r.width), Math.round(r.height), n.dataset.battlefieldLayout]; }));
console.log(JSON.stringify(cards));
const id = cards.find((c) => c[2] > 450 && c[1] > 300 && c[1] < 1100)?.[0];
console.log("pick", id, await page.evaluate((id) => window.__ironsmithArrivalFx(id, "creature", ["R"]), id));
await page.waitForTimeout(300);
console.log(await page.evaluate(() => { const c = document.querySelector(".arrival-fx-canvas"); return c && JSON.stringify({ d: getComputedStyle(c).display, z: getComputedStyle(c).zIndex, w: c.width, h: c.height, sw: c.style.width }); }));
await page.screenshot({ path: `${out}full-300.jpg`, type: "jpeg", quality: 70 });
await browser.close();
