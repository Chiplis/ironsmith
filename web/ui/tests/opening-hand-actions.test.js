import test from "node:test";
import assert from "node:assert/strict";
import {
  findOpeningHandMulliganAction,
  findPregameActions,
  isOpeningHandDecision,
} from "../src/lib/opening-hand-actions.js";

const keepHand = { index: 0, kind: "pass_priority", label: "Keep hand", action_ref: { kind: "keep_opening_hand" } };
const mulligan = { index: 1, kind: "take_mulligan", label: "Mulligan", action_ref: { kind: "take_mulligan" } };
const passPriority = { index: 0, kind: "pass_priority", label: "Pass priority", action_ref: { kind: "pass_priority" } };

test("finds the mulligan action beside the keep-hand advance action", () => {
  const actions = [keepHand, mulligan];
  assert.equal(isOpeningHandDecision(actions, keepHand), true);
  assert.equal(findOpeningHandMulliganAction(actions, keepHand), mulligan);
});

test("recognizes keep hand from the pass action label alone", () => {
  const keepByLabel = { index: 0, kind: "pass_priority", label: "Keep hand" };
  assert.equal(findOpeningHandMulliganAction([keepByLabel, mulligan], keepByLabel), mulligan);
});

test("returns null once the player can no longer mulligan", () => {
  assert.equal(findOpeningHandMulliganAction([keepHand], keepHand), null);
});

test("ignores non-opening-hand priority decisions", () => {
  const cast = { index: 1, kind: "cast_spell", label: "Cast Mulligan", object_id: 7 };
  const stray = { index: 2, kind: "take_mulligan", label: "Mulligan" };
  assert.equal(isOpeningHandDecision([passPriority, cast, stray], passPriority), false);
  assert.equal(findOpeningHandMulliganAction([passPriority, cast, stray], passPriority), null);
});


test("surfaces the choice of next teammate beside the other pregame actions", () => {
  const teammate = {index: 2, action_ref: {kind: "choose_pregame_teammate", player: 1}};
  const reveal = {index: 3, kind: "use_pregame_action"};
  assert.deepEqual(findPregameActions([keepHand, mulligan, teammate, reveal]), [teammate, reveal]);
});
