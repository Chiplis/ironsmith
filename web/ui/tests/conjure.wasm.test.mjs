import assert from "node:assert/strict";
import test from "node:test";
import { WasmGame, passPriority } from "./fixtures/rules-audit-game.mjs";

function resolveConjure(oracleText) {
  const game = new WasmGame();
  try {
    game.resetEmpty(["Alice", "Bob"], 20);
    game.createCustomCard({
      draft: {
        layout: "single",
        hasFuse: false,
        faces: [{
          name: "Lotus Test",
          manaCost: "{0}",
          cardTypes: ["Instant"],
          oracleText,
        }],
      },
      playerIndex: 0,
      zoneName: "hand",
      skipTriggers: true,
    });

    const cast = game.uiState().decision.actions.find(action => action.action_ref.kind === "cast_spell");
    assert.ok(cast);
    game.dispatch({ type: "priority_action", action_ref: cast.action_ref });
    passPriority(game);
    passPriority(game);

    return game.uiState().players[0];
  } finally {
    game.free();
  }
}

test("Conjure resolves from the embedded catalog without preloading the named card", () => {
  const player = resolveConjure("Conjure a Black Lotus card onto the battlefield.");
  assert.deepEqual(player.battlefield.map(card => card.name), ["Black Lotus"]);
  assert.equal(player.hand_size, 0);
  assert.equal(player.graveyard_size, 1);
});

test("Conjure looks up accented names and preserves the requested destination", () => {
  const player = resolveConjure("Conjure a Lórien Revealed card into your graveyard.");
  assert.deepEqual(player.graveyard_cards.map(card => card.name).sort(), ["Lotus Test", "Lórien Revealed"]);
  assert.equal(player.hand_size, 0);
});
