import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import initEngine, { WasmGame } from "../../wasm_demo/pkg/engine.js";
import { replayTrustedActions } from "../src/lib/relay/replay-trusted-match.js";
import { finishPuzzlePregame, passToFirstMain } from "./fixtures/native-game-setup.mjs";

await initEngine({ module_or_path: await readFile(new URL("../../wasm_demo/pkg/engine_bg.wasm", import.meta.url)) });

async function cardSources(routes) {
  return Promise.all(routes.map(async name =>
    JSON.parse(await readFile(new URL(`../public/cards/${name}.json`, import.meta.url)))));
}

test("real WASM opens unproven casts, funds simple payments, and accepts manual floating mana", async () => {
  const sources = await cardSources(["grizzly-bears", "forest"]);
  for (const count of [1, 2]) {
    const game = new WasmGame();
    try {
      game.registerExternalCardSourcesJson(JSON.stringify(sources));
      game.resetEmpty(["Alice", "Bob"], 20);
      const spell = game.addCardToZone(0, "Grizzly Bears", "hand", true);
      for (let index = 0; index < count; index++) game.addCardToZone(0, "Forest", "battlefield", true);
      game.setDeferredPriorityAnalysis(true);
      game.finishPuzzleSetup();
      let state = game.uiState();
      let cast;
      for (let step = 0; step < 20; step++) {
        cast = state.decision?.actions?.find(action => action.kind === "cast_spell" && Number(action.object_id) === Number(spell));
        if (cast) break;
        const next = state.decision?.actions?.find(action => ["keep_opening_hand", "continue_pregame", "begin_game", "pass_priority"].includes(action.kind));
        assert.ok(next, "setup reaches timing-legal priority");
        state = game.dispatch({ type: "priority_action", action_ref: next.action_ref });
      }
      assert.ok(cast);
      assert.equal(cast.payment_proven, false);
      state = game.dispatch({ type: "priority_action", action_ref: cast.action_ref });
      assert.equal(state.decision?.kind, "mana_payment");
      assert.equal(state.mana_payment.can_confirm, count === 2);
      assert.equal(state.mana_payment.allocations.length, count === 2 ? 2 : 0);
      assert.equal(state.mana_payment.pool_before.green, 0, "opening a proposal has not tapped its sources");
      assert.ok(state.players[0].battlefield.every(card => !card.tapped));
      let activation;
      for (let index = 0; index < count; index++) {
        const ability = state.mana_payment.mana_abilities[0];
        assert.ok(ability, "mana abilities remain available while paying");
        activation = { type: "mana_payment", response: { action: "activate", source_id: ability.source_id, ability_index: ability.ability_index } };
        state = game.dispatch(activation);
        assert.equal(state.decision?.kind, "mana_payment");
        assert.equal(state.mana_payment.pool_before.green, index + 1);
      }
      assert.equal(state.mana_payment.can_confirm, count === 2);
      if (count === 2) {
        state = game.dispatch({ type: "mana_payment", response: { action: "confirm", plan_id: state.decision.plan_id, request_hash: state.decision.request_hash } });
        assert.ok(state.stack_objects.some(card => card.name === "Grizzly Bears"));
        assert.equal(state.players[0].mana_pool.green, 0);
      } else {
        game.cancelDecision();
        state = game.uiState();
        assert.ok(state.players[0].hand_cards.some(card => card.name === "Grizzly Bears"));
        assert.equal(state.players[0].mana_pool.green, 0);
        assert.ok(state.players[0].battlefield.every(card => !card.tapped));
        state = await replayTrustedActions(game, [
          { seq: 1, command: { type: "priority_action", action_ref: cast.action_ref } },
          { seq: 2, command: activation },
          { seq: 3, command: { type: "cancel_decision" } },
        ]);
        assert.ok(state.players[0].hand_cards.some(card => card.name === "Grizzly Bears"));
        assert.equal(state.players[0].mana_pool.green, 0);
        assert.ok(state.players[0].battlefield.every(card => !card.tapped));
      }
    } finally { game.setDeferredPriorityAnalysis(false); game.free(); }
  }
});

test("payment analysis can fund Meteor Golem with four Ancient Tombs", async () => {
  const game = new WasmGame();
  try {
    game.registerExternalCardSourcesJson(JSON.stringify(await cardSources(["meteor-golem", "ancient-tomb", "mountain"])));
    game.resetEmpty(["Alice", "Bob"], 20);
    const golem = game.addCardToZone(0, "Meteor Golem", "hand", true);
    for (let land = 0; land < 4; land++) game.addCardToZone(0, "Ancient Tomb", "battlefield", true);
    finishPuzzlePregame(game);
    passToFirstMain(game);
    game.setDeferredPriorityAnalysis(true);
    const cast = game.uiState().decision.actions.find(action => action.kind === "cast_spell" && Number(action.object_id) === Number(golem));
    assert.ok(cast);
    let state = game.dispatch({ type: "priority_action", action_ref: cast.action_ref });
    assert.equal(state.decision.kind, "mana_payment");
    if (!state.mana_payment.can_confirm) {
      assert.equal(game.beginPaymentAnalysis("tombs"), true);
      let proposal = null;
      for (let step = 0; step < 1000 && proposal === null; step++) proposal = game.stepPaymentAnalysis("tombs", 8);
      assert.equal(proposal?.type, "mana_payment", "background analysis finds a payable plan");
      state = game.dispatch(proposal);
    }
    assert.equal(state.mana_payment.can_confirm, true);
    assert.equal(state.players[0].life, 20);
    state = game.dispatch({ type: "mana_payment", response: {
      action: "confirm", plan_id: state.decision.plan_id, request_hash: state.decision.request_hash,
    } });
    assert.ok(state.stack_objects.some(entry => entry.name === "Meteor Golem"));
    assert.equal(state.players[0].life, 12, "each Ancient Tomb deals two damage");
    assert.equal(state.players[0].mana_pool.colorless, 1, "the four lands produce eight mana and the spell costs seven");
  } finally { game.setDeferredPriorityAnalysis(false); game.free(); }
});
