import { chromium } from "playwright";
const puzzle = process.argv[2];
const out = new URL(".", import.meta.url).pathname;
const browser = await chromium.launch({ channel: "chromium", headless: true,
  args: ["--use-angle=metal", "--enable-gpu", "--ignore-gpu-blocklist"] });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
const errors = [];
page.on("console", (m) => { if (m.type() === "error" || /arrival/i.test(m.text())) errors.push(m.text()); });
await page.goto(`http://localhost:5174/?puzzle=${puzzle}`);
await page.keyboard.press("Escape");
await page.waitForSelector(".game-card[data-battlefield-layout][data-object-id]", { timeout: 90000 });
await page.waitForTimeout(2500);
await page.keyboard.press("Escape");
// Biggest card on Alice's side (bottom half) as the stage.
const id = await page.evaluate(() => {
  const cards = [...document.querySelectorAll(".game-card[data-battlefield-layout][data-object-id]")]
    .map((n) => ({ id: n.dataset.objectId, r: n.getBoundingClientRect() }))
    .filter((c) => c.r.top > 450 && c.r.top < 600 && c.r.left > 700 && c.r.left < 900);
  return cards[0]?.id;
});
const rect = await page.evaluate((id) => {
  const r = document.querySelector(`.game-card[data-object-id="${id}"]`).getBoundingClientRect();
  return { x: r.left, y: r.top, w: r.width, h: r.height };
}, id);
console.log("stage", id, JSON.stringify(rect));
const runs = [["enchantment", ["W", "U"]], ["land", ["G"]]];
for (const [kind, colors] of runs) {
  const ok = await page.evaluate(([id, kind, colors]) => window.__ironsmithArrivalFx(id, kind, colors), [id, kind, colors]);
  const t0 = Date.now();
  for (const at of [150, 400, 750, 1100]) {
    await page.waitForTimeout(Math.max(0, at - (Date.now() - t0)));
    const pad = kind === "planeswalker" ? 260 : 220;
    await page.screenshot({ path: `${out}${kind}-${colors.join("") || "C"}-${at}.jpg`, type: "jpeg", quality: 70,
      clip: { x: Math.max(0, rect.x - pad), y: Math.max(0, rect.y - pad - (kind === "planeswalker" ? 200 : 0)),
        width: rect.w + pad * 2, height: Math.min(900, rect.h + pad * 2 + (kind === "planeswalker" ? 200 : 0)) } });
  }
  console.log(kind, colors.join(""), "hook", ok);
  await page.waitForTimeout(1200);
}
console.log("errors", JSON.stringify(errors.slice(0, 10)));
await browser.close();
