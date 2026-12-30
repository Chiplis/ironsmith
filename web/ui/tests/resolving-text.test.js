import test from "node:test";
import assert from "node:assert/strict";
import { resolvingText } from "../src/lib/resolving-text.js";

const THOUGHTSEIZE = "Target player reveals their hand. You choose a nonland card from it. That player discards that card. You lose 2 life.";
const ask = (effect_text, prompt, extra = {}) => resolvingText({
  decision: { kind: "select_objects", source_id: 7, ...extra },
  resolving: { id: 7, inspect_object_id: 7, effect_text },
  prompt,
});
const current = (content) => content.lines.flat().filter((s) => s.current).map((s) => s.text);

test("the whole text stays and only the asked sentence is current", () => {
  const content = ask(THOUGHTSEIZE, "You choose a nonland card from it.");
  assert.equal(content.lead, "");
  assert.equal(content.lines[0].length, 4);
  assert.deepEqual(current(content), ["You choose a nonland card from it."]);
});

test("a quoted clause or several quoted sentences light every sentence they touch", () => {
  assert.deepEqual(current(ask("Scry 1, then draw a card. You gain 1 life.", "draw a card")), ["Scry 1, then draw a card."]);
  assert.deepEqual(current(ask("Draw a card. You may copy it. The copy is red.", "copy it. The copy is red")),
    ["You may copy it.", "The copy is red."]);
});

test("a prompt that is absent, partial or ambiguous leads the unlit text", () => {
  for (const [text, prompt] of [[THOUGHTSEIZE, "Put into your hand"], ["Choose a cardboard box.", "Choose a card"],
    ["You may draw a card. You may draw a card.", "You may draw a card."]]) {
    const content = ask(text, prompt);
    assert.equal(content.lead, prompt);
    assert.deepEqual(current(content), []);
  }
});

test("joined printed lines come apart, semicolons inside a sentence do not", () => {
  assert.equal(ask("Draw a card.; Flashback {2}{U}", "x").lines.length, 2);
  assert.equal(ask("Choose fame; or fortune.", "x").lines.length, 1);
});

test("other sources and other prompt kinds have no resolving text", () => {
  assert.equal(ask(THOUGHTSEIZE, "x", { source_id: 8 }), null);
  assert.equal(ask(THOUGHTSEIZE, "x", { kind: "targets" }), null);
  assert.equal(ask("", "x"), null);
});
