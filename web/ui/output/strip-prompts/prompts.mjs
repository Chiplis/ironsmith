// Drives one decision-prompt scenario per run and screenshots the reworked strip.
// usage: node prompts.mjs <scenario|all> [steps-json]
import net from "node:net";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { createServer as createViteServer } from "vite";
import { encodePuzzlePayload } from "../../src/lib/puzzles.js";
import { SCENARIOS } from "./scenarios.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const UI_ROOT = path.resolve(__dirname, "../..");
const wanted = process.argv[2] || "all";
const extraSteps = process.argv[3] ? JSON.parse(process.argv[3]) : null;
const W = Number(process.env.VW || 1440); const H = Number(process.env.VH || 900);
const OUTDIR = process.env.OUTDIR ? path.resolve(process.env.OUTDIR) : null;
const names = wanted === "all" ? Object.keys(SCENARIOS) : wanted.split(",");

const port = await new Promise((r) => { const s = net.createServer(); s.listen(0, "127.0.0.1", () => { const p = s.address().port; s.close(() => r(p)); }); });
process.env.VITE_E2E_TEST = "true";
const vite = await createViteServer({ root: UI_ROOT, configFile: path.join(UI_ROOT, "vite.config.js"), clearScreen: false, logLevel: "silent", server: { host: "127.0.0.1", port, strictPort: true, hmr: false, watch: null } });
await vite.listen();
const browser = await chromium.launch({ ignoreDefaultArgs: ["--hide-scrollbars"] });

async function drive(page, scn) {
  return page.evaluate(async ({ actions, stopKind, stopMatch, answers, maxPasses }) => {
    const api = window.__ironsmithE2E; const log = [];
    const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    const state = async () => { for (let i = 0; i < 50; i++) { const st = await api.runtimeState(); if (st?.decision) return st; await sleep(200); } return null; };
    const pass = async (d) => {
      const a = (d.actions || []).find((x) => x.kind === "pass_priority");
      if (!a) return false;
      await api.dispatch({ type: "priority_action", action_index: Number(a.index), ...(a.action_ref ? { action_ref: a.action_ref } : {}) }, "probe");
      await sleep(350); return true;
    };
    const nameOf = (st, id) => {
      for (const p of st.players || []) for (const zone of ["hand", "battlefield", "graveyard", "exile", "command"]) {
        for (const c of p[zone] || []) if (Number(c.id) === Number(id) || (c.member_ids || []).map(Number).includes(Number(id))) return c.name;
      }
      return null;
    };
    // To Alice's first main phase.
    for (let i = 0; i < 30; i++) {
      const st = await state(); const d = st?.decision;
      if (!d) { log.push("nodecision"); break; }
      if (d.kind === "priority" && Number(d.player) === Number(st.players?.[0]?.id ?? 0) && /first main|FirstMain/i.test(String(st.phase))) break;
      if (d.kind !== "priority" || !(await pass(d))) { log.push("stuck:" + d.kind); break; }
    }
    for (const act of actions) {
      const st = await state(); const d = st.decision;
      const choice = (d.actions || []).find((a) => (act.kind ? a.kind === act.kind : true) && (a.label || "").includes(act.name) && (act.match ? new RegExp(act.match, "i").test(a.label || "") : true));
      if (!choice) { log.push("noaction:" + act.name + " have " + (d.actions || []).map((a) => `${a.kind}:${nameOf(st, a.object_id)}:${a.label}`).join(";")); return log; }
      await api.dispatch({ type: "priority_action", action_index: Number(choice.index), ...(choice.action_ref ? { action_ref: choice.action_ref } : {}) }, "probe");
      await sleep(500);
      // Answer intermediate prompts named by kind.
      for (let k = 0; k < 12; k++) {
        const s2 = await state(); const d2 = s2.decision;
        const ans = answers?.[d2.kind];
        if (!ans || (act.last && d2.kind === stopKind)) break;
        if (ans === "pass") { if (d2.kind === "priority" && (s2.stack_objects || []).length && Number(d2.player) === 0) { await pass(d2); continue; } break; }
        await api.dispatch(ans, "probe"); await sleep(400);
      }
    }
    for (let i = 0; i < maxPasses; i++) {
      const st = await state(); const d = st.decision;
      log.push(`${d.kind}:${d.player}:${(d.title || d.description || "").slice(0, 40)}`);
      if ((stopKind === "*" ? d.kind !== "priority" : d.kind === stopKind) && (!stopMatch || new RegExp(stopMatch, "i").test(JSON.stringify(d)))) { log.push("STOP"); break; }
      if (d.kind === "priority") { if (!(await pass(d))) break; continue; }
      const ans = answers?.[d.kind];
      if (ans === "attackAllIfBob") {
        const declarations = Number(d.player) === 1
          ? (d.attacker_options || []).map((o) => ({ creature: Number(o.creature), target: { kind: "player", player: 0 } })) : [];
        await api.dispatch({ type: "declare_attackers", declarations }, "probe"); await sleep(500); continue;
      }
      if (ans && ans !== "pass") { await api.dispatch(ans, "probe"); await sleep(400); continue; }
      break;
    }
    return log;
  }, { actions: scn.actions || [], stopKind: scn.stopKind || "*", stopMatch: scn.stopMatch || null, answers: scn.answers || {}, maxPasses: scn.maxPasses ?? 8 });
}

try {
  for (const name of names) {
    const scn = SCENARIOS[name];
    const lib = scn.library || Array.from({ length: 10 }, () => "Plains");
    const PUZZLE = encodePuzzlePayload({ version: 1, players: [
      { name: "Alice", life: 20, zones: { battlefield: scn.alice || [], hand: scn.hand || [], graveyard: scn.graveyard || [], library: scn.aliceLibrary || lib } },
      { name: "Bob", life: 20, zones: { battlefield: scn.bob || ["Island"], hand: scn.bobHand || [], library: lib } },
    ] });
    const page = await browser.newPage({ viewport: { width: scn.width || W, height: scn.height || H } });
    if (process.env.NOSTRIP === "1") await page.addInitScript(() => { globalThis.__noStrip = true; });
    if (scn.init) await page.addInitScript((entries) => { for (const [k, v] of entries) localStorage.setItem(k, v); }, Object.entries(scn.init));
    page.on("console", async (m) => { if (m.type() === "error" && process.env.CONSOLE) { const parts = await Promise.all(m.args().map((a) => a.evaluate((v) => (v && v.stack ? v.stack : typeof v === "object" ? JSON.stringify(v)?.slice(0, 400) : String(v))).catch(() => "?"))); console.log(name, "CONSOLE", parts.join(" ").slice(0, 2500)); } });
    page.on("pageerror", (e) => console.log(name, "PAGEERROR", String(e?.stack || e).slice(0, 300)));
    await page.goto(`http://127.0.0.1:${port}/?puzzle=${PUZZLE}`);
    await page.locator(".game-card[data-object-id]").first().waitFor({ timeout: 90000 });
    await page.keyboard.press("Escape");
    await page.waitForTimeout(800);
    const log = await drive(page, scn);
    console.log(name, log.join(" > "));
    await page.mouse.move(60, H - 300);
    await page.waitForTimeout(1300);
    for (const step of [...(scn.steps || []), ...(extraSteps || [])]) {
      if (step.click) await page.locator(step.click).first().click({ force: true });
      if (step.hover) await page.locator(step.hover).first().hover({ force: true });
      if (step.option) await page.locator(".desktop-decision-window .decision-target-option > button:first-child, .battlefield-human-action-dock .decision-target-option > button:first-child", { hasText: step.option }).first().click({ force: true });
      if (step.dock) await page.locator(".desktop-decision-window-actions button, .battlefield-human-action-dock button", { hasText: new RegExp(step.dock, "i") }).first().click({ force: true });
      if (step.scrollBody) await page.evaluate(() => { const b = document.querySelector(".desktop-decision-window__body"); b.scrollTop = b.scrollHeight / 3; });
      if (step.exact) await page.getByText(step.exact, { exact: true }).first().click({ force: true });
      if (step.type) await page.keyboard.type(step.type);
      if (step.key) await page.keyboard.press(step.key);
      if (step.passUntilChoice) console.log(name, "pass", await page.evaluate(async () => {
        const api = window.__ironsmithE2E; const out = [];
        for (let i = 0; i < 8; i++) {
          const st = await api.runtimeState(); const d = st?.decision; if (!d) break;
          out.push(`${d.kind}:${d.player}`);
          if (d.kind !== "priority") break;
          const a = (d.actions || []).find((x) => x.kind === "pass_priority");
          await api.dispatch({ type: "priority_action", action_index: Number(a.index), ...(a.action_ref ? { action_ref: a.action_ref } : {}) }, "probe");
          await new Promise((r) => setTimeout(r, 400));
        }
        return out.join(" ");
      }));
      if (step.js) console.log(name, "js", JSON.stringify(await page.evaluate(step.js)));
      await page.waitForTimeout(step.wait || 600);
      if (step.shot) await page.screenshot({ path: `${OUTDIR || __dirname}/${name}-${step.shot}.png` });
    }
    if (!process.env.KEEPMOUSE) { await page.mouse.move(60, (scn.height || H) - 300); await page.waitForTimeout(700); }
    await page.screenshot({ path: `${OUTDIR || __dirname}/${name}.png` });
    const info = await page.evaluate(() => {
      const w = document.querySelector(".desktop-decision-window"); const b = w?.querySelector(".desktop-decision-window__body");
      const r = w?.getBoundingClientRect();
      return w ? { kind: w.dataset.decisionKind, rect: [r.left, r.top, r.width, r.height].map(Math.round), scroll: b ? [b.scrollHeight, b.clientHeight] : null, dock: document.querySelector(".desktop-decision-window-actions")?.innerText.replace(/\n/g, " | ") } : { none: true, dock: document.querySelector(".battlefield-human-action-dock")?.innerText.slice(0, 200).replace(/\n/g, " | ") };
    });
    console.log(name, JSON.stringify(info));
    if (process.env.DOM) console.log(await page.evaluate(() => {
      const walk = (el, d) => d > 9 ? "" : `${"  ".repeat(d)}<${el.tagName.toLowerCase()} ${String(el.className?.baseVal ?? el.className).slice(0, 110)}> ${Math.round(el.getBoundingClientRect().width)}x${Math.round(el.getBoundingClientRect().height)} ${getComputedStyle(el).display}\n` + [...el.children].slice(0, 4).map((c) => walk(c, d + 1)).join("");
      const b = document.querySelector(".desktop-decision-window__body"); return b ? walk(b, 0) : "";
    }));
    if (info.rect) {
      await page.screenshot({ path: `${OUTDIR || __dirname}/${name}-strip.png`, clip: { x: info.rect[0] - 140, y: Math.max(0, info.rect[1] - 10), width: info.rect[2] + 140, height: info.rect[3] + 20 } });
      const dock = await page.evaluate(() => { const r = document.querySelector(".battlefield-human-action-dock")?.getBoundingClientRect(); return r ? [r.left, r.top, r.width, r.height] : null; });
      if (dock) await page.screenshot({ path: `${OUTDIR || __dirname}/${name}-dock.png`, clip: { x: Math.max(0, dock[0] - 10), y: dock[1] - 10, width: Math.min(W - dock[0] + 10, dock[2] + 20), height: Math.min(H - dock[1] + 10, dock[3] + 20) } });
    }
    await page.close();
  }
} finally { await browser.close(); await vite.close(); }
