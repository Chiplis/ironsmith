// Stack countdown probe: frame-render gating and resting-pointer pause.
// Run from web/ui: node output/countdown-probe/probe.mjs
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { createServer as createViteServer } from "vite";
import { encodePuzzlePayload } from "../../src/lib/puzzles.js";

const UI_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const PUZZLE = encodePuzzlePayload({ version: 1, players: [
  { name: "Alice", life: 20, zones: { battlefield: ["Forest", "Forest", "Forest", "Forest"],
    hand: ["Grizzly Bears", "Llanowar Elves", "Elvish Mystic"], library: Array.from({ length: 8 }, () => "Forest") } },
  { name: "Bob", life: 20, zones: { battlefield: ["Plains"], library: Array.from({ length: 8 }, () => "Plains") } },
] });

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const vite = await createViteServer({ root: UI_ROOT, configFile: path.join(UI_ROOT, "vite.config.js"), clearScreen: false,
  logLevel: "silent", server: { host: "127.0.0.1", port: 5191, strictPort: true, hmr: false, watch: null } });
await vite.listen();
const browser = await chromium.launch({ channel: "chromium", headless: true,
  args: ["--use-angle=metal", "--enable-gpu", "--ignore-gpu-blocklist"] });
try {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  page.on("pageerror", (e) => console.log("pageerror", String(e).slice(0, 200)));
  await page.goto(`http://127.0.0.1:5191/?puzzle=${PUZZLE}`);
  await page.locator('.game-card.hand-card[data-card-name="Grizzly Bears"]').waitFor({ timeout: 180000 });
  await sleep(1500);
  await page.keyboard.press("Escape");
  await page.locator('[aria-label="Close keyboard shortcuts"]').click({ timeout: 3000 }).catch(() => {});
  await page.locator(".player-goldfish-toggle").first().click();
  await page.locator('[role="menuitemradio"]', { hasText: "Goldfish on" }).click();
  await sleep(500);
  for (let step = 0; step < 14; step += 1) {
    const button = page.locator(".decision-main-button").first();
    const label = ((await button.count()) ? await button.textContent() : "").trim();
    console.log("step", label);
    if (/^(go to combat|pass)/i.test(label)) break;
    if (/^(keep hand|pregame|continue|begin game|go to)/i.test(label)) await button.click();
    await sleep(1300);
  }
  await page.screenshot({ path: "output/countdown-probe/start.png" });
  await page.mouse.move(1300, 120);

  await page.evaluate(() => {
    window.__s = [];
    const t0 = performance.now();
    const iv = setInterval(() => {
      const slot = document.querySelector('[data-card-stack-pile] .card-stack-slot[data-top="true"]');
      const canvas = slot?.querySelector("canvas[data-card-glint-frame], canvas[data-mse-frame]");
      const float = slot?.querySelector(".card-stack-float");
      const anim = document.querySelector(".priority-hold-window-fill")?.getAnimations()[0];
      window.__s.push({ t: Math.round(performance.now() - t0),
        frame: canvas ? canvas.dataset.cardGlintFrame ?? canvas.dataset.mseFrame : (slot ? "none" : null),
        visible: slot ? slot.querySelector(".card-stack-motion").style.opacity !== "0" : null,
        grow: float ? +(+getComputedStyle(float).getPropertyValue("--card-stack-countdown")).toFixed(3) : null,
        fill: anim ? Math.round(anim.currentTime) : null, state: anim?.playState ?? null,
        clip: anim ? +(getComputedStyle(document.querySelector(".priority-hold-window-fill")).clipPath.match(/inset\(([\d.]+)/)?.[1] ?? 0) : null });
      if (performance.now() - t0 > 40000) clearInterval(iv);
    }, 16);
  });

  const cast = async (name) => {
    const box = await page.locator(`.game-card.hand-card[data-card-name="${name}"]`).boundingBox();
    await page.mouse.move(box.x + box.width / 2, box.y + 24);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width / 2, box.y - 80, { steps: 8 });
    await page.mouse.move(720, 560, { steps: 10 });
    await sleep(300);
    await page.mouse.up();
    await sleep(1500);
    await page.screenshot({ path: `output/countdown-probe/cast-${name.replace(/\W/g, "")}.png` });
    await page.locator("button", { hasText: /^\s*Pay\s*\d*\s*$/i }).first().waitFor({ timeout: 15000 });
  };
  const summarize = (samples) => {
    const out = []; let prev = "";
    for (const x of samples) {
      const k = JSON.stringify([x.frame, x.visible, x.fill == null ? null : Math.round(x.fill / 300), x.state, x.grow == null ? null : Math.round(x.grow * 5)]);
      if (k !== prev) { out.push(x); prev = k; }
    }
    return out;
  };

  // Hold timings: wall time from the clock running until the painted fill
  // and card first move, and from both reaching the end until the window ends.
  const holds = (samples) => {
    const run = samples.find((x) => x.state === "running");
    if (!run) return "no run";
    const after = samples.filter((x) => x.t >= run.t);
    const fillMoves = after.find((x) => x.clip > 0.5);
    const cardMoves = after.find((x) => x.grow != null && x.grow < 0.995);
    const fillDone = after.find((x) => x.clip >= 99.5);
    const cardDone = after.find((x) => x.grow != null && x.grow <= 0.005);
    const gone = after.find((x) => x.fill == null || x.fill >= 2000);
    return { runAt: run.t, runFill: run.fill,
      startHoldFill: fillMoves && fillMoves.t - run.t + run.fill, startHoldCard: cardMoves && cardMoves.t - run.t + run.fill,
      endHoldFill: fillDone && gone && gone.t - fillDone.t, endHoldCard: cardDone && gone && gone.t - cardDone.t,
      clipMidAt1000: after.find((x) => x.fill >= 1000)?.clip, growMidAt1000: after.find((x) => x.fill >= 1000)?.grow };
  };

  // A: frame gating. The fill must not advance before the frame reads ready.
  await cast("Llanowar Elves");
  const markA = await page.evaluate(() => window.__s.at(-1).t);
  await page.mouse.move(1300, 120);
  await page.locator("button", { hasText: /^\s*Pay\s*\d*\s*$/i }).first().click();
  await sleep(6000);
  const a = await page.evaluate((m) => window.__s.filter((x) => x.t >= m), markA);
  console.log("A timeline", JSON.stringify(summarize(a), null, 0));
  const bad = a.filter((x) => x.fill > 0 && (x.frame === "pending" || x.frame === "updating" || x.visible === false));
  console.log("A fill advancing before frame ready:", bad.length);
  console.log("A holds", JSON.stringify(holds(a)));

  // B: pointer resting over the stack card where it will grow.
  await cast("Grizzly Bears");
  const pile = await page.locator("[data-card-stack-pile]").boundingBox();
  const rest = { x: pile.x + pile.width * 0.5, y: pile.y + pile.height * 0.5 };
  await page.locator("button", { hasText: /^\s*Pay\s*\d*\s*$/i }).first().hover();
  const markB = await page.evaluate(() => window.__s.at(-1).t);
  await page.keyboard.press("Space"); // pay and pass without moving the mouse onto the button
  await page.mouse.move(rest.x, rest.y, { steps: 6 });
  await sleep(4000);
  const b1 = await page.evaluate((m) => window.__s.filter((x) => x.t >= m), markB);
  console.log("B resting over card", JSON.stringify(summarize(b1), null, 0));
  const markB2 = await page.evaluate(() => window.__s.at(-1).t);
  await page.mouse.move(1300, 120, { steps: 6 });
  await sleep(3500);
  const b2 = await page.evaluate((m) => window.__s.filter((x) => x.t >= m), markB2);
  console.log("B after moving away", JSON.stringify(summarize(b2), null, 0));
  console.log("B holds", JSON.stringify(holds(b2)));

  // C: hovering the Respond? button rewinds the countdown; leaving restarts it.
  // The hover is dispatched in-page on the frame the fill passes 900ms
  // (React's enter/leave ride mouseover/mouseout), so load can't make it late.
  await cast("Elvish Mystic");
  await page.mouse.move(1300, 120);
  await page.evaluate(() => {
    window.__r = []; window.__c = {};
    const t0 = performance.now();
    const tick = () => {
      const slot = document.querySelector('[data-card-stack-pile] .card-stack-slot[data-top="true"]');
      const float = slot?.querySelector(".card-stack-float");
      const button = document.querySelector(".priority-hold-window");
      const fillEl = button?.querySelector(".priority-hold-window-fill");
      const anim = fillEl?.getAnimations()[0];
      const now = performance.now();
      const x = { t: +(now - t0).toFixed(1),
        grow: float ? +(+getComputedStyle(float).getPropertyValue("--card-stack-countdown")).toFixed(4) : null,
        clip: fillEl ? +(getComputedStyle(fillEl).clipPath.match(/inset\(([\d.]+)/)?.[1] ?? 0) : null,
        fill: anim ? Math.round(anim.currentTime) : null, state: anim?.playState ?? null,
        stack: document.querySelectorAll('[data-card-stack-pile] .card-stack-slot:not([data-leaving])').length };
      window.__r.push(x);
      const c = window.__c;
      if (c.hoverAt == null && x.state === "running" && x.fill >= 900) {
        c.hoverAt = x.t; c.target = button;
        const opts = { bubbles: true, clientX: 5, clientY: 5, relatedTarget: document.body };
        button.dispatchEvent(new MouseEvent("mouseover", opts));
        button.dispatchEvent(new MouseEvent("mousemove", opts));
      } else if (c.hoverAt != null && c.leaveAt == null && x.t - c.hoverAt >= 3000) {
        c.leaveAt = x.t;
        c.target.dispatchEvent(new MouseEvent("mouseout", { bubbles: true, relatedTarget: document.body }));
      }
      if (now - t0 < 25000 && !(c.leaveAt != null && x.t - c.leaveAt > 4000)) requestAnimationFrame(tick);
      else c.done = true;
    };
    requestAnimationFrame(tick);
  });
  await page.locator("button", { hasText: /^\s*Pay\s*\d*\s*$/i }).first().click();
  await page.mouse.move(1300, 120, { steps: 4 });
  await page.waitForFunction(() => window.__c.done, null, { timeout: 60000 });
  const { hoverAt, leaveAt } = await page.evaluate(() => window.__c);
  const r = await page.evaluate(() => window.__r);
  console.log("C hoverAt/leaveAt", hoverAt, leaveAt);
  console.log("C raw around hover", JSON.stringify(r.filter((x) => x.t > hoverAt - 60 && x.t < hoverAt + 450).map((x) => [x.t, x.clip, x.grow, x.fill, x.state])));
  // Shared progress: clip fraction drained vs card shrink (1 - grow).
  const drift = (x) => Math.abs(x.clip / 100 - (1 - x.grow));
  const before = r.filter((x) => x.t < hoverAt - 40 && x.clip != null);
  const hovered = r.filter((x) => x.t >= hoverAt - 60 && x.t <= leaveAt);
  const revStart = hovered.find((x, i) => i > 0 && x.clip < hovered[i - 1].clip - 0.05);
  const revEnd = revStart && hovered.find((x) => x.t > revStart.t && x.clip <= 0.01 && x.grow >= 0.9999);
  const revSamples = revStart ? hovered.filter((x) => x.t >= revStart.t - 20 && x.t <= (revEnd?.t ?? leaveAt)) : [];
  console.log("C before hover last", JSON.stringify(before.at(-1)));
  console.log("C reverse", JSON.stringify({ start: revStart, end: revEnd, visibleMs: revEnd && revStart && +(revEnd.t - revStart.t).toFixed(1),
    maxDrift: Math.max(...revSamples.map(drift)).toFixed(4), samples: revSamples.length }));
  console.log("C reverse samples", JSON.stringify(revSamples.map((x) => [x.t, x.clip.toFixed(2), x.grow.toFixed(3), x.fill, x.state])));
  const held = r.filter((x) => x.t > (revEnd?.t ?? hoverAt) && x.t <= leaveAt);
  console.log("C while hovered", JSON.stringify({ samples: held.length, minStack: Math.min(...held.map((x) => x.stack)),
    windowGone: held.filter((x) => x.fill == null).length, maxClip: Math.max(...held.map((x) => x.clip ?? -1)),
    minGrow: Math.min(...held.map((x) => x.grow ?? 9)), states: [...new Set(held.map((x) => x.state))] }));
  const after = r.filter((x) => x.t > leaveAt).map((x) => ({ ...x, frame: "ready", visible: true }));
  const firstRun = after.find((x) => x.state === "running");
  console.log("C leave->run ms", firstRun && +(firstRun.t - leaveAt).toFixed(1), "fill at run", firstRun?.fill);
  console.log("C after leave", JSON.stringify(summarize(after.map((x) => ({ ...x, t: Math.round(x.t) }))), null, 0));
  console.log("C holds", JSON.stringify(holds(after)));
  console.log("C drift after leave", Math.max(...after.filter((x) => x.clip != null && x.grow != null).map(drift)).toFixed(4));
} finally {
  await browser.close();
  await vite.close();
}
