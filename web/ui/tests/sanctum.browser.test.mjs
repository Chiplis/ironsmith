import test from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { createServer } from "vite";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
// Exercise the real App, hand, selection panel, and WASM engine together.
// Inject only scenario setup/readback into the existing test-only API.
const scenarioApi = `const e2eApi = {
  scenarioState: () => state,
  setupSanctum: () => runWasmInteraction(async () => {
    setAutoPassEnabled(false);
    setHoldRule("always");
    await game.resetEmpty(["Alice", "Bob"], 20);
    await game.addCardToZone(0, "Polluted Delta", "battlefield", true);
    await game.addCardToZone(0, "Forest", "battlefield", true);
    for (const player of [0, 1]) {
      for (let i = 0; i < 5; i++) await game.addCardToZone(player, "Forest", "library", true);
    }
    await game.addCardToZone(0, "The Theorist, Jace Beleren", "hand", true);
    await game.finishPuzzleSetup();
    let next = await game.uiState();
    for (let i = 0; i < 30; i++) {
      if (next.phase === "first main phase" && next.active_player === 0) break;
      const action = next.decision?.actions?.find(action =>
        ["keep_opening_hand", "begin_game", "continue_pregame", "pass_priority"].includes(action.kind));
      if (!action) throw new Error("Cannot advance scenario: " + JSON.stringify(next.decision));
      next = await game.dispatch({ type: "priority_action", action_ref: action.action_ref });
    }
    await game.addCardToZone(0, "Theorist's Sanctum", "library", true);
    next = await game.uiState();
    const delta = next.players[0].battlefield.find(c=>c.name==="Polluted Delta");
    next = await game.dispatch({type:"priority_action",action_ref:{kind:"activate_ability",source:delta.id,ability_index:0}});
    for(let i=0; i<5 && next.decision.kind==="priority"; i++){
      next=await game.dispatch({type:"priority_action",action_ref:{kind:"pass_priority"}});
    }
    await finalizeState(game, next);
  }),`;

test("Polluted Delta offers a Jace reveal when fetching Theorist's Sanctum", { timeout: 150000 }, async () => {
  process.env.VITE_E2E_TEST = "true";
  const server = await createServer({
    root,
    logLevel: "error",
    server: { host: "127.0.0.1", port: 0, hmr: false },
    plugins: [{
      name: "sanctum-scenario",
      transform(code, id) {
        if (!id.endsWith("/context/GameContext.jsx")) return;
        assert.ok(code.includes("const e2eApi = {"));
        return code.replace("const e2eApi = {", scenarioApi);
      },
    }],
  });
  await server.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/`);
    await page.waitForFunction(() => window.__ironsmithE2E?.snapshot()?.loading === false);
    await page.waitForTimeout(1500); // Let the initial board presentation finish before replacing the game.
    await page.keyboard.press("Escape");
    await page.evaluate(() => window.__ironsmithE2E.setupSanctum());
    const state = () => page.evaluate(() => window.__ironsmithE2E.scenarioState());
    await page.waitForFunction(() => window.__ironsmithE2E.scenarioState()?.decision?.kind==="select_objects");
    await page.waitForTimeout(1500);
    const option = name => page.locator("[data-decision-option-object]").filter({hasText:name});
    const submit = page.getByRole("button", {name: /^Submit/i}).filter({visible:true}).last();
    await option("Theorist's Sanctum").click();
    await page.mouse.move(720, 210);
    await submit.click();
    const jace = option("The Theorist, Jace Beleren");
    await jace.waitFor();
    assert.match((await state()).decision.description, /(?:Reveal|Behold) a Jace/i);
    await jace.click();
    await page.locator('[data-decision-option-object][aria-pressed="true"]').waitFor();
    await page.mouse.move(720, 210);
    await submit.click();
    await page.waitForFunction(() => window.__ironsmithE2E.scenarioState().players[0].battlefield
      .some(card => card.name === "Theorist's Sanctum"));
    const land = (await state()).players[0].battlefield.find(card => card.name === "Theorist's Sanctum");
    assert.equal(land.tapped, false);
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
    await server.close();
  }
});
