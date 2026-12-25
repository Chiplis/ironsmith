import test from "node:test";
import assert from "node:assert/strict";
import { handSideReserve } from "../src/lib/floating-dock-position.js";

test("the desktop hand clears the brand and the zone column at every width", () => {
  for (const width of [1024, 1440, 2048, 3418]) assert.equal(handSideReserve(width), 216);
});

test("phones keep only a small margin beside the hand", () => {
  assert.equal(handSideReserve(400), 24);
});
