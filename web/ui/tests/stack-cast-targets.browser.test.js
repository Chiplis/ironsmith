import test from "node:test";
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { createServer } from "vite";

const spell = { id: 30, inspect_object_id: 30, stable_id: 7, name: "Lightning Bolt", controller: 0, targets: [] };
const players = ["Alice", "Bob", "Carol"].map((name, id) => ({ name, id, hand_cards: [], battlefield: [] }));
const requirement = {
  description: "target player", min_targets: 1, max_targets: 1,
  legal_targets: players.map(({ name, id }) => ({ kind: "player", name, player: id })),
};
const targets = (...requirements) => ({ kind: "targets", player: 0, source_id: spell.id, requirements });
const priority = { kind: "priority", player: 0, actions: [] };
const transition = { id: 1, stable_id: 7, old_object_id: 7, new_object_id: 30, owner: 0,
  from_zone: "hand", to_zone: "stack", card: spell };

test("spell frames and flights wait for mandatory target choices", { timeout: 120000 }, async t => {
  const vite = await createServer({ server: { host: "127.0.0.1", port: 0 }, logLevel: "silent" });
  await vite.listen();
  const browser = await chromium.launch();
  t.after(async () => { await browser.close(); await vite.close(); });
  const page = await browser.newPage({ viewport: { width: 1400, height: 900 } });
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  await page.route("**/*.scryfall.com/**", route => route.abort());
  await page.route("**/cards.scryfall.io/**", route => route.abort());
  // Record the real launch arguments while still running the animation.
  await page.route("**/motion/stack-fx.js*", async route => {
    const response = await route.fetch();
    const body = (await response.text()).replace("const origin = center(from);",
      "const origin = center(from); if (style === 'star') window.launches.push(origin);");
    await route.fulfill({ response, body });
  });
  await page.addInitScript(() => { window.launches = []; });
  const open = () => page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/stack-card-glint.html`, { timeout: 90000 });
  const show = (decision, stack_objects = [spell], zone_transitions = [], mobile = false) =>
    page.evaluate(snapshot => {
      window.showSnapshot(snapshot);
      return new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
    }, { state: { decision, players, perspective: 0, stack_objects, zone_transitions }, details: {30: spell}, mobile });
  const card = page.locator('.stack-card--frame[data-object-id="30"]');
  const option = name => page.locator(".decision-option-row").filter({ hasText: name }).first();
  const click = async locator => {
    await locator.waitFor();
    const box = await locator.boundingBox();
    const point = { x: Math.floor(box.x + 12), y: Math.floor(box.y + box.height / 2) };
    await page.mouse.click(point.x, point.y);
    return point;
  };
  const launches = () => page.evaluate(() => window.launches);
  const checkLaunch = async point => {
    await card.waitFor({state: "attached"});
    await page.waitForFunction(() => window.launches.length > 0);
    assert.deepEqual(await launches(), [point]);
  };

  await t.test("a partial selection keeps the arrow and the last required click launches before optional picks", async () => {
    await open();
    await show({ ...priority, actions: [{kind: "cast_spell", object_id: 7, drag_requires_targets: true}] }, []);
    await show({ kind: "number", player: 0, source_id: 30 }, [spell], [transition]);
    assert.equal(await card.count(), 0);
    await show(targets(requirement, requirement, { ...requirement, min_targets: 0 }));
    await page.waitForSelector('path[marker-end="url(#arrowhead-drag)"][d^="M"]', { state: "attached" });
    await click(option("Alice"));
    await page.locator(".decision-submit-button:disabled").waitFor();
    assert.equal(await card.count(), 0);
    assert.deepEqual(await launches(), []);
    const point = await click(option("Bob"));
    await checkLaunch(point);
    await click(option("Carol"));
    await show(priority, [{ ...spell, id: 31 }]);
    assert.deepEqual(await launches(), [point]);
  });

  await t.test("quick-submit also starts at the click", async () => {
    await open();
    await show(targets(requirement));
    assert.equal(await card.count(), 0);
    await checkLaunch(await click(page.locator(".decision-target-quick-submit").first()));
    assert.equal(await page.evaluate(() => window.submitted.type), "select_targets");
  });

  await t.test("a drag supplies its release point and a cancelled cast never mounts", async () => {
    await open();
    await show(targets(requirement));
    await show(priority, []);
    assert.equal(await card.count(), 0);
    assert.deepEqual(await launches(), []);
    await show(targets(requirement));
    await option("Bob").waitFor();
    const point = { x: 860, y: 390 };
    await page.evaluate(point => window.dispatchEvent(new CustomEvent("ironsmith:target-choice", {
      detail: { point, fromHandDrag: true, submitIfComplete: true, target: { kind: "player", player: 1 } },
    })), point);
    await checkLaunch(point);
  });

  await t.test("the earlier spell remains targetable and launches the new spell from the pick", async () => {
    await open();
    const earlier = { ...spell, id: 40, inspect_object_id: 41, target_object_id: 41, name: "Shock", stable_id: 8 };
    await show(priority, [earlier]);
    await page.waitForFunction(() => window.launches.length === 1);
    await page.evaluate(() => { window.launches = []; });
    await show(targets({ ...requirement, legal_targets: [41, 42].map(object => ({ kind: "object", object })) }),
      [spell, earlier]);
    assert.equal(await card.count(), 0);
    const other = page.locator('.stack-card--frame.target-legal[data-object-id="40"]');
    // The frame floats continuously, so pick its current center directly.
    await other.waitFor();
    const box = await other.boundingBox();
    const point = { x: Math.floor(box.x + box.width / 2), y: Math.floor(box.y + box.height / 2) };
    await page.mouse.click(point.x, point.y);
    await checkLaunch(point);
  });

  await t.test("forced targets also release the frame with reduced motion", async () => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await open();
    await show(targets({ ...requirement, legal_targets: [requirement.legal_targets[1]] }));
    await card.waitFor();
    await page.waitForFunction(() => window.submitted?.type === "select_targets");
    assert.deepEqual(await launches(), []);
    await page.emulateMedia({ reducedMotion: "no-preference" });
  });

  await t.test("optional-only casts appear immediately", async () => {
    await open();
    await show(targets({ ...requirement, min_targets: 0 }));
    await card.waitFor({ state: "attached" });
  });

  await t.test("the mobile zone flight waits for the second target and starts at its tap", async () => {
    await open();
    await show(priority, [], [], true);
    await show(targets({ ...requirement, min_targets: 2, max_targets: 2 }), [spell], [transition], true);
    await click(option("Alice"));
    const flight = page.locator(".game-fx-flight");
    assert.equal(await flight.count(), 0);
    const point = await click(option("Bob"));
    assert.deepEqual(await flight.evaluate(el => ({
      x: parseFloat(el.style.left) + el.offsetWidth / 2, y: parseFloat(el.style.top) + el.offsetHeight / 2,
    })), point);
  });
  assert.deepEqual(errors, []);
});
