import { chromium } from "playwright";
import fs from "node:fs";
const [puzzle, tag = "before"] = process.argv.slice(2);
const out = new URL(`./land-${tag}/`, import.meta.url).pathname;
fs.rmSync(out, { recursive: true, force: true }); fs.mkdirSync(out, { recursive: true });
const browser = await chromium.launch({ channel: "chromium", headless: true,
  args: ["--use-angle=metal", "--enable-gpu", "--ignore-gpu-blocklist"] });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
page.on("pageerror", (e) => console.log("pageerror:", e.message));
await page.goto(`http://localhost:5174/?puzzle=${puzzle}`);
await page.waitForSelector(".game-card[data-battlefield-layout][data-object-id]", { timeout: 90000 });
await page.waitForTimeout(3000);
await page.keyboard.press("Escape");
const box = await page.evaluate(() => {
  const n = [...document.querySelectorAll(".game-card[data-card-name]:not([data-battlefield-layout])")]
    .find((el) => el.dataset.cardName === "Forest" && el.getBoundingClientRect().top > 760);
  const r = n.getBoundingClientRect(); return { x: r.left + r.width / 2, y: Math.min(r.top + 24, 890) };
});
await page.mouse.move(box.x, box.y);
await page.mouse.down();
for (let i = 1; i <= 14; i++) await page.mouse.move(box.x + (760 - box.x) * i / 14, box.y + (520 - box.y) * i / 14);
await page.waitForTimeout(250);
// Freeze the settle so each phase can be photographed.
await page.evaluate(() => {
  window.__settleSeen = null;
  const orig = Element.prototype.animate;
  Element.prototype.animate = function (k, o) {
    const a = orig.call(this, k, o);
    if (this.classList?.contains("dragged-full-card") && !this.dataset.heldCard && o?.duration >= 300 && o?.duration <= 500
      && Array.isArray(k) && k[1]?.clipPath) {
      a.pause(); window.__settleSeen = a;
      // Scrubbing outlives the flight's cleanup timer: keep the copy, hide the real tile.
      this.remove = () => {};
      const ids = [...document.querySelectorAll('.game-card[data-battlefield-layout][data-card-name="Forest"]')].map(n => +n.dataset.objectId);
      const st = document.createElement("style"); st.id = "scrub-hide";
      st.textContent = `.game-card[data-battlefield-layout][data-object-id="${Math.max(...ids)}"] { visibility: hidden !important; }`;
      document.head.append(st);
    }
    return a;
  };
});
await page.mouse.up();
await page.mouse.move(1350, 250);
await page.waitForFunction(() => window.__settleSeen, null, { timeout: 15000 });
for (const f of [0, 0.25, 0.5, 0.75, 1]) {
  console.log(f, await page.evaluate((f) => { const a = window.__settleSeen; a.currentTime = a.effect.getTiming().duration * f;
    const el = a.effect.target; const r = el.getBoundingClientRect(); const real = document.querySelector('.game-card[data-battlefield-layout][data-card-name="Forest"]:last-of-type');
    return JSON.stringify({ r: [r.left, r.top, r.width, r.height].map(Math.round), op: getComputedStyle(el).opacity, clip: getComputedStyle(el).clipPath.slice(0, 60), tf: getComputedStyle(el).transform.slice(0, 60), kf: a.effect.getKeyframes().map(k => (k.transform||'').slice(0,70)), state: a.playState }); }, f));
  await page.waitForTimeout(120);
  await page.screenshot({ path: `${out}${String(f * 100).padStart(3, "0")}.jpg`, type: "jpeg", quality: 80 });
}
await page.evaluate(() => { document.getElementById("scrub-hide")?.remove(); window.__settleSeen.effect.target.style.opacity = "0"; });
await page.waitForTimeout(60);
await page.screenshot({ path: `${out}z1.jpg`, type: "jpeg", quality: 80 });
await page.waitForTimeout(700);
await page.screenshot({ path: `${out}z2.jpg`, type: "jpeg", quality: 80 });
await browser.close();
