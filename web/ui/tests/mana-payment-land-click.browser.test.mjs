import test from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { createServer } from "vite";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
// Open battlefield and Escape still cancel payment alongside the Cancel button.
async function pressOpenBattlefield(page) {
  const point = await page.evaluate(() => {
    for (let y = 120; y < 700; y += 20) for (let x = 200; x < 1400; x += 40) {
      const element = document.elementFromPoint(x, y);
      if (element?.closest(".battlefield-row") && !element.closest('[data-object-id], button, [role="button"], [data-action-popover]')) return { x, y };
    }
    return null;
  });
  assert.ok(point, "an open battlefield point exists");
  await page.mouse.click(point.x, point.y);
}
const scenarioApi = `const e2eApi = {
  scenarioState: () => state,
  setupPayment: ({ card, lands, failAnalysis, extraHand = [] }) => runWasmInteraction(async () => {
    setAutoPassEnabled(false);
    setHoldRule("always");
    await game.resetEmpty(["Alice", "Bob"], 20);
    for (const name of lands) {
      await game.addCardToZone(0, name, "battlefield", true);
    }
    await game.addCardToZone(0, card, "hand", true);
    for (const name of extraHand) await game.addCardToZone(0, name, "hand", true);
    for (const seat of [0, 1]) await game.addCardToZone(seat, "Island", "library", true);
    await game.finishPuzzleSetup();
    let next = await game.uiState();
    for (let i = 0; i < 30; i++) {
      if (next.phase === "first main phase" && next.active_player === 0) break;
      const action = next.decision?.actions?.find(action =>
        ["keep_opening_hand", "begin_game", "continue_pregame", "pass_priority"].includes(action.kind));
      if (!action) throw new Error("Cannot advance scenario: " + JSON.stringify(next.decision));
      next = await game.dispatch({ type: "priority_action", action_ref: action.action_ref });
    }
    if (failAnalysis) {
      game.getPaymentActivationOptions = async () => { throw new Error("Payment options unavailable in regression"); };
      game.analyzePayment = async () => { throw new Error("Payment ranking unavailable in regression"); };
    }
    await finalizeState(game, next);
  }),`;

async function withPayment(scenario, run) {
  process.env.VITE_E2E_TEST = "true";
  const server = await createServer({
    root,
    logLevel: "error",
    server: { host: "127.0.0.1", port: 0, hmr: false },
    plugins: [{
      name: "mana-payment-land-scenario",
      transform(code, id) {
        if (!id.endsWith("/context/GameContext.jsx")) return;
        assert.ok(code.includes("const e2eApi = {"));
        // Widen the race window so hand pricing runs while the target is queued.
        if (scenario.cooldown) code = code.replace("createWasmInteractionGate()",
          `createWasmInteractionGate({ debounceMs: ${scenario.cooldown} })`);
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
    // Start with an empty table so random board initialization cannot replace the fixture.
    const deck = Buffer.from("60 Island").toString("base64url");
    await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/?deck=${deck}`);
    await page.waitForFunction(() => window.__ironsmithE2E?.snapshot()?.loading === false);
    await page.waitForFunction(() => window.__ironsmithE2E.snapshot().status?.msg.includes("WASM loaded"));
    const close = page.getByRole("button", { name: "Close keyboard shortcuts" });
    if (await close.isVisible()) await close.click();
    await page.evaluate(input => window.__ironsmithE2E.setupPayment(input), scenario);
    await page.waitForFunction(() => {
      const state = window.__ironsmithE2E.scenarioState();
      return state?.phase === "first main phase" && state.decision?.analysis_complete !== false;
    });
    await page.waitForTimeout((scenario.cooldown || 0) + 300);
    await run(page);
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
    await server.close();
  }
}

test("real payment editor activates clicked lands when background options and ranking fail, and cancel restores them", { timeout: 90000 }, async () => {
  await withPayment({ card: "Tenured Inkcaster", lands: ["Plains", "Island", "Swamp"], failAnalysis: true }, async page => {
    const before = await page.evaluate(() => window.__ironsmithE2E.scenarioState());
    await page.evaluate(() => {
      const state = window.__ironsmithE2E.scenarioState();
      const spell = state.players[0].hand_cards.find(card => card.name === "Tenured Inkcaster");
      const action = state.decision.actions.find(action => action.kind === "cast_spell" && action.object_id === spell.id);
      if (!action) throw new Error("Missing timing-legal spell: " + JSON.stringify(state.decision));
      return window.__ironsmithE2E.dispatch({
        type: "priority_action", action_ref: action.action_ref,
      });
    });
    await page.waitForFunction(() => ["mana_payment", "select_options"].includes(window.__ironsmithE2E.scenarioState()?.decision?.kind));
    if (await page.evaluate(() => window.__ironsmithE2E.scenarioState().decision.kind === "select_options")) {
      await page.waitForTimeout(150);
      await page.evaluate(() => {
        const options = window.__ironsmithE2E.scenarioState().decision.options;
        const normal = options.find(option => /normal cast/i.test(option.description));
        if (!normal) throw new Error("Missing normal casting method: " + JSON.stringify(options));
        return window.__ironsmithE2E.dispatch({ type: "select_options", option_indices: [normal.index] });
      });
    }
    await page.waitForFunction(() => window.__ironsmithE2E.scenarioState()?.decision?.kind === "mana_payment");
    await page.waitForFunction(() => {
      const payment = window.__ironsmithE2E.scenarioState().mana_payment;
      return payment.mana_abilities.length === 3 && payment.activation_options_error === true;
    });
    for (const [name, color] of [["Island", "blue"], ["Plains", "white"], ["Swamp", "black"]]) {
      const land = before.players[0].battlefield.find(card => card.name === name);
      await page.locator(`.battlefield-row-card[data-object-id="${land.id}"]`).first().click();
      await page.waitForFunction(({ id, color }) => {
        const state = window.__ironsmithE2E.scenarioState();
        return state.players[0].mana_pool[color] === 1
          && state.players[0].battlefield.find(card => card.id === id)?.tapped === true;
      }, { id: land.id, color }, { timeout: 5000 });
      assert.equal(await page.getByRole("dialog", { name: "Activate mana ability" }).count(), 0);
    }
    const paid = await page.evaluate(() => window.__ironsmithE2E.scenarioState());
    assert.equal(paid.mana_payment.can_confirm, false, "three lands cannot fund the five-mana spell");
    await page.keyboard.press("Escape");
    await page.waitForFunction(() => window.__ironsmithE2E.scenarioState()?.decision?.kind === "priority");
    const after = await page.evaluate(() => window.__ironsmithE2E.scenarioState());
    assert.ok(after.players[0].hand_cards.some(card => card.name === "Tenured Inkcaster"));
    assert.ok(after.players[0].battlefield.every(card => !card.tapped));
    for (const color of ["white", "blue", "black"]) assert.equal(after.players[0].mana_pool[color], 0);
  });
});

test("Islandcycling stays private through edits and Cancel, then Pay commits the chosen land", { timeout: 90000 }, async () => {
  await withPayment({ card: "Lórien Revealed", lands: ["Island", "Mountain"] }, async page => {
    const live = () => page.evaluate(() => window.__ironsmithE2E.runtimeState());
    const view = () => page.evaluate(() => window.__ironsmithE2E.scenarioState());
    const start = async () => {
      await page.waitForFunction(() => window.__ironsmithE2E.scenarioState()?.decision?.actions?.some(a => a.kind === "activate_ability"));
      await page.waitForFunction(() => window.__ironsmithE2E.scenarioState().decision.analysis_complete !== false);
      await page.waitForTimeout(300);
      await page.evaluate(() => {
        const api = window.__ironsmithE2E;
        const action = api.scenarioState().decision.actions.find(a => a.kind === "activate_ability");
        return api.dispatch({ type: "priority_action", action_ref: action.action_ref });
      });
      await page.waitForFunction(() => window.__ironsmithE2E.scenarioState()?.mana_payment?.can_confirm, null, {timeout: 5000});
      assert.equal((await view()).cancelable, true);
      assert.equal((await live()).decision.kind, "priority");
    };
    await start();
    await pressOpenBattlefield(page);
    await page.waitForFunction(() => window.__ironsmithE2E.scenarioState().decision.kind === "priority");
    const restored = await live();
    assert.equal(restored.players[0].hand_cards[0].name, "Lórien Revealed");
    assert.equal(restored.players[0].graveyard_size, 0);
    assert.ok(restored.players[0].battlefield.every(card => !card.tapped));
    await start();
    const selected = (await view()).mana_payment.planned_sources[0].source_id;
    const other = restored.players[0].battlefield.find(card => String(card.id) !== selected);
    await page.waitForTimeout(400);
    await page.locator(`.battlefield-row-card[data-object-id="${other.id}"]`).first().click();
    // A basic land with a single tap ability is selected by the click itself.
    await page.waitForFunction(id => window.__ironsmithE2E.scenarioState().mana_payment?.planned_sources[0]?.source_id === String(id),
      other.id, { timeout: 5000 });
    assert.equal((await live()).decision.kind, "priority");
    await page.locator(".desktop-payment-action--hold").click();
    await page.waitForFunction(() => window.__ironsmithE2E.scenarioState().players[0].graveyard_size === 1, null, { timeout: 5000 });
    const paid = await live();
    assert.equal(paid.players[0].graveyard_cards[0].name, "Lórien Revealed");
    assert.deepEqual(paid.players[0].battlefield.filter(card => card.tapped).map(card => card.id), [other.id]);
    assert.equal(paid.stack_size, 1);
    assert.equal(paid.cancelable, false);
  });
});

for (const pay of [false, true]) {
  test(`Orchard completes its forced target during hand pricing after ${pay ? "Pay for Flash" : "a direct tap"}`, { timeout: 90000 }, async () => {
    const cooldown = 1500;
    await withPayment({
      card: "Flash", lands: ["Forbidden Orchard", "Boseiju, Who Endures"], cooldown,
      extraHand: [...Array(5).fill("Island"), "Atraxa, Grand Unifier"],
    }, async page => {
      await page.evaluate(pay => {
        const api = window.__ironsmithE2E;
        const state = api.scenarioState();
        const player = state.players[0];
        const card = pay ? player.hand_cards.find(c => c.name === "Flash")
          : player.battlefield.find(c => c.name === "Forbidden Orchard");
        const action = state.decision.actions.find(a => a.object_id === card.id);
        return api.dispatch({ type: "priority_action", action_ref: action.action_ref });
      }, pay);
      await page.waitForTimeout(cooldown + 150);
      if (pay) await page.locator(".desktop-payment-action--pay").click();
      else await page.getByRole("button", { name: "Blue", exact: true }).click();
      await page.waitForFunction(() => {
        const state = window.__ironsmithE2E.scenarioState();
        return state.decision.kind === "priority" && state.stack_objects[0]?.name === "Forbidden Orchard";
      }, null, { timeout: 10000 });
      const stack = await page.evaluate(() => window.__ironsmithE2E.scenarioState().stack_objects);
      assert.equal(stack[0].targets[0].player, 1);
      if (pay) assert.deepEqual(stack.find(o => o.name === "Flash").targets, []);
    });
  });
}
