import test from "node:test";
import assert from "node:assert/strict";
import {combinedFaceLayout, withOfficialOracleText} from "../src/lib/hand-oracle-text.js";
import {customCardAssets, registerCustomCardAssets} from "../src/lib/custom-card-assets.js";
import {handFrameFace} from "../src/lib/card-glint/hand.mjs";
import {cardGlintFace} from "../src/lib/card-glint/card.mjs";
import {cardFrameSnapshot} from "../src/lib/card-frame-snapshot.mjs";
import {handManaCostPresentation} from "../src/lib/hand-mana-cost.js";

test("hand cards take official Oracle text for single cards, the named face, and every split face", () => {
  const compiled = {name: "Lightning Bolt", oracle_text: "compiled"};
  assert.equal(withOfficialOracleText(compiled, {oracle_text: "Lightning Bolt deals 3 damage to any target."}).oracle_text,
    "Lightning Bolt deals 3 damage to any target.");
  const mdfc = {name: "Delver of Secrets", card_faces: [{name: "Delver of Secrets", oracle_text: "upkeep"}, {name: "Insectile Aberration", oracle_text: "Flying"}]};
  assert.equal(withOfficialOracleText({name: "Delver of Secrets", oracle_text: "compiled"}, mdfc).oracle_text, "upkeep");
  const split = withOfficialOracleText({name: "Fire // Ice", card_faces: [{name: "Fire", oracle_text: "a"}, {name: "Ice", oracle_text: "b"}]},
    {card_faces: [{name: "Fire", oracle_text: "Fire text"}, {name: "Ice", oracle_text: "Ice text"}]});
  assert.deepEqual(split.card_faces.map(face => face.oracle_text), ["Fire text", "Ice text"]);
});

test("missing official text keeps the compiled text", () => {
  const card = {name: "Unknown", oracle_text: "compiled"};
  assert.equal(withOfficialOracleText(card, null), card);
  assert.equal(withOfficialOracleText(card, {oracle_text: undefined}).oracle_text, "compiled");
  assert.equal(withOfficialOracleText(card, {card_faces: [{name: "Other", oracle_text: "x"}]}).oracle_text, "compiled");
});

const giant = {id: 4, name: "Bonecrusher Giant", mana_cost: "{2}{R}", oracle_text: "compiled", power_toughness: "4/3", card_types: ["creature"]};
const giantSource = {name: "Bonecrusher Giant // Stomp", layout: "adventure", keywords: [], card_faces: [
  {name: "Bonecrusher Giant", mana_cost: "{2}{R}", type_line: "Creature — Giant", oracle_text: "Giant text", power: "4", toughness: "3", image_uris: {art_crop: "default.jpg"}},
  {name: "Stomp", mana_cost: "{1}{R}", type_line: "Instant — Adventure", oracle_text: "Stomp text", image_uris: {art_crop: "default.jpg"}},
]};
const frame = (card, options) => cardGlintFace(JSON.parse(cardFrameSnapshot(card)), options);

test("a front-only hand card regains the other half printed on the same side", () => {
  const face = frame(withOfficialOracleText(giant, giantSource), {imageUrl: "chosen.jpg"});
  assert.equal(face.layout, "adventure");
  assert.deepEqual(face.faces.map(part => [part.name, part.rulesText, part.manaSymbols.join("")]),
    [["Bonecrusher Giant", "Giant text", "2R"], ["Stomp", "Stomp text", "1R"]]);
  assert.deepEqual([face.power, face.toughness], ["4", "3"]);
  assert.deepEqual(face.faces.map(part => part.illustration), ["chosen.jpg", "chosen.jpg"], "both halves keep the chosen printing");
});

test("live price and stats stay on the half the engine sent", () => {
  const live = handManaCostPresentation({...giant, power_toughness: "5/5"}, {players: [{hand_mana_costs: [{id: 4, name: giant.name, mana_cost: "{R}"}]}]});
  const face = frame(withOfficialOracleText(live, giantSource));
  assert.deepEqual(face.faces.map(part => part.manaSymbols.join("")), ["R", "1R"]);
  assert.deepEqual([face.power, face.toughness], ["5", "5"]);
});

test("every same-side layout is combined and double-faced cards are not", () => {
  const faces = [{name: "A", type_line: "Sorcery"}, {name: "B", type_line: "Sorcery"}];
  for (const layout of ["split", "aftermath", "adventure", "prepare", "room", "flip"]) {
    assert.equal(combinedFaceLayout({layout, card_faces: faces}), layout);
    assert.equal(withOfficialOracleText({name: "A"}, {layout, card_faces: faces}).card_faces.length, 2, layout);
  }
  assert.equal(combinedFaceLayout({layout: "omen", card_faces: faces}), "adventure");
  for (const layout of ["transform", "modal_dfc", "meld", undefined]) {
    assert.equal(withOfficialOracleText({name: "A"}, {layout, card_faces: faces}).card_faces, undefined, String(layout));
  }
  assert.equal(withOfficialOracleText({name: "Other"}, giantSource).card_faces, undefined, "a mismatched source is ignored");
});

test("the opening-hand prewarm requests the same frame as the mounted card", () => {
  const entry = {name: giant.name, oracle_text: "Giant text", mana_cost: "{2}{R}", power_toughness: "4/3", card_types: ["creature"],
    layout: giantSource.layout, keywords: [], card_faces: giantSource.card_faces.map(face => ({...face, image_uris: undefined}))};
  const options = {imageUrl: "chosen.jpg", printing: {set: "eld"}};
  const mounted = frame(withOfficialOracleText(giant, entry), options);
  assert.deepEqual(handFrameFace(entry, options), mounted);
  assert.deepEqual(frame(withOfficialOracleText(giant, giantSource), options), mounted, "catalogue and deck sources agree");
});

test("a custom two-part design prints both halves with their own art", () => {
  registerCustomCardAssets([{draft: {layout: "omen", faces: [
    {name: "Test Drake", cardTypes: ["Creature"], subtypes: ["Drake"], manaCost: "{3}{U}", oracleText: "Flying", power: "3", toughness: "2", artUrl: "https://example.test/drake.png", imageUrl: "https://example.test/full.png"},
    {name: "Test Portent", cardTypes: ["Sorcery"], subtypes: ["Omen"], manaCost: "{U}", oracleText: "Draw a card.", power: "", toughness: "", artUrl: "https://example.test/portent.png", imageUrl: "https://example.test/full.png"},
  ]}}]);
  const custom = customCardAssets("Test Drake");
  const face = frame(withOfficialOracleText({id: 1, name: "Test Drake", mana_cost: "{3}{U}", oracle_text: "compiled", power_toughness: "3/2"},
    {oracle_text: custom.displayOracleText, ...custom.printed}));
  assert.equal(face.layout, "adventure");
  assert.deepEqual(face.faces.map(part => [part.name, part.rulesText, part.illustration]), [
    ["Test Drake", "Flying", "https://example.test/drake.png"], ["Test Portent", "Draw a card.", "https://example.test/portent.png"]]);
});
