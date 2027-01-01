import test from "node:test";
import assert from "node:assert/strict";
import {
  decisionButtonAccentVars,
  decisionButtonPlayerId,
  useDecisionButtonAccent,
} from "../src/lib/decision-button-style.js";

const players = [
  { id: 0, name: "Alice" },
  { id: 1, name: "Bob" },
];

test("decision button uses the local accent with priority on another turn", () => {
  const state = {
    players,
    perspective: 0,
    active_player: 1,
    priority_player: 0,
  };
  const decision = { kind: "priority", player: 0 };

  assert.equal(decisionButtonPlayerId(state, decision), 0);
  const { style, isLocal } = useDecisionButtonAccent(state, decision);
  assert.equal(isLocal, true);
  assert.equal(style["--decision-main-accent"], "#4da3ff");
  assert.equal(style["--decision-main-rgb"], "77, 163, 255");
});

test("waiting on our turn uses the priority player's muted accent", () => {
  const state = { players, perspective: 0, active_player: 0, priority_player: 1 };
  const { style, isLocal } = useDecisionButtonAccent(state);
  assert.equal(isLocal, false);
  assert.equal(style["--decision-main-accent"], "#ff3b30");
  assert.equal(decisionButtonPlayerId(state, { kind: "targets", player: 0 }), 0);
});

test("decision button falls back to the local accent during phase transitions", () => {
  const state = {
    players,
    perspective: 0,
    active_player: null,
    priority_player: null,
  };

  assert.equal(decisionButtonPlayerId(state, null), 0);
  assert.equal(decisionButtonAccentVars(state, null)["--decision-main-accent"], "#4da3ff");
});

test("decision button follows custom colors when the local seat changes", () => {
  const overrides = { 0: "#ff0000", 1: "#00ff00" };
  for (const perspective of [0, 1]) {
    const state = { players, perspective, decision: { kind: "priority", player: perspective } };
    const { style, isLocal } = useDecisionButtonAccent(state, state.decision, overrides);
    assert.equal(isLocal, true);
    assert.equal(style["--decision-main-accent"], overrides[perspective]);
    assert.equal(style["--decision-main-rgb"], perspective === 0 ? "255, 0, 0" : "0, 255, 0");
    assert.equal(useDecisionButtonAccent(state, { player: 1 - perspective }, overrides).isLocal, false);
  }
});
