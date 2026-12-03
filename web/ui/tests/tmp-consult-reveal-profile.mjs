// Profiling probe: Verified-mode Demonic Consultation naming a missing card.
// Times each step from naming to the library landing in exile and records a
// CPU profile of both peers over that window.
// Run: node tests/tmp-consult-reveal-profile.mjs [outDir]
import {
  chromium, closePeerServer, driveDemonicConsultationCast, freePort, fs, fullUiSnapshot,
  clickLocalButton, clickEnabledButton, path, sleep, snapshotPlayer,
  startHarnessServer, startPeerServer, waitAndClickLocalButton, withTimeout,
  deckUrlParam, openFullUiPage, waitForFullUiSnapshot, visibleHandCardNames,
} from "./peerjs-resync-harness.js";

// The landing page now opens a game with a shortcuts overlay; a lobby is
// created from the LOBBY sheet.
async function startMatch({ baseUrl, hostContext, guestContext, hostDeckText, guestDeckText }) {
  const q = "&securityMode=verified";
  const hostPage = await openFullUiPage(hostContext, `${baseUrl}/?name=Host&deck=${deckUrlParam(hostDeckText)}${q}`, "host");
  await hostPage.getByRole("button").filter({ hasText: /^LOBBY$/i }).first().waitFor({ timeout: 120000 });
  await sleep(3000);
  await hostPage.keyboard.press("Escape");
  await sleep(500);
  await hostPage.getByRole("button").filter({ hasText: /^LOBBY$/i }).first().click();
  await hostPage.locator('select[aria-label="Official"]').selectOption({ label: "Freeform (no card legality)" });
  await hostPage.locator('input[name="create-security-mode"][value="verified"]').check({ force: true });
  await sleep(500);
  await hostPage.getByRole("button").filter({ hasText: /^Create Lobby$/i }).first().click({ timeout: 30000 });
  const lobby = await waitForFullUiSnapshot(hostPage, (snap) => snap.multiplayer.mode === "lobby" && snap.multiplayer.lobbyId, "host lobby", 120000);
  const guestPage = await openFullUiPage(guestContext,
    `${baseUrl}/?lobby=${encodeURIComponent(lobby.multiplayer.lobbyId)}&name=Caster&deck=${deckUrlParam(guestDeckText)}`, "guest");
  await waitForFullUiSnapshot(hostPage, (snap) => snap.canStartHostedMatch && snap.multiplayer.players.length === 2
    && snap.multiplayer.players.every((player) => player.connected !== false && player.ready), "host can start", 120000);
  const security = await hostPage.evaluate(() => window.__ironsmithE2E?.snapshot?.()?.multiplayer?.securityMode ?? null);
  console.log("lobby security mode:", security);
  const startButtons = await hostPage.getByRole("button").evaluateAll(bs => bs.filter(b => b.offsetParent).map(b => (b.innerText || "").trim()).filter(t => /start|begin/i.test(t)));
  console.log("start buttons:", JSON.stringify(startButtons));
  await hostPage.getByRole("button").filter({ hasText: /START GAME|START MATCH/i }).first().click();
  await waitForFullUiSnapshot(hostPage, (snap) => snap.multiplayer.matchStarted, "host match", 180000);
  await waitForFullUiSnapshot(guestPage, (snap) => snap.multiplayer.matchStarted && snap.multiplayer.localPlayerIndex === 1, "guest match", 120000);
  return { hostPage, guestPage };
}

const outDir = path.resolve(process.argv[2] || "/tmp/consult-profile");
fs.mkdirSync(outDir, { recursive: true });
const t0 = Date.now();
const marks = [];
const mark = (label, extra = {}) => {
  const entry = { label, ms: Date.now() - t0, ...extra };
  marks.push(entry);
  console.log(`[${String(entry.ms).padStart(7)} ms] ${label}`, Object.keys(extra).length ? JSON.stringify(extra) : "");
};

const peerPort = await freePort();
const peerServer = await startPeerServer(peerPort);
const { vite, baseUrl } = await startHarnessServer(peerPort);
const browser = await chromium.launch({ channel: 'chromium', headless: true, args: ['--use-angle=metal', '--enable-gpu', '--ignore-gpu-blocklist'] });
const hostContext = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
let debugPages = [];
const guestContext = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
try {
  const match = await startMatch({
    baseUrl, hostContext, guestContext,
    hostDeckText: "60 Island",
    guestDeckText: "56 Swamp\n4 Demonic Consultation",
  });
  const { hostPage, guestPage } = match;
  debugPages = [["host", hostPage], ["caster", guestPage]];
  // Each seat answers its own pregame decision; the caster mulligans until
  // Demonic Consultation is in hand.
  const localButtons = (page) => page.evaluate(() => [...document.querySelectorAll('button[data-local-action="true"]')]
    .filter((b) => b.offsetParent && !b.disabled).map((b) => (b.innerText || "").trim().replace(/\s+/g, " ")));
  const clickLocal = (page, pattern) => page.evaluate((source) => {
    const re = new RegExp(source, "i");
    const button = [...document.querySelectorAll('[data-local-action="true"]')]
      .find((b) => b.offsetParent && !b.disabled && re.test((b.innerText || "").trim()));
    if (!button) return false;
    button.click();
    return true;
  }, pattern);
  let casterKept = false;
  for (let attempt = 0; attempt < 900 && !casterKept; attempt += 1) {
    const casterSnap = await fullUiSnapshot(guestPage);
    const decision = casterSnap?.state?.decision || null;
    if (decision?.kind === "select_objects" && /bottom/i.test(String(decision.description || ""))
        && String(decision.player) === String(casterSnap?.state?.perspective)) {
      const candidates = casterSnap?.state?.decisionCandidates || [];
      const ordered = [...candidates.filter((c) => !/Consultation/i.test(c.name)), ...candidates.filter((c) => /Consultation/i.test(c.name))];
      const count = Number((String(decision.description).match(/Choose (\d+)/) || [])[1] || 1);
      const ids = ordered.slice(0, count).map((c) => Number(c.id));
      await guestPage.evaluate(async (ids) => window.__ironsmithE2E?.submitMultiplayerCommand?.({ type: "select_objects", object_ids: ids }, "bottom"), ids);
      console.log("caster bottomed", JSON.stringify(ids));
      await sleep(2000);
      continue;
    }
    if (await clickLocalButton(guestPage, "caster-order", /SUBMIT ORDER/i)) {
      console.log("caster submitted bottom order");
      await sleep(2000);
      continue;
    }
    const hostButtons = await localButtons(hostPage);
    if (hostButtons.some((t) => /^KEEP HAND/i.test(t))) {
      const clicked = await clickLocalButton(hostPage, "host-keep", /^\s*KEEP HAND/i);
      console.log("host kept", JSON.stringify(clicked));
      await sleep(2000);
      continue;
    }
    const casterButtons = await localButtons(guestPage);
    if (casterButtons.some((t) => /^KEEP HAND/i.test(t))) {
      const hand = await visibleHandCardNames(guestPage);
      if (hand.some((n) => /Consultation/i.test(n))) {
        await clickLocalButton(guestPage, "caster-keep", /^\s*KEEP HAND/i);
        console.log("caster kept", JSON.stringify(hand));
        casterKept = true;
      } else {
        await clickLocalButton(guestPage, "caster-mulligan", /^\s*MULLIGAN/i);
        console.log("caster mulligan", JSON.stringify(hand));
      }
      await sleep(2500);
      continue;
    }
    await sleep(1000);
  }
  if (!casterKept) throw new Error("caster never kept a hand with Demonic Consultation");
  // Drive to the caster's turn, play a Swamp and cast Consultation through
  // the e2e command API (the stale harness helper looks for old labels).
  const rawState = (page) => page.evaluate(async () => {
    const api = window.__ironsmithE2E;
    const rs = await api?.runtimeState?.();
    return rs ? { perspective: rs.perspective, decision: rs.decision, verified_consult: rs.verified_consult,
      active: rs.active_player, mana_payment: rs.mana_payment || null, stack: (rs.stack_objects || []).map((e) => e.name),
      players: (rs.players || []).map((p) => ({ library: p.library_size, exile: (p.exile_cards || p.exile || []).length })) } : null;
  });
  const submit = (page, command, label) => page.evaluate(async ({ command, label }) => {
    try { await window.__ironsmithE2E.submitMultiplayerCommand(command, label); return true; } catch (e) { return String(e?.message || e); }
  }, { command, label });
  let playedSwamp = false;
  let castDone = false;
  for (let step = 0; step < 400 && !castDone; step += 1) {
    let acted = false;
    for (const [page, name] of [[guestPage, "caster"], [hostPage, "host"]]) {
      const rs = await rawState(page);
      const d = rs?.decision;
      if (!d || String(d.player) !== String(rs.perspective)) continue;
      if (name === "caster" && d.kind === "text_input") { castDone = true; break; }
      if (d.kind === "priority") {
        const actions = d.actions || [];
        let pick = null;
        if (name === "caster" && String(rs.active) === String(rs.perspective) && !playedSwamp) pick = actions.find((a) => /play.*swamp/i.test(a.label));
        if (name === "caster" && playedSwamp && !rs.stack.some((n) => /Consultation/.test(n))) pick = pick || actions.find((a) => /Demonic Consultation/i.test(a.label) && /cast/i.test(a.label + a.kind));
        if (pick) {
          const r = await submit(page, { type: "priority_action", action_index: pick.index, action_ref: pick.action_ref }, pick.label);
          console.log(`${name} -> ${pick.label}: ${r}`);
          if (/play.*swamp/i.test(pick.label)) playedSwamp = true;
          acted = true; await sleep(2500); break;
        }
        const pass = actions.find((a) => /pass/i.test(a.kind) || /^pass/i.test(a.label));
        if (pass) { await submit(page, { type: "priority_action", action_index: pass.index, action_ref: pass.action_ref }, "pass"); acted = true; await sleep(1500); break; }
        console.log(`${name} priority without pass`, JSON.stringify(actions.map((a) => [a.index, a.kind, a.label])));
      } else if (d.kind === "mana_payment") {
        const paid = await page.getByRole("button").filter({ hasText: /^\s*PAY\s*\d*\s*$/i }).first().click({ timeout: 5000 }).then(() => true).catch(() => false);
        console.log(`${name} pay clicked: ${paid}`);
        acted = true; await sleep(3000); break;
      } else {
        console.log(`${name} decision`, JSON.stringify(d).slice(0, 600), "payment", JSON.stringify(rs.mana_payment).slice(0, 300));
        if (d.kind === "select_options") {
          const opt = (d.options || []).find((o) => o.legal !== false && /swamp|\{B\}|black|pay|use/i.test(o.description)) || (d.options || []).find((o) => o.legal !== false);
          if (opt) { await submit(page, { type: "select_options", option_indices: [opt.index] }, opt.description); acted = true; await sleep(2500); break; }
        }
      }
    }
    if (!acted && !castDone) await sleep(1000);
  }
  if (!castDone) throw new Error("never reached the Consultation naming prompt");
  mark("cast driven");

  const sessions = await Promise.all([hostPage, guestPage].map(async (page) => {
    const session = await page.context().newCDPSession(page);
    await session.send("Profiler.enable");
    await session.send("Profiler.setSamplingInterval", { interval: 500 });
    return session;
  }));

  await Promise.all([hostPage, guestPage].map((page) => page.evaluate(() => { globalThis.__probeWorkerTaskLog = []; globalThis.__probeRenderLog = []; globalThis.__probeStateLog = []; })));
  // Worker CPU profiles (the engine runs in a dedicated worker).
  const workerProfilers = [];
  try {
    const bsession = await browser.newBrowserCDPSession();
    const { targetInfos } = await bsession.send("Target.getTargets");
    let nextId = 1;
    const pending = new Map();
    bsession.on("Target.receivedMessageFromTarget", (event) => {
      const message = JSON.parse(event.message);
      const resolve = pending.get(`${event.sessionId}:${message.id}`);
      if (resolve) { pending.delete(`${event.sessionId}:${message.id}`); resolve(message.result ?? message); }
    });
    const call = (sessionId, method, params = {}) => new Promise((resolve) => {
      const id = nextId++;
      pending.set(`${sessionId}:${id}`, resolve);
      bsession.send("Target.sendMessageToTarget", { sessionId, message: JSON.stringify({ id, method, params }) }).catch(() => resolve(null));
    });
    for (const info of targetInfos.filter((t) => t.type === "worker")) {
      const { sessionId } = await bsession.send("Target.attachToTarget", { targetId: info.targetId, flatten: false });
      await call(sessionId, "Profiler.enable");
      await call(sessionId, "Profiler.setSamplingInterval", { interval: 500 });
      workerProfilers.push({ info, sessionId, call });
    }
    console.log("worker targets", workerProfilers.map((w) => w.info.url.split("/").slice(-1)[0]));
  } catch (error) { console.log("worker profiling unavailable", String(error)); }

  let named = false;
  let revealSeenAt = null, peekSeenAt = null, forcedReveal = false, forcedPeek = false;
  let profiling = false;
  let seenSteps = new Set();
  let preLibrary = null;
  for (let step = 0; step < 600; step += 1) {
    const [hostSnap, guestSnap, guestRaw] = await Promise.all([fullUiSnapshot(hostPage), fullUiSnapshot(guestPage), rawState(guestPage)]);
    const decision = guestRaw?.decision || guestSnap?.state?.decision || null;
    const hint = guestRaw?.verified_consult || null;
    const caster = snapshotPlayer(guestSnap, 1);
    const hostCaster = snapshotPlayer(hostSnap, 1);
    const key = `${decision?.kind || "none"}:${decision?.player ?? ""}:${hint?.step || ""}:${String(decision?.description || "").slice(0, 60)}`;
    if (!seenSteps.has(key)) {
      seenSteps.add(key);
      mark("caster decision", { key, library: caster?.library_size, hostLibrary: hostCaster?.library_size,
        wait: guestSnap?.multiplayer?.peerWait?.operation || null });
    }
    if (!named && decision?.kind === "text_input") {
      preLibrary = Number(caster?.library_size);
      await guestPage.locator('input[placeholder="Enter a card name"], input[type="text"]').first().fill("Black Lotus");
      await Promise.all(sessions.map((s) => s.send("Profiler.start")));
      await Promise.all(workerProfilers.map((w) => w.call(w.sessionId, "Profiler.start")));
      profiling = true;
      mark("profiling started; naming Black Lotus", { library: preLibrary });
      await guestPage.evaluate(async () => {
        await window.__ironsmithE2E?.submitMultiplayerCommand?.({ type: "text_choice", value: "Black Lotus" }, "Black Lotus");
      });
      named = true;
      mark("name submitted");
      continue;
    }
    if (named && Number(caster?.library_size) === 0 && Number(hostCaster?.library_size) === 0) {
      mark("both peers see an empty library");
      break;
    }
    // Never answer the reveal prompt: record whether the client does.
    if (named && decision?.kind === "select_objects" && hint?.step === "reveal_prefix") {
      revealSeenAt ??= Date.now();
      if (Date.now() - revealSeenAt > 15000 && !forcedReveal) {
        // The owner client answers this prompt; the decision stays pending
        // while that submission runs, so check the hook actually sent it.
        const dbg = await guestPage.evaluate(() => (window.__autoRevealDebug || []).filter((entry) => entry.submit === "Reveal consulted cards"));
        mark(dbg.some((entry) => entry.sent) ? "auto-reveal dispatched" : "AUTO-REVEAL NOT DISPATCHED", { hint, attempts: dbg.length });
        forcedReveal = true;
        // Native main-thread breakdown (style/layout/paint) for 8 s of the reveal.
        if (process.env.PROBE_TRACE === "1") try {
          const cdp = sessions[1];
          const chunks = [];
          cdp.on("Tracing.dataCollected", (event) => chunks.push(...event.value));
          const done = new Promise((resolve) => cdp.once("Tracing.tracingComplete", resolve));
          await cdp.send("Tracing.start", { categories: "devtools.timeline,v8,blink,disabled-by-default-devtools.timeline", transferMode: "ReportEvents" });
          await sleep(8000);
          await cdp.send("Tracing.end");
          await done;
          fs.writeFileSync(path.join(outDir, "caster-trace.json"), JSON.stringify(chunks));
          mark("trace captured", { events: chunks.length });
        } catch (error) { mark("trace failed", { error: String(error) }); }
      }
    }
    if (named && decision?.kind === "select_options" && hint?.step === "peek_offer") {
      peekSeenAt ??= Date.now();
      if (Date.now() - peekSeenAt > 30000 && !forcedPeek) {
        mark("AUTO-PEEK DID NOT FIRE after 30 s; answering yes");
        await submit(guestPage, { type: "select_options", option_indices: [1] }, "manual peek");
        forcedPeek = true;
      }
    }
    for (const [page, label] of [[guestPage, "caster"], [hostPage, "host"]]) {
      if (await clickLocalButton(page, `${label}-done-${step}`, /^DONE$/i)) mark(`${label} pressed DONE`);
    }
    await sleep(250);
  }

  if (profiling) {
    const profiles = await Promise.all(sessions.map((s) => s.send("Profiler.stop")));
    for (const [index, { profile }] of profiles.entries()) {
      const name = index === 0 ? "host" : "caster";
      fs.writeFileSync(path.join(outDir, `${name}.cpuprofile`), JSON.stringify(profile));
      // Self time by function (+ url:line), top 40.
      const byId = new Map(profile.nodes.map((node) => [node.id, node]));
      const self = new Map();
      const dt = profile.timeDeltas;
      profile.samples.forEach((id, i) => {
        const node = byId.get(id);
        const f = node.callFrame;
        const k = `${f.functionName || "(anon)"} ${String(f.url).split("/").slice(-1)[0]}:${f.lineNumber + 1}`;
        self.set(k, (self.get(k) || 0) + (dt[i] || 0) / 1000);
      });
      const total = [...self.values()].reduce((a, b) => a + b, 0);
      const top = [...self.entries()].sort((a, b) => b[1] - a[1]).slice(0, 40);
      const lines = [`${name}: ${total.toFixed(0)} ms sampled`, ...top.map(([k, v]) => `${v.toFixed(0).padStart(8)} ms  ${k}`)];
      fs.writeFileSync(path.join(outDir, `${name}-top.txt`), lines.join("\n"));
      console.log(lines.slice(0, 25).join("\n"));
    }
  }
  for (const [index, w] of workerProfilers.entries()) {
    const result = await Promise.race([w.call(w.sessionId, "Profiler.stop").catch(() => null), sleep(3000).then(() => null)]);
    if (result?.profile) fs.writeFileSync(path.join(outDir, `worker${index}.cpuprofile`), JSON.stringify(result.profile));
  }
  for (const [page, name] of [[hostPage, "host"], [guestPage, "caster"]]) {
    const tasks = await page.evaluate(() => ({ tasks: globalThis.__probeWorkerTaskLog || [], renders: globalThis.__probeRenderLog || [], states: globalThis.__probeStateLog || [] }));
    fs.writeFileSync(path.join(outDir, `${name}-worker-tasks.json`), JSON.stringify(tasks));
  }
  for (const [page, name] of [[hostPage, "host"], [guestPage, "caster"]]) {
    const events = await page.evaluate(() => ({
      peerSync: window.__ironsmithPeerSyncEvents || [],
      perf: window.__ironsmithPerfEvents || [],
      diagnostics: window.__ironsmithDiagnostics?.export?.() || null,
    }));
    fs.writeFileSync(path.join(outDir, `${name}-events.json`), JSON.stringify(events, null, 1));
  }
  fs.writeFileSync(path.join(outDir, "marks.json"), JSON.stringify(marks, null, 1));
  console.log(`wrote ${outDir}`);
} catch (error) {
  console.error("PROBE FAILED", error?.stack || error);
  fs.writeFileSync(path.join(outDir, "error.txt"), String(error?.stack || error));
  for (const [name, page] of debugPages) {
    const buttons = await page.getByRole("button").evaluateAll((bs) => bs.filter((b) => b.offsetParent).map((b) => (b.innerText || b.getAttribute("aria-label") || "").trim().replace(/\s+/g, " ")).filter(Boolean)).catch(() => []);
    const snap = await fullUiSnapshot(page).catch(() => null);
    console.error(`DEBUG ${name} buttons`, JSON.stringify(buttons));
    console.error(`DEBUG ${name} decision`, JSON.stringify(snap?.state?.decision || null).slice(0, 800));
    console.error(`DEBUG ${name} status`, JSON.stringify(snap?.status || null), "step", snap?.state?.step, "wait", JSON.stringify(snap?.multiplayer?.peerWait || null).slice(0, 300));
  }
} finally {
  await withTimeout(Promise.allSettled([hostContext.close(), guestContext.close(), browser.close()]), 10000);
  await withTimeout(vite.close(), 10000);
  await closePeerServer(peerServer);
  process.exit(0);
}
