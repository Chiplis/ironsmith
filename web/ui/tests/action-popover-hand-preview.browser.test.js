import process from "node:process";
import {Buffer} from "node:buffer";
import test, {after} from "node:test";
import {readFile,writeFile} from "node:fs/promises";
import {localCardBuildSource} from "../src/lib/card-build-draft.js";
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { createServer } from "vite";

const ritual = { id: 9, name: "Dark Ritual", card_types: ["instant"], type_line: "Instant" };
const elves = { id: 21, name: "Llanowar Elves", card_types: ["creature"], type_line: "Creature — Elf Druid" };

const state = {
  perspective: 0,
  players: [{
    id: 0,
    index: 0,
    name: "You",
    can_view_hand: true,
    hand_cards: [ritual],
    battlefield: [elves],
  }],
  decision: {
    kind: "priority",
    player: 0,
    actions: [
      { index: 0, kind: "cast_spell", object_id: 9, label: "Cast Dark Ritual", action_ref: { kind: "cast_spell", spell_id: 9 } },
      { index: 1, kind: "cast_spell", object_id: 9, label: "Cast Dark Ritual with kicker", action_ref: { kind: "cast_spell", spell_id: 9, casting_method: { kind: "kicker" } } },
      { index: 2, kind: "activate_ability", object_id: 21, label: "Activate Llanowar Elves: Add G", action_ref: { kind: "activate_ability", source_id: 21 } },
    ],
  },
};

// Only the first page pays for Vite's cold transforms.
let shared;
function startShared() {
  return shared ??= (async () => {
    const vite = await createServer({ server: { host: "127.0.0.1", port: 0, hmr: false, watch: null }, logLevel: "silent" });
    await vite.listen();
    return { vite, browser: await chromium.launch() };
  })();
}
after(async () => {
  if (!shared) return;
  const { vite, browser } = await shared;
  await browser.close();
  await vite.close();
});

async function harness(fixtureState = state, renderGate) {
  const { vite, browser } = await startShared();
  const page = await browser.newPage({ viewport: { width: 1200, height: 700 }, reducedMotion: "reduce" });
  const errors = [];
  page.on("pageerror", (error) => errors.push(String(error?.message || error)));
  await page.route("**/api.scryfall.com/**", (route) => route.abort());
  await page.route("**/cards.scryfall.io/**", (route) => route.abort());
  if (renderGate) await page.route("**/card-glint/**/magic-presentation.js", async route => {
    await renderGate;
    await route.continue();
  });
  await page.addInitScript((fixture) => { window.__actionPopoverHoverFixture = fixture; }, {
    state: fixtureState,
    actions: fixtureState.decision.actions,
    anchorRect: { left: 520, top: 180, right: 640, bottom: 320, width: 120, height: 140 },
  });
  await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/action-popover-hand-preview.html`, { timeout: 90000 });
  await page.locator('[data-action-popover] [data-action-row]').first().waitFor();
  await page.locator('[data-hand-case] .game-card.hand-card').first().waitFor();
  const rows = page.locator('[data-action-popover] [data-action-row]');
  return {
    page,
    errors,
    hover: async (index) => {
      await rows.nth(index).hover();
      await page.waitForTimeout(120);
    },
    away: async () => {
      await page.mouse.move(20, 20);
      await page.waitForTimeout(120);
    },
    previewObjectId: () => page.evaluate(() => window.__hoveredObjectId ?? null),
    liftedInHand: () => page.evaluate(
      () => Array.from(document.querySelectorAll('[data-hand-case] .game-card.inspected'))
        .map((card) => card.getAttribute("data-object-id")),
    ),
    close: () => page.close(),
  };
}

test("a menu row previews its card once: in hand if the hand is showing it, otherwise in the frame", { timeout: 120000 }, async () => {
  const { hover, away, previewObjectId, liftedInHand, errors, close } = await harness();
  try {
    // A card the hand is holding answers the hover by lifting out of the fan.
    // Opening the frame preview too would say the same thing twice.
    await hover(0);
    assert.deepEqual(await liftedInHand(), ["9"]);
    assert.equal(await previewObjectId(), null, "no frame preview for a card the hand is showing");

    await hover(1);
    assert.deepEqual(await liftedInHand(), ["9"], "every way to play it lifts the same card");
    assert.equal(await previewObjectId(), null);

    // Nothing in the hand can show a battlefield permanent, so its row falls
    // back to the frame preview.
    await hover(2);
    assert.deepEqual(await liftedInHand(), [], "the hand card drops back into the fan");
    assert.equal(await previewObjectId(), "21");

    // Walking back onto a hand row closes the frame preview it left open.
    await hover(0);
    assert.deepEqual(await liftedInHand(), ["9"]);
    assert.equal(await previewObjectId(), null);

    await away();
    assert.deepEqual(await liftedInHand(), []);
    assert.equal(await previewObjectId(), null);
  } finally {
    assert.deepEqual(errors, []);
    await close();
  }
});


function modalDoubleFacedHand() {
  const front = {name:"Test Front", type_line:"Creature — Wizard", oracle_text:"Flying", mana_cost:"{U}"};
  const back = {name:"Test Back", type_line:"Land", oracle_text:"{T}: Add {U}.", mana_cost:""};
  const card = {...front, id:9, stable_id:99, layout:"modal_dfc", card_faces:[front, back]};
  const actions = [
    {index:0, kind:"cast_spell", object_id:9, label:"Cast Test Front", action_ref:{kind:"cast_spell", spell_id:9}},
    {index:1, kind:"play_land", object_id:9, label:"Play Test Back", action_ref:{kind:"play_land", land_id:9, back_face:true}},
  ];
  return {...state, players:[{...state.players[0], hand_cards:[card]}], decision:{...state.decision, actions}};
}

test("alternate-face menu hover turns the hand card and retains it after leaving", {timeout:120000}, async()=>{
  const {page,hover,away,errors,close}=await harness(modalDoubleFacedHand());
  try {
    const hand=page.locator('[data-hand-case] .game-card.hand-card');
    await hover(1);
    await page.waitForFunction(()=>document.querySelector('.hand-card')?.getAttribute('data-card-name')==='Test Back');
    await away();
    assert.equal(await hand.getAttribute('data-card-name'),'Test Back');
    await hover(0);
    await page.waitForFunction(()=>document.querySelector('.hand-card')?.getAttribute('data-card-name')==='Test Front');
    await away();
    assert.equal(await hand.getAttribute('data-card-name'),'Test Front');
    assert.deepEqual(errors,[]);
  } finally {await close();}
});


test("a held MDFC finishes the same back face as the hand while the pointer is still down", {timeout:120000}, async () => {
  let release;
  const gate = new Promise(resolve => { release = resolve; });
  const {page, hover, away, errors, close} = await harness(modalDoubleFacedHand(), gate);
  try {
    await hover(1);
    await away();
    const hand = page.locator('.hand-card[data-card-name="Test Back"]');
    const box = await hand.boundingBox();
    await page.mouse.move(box.x + box.width / 2, box.y + 24);
    await page.mouse.down();
    await page.mouse.move(320, 300, {steps:5});
    const held = page.locator('[data-held-card="9"]');
    await held.locator('.card-frame-fallback [aria-label="Test Back"]').waitFor();
    assert.equal(await held.locator("[data-displayed-mana-cost]").getAttribute("data-displayed-mana-cost"), "");
    release();
    const ready = '[data-card-glint-frame="ready"]';
    await held.locator(ready).waitFor();
    await hand.locator(ready).waitFor();
    assert.match(await held.locator(ready).getAttribute("aria-label"), /Test Back: Land.*Add/);
    assert.equal(await held.locator('.card-frame-fallback').count(), 0);
    assert.ok(await page.evaluate(() => {
      const held = document.querySelector('[data-held-card="9"] [data-card-glint-frame="ready"]');
      const hand = document.querySelector('.hand-card [data-card-glint-frame="ready"]');
      return held.toDataURL() === hand.toDataURL();
    }), "the held and in-hand frames have identical pixels");
    await page.mouse.up();
    assert.deepEqual(errors, []);
  } finally { release(); await close(); }
});

for (const embeddedFaces of [false,true]) {
  test(`Arkenstone Adventure hover persists with ${embeddedFaces ? 'embedded' : 'catalog'} faces`, {timeout:120000}, async()=>{
    const payload=JSON.parse(await readFile(new URL('../public/cards/the-arkenstone.json',import.meta.url),'utf8'));
    const source=localCardBuildSource(payload);
    const card={...source.card_faces[0],id:9,...(embeddedFaces ? {layout:'adventure',card_faces:source.card_faces} : {})};
    const actions=[
      {index:0,kind:'cast_spell',object_id:9,label:'Cast The Arkenstone',action_ref:{kind:'cast_spell',spell_id:9,casting_method:{kind:'normal'}}},
      {index:1,kind:'cast_spell',object_id:9,label:'Cast Seek the Heart (other half)',action_ref:{kind:'cast_spell',spell_id:9,casting_method:{kind:'split_other_half'}}},
    ];
    const fixture={...state,players:[{...state.players[0],hand_cards:[card]}],decision:{...state.decision,actions}};
    const {page,hover,away,errors,close}=await harness(fixture);
    try {
      await hover(1);
      await page.waitForFunction(()=>document.querySelector('.hand-card')?.dataset.cardName==='Seek the Heart');
      const hand=page.locator('[data-hand-case] .game-card.hand-card');
      await hand.getByRole('img',{name:/Seek the Heart/,includeHidden:true}).waitFor({state:'attached'});
      await away();
      assert.equal(await hand.getAttribute('data-card-name'),'Seek the Heart');
      await hover(0);
      await page.waitForFunction(()=>document.querySelector('.hand-card')?.dataset.cardName==='The Arkenstone');
      await away();
      assert.equal(await hand.getAttribute('data-card-name'),'The Arkenstone');
      assert.deepEqual(errors,[]);
    } finally {await close();}
  });
}

for (const [route, front, back] of [
  ['bonecrusher-giant', 'Bonecrusher Giant', 'Stomp'],
  ['sagu-wildling', 'Sagu Wildling', 'Roost Seek'],
  ['fire', 'Fire', 'Ice'],
  ['commit', 'Commit', 'Memory'],
  ['bottomless-pool', 'Bottomless Pool', 'Locker Room'],
  ['budoka-gardener', 'Budoka Gardener', 'Dokai, Weaver of Life'],
]) {
  test(`a front-only ${front} in hand prints ${back} too`, {timeout:120000}, async()=>{
    const source=localCardBuildSource(JSON.parse(await readFile(new URL(`../public/cards/${route}.json`,import.meta.url),'utf8')));
    const {name,mana_cost,oracle_text,power,toughness}=source.card_faces[0];
    // Exactly what the engine's hand snapshot carries.
    const card={id:9,stable_id:9,name,mana_cost,oracle_text,card_types:source.card_faces[0].type_line.split(' — ')[0].toLowerCase().split(' '),
      power_toughness:power!=null?`${power}/${toughness}`:null};
    const actions=[{index:0,kind:'cast_spell',object_id:9,label:`Cast ${front}`,action_ref:{kind:'cast_spell',spell_id:9}}];
    const {page,errors,close}=await harness({...state,players:[{...state.players[0],hand_cards:[card]}],decision:{...state.decision,actions}});
    try {
      const canvas=page.locator('[data-hand-case] .hand-card [data-card-glint-frame="ready"]');
      await canvas.waitFor({timeout:60000});
      const label=await canvas.getAttribute('aria-label');
      assert.ok(label.startsWith(`${front}: `) && label.includes(` // ${back}: `),label);
      if (process.env.HAND_SHOT_DIR) {
        const png=await canvas.evaluate(node=>node.toDataURL());
        await writeFile(`${process.env.HAND_SHOT_DIR}/${route}.png`,Buffer.from(png.split(',')[1],'base64'));
      }
      assert.deepEqual(errors,[]);
    } finally {await close();}
  });
}
