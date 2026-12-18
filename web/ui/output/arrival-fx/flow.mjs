import { chromium } from "playwright";
const puzzle = process.argv[2];
const out = new URL(".", import.meta.url).pathname;
const browser = await chromium.launch({ channel: "chromium", headless: true,
  args: ["--use-angle=metal", "--enable-gpu", "--ignore-gpu-blocklist"] });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
page.on("pageerror", (e) => console.log("pageerror:", e.message));
await page.goto(`http://localhost:5174/?puzzle=${puzzle}`);
await page.waitForSelector(".game-card[data-battlefield-layout][data-object-id]", { timeout: 90000 });
await page.waitForTimeout(3000);
await page.keyboard.press("Escape");
// Watch the arrival canvas: record when it is shown.
await page.evaluate(() => {
  window.__arrivalSeen = [];
  setInterval(() => {
    const c = document.querySelector(".arrival-fx-canvas");
    if (c && c.style.display === "block") window.__arrivalSeen.push(performance.now());
  }, 30);
});
async function useHandCard(name, buttonRe) {
  const card = page.locator(".hand-zone .game-card, [data-hand-card]").filter({ hasText: name }).first();
  const handCards = await page.evaluate(() => [...document.querySelectorAll(".game-card[data-card-name]:not([data-battlefield-layout])")].map((n) => n.dataset.cardName + "@" + Math.round(n.getBoundingClientRect().top)).slice(0, 10));
  console.log("hand", JSON.stringify(handCards));
  const box = await page.evaluate((name) => {
    const n = [...document.querySelectorAll(".game-card[data-card-name]:not([data-battlefield-layout])")].find((el) => el.dataset.cardName.includes(name) && el.getBoundingClientRect().top > 760);
    if (!n) return null; const r = n.getBoundingClientRect(); return { x: r.left + r.width / 2, y: Math.min(r.top + 24, 890) };
  }, name);
  if (!box) return console.log("no hand card", name);
  await page.mouse.move(box.x, box.y);
  await page.mouse.down();
  for (let i = 1; i <= 12; i++) await page.mouse.move(box.x + (720 - box.x) * i / 12, box.y + (560 - box.y) * i / 12);
  await page.waitForTimeout(150);
  await page.mouse.up();
  await page.mouse.move(1300, 300);
  await page.waitForTimeout(700);
  const buttons = await page.evaluate(() => [...document.querySelectorAll("button")].map((b) => b.innerText.trim()).filter(Boolean).slice(0, 60));
  const label = buttons.find((b) => buttonRe.test(b));
  console.log("button for", name, "->", label);
  if (label) await page.getByRole("button", { name: label }).first().click();
}
const before = await page.evaluate(() => window.__arrivalSeen.length);
await useHandCard("Forest", /^play\b/i);
await page.waitForTimeout(500);
await page.screenshot({ path: `${out}flow-land.jpg`, type: "jpeg", quality: 70 });
await page.waitForTimeout(1500);
const afterLand = await page.evaluate(() => window.__arrivalSeen.length);
console.log("land arrival frames", afterLand - before);
await useHandCard("Llanowar", /without paying/i);
await page.waitForTimeout(1500);
const main = await page.evaluate(() => document.querySelector(".decision-main-button")?.innerText);
console.log("decision", main);
await page.click(".decision-main-button").catch(() => {});
await page.waitForTimeout(1400);
await page.screenshot({ path: `${out}flow-creature.jpg`, type: "jpeg", quality: 70 });
await page.waitForTimeout(1500);
console.log("creature arrival frames", (await page.evaluate(() => window.__arrivalSeen.length)) - afterLand);
await browser.close();
