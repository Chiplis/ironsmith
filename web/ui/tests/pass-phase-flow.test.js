import test from "node:test";
import assert from "node:assert/strict";

import { passPhaseFlow } from "../src/lib/priority-stops.js";

const bear = { card_types: ["creature"], summoning_sick: false, tapped: false };
const state = (phase, step, battlefield = []) => ({
  phase, step, active_player: 0, perspective: 0,
  players: [{ id: 0, battlefield }, { id: 1, battlefield: [] }],
});

test("by default your own beginning of combat is the next stop after Main I", () => {
  assert.deepEqual(passPhaseFlow(state("FirstMain", null)), { from: "Main I", to: "Combat", nextTurn: false });
  assert.deepEqual(passPhaseFlow(state("FirstMain", null, [bear])), { from: "Main I", to: "Combat", nextTurn: false });
});

test("main phase with a ready attacker passes to the attack declaration", () => {
  assert.deepEqual(passPhaseFlow(state("FirstMain", null, [bear]), { "step:BeginCombat": "off" }),
    { from: "Main I", to: "Attackers", nextTurn: false });
});

test("without attackers the pass runs to the next selected stop", () => {
  assert.deepEqual(passPhaseFlow(state("FirstMain", null), { "step:BeginCombat": "off" }), { from: "Main I", to: "Main II", nextTurn: false });
  assert.deepEqual(passPhaseFlow(state("FirstMain", null), { "phase:Main2": "off", "step:BeginCombat": "always" }),
    { from: "Main I", to: "Combat", nextTurn: false });
});

test("past the last stop the pass runs into the next turn", () => {
  const flow = passPhaseFlow(state("Ending", "End"));
  assert.equal(flow.to, "Next Turn");
  assert.equal(flow.nextTurn, true);
});
