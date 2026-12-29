import test from "node:test";
import assert from "node:assert/strict";
import { setImmediate as tick } from "node:timers/promises";
import { gameArtPlan, lobbyArtPlan, preloadArtPlan, workQueue } from "../src/lib/known-card-art.js";
import { preloadPrivateDeckManifestArt } from "../src/hooks/peer-lobby/shared.js";
import { installEmbeddedCardCatalog } from "../src/lib/embedded-card-catalog.js";
import { buildRandomStartingBoard, loadRandomStartingBoard } from "../src/lib/starting-board.js";
import { poolImageHint, poolImageUrl, RANDOM_CARD_POOL_FORMAT } from "../src/lib/random-card-pool.js";
import { createArtPreviewLookup } from "../src/lib/scryfall.js";

test("puzzles prioritize the opening view, deduplicate all zones and omit placeholders", () => {
  assert.deepEqual(gameArtPlan({ players: [
    { zones: { hand: ["Lightning Bolt", "Hidden card"], library: ["Forest", "lightning bolt", "Island"] } },
    { zones: { hand: ["Mountain"], battlefield: ["Forest"], command: ["Atraxa"], graveyard: ["A"],
      exile: ["B"], ante: ["Cryptic Spires ({W}{B})"] } },
  ] }), { visible: ["Lightning Bolt", "Forest", "Atraxa", "A", "B"], later: ["Mountain", "Island", "Cryptic Spires"] });
  assert.deepEqual(gameArtPlan({ match: {
    decks: [["A"], ["B"]], sideboards: [["C"]], commanders: [["D"]], planarDecks: [["E"]],
  } }), { visible: ["D"], later: ["A", "B", "C", "E"] });
});

test("verified, unsettled and tournament lobbies never read opponents, including open lists", () => {
  const local = { localDeckText: "4 Lightning Bolt\nSideboard\n1 Forest", localCommanderText: "1 Sliver Queen" };
  for (const mode of [
    { securityMode: "verified", lockedSecurityMode: "verified", openDecklists: true },
    { securityMode: "trusted" },
    { securityMode: "trusted", lockedSecurityMode: "verified" },
    { securityMode: "trusted", lockedSecurityMode: "trusted", tournament: { tournamentId: "abc" } },
  ]) {
    const session = { ...local, ...mode, get players() { throw Error("accessed remote seats"); } };
    assert.deepEqual(lobbyArtPlan(session), { visible: ["Sliver Queen"], later: ["Lightning Bolt", "Forest"] });
  }
  const remote = { owner: 1, get slotSecrets() { throw Error("accessed remote openings"); } };
  preloadPrivateDeckManifestArt(remote, 0);
  preloadPrivateDeckManifestArt(remote, null);
  assert.deepEqual(lobbyArtPlan({ ...local, securityMode: "trusted", lockedSecurityMode: "trusted",
    players: [{ deck: ["Lightning Bolt"] }, { deck: ["Mountain"], commanders: ["A"], sideboard: ["B"] }],
  }), { visible: ["Sliver Queen", "A"], later: ["Lightning Bolt", "Mountain", "Forest", "B"] });
});

test("verified and trusted requests stay scoped, even with live fallback and WASM pending", async t => {
  const oldWindow = globalThis.window;
  const oldFetch = globalThis.fetch;
  const remove = installEmbeddedCardCatalog({ ready: new Promise(() => {}) });
  t.after(() => {
    remove();
    globalThis.fetch = oldFetch;
    if (oldWindow === undefined) delete globalThis.window;
    else globalThis.window = oldWindow;
  });
  const id = "132dc07f-74e2-4bd7-bdb1-4f5d5253c7f2";
  const scans = [], searches = [];
  globalThis.window = {};
  globalThis.fetch = async input => {
    const url = new URL(input);
    if (url.pathname === "/random-card-pool.json") return Response.json({
      format: RANDOM_CARD_POOL_FORMAT, cards: [
        ["Lightning Bolt", [], [], [], 1, 1, 1, id],
        ["Storm Crow", [], [], [], 2, 1, 1, false],
      ],
    });
    if (url.hostname === "api.scryfall.com") {
      searches.push(url.searchParams.get("q"));
      return Response.json({ data: [{ name: "Storm Crow",
        image_uris: { normal: "https://cards.scryfall.io/normal/front/0/0/crow.jpg" } }] });
    }
    scans.push(url.pathname);
    return new Response("image");
  };
  const warm = mode => preloadArtPlan(lobbyArtPlan({
    securityMode: mode, lockedSecurityMode: mode, openDecklists: true,
    localDeckText: "4 Lightning Bolt\n1 Unfinished Na", players: [{ deck: ["Storm Crow"] }],
  }), { knownOnly: true });
  warm("verified");
  await tick();
  assert.deepEqual(scans, ["/art/front/1/3/" + id + ".webp"]);
  assert.deepEqual(searches, []);
  warm("trusted");
  await tick();
  assert.equal(searches.length, 1);
  assert.match(searches[0], /Storm Crow/);
  assert.deepEqual(scans, ["/art/front/1/3/" + id + ".webp", "/art/front/0/0/crow.webp"]);
});

test("pool hints preserve CDN revisions and respect live basic land selection", () => {
  const url = "https://cards.scryfall.io/normal/front/1/3/132dc07f-74e2-4bd7-bdb1-4f5d5253c7f2.jpg?1787678033";
  const webp = url.replace("/normal/", "/grid/").replace(".jpg", ".webp");
  assert.equal(poolImageUrl(poolImageHint(url)), webp);
  assert.equal(poolImageUrl(poolImageHint(webp)), webp);
  assert.equal(poolImageHint(url.replace("/front/", "/back/")), null);
  assert.equal(poolImageHint(url.replace("/1/3/", "/0/0/")), null);
  assert.equal(poolImageUrl(false), "");
  const preview = createArtPreviewLookup();
  assert.equal(preview("Lightning Bolt", url).url, url);
  assert.ok(!preview("Forest", url).url);
});

test("visible work can overtake queued library work and failures can retry", async () => {
  const schedule = workQueue(1);
  const events = [];
  const add = (id, visible = false) => schedule(id, visible, () => events.push(id));
  schedule("a", false, async () => { events.push("a"); throw Error("offline"); });
  add("a"); add("b"); add("c"); add("c", true);
  await tick();
  add("a"); add("b");
  await tick();
  assert.deepEqual(events, ["a", "c", "b", "a"]);
});

test("startup chooses a complete board before engine readiness and rechecks its score", { timeout: 3000 }, async t => {
  let release;
  const ready = new Promise(resolve => { release = resolve; });
  const remove = installEmbeddedCardCatalog({
    ready, getIndexJson: () => ({ cards: [{ name: "Forest", route: "forest", score: 0.9 }] }),
    getSourceJson: () => assert.fail("the build pool should supply the classification"),
  });
  t.after(() => { release(); remove(); });
  const files = {
    "/random-card-pool.json": { format: RANDOM_CARD_POOL_FORMAT, types: ["Land"], supertypes: ["Basic"],
      cards: [["Forest", [0], [0], [], 0, 1, 1]] },
    "/catalog/modern/index.json": { decks: [{ detail: "forest.json" }] },
    "/catalog/modern/search-index.json": {},
    "/catalog/modern/forest.json": { mainboard: [{ name: "Forest", count: 60 }] },
  };
  const fetchImpl = async url => {
    const data = files[new URL(url).pathname];
    assert.ok(data, String(url));
    return { ok: true, json: async () => data };
  };
  const players = ["Alice", "Bob"];
  const board = await buildRandomStartingBoard(players, 20, 96, { rng: () => .99, fetchImpl, prefetch: true });
  assert.equal(board.match.decks[0].length, 60);
  release();
  const apply = async () => {};
  assert.equal(await loadRandomStartingBoard(players, 20, 90, {
    initialPayload: board, build: () => assert.fail("valid deal should be reused"), apply,
  }), board);
  const replacement = { players: [] };
  assert.equal(await loadRandomStartingBoard(players, 20, 96, {
    initialPayload: board, build: async () => replacement, apply,
  }), replacement);
});
