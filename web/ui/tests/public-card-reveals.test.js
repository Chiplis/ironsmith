import { test } from "node:test";
import assert from "node:assert/strict";
import { newPublicCardReveals, publicCardRevealLabel } from "../src/lib/public-card-reveals.js";
import { translateUiText } from "../src/i18n/catalog.js";

test("a large public disclosure reaches both players and repeats only after a rewind", () => {
  const reveals = Array.from({ length: 72 }, (_, index) => ({
    player: index % 2, stable_id: index + 1, name: index % 2 ? "Clone" : "Grizzly Bears",
  }));
  assert.deepEqual(newPublicCardReveals([], reveals), reveals);
  assert.deepEqual(newPublicCardReveals(reveals, structuredClone(reveals)), []);
  assert.deepEqual(newPublicCardReveals(reveals, reveals.slice(0, 2)), []);
  const alternate = [...reveals.slice(0, 2), { ...reveals[2], name: "Shock" }];
  assert.deepEqual(newPublicCardReveals(reveals, alternate), [alternate[2]]);
  const players = [{ id: 0, name: "Alice" }, { id: 1, name: "Bob" }];
  for (const [locale, message] of [["en", "Bob revealed Clone"], ["es", "Bob reveló Clone"]]) {
    const ui = (source, params) => translateUiText(source, params, locale);
    assert.equal(publicCardRevealLabel(reveals[1], players, ui), message);
  }
});
