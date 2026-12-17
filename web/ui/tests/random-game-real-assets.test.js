import assert from "node:assert/strict";
import test from "node:test";
import { readFile, stat } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { collectRandomGameCards, randomGameCardBudget, resolveNamedCards } from "../src/lib/random-game-catalog.js";
import {
  cardMatchesFilters,
  createSeededRng,
  generateRandomGamePayload,
  randomGameDefaults,
  RANDOM_GAME_ZONES,
  zoneAcceptsCard,
} from "../src/lib/random-game.js";
import { normalizePuzzlePayload, PUZZLE_ZONE_ORDER } from "../src/lib/puzzles.js";
import { buildRandomStartingBoard } from "../src/lib/starting-board.js";

const CARDS_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../public/cards");
const built = await stat(path.join(CARDS_DIR, "index.json")).then(() => true, () => false);

/** Read the generated card assets straight off disk, as the browser would over HTTP. */
const fileFetch = async (url) => {
  const file = path.join(CARDS_DIR, "..", new URL(url).pathname);
  try {
    const body = await readFile(file, "utf8");
    return { ok: true, json: async () => JSON.parse(body) };
  } catch {
    return { ok: false, status: 404, json: async () => ({}) };
  }
};

test("startup starts a 1v1 match from complete supported lobby decks", { skip: !built }, async () => {
  const names = ["Alice", "Bob"];
  const requested = new Set();
  const fetchImpl = async (url) => {
    requested.add(String(url));
    return fileFetch(url);
  };
  const first = await buildRandomStartingBoard(names, 25, 96, {
    rng: createSeededRng("startup-catalogue"), fetchImpl,
  });
  const second = await buildRandomStartingBoard(names, 25, 96, {
    rng: createSeededRng("another-startup"), fetchImpl,
  });
  assert.deepEqual(first.players.map(player => player.name), names.slice(0, 2));
  assert.ok(requested.has(`http://localhost/catalog/${first.format}/index.json`));
  assert.notDeepEqual(first, second);
  // A real match start: no cards are placed; the engine deals and mulligans.
  assert.ok(first.players.every(player => Object.values(player.zones).flat().length === 0));
  assert.equal(first.match.format, "normal");
  assert.equal(first.match.startingLife, 25);
  assert.deepEqual(first.match.playerNames, names);
  assert.equal(first.match.commanders, undefined);
  const index = await fileFetch("http://localhost/cards/index.json").then(response => response.json());
  const cards = new Map(index.cards.map(card => [card.name, card]));
  for (const deck of first.match.decks) {
    assert.ok(deck.length >= 40);
    for (const name of deck) {
      assert.ok(cards.has(name), `${name} is supported`);
      assert.ok(cards.get(name).score >= .96, `${name} meets the fidelity setting`);
    }
  }
});

test("four-player startup builds Commander and Pauper EDH matches", { skip: !built }, async () => {
  const names = ["Alice", "Bob", "Charlie", "Diana"];
  for (const [rng, format, engineFormat, life] of [
    [() => 0.99, "commander", "commander", 40],
    [() => 0, "paupercommander", "pauper_commander", 30],
  ]) {
    const payload = await buildRandomStartingBoard(names, 123, 0, { rng, fetchImpl: fileFetch });
    assert.equal(payload.format, format);
    assert.equal(payload.match.format, engineFormat);
    assert.deepEqual(payload.match.playerNames, names);
    assert.equal(payload.match.startingLife, life);
    assert.equal(payload.match.decks.length, 4);
    assert.equal(payload.match.commanders.length, 4);
    for (let seat = 0; seat < 4; seat++) {
      assert.ok(payload.match.commanders[seat].length > 0);
      assert.equal(payload.match.decks[seat].length + payload.match.commanders[seat].length, 100);
    }
  }
});

test("a table generated from the real card assets is one the engine can be handed", { skip: !built, timeout: 120000 }, async () => {
  const config = {
    ...randomGameDefaults(),
    playerCount: 2,
    zones: {
      battlefield: { count: 6, basics: 2 },
      hand: { count: 5, basics: 1 },
      library: { count: 12, basics: 6 },
      graveyard: { count: 3, basics: 0 },
      exile: { count: 1, basics: 0 },
      command: { count: 1, basics: 0 },
    },
  };
  const { cards, indexSize } = await collectRandomGameCards({
    config,
    rng: createSeededRng("real-assets"),
    want: randomGameCardBudget(config),
    accept: (card) => cardMatchesFilters(card, config)
      && RANDOM_GAME_ZONES.some((zone) => zoneAcceptsCard(zone, card)),
    fetchImpl: fileFetch,
  });
  assert.ok(indexSize > 1000, `the manifest should list the whole catalogue, saw ${indexSize}`);
  assert.ok(cards.length > 20, `the pool should fill from real cards, saw ${cards.length}`);
  assert.ok(cards.some((card) => card.permanent), "including permanents");
  assert.ok(cards.some((card) => !card.permanent), "and spells");

  const guaranteedCards = await resolveNamedCards(config.alwaysOnMyBattlefield, { fetchImpl: fileFetch });
  const guaranteedHandCards = await resolveNamedCards(config.alwaysInMyHand, { fetchImpl: fileFetch });
  assert.deepEqual(
    guaranteedCards.map((card) => card.name),
    ["Omniscience"],
    "the promised card resolves out of the real catalogue",
  );
  assert.deepEqual(
    guaranteedHandCards.map((card) => card.name),
    ["Sphinx of Foresight"],
    "the opening-hand card resolves out of the real catalogue",
  );
  const { payload, shortfalls, unavailableGuaranteed, unavailableGuaranteedHand } = generateRandomGamePayload({
    config,
    cards,
    guaranteedCards,
    guaranteedHandCards,
    rng: createSeededRng("real-table"),
  });
  assert.deepEqual(shortfalls, [], "the pool should cover every zone");
  assert.deepEqual(unavailableGuaranteed, []);
  assert.deepEqual(unavailableGuaranteedHand, []);
  assert.ok(payload.players[0].zones.battlefield.includes("Omniscience"), "on our own battlefield");
  assert.ok(!payload.players[1].zones.battlefield.includes("Omniscience"), "and only ours");
  assert.equal(payload.players[0].zones.hand.filter((name) => name === "Sphinx of Foresight").length, 1, "once in our own hand");

  // The payload has to survive the same normalisation the puzzle loader applies.
  const normalized = normalizePuzzlePayload(payload);
  assert.ok(normalized, "a puzzle payload the loader accepts");
  assert.equal(normalized.players.length, 2);
  assert.equal(normalized.players[0].zones.hand.filter((name) => name === "Sphinx of Foresight").length, 1);

  const byName = new Map([...cards, ...guaranteedCards].map((card) => [card.name, card]));
  const basics = new Set(["Plains", "Island", "Swamp", "Mountain", "Forest", "Wastes"]);
  for (const player of normalized.players) {
    // Zones the engine has no name for would reject the whole batch of cards.
    // Normalisation fills in every zone the loader knows, ante included, so
    // what matters is that no card was generated into it.
    for (const zone of Object.keys(player.zones)) {
      assert.ok(PUZZLE_ZONE_ORDER.includes(zone), `${zone} is a zone the loader knows`);
    }
    assert.deepEqual(player.zones.ante, [], "the engine has no ante zone to place a card in");
    assert.equal(player.zones.battlefield.length, 6);
    for (const name of player.zones.battlefield) {
      if (basics.has(name)) continue;
      const card = byName.get(name);
      assert.ok(card, `${name} came from the pool`);
      assert.equal(card.permanent, true, `${name} (${card.types.join("/")}) may sit on the battlefield`);
    }
    for (const name of player.zones.command) {
      const card = byName.get(name);
      assert.equal(card.legendary, true, `${name} can command`);
      assert.ok(card.types.some((type) => type === "Creature" || type === "Planeswalker"), name);
    }
    assert.equal(player.zones.library.filter((name) => basics.has(name)).length, 6);
  }
});
