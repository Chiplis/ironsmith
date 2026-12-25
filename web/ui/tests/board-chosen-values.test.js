import test from "node:test";
import assert from "node:assert/strict";
import { boardChosenValues } from "../src/lib/board-chosen-values.js";

test("held exiled cards share one badge led by a card name", () => {
  assert.deepEqual(boardChosenValues(["Exiled: Orim's Chant", "Color: blue"]), [
    { value: "Orim's Chant", title: "Exiled: Orim's Chant", exiled: true },
    { value: "Color: blue", title: "Color: blue", exiled: false },
  ]);
  assert.deepEqual(boardChosenValues(["Exiled: Bolt", "Exiled: face-down card ×2"]), [
    { value: "+1 Bolt", title: "Exiled: Bolt\nExiled: face-down card ×2", exiled: true },
  ]);
  assert.deepEqual(boardChosenValues(), []);
});
