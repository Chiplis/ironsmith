import test from "node:test";
import assert from "node:assert/strict";
import { hoverKeywords } from "../src/lib/card-hover-keywords.js";

const titles = (...args) => hoverKeywords(...args).map(part => part.rule.title);

test("Emperor of Bones grants haste to the returned creature, not itself", () => {
  const trigger = "Whenever one or more +1/+1 counters are put on this creature, put a creature card exiled with this creature onto the battlefield under your control with a finality counter on it. It gains haste. Sacrifice it at the beginning of the next end step.";
  assert.deepEqual(titles({ abilities: [trigger], summoning_sick: true }, true, trigger), []);
  assert.deepEqual(titles({}, false, trigger), []);
  assert.deepEqual(titles({ abilities: ["Haste"] }, true, ""), ["Haste"]);
});

test("current abilities replace printed keywords even when all abilities are lost", () => {
  assert.deepEqual(titles({ abilities: [] }, true, "Haste"), ["Haste"]);
  const card = { keywords: ["Flying"], abilities: [], compiled_text: [] };
  assert.deepEqual(titles(card, true, "Flying"), []);
  assert.deepEqual(titles({ ...card, compiled_text: ["Vigilance", "Vigilance"] }, true, "Flying"), ["Vigilance"]);
});

test("grants, conditions and reminders do not add hover statuses", () => {
  const text = "Flying, vigilance (Attacking doesn't cause this creature to tap.)\nTarget creature gains haste, trample, and lifelink.\nFlying creatures have menace.\nAs long as you control a Mountain, this creature has haste.";
  assert.deepEqual(titles({}, true, text), ["Flying", "Vigilance"]);
});

test("preserve keyword parameters and counter grants on older snapshots", () => {
  const parts = hoverKeywords({}, true, "Ward {2}", [{ kind: "Haste" }]);
  assert.equal(parts[0].context.trim(), "{2}");
  assert.equal(parts[1].rule.title, "Haste");
});
