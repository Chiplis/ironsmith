import test from "node:test";
import assert from "node:assert/strict";
import { Buffer } from "node:buffer";
import fs from "node:fs";
import { spawn } from "node:child_process";
import net from "node:net";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { createServer as createViteServer } from "vite";
export { assert, chromium, fs, path, test };

export const __dirname = path.dirname(fileURLToPath(import.meta.url));
export const UI_ROOT = path.resolve(__dirname, "..");
export const HARNESS_PATH = "/tests/fixtures/peer-lobby-harness.html";
export const HOST_DECK = "60 Island";
export const GUEST_DECK = "60 Mountain";
export const FULL_UI_RECONNECT_DISCONNECT_MS = 15250;
export const HOST_ZIFFLE_PUBLIC_OPEN_DECK = "7 Island\n1 Mystical Tutor\n52 Mountain";
export const HOST_ZIFFLE_OPENED_LAND_DECK = "7 Mountain\n1 Island\n5 Mountain\n1 Mystical Tutor\n46 Mountain";
export const FOUR_PLAYER_DECKS = [
  "60 Island",
  "60 Mountain",
  "60 Forest",
  "60 Plains",
];

export const nodeTestKeepAlive = setInterval(() => {}, 1000);
test.after(() => {
  clearInterval(nodeTestKeepAlive);
});

export const testKeepAlives = new WeakMap();
test.beforeEach((context) => {
  const keepAlive = setInterval(() => {}, 1000);
  testKeepAlives.set(context, keepAlive);
});
test.afterEach((context) => {
  const keepAlive = testKeepAlives.get(context);
  if (keepAlive) {
    clearInterval(keepAlive);
  }
  testKeepAlives.delete(context);
});

export function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export async function withTimeout(promise, ms) {
  let timer = null;
  try {
    return await Promise.race([
      promise,
      new Promise((resolve) => {
        timer = setTimeout(resolve, ms);
      }),
    ]);
  } finally {
    if (timer) clearTimeout(timer);
  }
}

export async function withRejectingTimeout(promise, ms, label) {
  let timer = null;
  try {
    return await Promise.race([
      promise,
      new Promise((_, reject) => {
        timer = setTimeout(
          () => reject(new Error(`${label} timed out after ${ms}ms`)),
          ms,
        );
      }),
    ]);
  } finally {
    if (timer) clearTimeout(timer);
  }
}

export async function freePort() {
  return new Promise((resolve, reject) => {
    const server = net.createServer();
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const address = server.address();
      const port = typeof address === "object" && address ? address.port : 0;
      server.close(() => resolve(port));
    });
  });
}

export async function startPeerServer(port) {
  const child = spawn(
    process.execPath,
    [
      "--input-type=module",
      "-e",
      `
        import { PeerServer } from "peer";

        let httpServer = null;
        PeerServer({
          host: "127.0.0.1",
          port: Number(process.env.PEER_PORT),
          path: "/peerjs",
          key: "peerjs",
          allow_discovery: false,
        }, (server) => {
          httpServer = server;
          console.log("PEER_READY");
        }).once("error", (error) => {
          console.error(error?.stack || error);
          process.exit(1);
        });

        function shutdown() {
          if (!httpServer) {
            process.exit(0);
            return;
          }
          httpServer.closeAllConnections?.();
          httpServer.close(() => process.exit(0));
          setTimeout(() => process.exit(0), 1000).unref();
        }

        process.on("SIGTERM", shutdown);
        process.on("SIGINT", shutdown);
      `,
    ],
    {
      cwd: UI_ROOT,
      env: {
        ...process.env,
        PEER_PORT: String(port),
      },
      stdio: ["ignore", "pipe", "pipe"],
    }
  );
  let stderr = "";
  child.stderr.on("data", (chunk) => {
    stderr += String(chunk);
  });
  await new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      reject(new Error(`PeerJS server did not start\n${stderr}`));
    }, 10000);
    child.stdout.on("data", (chunk) => {
      if (!String(chunk).includes("PEER_READY")) return;
      clearTimeout(timer);
      resolve();
    });
    child.once("exit", (code) => {
      clearTimeout(timer);
      reject(new Error(`PeerJS server exited with code ${code}\n${stderr}`));
    });
  });
  return child;
}

export async function closePeerServer(child) {
  if (!child || child.exitCode !== null) return;
  child.kill("SIGTERM");
  const exited = await Promise.race([
    new Promise((resolve) => child.once("exit", () => resolve(true))),
    sleep(3000).then(() => false),
  ]);
  if (exited) return;
  child.kill("SIGKILL");
  await Promise.race([
    new Promise((resolve) => child.once("exit", resolve)),
    sleep(3000),
  ]);
}

// IRONSMITH_TEST_PKG points at a freshly built package without installing it.
const pkg = process.env.IRONSMITH_TEST_PKG;
export const testPackage = pkg ? [{ name: 'test-package', enforce: 'pre',
  load(id) { return /wasm_demo\/pkg\/engine\.js$/.test(id.split('?')[0]) ? fs.readFileSync(path.join(pkg, 'engine.js'), 'utf8') : null; },
  configureServer(server) { server.middlewares.use((request, response, next) => {
    if (!/engine_bg\.wasm/.test(request.url) || /import/.test(request.url)) return next();
    response.setHeader('content-type', 'application/wasm');
    fs.createReadStream(path.join(pkg, 'engine_bg.wasm')).pipe(response);
  }); } }] : [];

export async function startHarnessServer(peerPort, envOverrides = {}, plugins = []) {
  const vitePort = await freePort();
  const harnessEnv = {
    VITE_PEER_HOST: "127.0.0.1",
    VITE_PEER_PORT: String(peerPort),
    VITE_PEER_PATH: "/peerjs",
    VITE_PEER_KEY: "peerjs",
    VITE_PEER_SECURE: "false",
    VITE_PEER_HEARTBEAT_INTERVAL_MS: "500",
    VITE_PEER_HEARTBEAT_TIMEOUT_MS: "2000",
    VITE_E2E_TEST: "true",
    ...envOverrides,
  };
  const previousEnv = new Map(
    Object.keys(harnessEnv).map((key) => [key, process.env[key]])
  );
  for (const [key, value] of Object.entries(harnessEnv)) {
    process.env[key] = String(value);
  }

  const vite = await createViteServer({
    plugins: [...testPackage, ...plugins],
    root: UI_ROOT,
    configFile: path.join(UI_ROOT, "vite.config.js"),
    clearScreen: false,
    logLevel: "silent",
    server: {
      host: "127.0.0.1",
      port: vitePort,
      strictPort: true,
      hmr: false,
      watch: null,
    },
  });
  const closeVite = vite.close.bind(vite);
  vite.close = async (...args) => {
    try {
      return await closeVite(...args);
    } finally {
      for (const [key, value] of previousEnv.entries()) {
        if (value == null) {
          delete process.env[key];
        } else {
          process.env[key] = value;
        }
      }
    }
  };
  await vite.listen();
  return {
    vite,
    baseUrl: `http://127.0.0.1:${vitePort}`,
  };
}

export async function openHarness(context, baseUrl, label) {
  const page = await context.newPage();
  const pageErrors = [];
  const pageConsole = [];
  page.on("pageerror", (error) => pageErrors.push(String(error?.stack || error)));
  page.on("console", async (message) => {
    let argsText = "";
    try {
      const args = await Promise.all(message.args().map((arg) => arg.jsonValue().catch(() => null)));
      argsText = ` ${JSON.stringify(args)}`;
    } catch {
      argsText = "";
    }
    pageConsole.push(`${message.type()}: ${message.text()}${argsText}`);
    if (pageConsole.length > 6000) pageConsole.shift();
    if (message.type() === "error") {
      // A failed request names its URL only in the message location.
      const url = message.text().startsWith("Failed to load resource") ? message.location()?.url : "";
      pageErrors.push(url ? `${message.text()} ${url}` : message.text());
    }
  });
  await page.route("https://api.scryfall.com/**", (route) =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({
        object: "card",
        name: "Test Card",
        image_uris: {},
        card_faces: [],
      }),
    })
  );
  await page.goto(`${baseUrl}${HARNESS_PATH}`);
  await page.waitForFunction(() => window.__peerHarness?.ready === true);
  page.__peerHarnessErrors = pageErrors;
  page.__peerHarnessLabel = label;
  return page;
}

export async function snapshot(page) {
  return page.evaluate(() => window.__peerHarness.snapshot());
}

export function compactSnapshotForFailure(snap) {
  if (!snap || typeof snap !== "object") return snap;
  const multiplayer = snap.multiplayer || {};
  const visibleState = snap.visibleState || {};
  const transcript = snap.auditTranscript || snap.liveAuditTranscript || {};
  return {
    multiplayer: {
      role: multiplayer.role,
      mode: multiplayer.mode,
      lobbyId: multiplayer.lobbyId,
      hostPeerId: multiplayer.hostPeerId,
      localPeerId: multiplayer.localPeerId,
      localPlayerIndex: multiplayer.localPlayerIndex,
      matchStarted: multiplayer.matchStarted,
      lastAppliedSequence: multiplayer.lastAppliedSequence,
      submittingAction: multiplayer.submittingAction,
      players: (multiplayer.players || []).map((player) => ({
        index: player.index,
        name: player.name,
        peerId: player.peerId,
        currentPeerId: player.currentPeerId,
        routePeerId: player.routePeerId,
        connected: player.connected,
        ready: player.ready,
      })),
    },
    visibleState: {
      snapshot_id: visibleState.snapshot_id,
      perspective: visibleState.perspective,
      phase: visibleState.phase,
      active_player: visibleState.active_player,
      priority_player: visibleState.priority_player,
      decision: visibleState.decision
        ? {
            type: visibleState.decision.type,
            player: visibleState.decision.player,
            actionCount: Array.isArray(visibleState.decision.actions)
              ? visibleState.decision.actions.length
              : undefined,
          }
        : null,
      players: (visibleState.players || []).map((player) => ({
        index: player.index,
        battlefield: Array.isArray(player.battlefield) ? player.battlefield.length : undefined,
        hand: Array.isArray(player.hand) ? player.hand.length : undefined,
        library: Array.isArray(player.library) ? player.library.length : undefined,
        graveyard: Array.isArray(player.graveyard) ? player.graveyard.length : undefined,
        exile: Array.isArray(player.exile) ? player.exile.length : undefined,
      })),
    },
    statusEvents: (snap.statusEvents || []).slice(-20).map((event) => event.message || event),
    syncEvents: (snap.syncEvents || []).slice(-20).map((event) => ({
      type: event.type,
      sequence: event.syncContext?.sequence ?? event.sequence,
      commandType: event.command?.type,
      message: event.message,
    })),
    transcriptActions: (transcript.actions || []).slice(-5).map((action) => ({
      seq: action.seq,
      actorIndex: action.actorIndex,
      commandType: action.command?.type,
      label: action.label,
    })),
    transcriptOutcome: transcript.outcome || null,
    perfEvents: (snap.perfEvents || []).slice(-50).map((event) => ({
      label: event.label,
      seq: event.payload?.seq,
      actor: event.payload?.actor,
      target_peer_id: event.payload?.target_peer_id,
      target_player_index: event.payload?.target_player_index,
      sent: event.payload?.sent,
      route: event.payload?.route,
      error: event.payload?.error,
    })),
  };
}

export async function waitForSnapshot(page, predicate, label, timeoutMs = 20000) {
  const started = Date.now();
  let lastSnapshot = null;
  while (Date.now() - started < timeoutMs) {
    lastSnapshot = await snapshot(page);
    if (predicate(lastSnapshot)) return lastSnapshot;
    await sleep(100);
  }
  assert.fail(`${label}\nLast snapshot: ${JSON.stringify(compactSnapshotForFailure(lastSnapshot), null, 2)}`);
}

export function checkpointImportEvents(snap) {
  return (snap.syncEvents || []).filter((event) => event.type === "sync_checkpoint_import");
}

export function syncedCommandEvents(snap) {
  return (snap.syncEvents || []).filter((event) => event.type === "synced_command");
}

export function assertNoPageErrors(...pages) {
  for (const page of pages) {
    const errors = page?.__peerHarnessErrors || [];
    assert.deepEqual(errors, [], `${page?.__peerHarnessLabel || "page"} had browser errors`);
  }
}

export function deckUrlParam(deckText) {
  return Buffer.from(String(deckText || ""), "utf8").toString("base64url");
}

export async function openFullUiPage(context, url, label) {
  const page = await context.newPage();
  const pageErrors = [];
  const pageConsole = [];
  page.on("pageerror", (error) => pageErrors.push(String(error?.stack || error)));
  page.on("console", async (message) => {
    let argsText = "";
    try {
      const args = await Promise.all(message.args().map((arg) => arg.jsonValue().catch(() => null)));
      argsText = ` ${JSON.stringify(args)}`;
    } catch {
      argsText = "";
    }
    pageConsole.push(`${message.type()}: ${message.text()}${argsText}`);
    if (pageConsole.length > 6000) pageConsole.shift();
    if (message.type() === "error") {
      // A failed request names its URL only in the message location.
      const url = message.text().startsWith("Failed to load resource") ? message.location()?.url : "";
      pageErrors.push(url ? `${message.text()} ${url}` : message.text());
    }
  });
  // Test pages must not list, or fail to reach, the production lobbies.
  await page.route(/^https:.*\/lobbies$/, (route) => route.fulfill({ contentType: "application/json",
    body: '{"lobbies":[]}', headers: { "Access-Control-Allow-Origin": "*" } }));
  await page.route("https://api.scryfall.com/**", (route) =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({
        object: "card",
        name: "Test Card",
        image_uris: {},
        card_faces: [],
      }),
    })
  );
  // The first page of a run waits for Vite to build the whole UI.
  await page.goto(url, { waitUntil: "domcontentloaded", timeout: 240000 });
  page.__peerHarnessErrors = pageErrors;
  page.__peerHarnessConsole = pageConsole;
  page.__peerHarnessLabel = label;
  return page;
}

export async function fullUiSnapshot(page) {
  const snapshot = await withTimeout(
    page.evaluate(() => window.__ironsmithE2E?.snapshot?.() || null).catch(() => null),
    5000,
  );
  return snapshot || null;
}

export async function waitForFullUiSnapshot(page, predicate, label, timeoutMs = 60000) {
  const started = Date.now();
  let lastSnapshot = null;
  while (Date.now() - started < timeoutMs) {
    lastSnapshot = await fullUiSnapshot(page);
    if (lastSnapshot && predicate(lastSnapshot)) return lastSnapshot;
    await sleep(250);
  }
  let body = "";
  try {
    body = await visibleBodyText(page);
  } catch {
    body = "<page unavailable>";
  }
  let dom = null;
  try {
    dom = await page.evaluate(() => ({
      readyState: document.readyState,
      title: document.title,
      hasHarness: Boolean(window.__ironsmithE2E?.snapshot),
      bodyHtml: String(document.body?.innerHTML || "").slice(0, 2000),
      rootHtml: String(document.querySelector("#root")?.innerHTML || "").slice(0, 2000),
    }));
  } catch (err) {
    dom = { error: String(err?.message || err) };
  }
  assert.fail(`${label}\nLast snapshot: ${JSON.stringify(lastSnapshot, null, 2)}\nurl: ${page.url()}\nerrors: ${JSON.stringify(page.__peerHarnessErrors || [], null, 2)}\nconsole: ${JSON.stringify((page.__peerHarnessConsole || []).slice(-80), null, 2)}\ndom: ${JSON.stringify(dom, null, 2)}\nbody:\n${body}`);
}

export async function waitForFullUiSync(hostPage, guestPage, label, timeoutMs = 60000) {
  const started = Date.now();
  let lastHost = null;
  let lastGuest = null;
  while (Date.now() - started < timeoutMs) {
    [lastHost, lastGuest] = await Promise.all([
      fullUiSnapshot(hostPage),
      fullUiSnapshot(guestPage),
    ]);
    if (
      lastHost?.multiplayer?.matchStarted
      && lastGuest?.multiplayer?.matchStarted
      && lastHost?.state
      && lastGuest?.state
      && Number(lastHost?.multiplayer?.lastAppliedSequence) === Number(lastGuest?.multiplayer?.lastAppliedSequence)
    ) {
      return { host: lastHost, guest: lastGuest };
    }
    await sleep(250);
  }
  assert.fail(
    `${label}\nhost: ${JSON.stringify(lastHost, null, 2)}\nguest: ${JSON.stringify(lastGuest, null, 2)}`
  );
}

export async function waitForFullUiPair(hostPage, guestPage, predicate, label, timeoutMs = 60000, pollIntervalMs = 250) {
  assert.ok(Number.isFinite(pollIntervalMs) && pollIntervalMs > 0, 'Positive UI observation interval required');
  const started = Date.now();
  let lastHost = null;
  let lastGuest = null;
  while (Date.now() - started < timeoutMs) {
    [lastHost, lastGuest] = await Promise.all([
      fullUiSnapshot(hostPage),
      fullUiSnapshot(guestPage),
    ]);
    if (lastHost && lastGuest && predicate(lastHost, lastGuest)) {
      return { host: lastHost, guest: lastGuest };
    }
    await sleep(pollIntervalMs);
  }
  const summarize = (snap) => ({
    status: snap?.status,
    role: snap?.multiplayer?.role,
    localPlayerIndex: snap?.multiplayer?.localPlayerIndex,
    lastAppliedSequence: snap?.multiplayer?.lastAppliedSequence,
    matchStarted: snap?.multiplayer?.matchStarted,
    submittingAction: snap?.multiplayer?.submittingAction,
    players: snap?.multiplayer?.players?.map((player) => ({
      index: player.index,
      name: player.name,
      peerId: player.peerId,
      currentPeerId: player.currentPeerId,
      connected: player.connected,
    })),
    decision: snap?.state?.decision,
    handSizes: snap?.state?.players?.map((player) => player.hand_size),
    librarySizes: snap?.state?.players?.map((player) => player.library_size),
    lastPerfEvents: snap?.perfEvents?.slice(-12),
  });
  const checkpointSummary = async (page) => page.evaluate(async () => {
    const checkpoint = await window.__ironsmithE2E?.publicCheckpoint?.();
    const syncCheckpoint = await window.__ironsmithE2E?.checkpoint?.();
    const objectsById = new Map((syncCheckpoint?.objects || []).map((object) => [
      Number(object.id),
      object,
    ]));
    const handEntries = (syncCheckpoint?.players || []).flatMap((player) =>
      (player.hand || []).map((objectId, index) => {
        const object = objectsById.get(Number(objectId)) || {};
        const hidden = object.hiddenCard || object.hidden_card || {};
        return {
          owner: player.id,
          index,
          objectId,
          name: object.name,
          slot: hidden.slot,
          publicSlot: hidden.publicSlot ?? hidden.public_slot,
          commitment: hidden.commitment,
          publicCommitment: hidden.publicCommitment ?? hidden.public_commitment,
        };
      })
    );
    return {
      hiddenZones: (checkpoint?.hidden_zones || checkpoint?.hiddenZones || []).map((zone) => ({
        owner: zone.owner,
        zone: zone.zone,
        count: zone.count,
        commitmentRoot: zone.commitmentRoot ?? zone.commitment_root,
      })),
      battlefield: checkpoint?.battlefield || [],
      publicExile: checkpoint?.publicExile || checkpoint?.public_exile || [],
      stack: checkpoint?.stack || [],
      objects: (checkpoint?.objects || []).map((object) => ({
        id: object.id,
        stableId: object.stableId ?? object.stable_id,
        owner: object.owner,
        controller: object.controller,
        zone: object.zone,
        name: object.identity?.name || null,
      })),
      handEntries,
    };
  }).catch((err) => ({ error: String(err?.message || err) }));
  const [hostCheckpoint, guestCheckpoint] = await Promise.all([
    checkpointSummary(hostPage),
    checkpointSummary(guestPage),
  ]);
  assert.fail(
    `${label}`
    + `\nhost(${hostPage.__peerHarnessLabel || "host"}): ${JSON.stringify(summarize(lastHost), null, 2)}`
    + `\nhostCheckpoint: ${JSON.stringify(hostCheckpoint, null, 2)}`
    + `\nguest(${guestPage.__peerHarnessLabel || "guest"}): ${JSON.stringify(summarize(lastGuest), null, 2)}`
    + `\nguestCheckpoint: ${JSON.stringify(guestCheckpoint, null, 2)}`
  );
}

export async function waitForFullUiSequenceAdvance(hostPage, guestPage, beforeSequence, label, timeoutMs = 120000) {
  return waitForFullUiPair(
    hostPage,
    guestPage,
    (host, guest) =>
      Number(host?.multiplayer?.lastAppliedSequence || 0) > Number(beforeSequence || 0)
      && Number(host?.multiplayer?.lastAppliedSequence || 0)
        === Number(guest?.multiplayer?.lastAppliedSequence || 0),
    label,
    timeoutMs,
  );
}

export async function assertNoFullUiSyncFailures(...pages) {
  const text = (await Promise.all(
    pages.filter(Boolean).map((page) => visibleBodyText(page).catch(() => ""))
  )).join("\n");
  assertNoSyncFailureText(text);
}

export async function assertNoFullUiSyncFailuresWithDebug(label, ...pages) {
  const text = (await Promise.all(
    pages.filter(Boolean).map((page) => visibleBodyText(page).catch(() => ""))
  )).join("\n");
  try {
    assertNoSyncFailureText(text, label);
  } catch (err) {
    const debug = await Promise.all(
      pages.filter(Boolean).map((page, index) => fullUiPageDebug(page, index))
    );
    const summary = debug.map((entry) => ({
      index: entry.index,
      status: entry.snapshot?.status || null,
      lastAppliedSequence: entry.snapshot?.multiplayer?.lastAppliedSequence ?? null,
      matchStarted: entry.snapshot?.multiplayer?.matchStarted ?? null,
      mode: entry.snapshot?.multiplayer?.mode ?? null,
      matchDisputed: entry.snapshot?.multiplayer?.matchDisputed || null,
    }));
    assert.fail(`${label}\n${err?.message || err}\nsummary: ${JSON.stringify(summary, null, 2)}\n${JSON.stringify(debug, null, 2)}`);
  }
}

export async function clickLocalButton(page, label, textPattern = null) {
  let button = page.locator('button:visible[data-local-action="true"]:enabled:not([aria-disabled="true"])');
  if (textPattern) {
    button = button.filter({ hasText: textPattern });
  }
  button = button.first();
  if ((await button.count()) === 0) return null;
  try {
    const text = (await button.innerText({ timeout: 1000 })).replace(/\s+/g, " ").trim();
    await activateButtonNode(button);
    return { label, text };
  } catch (err) {
    const message = String(err?.message || err || "");
    if (!message.includes("Timeout") && !message.includes("detached")) {
      throw err;
    }
    return null;
  }
}

export async function activateLocalButton(page, label, textPattern) {
  const button = page.locator('button:visible[data-local-action="true"]:enabled:not([aria-disabled="true"])').filter({ hasText: textPattern }).first();
  if ((await button.count()) === 0) return null;
  try {
    const text = (await button.innerText({ timeout: 1000 })).replace(/\s+/g, " ").trim();
    await activateButtonNode(button);
    return { label, text };
  } catch (err) {
    const message = String(err?.message || err || "");
    if (!message.includes("Timeout") && !message.includes("detached")) {
      throw err;
    }
    return null;
  }
}

export async function activateButtonNode(button) {
  await button.evaluate((node) => {
    node.dispatchEvent(new PointerEvent("pointerdown", {
      bubbles: true,
      cancelable: true,
      button: 0,
      buttons: 1,
      pointerId: 1,
      pointerType: "mouse",
    }));
    node.dispatchEvent(new PointerEvent("pointerup", {
      bubbles: true,
      cancelable: true,
      button: 0,
      buttons: 0,
      pointerId: 1,
      pointerType: "mouse",
    }));
    node.dispatchEvent(new MouseEvent("click", {
      bubbles: true,
      cancelable: true,
      button: 0,
      detail: 1,
    }));
  });
}

export async function clickEnabledButton(page, label, textPattern) {
  const button = page.locator('button:visible:enabled:not([aria-disabled="true"])').filter({ hasText: textPattern }).first();
  if ((await button.count()) === 0) return null;
  try {
    const text = (await button.innerText({ timeout: 1000 })).replace(/\s+/g, " ").trim();
    await activateButtonNode(button);
    return { label, text };
  } catch (err) {
    const message = String(err?.message || err || "");
    if (!message.includes("Timeout") && !message.includes("detached")) {
      throw err;
    }
    return null;
  }
}

export async function clickLastEnabledButton(page, label, textPattern) {
  const button = page.locator("button:enabled").filter({ hasText: textPattern }).last();
  if ((await button.count()) === 0) return null;
  try {
    const text = (await button.innerText({ timeout: 1000 })).replace(/\s+/g, " ").trim();
    await activateButtonNode(button);
    return { label, text };
  } catch (err) {
    const message = String(err?.message || err || "");
    if (!message.includes("Timeout") && !message.includes("detached")) {
      throw err;
    }
    return null;
  }
}

export async function clickLocalDecisionButton(page, label) {
  return clickLocalButton(page, label);
}

export async function visibleBodyText(page) {
  const text = await withTimeout(
    page.locator("body").innerText({ timeout: 10000 }).catch(() => ""),
    15000,
  );
  return String(text || "");
}

export async function buttonDebugText(page) {
  const buttons = await withTimeout(
    page.locator("button").evaluateAll((nodes) =>
      nodes.map((button) => ({
        text: (button.innerText || button.textContent || "").replace(/\s+/g, " ").trim(),
        disabled: button.disabled,
        ariaDisabled: button.getAttribute("aria-disabled"),
        localAction: button.getAttribute("data-local-action"),
      }))
    ).catch(() => []),
    5000,
  );
  return Array.isArray(buttons) ? buttons : [];
}

export async function fullUiPageDebug(page, index = 0) {
  const auditTranscript = await page.evaluate(async () => {
    const transcript = await window.__ironsmithE2E?.auditTranscript?.();
    const actions = Array.isArray(transcript?.actions) ? transcript.actions : [];
    return {
      actionCount: actions.length,
      actions: actions.map((action) => ({
        seq: action.seq,
        actor: action.actor,
        commandType: action.command?.type,
        commandKind: action.command?.kind,
        shuffleProofs: (action.audit?.shuffleProofs || []).map((proof) => ({
          owner: proof.owner,
          deckHash: proof.deckHash,
          beforeLen: (proof.beforeOrder || proof.before_order || []).length,
          afterLen: (proof.afterOrder || proof.after_order || []).length,
          epoch: proof.epoch,
        })),
        openings: (action.audit?.openings || []).map((opening) => ({
          owner: opening.owner,
          slot: opening.slot,
          objectId: opening.objectId ?? opening.object_id ?? null,
          shuffleObjectId: opening.shuffleObjectId ?? opening.shuffle_object_id ?? null,
          card: opening.card,
          position: opening.position ?? null,
          positionCommitment: opening.positionCommitment ?? opening.position_commitment ?? "",
          hasProof: Boolean(opening.ziffleReveal || opening.ziffleProof || opening.positionOpeningProof),
          timing: opening.timing,
        })),
      })),
    };
  }).catch((err) => ({ error: String(err?.message || err) }));
  const publicCheckpoint = await page.evaluate(async () => {
    const checkpoint = await window.__ironsmithE2E?.publicCheckpoint?.();
    const syncCheckpoint = await window.__ironsmithE2E?.checkpoint?.();
    const objectsById = new Map((syncCheckpoint?.objects || []).map((object) => [
      Number(object.id),
      object,
    ]));
    if (!checkpoint) return null;
    return {
      hiddenZones: (checkpoint.hidden_zones || checkpoint.hiddenZones || []).map((zone) => ({
        owner: zone.owner,
        zone: zone.zone,
        count: zone.count,
        commitmentRoot: zone.commitmentRoot ?? zone.commitment_root ?? null,
      })),
      players: (checkpoint.players || []).map((player) => ({
        id: player.id,
        life: player.life,
        handCount: player.hand_count ?? player.handCount,
        libraryCount: player.library_count ?? player.libraryCount,
        graveyard: player.graveyard || [],
      })),
      battlefield: checkpoint.battlefield || [],
      stack: checkpoint.stack || [],
      objects: (checkpoint.objects || []).map((object) => ({
        id: object.id,
        stableId: object.stableId ?? object.stable_id,
        owner: object.owner,
        controller: object.controller,
        zone: object.zone,
        name: object.identity?.name || null,
        tapped: object.tapped,
      })),
      handEntries: (syncCheckpoint?.players || []).flatMap((player) =>
        (player.hand || []).map((objectId, index) => {
          const object = objectsById.get(Number(objectId)) || {};
          const hidden = object.hiddenCard || object.hidden_card || {};
          return {
            owner: player.id,
            index,
            objectId: Number(objectId),
            name: object.name || object.identity?.name || null,
            hiddenSlot: hidden.slot ?? null,
            hiddenCommitment: hidden.commitment || "",
            publicSlot: hidden.publicSlot ?? hidden.public_slot ?? null,
            publicCommitment: hidden.publicCommitment || hidden.public_commitment || "",
          };
        })
      ),
    };
  }).catch((err) => ({ error: String(err?.message || err) }));
  return {
    index,
    label: page?.__peerHarnessLabel || "",
    url: page?.url?.() || "",
    errors: page?.__peerHarnessErrors || [],
    console: (page?.__peerHarnessConsole || []).slice(-30),
    snapshot: await fullUiSnapshot(page).catch((err) => String(err?.message || err)),
    auditTranscript,
    publicCheckpoint,
    buttons: await buttonDebugText(page).catch((err) => String(err?.message || err)),
    body: await visibleBodyText(page).catch((err) => String(err?.message || err)),
  };
}

export async function visibleHandCardNames(page) {
  const names = await withTimeout(
    page.locator(".hand-card[data-card-name]").evaluateAll((cards) =>
      cards
        .map((card) => String(card.getAttribute("data-card-name") || "").trim())
        .filter(Boolean)
    ).catch(() => []),
    5000,
  );
  return Array.isArray(names) ? names : [];
}

export function snapshotPlayer(snapshot, playerIndex) {
  return (snapshot?.state?.players || []).find(
    (player) => Number(player?.id) === Number(playerIndex)
  ) || null;
}

export async function stackCardCount(page, cardName) {
  const count = await withTimeout(
    page.locator(".stack-card[data-card-name]").evaluateAll((cards, name) =>
      cards.filter((card) => String(card.getAttribute("data-card-name") || "") === name).length,
      cardName,
    ).catch(() => 0),
    5000,
  );
  return Number(count) || 0;
}

export async function waitForNamedVisibleHand(page, label, timeoutMs = 60000, snapshotPredicate = null) {
  const started = Date.now();
  let names = [];
  let snapshot = null;
  while (Date.now() - started < timeoutMs) {
    if (snapshotPredicate) {
      snapshot = await fullUiSnapshot(page);
      if (!snapshotPredicate(snapshot)) {
        await sleep(250);
        continue;
      }
    }
    names = await visibleHandCardNames(page);
    if (names.length >= 7 && names.every((name) => !/^Hidden Card$/i.test(name))) {
      return names;
    }
    await sleep(250);
  }
  assert.fail(`${label}\nsnapshot: ${JSON.stringify(snapshot, null, 2)}\nhand: ${JSON.stringify(names, null, 2)}\nbody:\n${await visibleBodyText(page)}`);
}

export async function waitForVisibleBodyText(page, pattern, label, timeoutMs = 60000) {
  const started = Date.now();
  let text = "";
  while (Date.now() - started < timeoutMs) {
    text = await visibleBodyText(page);
    if (pattern.test(text)) return text;
    await sleep(500);
  }
  assert.fail(`${label}\nerrors: ${JSON.stringify(page.__peerHarnessErrors || [], null, 2)}\nconsole: ${JSON.stringify((page.__peerHarnessConsole || []).slice(-80), null, 2)}\nLast body text:\n${text}`);
}

export function assertNoSyncFailureText(text, label = "unexpected sync failure") {
  const failurePattern = /Unknown Ziffle Ceremony|Unknown ziffle ceremony|Private deck opening does not match slot|Ziffle card opening proof reveals a different committed slot|hidden card commitment does not match reveal|No direct ziffle route|Match clock elapsed time exceeds local observation|Sequenced action public checkpoint hash does not match local state|Sync failed|Match start failed|Auto-pass failed|Resync checkpoint hash mismatch|Match disputed|Protocol response timeout|Disconnect timeout policy failed/i;
  const match = String(text || "").match(failurePattern);
  assert.ok(!match, `${label}: ${match?.[0] || ""}`);
}

export async function hasLocalButton(page, textPattern) {
  const buttons = await buttonDebugText(page);
  return buttons.some((button) =>
    button.localAction === "true"
    && !button.disabled
    && button.ariaDisabled !== "true"
    && textPattern.test(button.text)
  );
}

export async function waitAndClickLocalButton(page, label, textPattern, timeoutMs = 90000) {
  const started = Date.now();
  while (Date.now() - started < timeoutMs) {
    const clicked = await activateLocalButton(page, label, textPattern);
    if (clicked) return clicked;
    await sleep(250);
  }
  assert.fail(
    `${label}\nbuttons: ${JSON.stringify(await buttonDebugText(page), null, 2)}\nbody:\n${await visibleBodyText(page)}`
  );
}

export async function waitAndClickEnabledButton(page, label, textPattern, timeoutMs = 90000) {
  const started = Date.now();
  while (Date.now() - started < timeoutMs) {
    const clicked = await clickEnabledButton(page, label, textPattern);
    if (clicked) return clicked;
    await sleep(500);
  }
  assert.fail(
    `${label}\nbuttons: ${JSON.stringify(await buttonDebugText(page), null, 2)}\nbody:\n${await visibleBodyText(page)}`
  );
}

export async function submitFullUiMultiplayerCommand(page, command, label, options = {}) {
  const attempts = Math.max(1, Number(options.routeRetryAttempts || 3));
  const timeoutMs = Math.max(1000, Number(options.timeoutMs || 120000));
  for (let attempt = 1; attempt <= attempts; attempt += 1) {
    try {
      return await withRejectingTimeout(
        page.evaluate(({ command: nextCommand, label: nextLabel }) => (
          window.__ironsmithE2E.submitMultiplayerCommand(nextCommand, nextLabel)
        ), { command, label }),
        timeoutMs,
        `${label || "multiplayer command"} submit`,
      );
    } catch (err) {
      const message = String(err?.message || err || "");
      const retryable =
        /No direct ziffle route to peer/i.test(message)
        || /Execution context was destroyed|navigation/i.test(message);
      if (
        attempt >= attempts
        || !retryable
      ) {
        const detailedMessage = `${message}
command: ${JSON.stringify(command, null, 2)}
buttons: ${JSON.stringify(await buttonDebugText(page).catch(() => []), null, 2)}
errors: ${JSON.stringify(page.__peerHarnessErrors || [], null, 2)}
console: ${JSON.stringify((page.__peerHarnessConsole || []).slice(-80), null, 2)}
body:
${await visibleBodyText(page).catch(() => "<page unavailable>")}`;
        throw new Error(detailedMessage, { cause: err });
      }
      await page.waitForLoadState("domcontentloaded", { timeout: 10000 }).catch(() => {});
      await page.waitForFunction(
        () => Boolean(window.__ironsmithE2E?.submitMultiplayerCommand),
        null,
        { timeout: 15000 }
      ).catch(() => {});
      await sleep(Math.max(500, Number(options.routeRetryDelayMs || 5000)));
    }
  }
  return null;
}

export async function startFullUiPeerMatch({
  baseUrl,
  hostContext,
  guestContext,
  hostDeckText = "60 Mountain",
  guestDeckText = "60 Mountain",
  hostName = "Chiplis",
  guestName = "Alice",
  hostLabel = "host-ui",
  guestLabel = "guest-ui",
  securityMode = "",
}) {
  const hostDeck = deckUrlParam(hostDeckText);
  const guestDeck = deckUrlParam(guestDeckText);
  const securityQuery = securityMode ? `&securityMode=${encodeURIComponent(securityMode)}` : "";
  const hostPage = await openFullUiPage(
    hostContext,
    `${baseUrl}/?name=${encodeURIComponent(hostName)}&deck=${hostDeck}${securityQuery}`,
    hostLabel
  );
  await hostPage.locator(".topbar-brand-menu-trigger").click({ timeout: 120000 });
  await hostPage.getByRole("button", { name: "Lobby", exact: true }).click();
  await hostPage.locator(".game-connection summary").click();
  await hostPage.getByLabel("Connection", { exact: true }).selectOption("peerjs");
  await hostPage.getByLabel("Format", { exact: true }).selectOption("normal");
  await hostPage.getByRole("button", { name: "Create Lobby", exact: true }).click();
  const lobby = await waitForFullUiSnapshot(hostPage,
    snap => snap.multiplayer.mode === 'lobby' && snap.multiplayer.lobbyId,
    "host creates shareable lobby", 120000);
  const lobbyCode = lobby.multiplayer.lobbyId;
  assert.ok(lobbyCode, "expected the full UI to create a lobby code");

  const guestPage = await openFullUiPage(
    guestContext,
    `${baseUrl}/?lobby=${encodeURIComponent(lobbyCode)}&name=${encodeURIComponent(guestName)}&deck=${guestDeck}`,
    guestLabel,
  );
  await Promise.all([
    waitForFullUiSnapshot(
      hostPage,
      (snap) => snap.canStartHostedMatch
        && snap.multiplayer.mode === "lobby"
        && snap.multiplayer.players.length === 2
        && snap.multiplayer.players.every((player) => player.connected !== false && player.ready),
      "host can start full UI match",
      60000,
    ),
    waitForFullUiSnapshot(
      guestPage,
      (snap) => snap.multiplayer.mode === "lobby"
        && snap.multiplayer.localPlayerIndex === 1
        && snap.multiplayer.players.length === 2
        && snap.multiplayer.players.every((player) => player.connected !== false && player.ready),
      "guest is ready in full UI lobby",
      60000,
    ),
  ]);

  await hostPage.getByRole("button", { name: "Start game", exact: true }).click();
  await Promise.all([hostPage, guestPage].map((page, seat) =>
    waitForFullUiSnapshot(page, (snap) => {
      assert.ok(!snap.status?.isError, snap.status?.msg);
      return snap.multiplayer.matchStarted && snap.multiplayer.localPlayerIndex === seat;
    }, `seat ${seat} starts full UI match`, 120000)
  ));

  return {
    hostPage,
    guestPage,
    lobbyCode,
    hostDeck,
    guestDeck,
  };
}

// ---------------------------------------------------------------------------
// Playing a full UI match by what each seat's page shows it.

const CHEAT_TEXT = /Cheat detected|Invalid priority action ref|Action order mismatch|invalid action sequence|command type does not match pending decision|does not match pending decision|invalid command payload|hidden object reference is not legal|Missing audit material|Missing public_open audit opening|Ziffle reveal-token request is not authorized|Ziffle card opening proof/i;

const seatView = page => page.evaluate(() => {
  const api = window.__ironsmithE2E;
  const state = api?.visibleState?.() || null;
  const { multiplayer, status } = api?.snapshot?.() || {};
  return JSON.parse(JSON.stringify({ state, multiplayer, status, draft: Boolean(state?.__actionDraft) }));
});

// An action being worked out here, or signed and not yet settled with the peers.
const inFlight = multiplayer => Boolean(multiplayer.submittingAction || multiplayer.verifyingAction);

const viewKey = ({ state, multiplayer }) => JSON.stringify([multiplayer?.lastAppliedSequence, state?.snapshot_id, state?.decision]);

export const offeredAction = (state, kind, name = "") => state.decision?.kind === "priority"
  ? state.decision.actions.find(action => action.action_ref?.kind === kind
    && action.payment_proven !== false && String(action.label).includes(name))
  : undefined;
export const priorityCommand = action => ({ type: "priority_action", action_ref: action.action_ref });
export const selectObjects = cards => ({ type: "select_objects", object_ids: cards.map(card => Number(card.id)) });
export const handNames = state => state.players[state.perspective].hand_cards.map(card => card.name);
export const onBattlefield = (state, seat, name) => (state.players[seat].battlefield || [])
  .filter(card => card.name === name).reduce((total, card) => total + Math.max(1, Number(card.count) || 1), 0);

// Trusted matches let the host pick the seed, so a case can fix its deal.
const forceTrustedSeed = seed => ({
  name: "forced-trusted-seed",
  transform(source, id) {
    if (!id.endsWith("/hooks/peer-lobby/messaging.js")) return undefined;
    assert.ok(source.includes("payload.seed = createMatchSeed(payload);"), "the host still picks the Trusted seed here");
    return source.replaceAll("payload.seed = createMatchSeed(payload);",
      `payload.seed = payload.securityMode === "trusted" ? ${seed} : createMatchSeed(payload);`);
  },
});

/**
 * Start a match in the real UI and hand `play` a driver for both seats.
 *
 * Decks must be legal, so no hand is certain. `hands[seat]` says which `cards`
 * a seat must keep and how many mulligans it takes (`least` to `most`). Nobody
 * can choose a Verified seed: when mulligans do not find the cards, a new
 * match is started. A `seed` makes the match Trusted and its deal fixed.
 * `actor` is the seat that takes the actions the case is about.
 */
export async function withFullUiMatch(options, play) {
  const { hostDeckText, guestDeckText, hands = [], actor = 0, startingSeat = null, seed = null, deals = 10 } = options;
  const securityMode = seed == null ? "verified" : "trusted";
  const peerPort = await freePort();
  const peerServer = await startPeerServer(peerPort);
  const { vite, baseUrl } = await startHarnessServer(peerPort, {
    VITE_PEER_HEARTBEAT_INTERVAL_MS: "3000", VITE_PEER_HEARTBEAT_TIMEOUT_MS: "45000",
  }, [...(seed == null ? [] : [forceTrustedSeed(seed)]), { name: "zz-log", transform(s, id) {
  if (id.endsWith("/peer-lobby/crypto-resync.js")) { const o = "    const dispute = buildActionForkDisputeEvidence({"; if (!s.includes(o)) throw new Error("zz1");
    const m = "    const existing = actionHistoryEntryForSequence(seq);"; if (!s.includes(m)) throw new Error("zz3");
    return s.replace(o, "const brief = a => JSON.stringify({seq:a.seq,actor:a.actorIndex,command:a.command,label:a.label,auditActor:a.audit?.actor,clock:a.audit?.clock||a.clock,ts:a.audit?.signedAtMs}).slice(0,1800); console.info('ZZFORK existing', brief(existing)); console.info('ZZFORK conflicting', brief(message));\n" + o); }
  if (id.endsWith("/hooks/usePeerLobby.js")) { const o = "      updateMultiplayer((prev) => ({ ...prev, submittingAction: true }));\n      try {\n"; if (s.split(o).length < 2) throw new Error("zz2");
    return s.replace(o, "      console.info('ZZSUBMIT', Math.round(performance.now()), 'after', multiplayerRef.current.lastAppliedSequence, JSON.stringify(command).slice(0,400), new Error().stack.split('\\n').slice(2,8).map(l=>l.trim().replace(/http.*src/,'')).join(' < '));\n" + o); }
} }]);
  const browser = await chromium.launch();
  try {
    for (let deal = 1; ; deal += 1) {
      const view = { viewport: { width: 1600, height: 1000 }, reducedMotion: "reduce" };
      const contexts = [await browser.newContext(view), await browser.newContext(view)];
      const { hostPage, guestPage } = await startFullUiPeerMatch({ baseUrl, hostContext: contexts[0],
        guestContext: contexts[1], hostDeckText, guestDeckText, securityMode, hostName: "Alice", guestName: "Bob" });
      const match = fullUiDriver([hostPage, guestPage], actor);
      assert.equal((await fullUiSnapshot(hostPage)).multiplayer.securityMode, securityMode);
      // The seat a case is about acts only when told to; the other auto-passes.
      const control = match.pages[actor].getByRole("button", { name: "Full control", exact: true }).first();
      if (await control.getAttribute("aria-pressed") !== "true") await control.click();
      match.mulligans = await match.openingHands(hands, startingSeat);
      if (match.mulligans) {
        await play(match);
        await match.settled();
        await match.assertClean("at the end of the match");
        assertNoPageErrors(hostPage, guestPage);
        return;
      }
      await match.assertClean(`deal ${deal}`);
      assert.ok(seed == null && deal < deals, `no deal gave the needed opening hands (${deal} tried)`);
      await Promise.all(contexts.map(context => context.close()));
    }
  } finally {
    await withTimeout(browser.close(), 10000);
    await withTimeout(vite.close(), 10000);
    await closePeerServer(peerServer);
  }
}

function fullUiDriver(pages, actor) {
  const texts = () => Promise.all(pages.map(visibleBodyText));

  async function assertClean(label) {
    for (const [seat, text] of (await texts()).entries()) {
      try {
        assertNoSyncFailureText(text, `${label}, seat ${seat}`);
        const cheat = text.match(CHEAT_TEXT);
        assert.ok(!cheat, `${label}, seat ${seat}: ${cheat?.[0]}`);
      } catch (error) {
        const views = await Promise.all(pages.map(seatView));
        const logs = pages.map(page => page.__peerHarnessConsole
          .filter(line => /fail|error|cheat|mismatch|reject/i.test(line)).slice(-6).map(line => line.slice(0, 600)));
        pages.forEach((p, i) => fs.writeFileSync(`${process.env.FULLLOG}-${i}.log`, p.__peerHarnessConsole.join('\n')));
        assert.fail(`${error.message}\n${describe(views)}\n${JSON.stringify(logs, null, 1)}`);
      }
    }
  }

  const describe = views => JSON.stringify(views.map(({ state, multiplayer, status, draft }) => ({
    sequence: multiplayer?.lastAppliedSequence, submitting: multiplayer?.submittingAction,
    verifying: multiplayer?.pendingVerification, mode: multiplayer?.mode, status, draft, turn: state?.turn_number,
    phase: state?.phase, step: state?.step, hand: state && handNames(state),
    decision: JSON.stringify(state?.decision)?.slice(0, 700),
  })), null, 1);

  /** Both seats agree and know their hands, nothing is in flight, and one has a decision. */
  async function settled(changedFrom = null, timeoutMs = 300000) {
    const end = Date.now() + timeoutMs;
    let views = [];
    while (Date.now() < end) {
      views = await Promise.all(pages.map(seatView));
      const [host, guest] = views;
      const quiet = views.every(({ state, multiplayer }) => state && multiplayer
        && !inFlight(multiplayer) && !multiplayer.pendingVerification
        // A Verified seat has its cards before it has opened them.
        && !handNames(state).includes("Hidden Card"))
        && host.multiplayer.lastAppliedSequence === guest.multiplayer.lastAppliedSequence;
      // An unfinished action exists only on the acting player's page.
      const drafting = views.findIndex(view => view.draft);
      const seat = drafting >= 0 ? drafting : Number(host.state?.decision?.player ?? -1);
      const agreed = drafting >= 0
        || host.state?.decision?.player === guest.state?.decision?.player && host.state?.decision?.kind === guest.state?.decision?.kind;
      // Whether an action can be paid for is worked out after priority arrives.
      const analyzed = views[seat]?.state?.decision?.analysis_complete !== false
        && views[seat]?.state?.mana_payment?.can_confirm !== false;
      if (quiet && agreed && analyzed && seat >= 0 && (!changedFrom || viewKey(views[seat]) !== changedFrom[seat])) {
        return { seat, state: views[seat].state, views, keys: views.map(viewKey) };
      }
      await assertClean("while waiting for both seats");
      await sleep(200);
    }
    assert.fail(`the seats never settled\n${describe(views)}`);
  }

  /**
   * Submit the deciding seat's command and wait until both seats have it.
   * The UI drops input aimed at a state it has not rendered yet, so repeat it,
   * but only while the page still shows the decision it answers.
   */
  async function act(now, command) {
    const end = Date.now() + 90000;
    let error = null;
    while (Date.now() < end) {
      const view = await seatView(pages[now.seat]);
      if (viewKey(view) !== now.keys[now.seat]) return settled(now.keys);
      if (!inFlight(view.multiplayer)) {
        console.log('LOG act', now.seat, view.multiplayer.lastAppliedSequence, JSON.stringify(command).slice(0,120));
        await withRejectingTimeout(pages[now.seat].evaluate(next => window.__ironsmithE2E.dispatch(next), command),
          60000, JSON.stringify(command)).catch(reason => { error = reason; });
      }
      for (let tries = 0; tries < 5 && viewKey(await seatView(pages[now.seat])) === now.keys[now.seat]; tries += 1) await sleep(200);
      await assertClean(JSON.stringify(command));
    }
    assert.fail(`${JSON.stringify(command)} had no effect: ${error?.message || error}\n${describe(await Promise.all(pages.map(seatView)))}`);
  }

  /** What a seat with nothing to do submits. `keep` names cards not to give up. */
  function idleCommand({ state }, keep = []) {
    const { decision } = state;
    if (decision.kind === "priority") {
      const action = ["keep_opening_hand", "continue_pregame", "begin_game", "pass_priority"]
        .map(kind => offeredAction(state, kind)).find(Boolean);
      assert.ok(action, `no way on from ${JSON.stringify(decision).slice(0, 600)}`);
      return priorityCommand(action);
    }
    if (decision.kind === "attackers" || decision.kind === "blockers") return { type: `declare_${decision.kind}`, declarations: [] };
    if (decision.kind === "mana_payment") {
      const payment = state.mana_payment || decision;
      return { type: "mana_payment", response: { action: "confirm", plan_id: payment.plan_id, request_hash: payment.request_hash } };
    }
    if (decision.kind === "select_objects") {
      const spare = [], kept = [], needed = [...keep];
      for (const card of decision.candidates.filter(entry => entry.legal !== false)) {
        const index = needed.indexOf(card.name);
        if (index < 0) spare.push(card); else { needed.splice(index, 1); kept.push(card); }
      }
      return selectObjects([...spare, ...kept].slice(0, decision.min || 0));
    }
    if (decision.kind === "select_options") {
      return { type: "select_options", option_indices: decision.options.filter(option => option.legal !== false)
        .slice(0, decision.min || 0).map(option => option.index) };
    }
    return assert.fail(`unexpected decision: ${JSON.stringify(decision).slice(0, 600)}`);
  }

  /**
   * Play on until `next` returns true. It sees each decision first and may
   * return a command for it; otherwise the seat passes, keeps or discards.
   */
  async function playUntil(label, next, { keep = [], timeoutMs = 600000 } = {}) {
    const end = Date.now() + timeoutMs;
    let now = await settled();
    while (Date.now() < end) {
      const chosen = await next(now);
      if (chosen === true) return now;
      const actions = now.state.decision.actions || [];
      if (!chosen && (now.state.decision.private_gate
        || now.state.decision.kind === "priority" && now.seat !== actor && !offeredAction(now.state, "keep_opening_hand")
        || actions.length === 1 && /^(continue_pregame|begin_game)$/.test(actions[0].action_ref?.kind))) {
        // The page answers this by itself unless the seat has a play to make;
        // submitting the same answer beside it would race.
        const moved = await settled(now.keys, 30000).catch(error => {
          if (/never settled/.test(error.message)) return null;
          throw error;
        });
        if (moved) { now = moved; continue; }
      }
      now = await act(now, chosen || idleCommand(now, keep[now.seat]));
    }
    return assert.fail(`${label}\n${describe(await Promise.all(pages.map(seatView)))}`);
  }

  /**
   * Mulligan and keep as `hands` asks. Returns the mulligans each seat took,
   * or null when this deal cannot give a seat its cards.
   */
  async function openingHands(hands, startingSeat = null) {
    const taken = [0, 0];
    let failed = false, first = null;
    await playUntil("both seats keep an opening hand", now => {
      const { decision } = now.state;
      first ??= now.seat;
      if (startingSeat != null && first !== startingSeat) return failed = true;
      const { cards = [], least = 0, most = cards.length ? 2 : least } = hands[now.seat] || {};
      if (decision.kind !== "priority") return undefined;
      const mulligan = decision.actions.find(action => action.action_ref?.kind === "take_mulligan");
      if (!mulligan) return !offeredAction(now.state, "keep_opening_hand");
      // Each mulligan has already put its cards on the bottom.
      const hand = handNames(now.state);
      assert.ok(hand.length === 7 - taken[now.seat] && !hand.includes("Hidden Card"),
        `seat ${now.seat} sees its own hand after ${taken[now.seat]} mulligans: ${hand}`);
      if (taken[now.seat] >= least && holds(hand, cards)) return undefined;
      if (taken[now.seat] >= most) return failed = true;
      taken[now.seat] += 1;
      return priorityCommand(mulligan);
    }, { keep: hands.map(hand => hand?.cards || []) });
    return failed ? null : taken;
  }

  return { pages, settled, act, playUntil, openingHands, assertClean, idleCommand };
}

/** The cards a seat's page draws face up in the opponent's hand. */
export const shownOpponentHand = (page, seat) => page.locator(`[data-opponent-hand="${1 - seat}"] [data-known]`)
  .evaluateAll(cards => cards.map(card => card.getAttribute("aria-label")));

/** The labels of the cards in the strip that opens over `owner`'s zone icon. */
export async function shownZoneCards(page, owner, zone) {
  await page.mouse.move(800, 400);
  await page.locator(`[data-zone-pile="${zone}"][data-zone-owner="${owner}"]`).hover();
  const cards = page.locator(`[data-zone-card="${zone}"]`);
  await cards.first().waitFor({ timeout: 30000 });
  const labels = await cards.evaluateAll(rows => rows.map(row => row.getAttribute("aria-label")));
  await page.mouse.move(800, 400);
  return labels;
}

/** The stack is empty and somebody has priority again, for both seats. */
export const resolved = ({ views }) => views.every(({ state, draft }) => !draft && state.stack_size === 0
  && state.decision?.kind === "priority");

export function holds(hand, cards) {
  const left = [...hand];
  return cards.every(card => {
    const index = left.indexOf(card);
    if (index >= 0) left.splice(index, 1);
    return index >= 0;
  });
}

const zoneSize = cards => (cards || []).reduce((total, card) => total + Math.max(1, Number(card.count) || 1), 0);
const stackNames = state => (state.stack_objects || state.stack_preview || []).map(entry => entry.name || entry.source_name || String(entry));
export const targetPlayer = player => ({ type: "select_targets", targets: [{ kind: "player", player }] });

/** Play a land and then cast `name`, as soon as `seat` can. */
export function develop({ state, seat }, actor, name) {
  if (seat !== actor || state.decision.kind !== "priority" || state.stack_size) return undefined;
  const action = offeredAction(state, "play_land") || offeredAction(state, "cast_spell", name);
  return action && priorityCommand(action);
}

/** Leaves the spell on the stack, agreed on by both seats. */
export async function castFromHand(match, actor, name) {
  const { views } = await match.playUntil(`seat ${actor} casts ${name}`, now => {
    const { state, seat, views } = now;
    if (views.every(view => view.state.stack_size === 1 && !view.draft)) return true;
    if (seat === actor && state.decision.kind === "targets") return targetPlayer(1 - actor);
    return develop(now, actor, name);
  });
  for (const { state } of views) assert.deepEqual(stackNames(state), [name], "both seats see the spell on the stack");
}

/** Name a card that is not in the deck, so the whole library is exiled. */
export async function consultForMissingCard(match, actor, missingName = "Black Lotus") {
  let before = null;
  const { views } = await match.playUntil("Demonic Consultation exiles the library", now => {
    const { state, views } = now;
    if (state.decision.kind === "text_input") {
      before = views.map(view => view.state.players[actor]);
      return { type: "text_choice", value: missingName };
    }
    return before && resolved(now) || undefined;
    // Verified asks hidden hands about every card exiled, one signed answer at a time.
  }, { timeoutMs: 1500000 });
  for (const [viewer, { state }] of views.entries()) {
    const after = state.players[actor], start = before[viewer];
    assert.ok(start.library_size > 0);
    assert.equal(after.library_size, 0, `seat ${viewer} sees the library emptied`);
    assert.equal(zoneSize(after.exile_cards), zoneSize(start.exile_cards) + start.library_size,
      `seat ${viewer} sees the whole library in exile`);
    assert.ok(!after.exile_cards.some(card => card.name === "Hidden Card"), `seat ${viewer} sees the exiled cards by name`);
  }
}

export async function clickAnyFullUiProgressAction(pages, label, timeoutMs = 90000) {
  const progressPattern = /PLAY MOUNTAIN|KEEP HAND|PREGAME|BEGIN GAME|CONTINUE|UNTAP|UPKEEP|DRAW|MAIN|PASS PRIORITY|RESOLVE/i;
  const started = Date.now();
  while (Date.now() - started < timeoutMs) {
    await assertNoFullUiSyncFailuresWithDebug(`${label}: unexpected sync failure before click`, ...pages);
    for (const [index, page] of pages.entries()) {
      const click = await clickLocalButton(page, `${label}-${index}`, progressPattern);
      if (click) return { page, index, click };
    }
    await sleep(1000);
  }

  const debug = await Promise.all(pages.map(async (page, index) => ({
    index,
    buttons: await buttonDebugText(page).catch((err) => String(err?.message || err)),
    body: await visibleBodyText(page).catch((err) => String(err?.message || err)),
  })));
  assert.fail(`${label}\n${JSON.stringify(debug, null, 2)}`);
}


export async function driveDemonicConsultationCast({
  hostPage,
  guestPage,
  actorPage,
  actorLabel,
  landAlreadyPlayed = false,
  maxSteps = 160,
}) {
  let drivingPage = actorPage;
  let playedSwamp = Boolean(landAlreadyPlayed);
  let attemptedCastConsultation = false;
  let castConsultation = false;
  let consultationOnStack = false;
  let lastDebug = "";

  for (let step = 0; step < maxSteps && !consultationOnStack; step += 1) {
    const [hostText, guestText, hostSnapshot, guestSnapshot] = await Promise.all([
      visibleBodyText(hostPage),
      visibleBodyText(guestPage),
      fullUiSnapshot(hostPage),
      fullUiSnapshot(guestPage),
    ]);
    const actorText = drivingPage === hostPage ? hostText : guestText;
    const actorSnapshot = drivingPage === hostPage ? hostSnapshot : guestSnapshot;
    const actorDecisionKind = String(actorSnapshot?.state?.decision?.kind || "");
    const combinedText = `${hostText}\n${guestText}`;
    lastDebug = combinedText;
    try {
      assertNoSyncFailureText(combinedText, "Demonic Consultation cast/payment should stay synced");
    } catch {
      await assertNoFullUiSyncFailuresWithDebug(
        "Demonic Consultation cast/payment should stay synced",
        hostPage,
        guestPage,
      );
    }

    if (!playedSwamp) {
      const result = await clickLocalButton(drivingPage, `${actorLabel}-play-swamp`, /PLAY SWAMP/i);
      if (result) {
        playedSwamp = true;
        await sleep(3500);
        continue;
      }
    }

    if (playedSwamp && !castConsultation && /CAST DEMONIC CONSULTATION/i.test(combinedText)) {
      let result = null;
      const candidatePages = [...new Set([drivingPage, hostPage, guestPage])];
      for (const page of candidatePages) {
        result = await clickLocalButton(
          page,
          `${actorLabel}-cast-consultation`,
          /CAST DEMONIC CONSULTATION/i
        );
        if (result) {
          drivingPage = page;
          break;
        }
      }
      if (!result) {
        for (const page of candidatePages) {
          result = await clickEnabledButton(
            page,
            `${actorLabel}-cast-consultation`,
            /CAST DEMONIC CONSULTATION/i
          );
          if (result) {
            drivingPage = page;
            break;
          }
        }
      }
      if (result) {
        attemptedCastConsultation = true;
        await sleep(2500);
        const [nextHostSnapshot, nextGuestSnapshot] = await Promise.all([
          fullUiSnapshot(hostPage),
          fullUiSnapshot(guestPage),
        ]);
        const nextActorSnapshot = drivingPage === hostPage ? nextHostSnapshot : nextGuestSnapshot;
        const nextActorKind = String(nextActorSnapshot?.state?.decision?.kind || "");
        if (
          /^(choose_option|text_input)$/i.test(nextActorKind)
          || await stackCardCount(hostPage, "Demonic Consultation") > 0
          || await stackCardCount(guestPage, "Demonic Consultation") > 0
        ) {
          castConsultation = true;
        }
        continue;
      }
    }

    if (playedSwamp && !castConsultation && attemptedCastConsultation) {
      for (const page of [...new Set([hostPage, guestPage])]) {
        if (await hasLocalButton(page, /CAST DEMONIC CONSULTATION/i)) {
          drivingPage = page;
          attemptedCastConsultation = false;
          break;
        }
      }
      if (!attemptedCastConsultation) {
        continue;
      }
    }

    if (attemptedCastConsultation || castConsultation) {
      const paymentPending = /Pay [\s\S]*Demonic Consultation|CHOOSE OPTION|remaining|Use\s+from mana pool/i.test(actorText);
      if (paymentPending) {
        castConsultation = true;
        const paymentOption =
          await clickLocalButton(
            drivingPage,
            `${actorLabel}-pay-consultation-with-swamp`,
            /Tap Swamp|SWAMP|ADD|BLACK|Use\s+from mana pool|\{B\}/i
          )
          || await clickEnabledButton(
            drivingPage,
            `${actorLabel}-pay-consultation-with-swamp`,
            /Tap Swamp|SWAMP|ADD|BLACK|Use\s+from mana pool|\{B\}/i
          );
        if (paymentOption) {
          await sleep(3000);
          continue;
        }
        const paymentSubmit =
          await clickLocalButton(drivingPage, `${actorLabel}-submit-consultation-payment`, /^SUBMIT$|^PAY$/i)
          || await clickEnabledButton(drivingPage, `${actorLabel}-submit-consultation-payment`, /^SUBMIT$|^PAY$/i);
        if (paymentSubmit) {
          await sleep(3000);
          continue;
        }
      }
      if (
        !paymentPending
        && /^(priority|text_input)$/.test(actorDecisionKind)
        && (
          await stackCardCount(hostPage, "Demonic Consultation") > 0
          || await stackCardCount(guestPage, "Demonic Consultation") > 0
        )
      ) {
        consultationOnStack = true;
        break;
      }
    }

    if (playedSwamp && !castConsultation && attemptedCastConsultation) {
      await sleep(1000);
      continue;
    }

    const progressToConsultationPattern = playedSwamp || actorPage !== hostPage
      ? /KEEP HAND|PREGAME|BEGIN GAME|UPKEEP|DRAW|MAIN|COMBAT|ATTACKERS|BLOCKERS|NO ATTACKERS|DONE|M2|END|CLEAN|PASS PRIORITY|RESOLVE/i
      : /KEEP HAND|PREGAME|BEGIN GAME|UPKEEP|DRAW|MAIN|PASS PRIORITY|RESOLVE/i;
    const hostProgress = await clickLocalButton(
      hostPage,
      `${actorLabel}-host-progress-to-consultation`,
      progressToConsultationPattern
    );
    if (hostProgress) {
      await sleep(2500);
      continue;
    }
    const guestProgress = await clickLocalButton(
      guestPage,
      `${actorLabel}-guest-progress-to-consultation`,
      progressToConsultationPattern
    );
    if (guestProgress) {
      await sleep(2500);
      continue;
    }
    await sleep(1000);
  }

  assert.equal(playedSwamp, true, `expected to play Swamp\n${lastDebug}`);
  assert.equal(castConsultation, true, `expected to cast Demonic Consultation\n${lastDebug}`);
  assert.equal(consultationOnStack, true, `expected Demonic Consultation to reach the stack\n${lastDebug}`);
}

