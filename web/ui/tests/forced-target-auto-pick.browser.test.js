import test from "node:test";
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { createServer } from "vite";

async function withFixture(scenario, run, extraQuery = "") {
  const vite = await createServer({ server: { host: "127.0.0.1", port: 0 }, logLevel: "silent" });
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1400, height: 900 }, reducedMotion: "reduce" });
    const errors = [];
    page.on("pageerror", (error) => errors.push(String(error?.message || error)));
    await page.route("**/api.scryfall.com/**", (route) => route.abort());
    await page.route("**/cards.scryfall.io/**", (route) => route.abort());
    await page.goto(
      `http://127.0.0.1:${vite.httpServer.address().port}/tests/forced-target-auto-pick.html?scenario=${scenario}${extraQuery}`
    );
    await page.locator(".stack-card").first().waitFor({ timeout: 30000 });
    await run(page);
    assert.deepEqual(errors, [], "no page errors");
  } finally {
    await browser.close();
    await vite.close();
  }
}

const placedTargets = (page) => page.$$eval(
  '.decision-option-row[aria-pressed="true"]',
  (nodes) => nodes.map((node) => node.textContent.trim()),
);

const submitButton = (page) => page.locator(".decision-submit-button");

test("the only legal opponent is placed and submitted automatically", { timeout: 120000 }, async () => {
  await withFixture("forced-opponent", async (page) => {
    await page.waitForSelector('.decision-option-row[aria-pressed="true"]', { timeout: 10000 });
    assert.deepEqual(await placedTargets(page), ["Bob"], "the lone opponent is placed");
    assert.equal(await submitButton(page).count(), 0);
    await page.waitForFunction(() => window.__dispatches.length === 1);
    await page.waitForTimeout(300);
    assert.equal(await page.evaluate(() => window.__dispatches.length), 1, "submits exactly once");
    assert.equal(await page.evaluate(() => window.__cancelled), 0);
    assert.deepEqual(await page.evaluate(() => window.__dispatched), {
      type: "select_targets",
      targets: [{ kind: "player", player: 1 }],
    }, "auto-submit sends the forced opponent");
  });
});

test("an auto-placed target is the same state a manual click produces", { timeout: 120000 }, async () => {
  const read = async (scenario, beforeRead) => {
    let captured = null;
    await withFixture(scenario, async (page) => {
      if (beforeRead) await beforeRead(page);
      await page.waitForSelector('.decision-option-row[aria-pressed="true"]', { timeout: 10000 });
      captured = {
        placed: await placedTargets(page),
        submit: await submitButton(page).count(),
        // allDone is what a completed requirement looks like; a manual click
        // advances past the requirement and so must the automatic one.
        activeRequirements: await page.$$eval(
          ".decision-target-requirement.is-active",
          (nodes) => nodes.length,
        ),
      };
    });
    return captured;
  };

  const automatic = await read("forced-opponent");
  const manual = await read("two-opponents", async (page) => {
    await page.locator('.decision-option-row:has-text("Bob")').first().click();
  });
  assert.deepEqual(automatic, manual,
    "auto-placing must land in the same state as clicking the opponent");
});

test("a lone legal creature on the battlefield is placed too", { timeout: 120000 }, async () => {
  await withFixture("forced-creature", async (page) => {
    await page.waitForSelector('.decision-option-row[aria-pressed="true"]', { timeout: 10000 });
    assert.deepEqual(await placedTargets(page), ["Goblin Piker"]);
    await page.waitForFunction(() => window.__dispatches.length === 1);
    assert.deepEqual(await page.evaluate(() => window.__dispatched), {
      type: "select_targets", targets: [{ kind: "object", object: 20 }],
    });
  });
});

test("a real choice between opponents is left alone", { timeout: 120000 }, async () => {
  await withFixture("two-opponents", async (page) => {
    await page.waitForTimeout(600);
    assert.deepEqual(await placedTargets(page), [],
      "two legal players is a decision, not a forced target");
    assert.equal(await page.evaluate(() => window.__dispatched), null);
  });
});

test("an optional target is a choice even when only one is legal", { timeout: 120000 }, async () => {
  await withFixture("optional-opponent", async (page) => {
    await page.waitForTimeout(600);
    assert.deepEqual(await placedTargets(page), [],
      "'up to one target' must stay up to the player");
    assert.equal(await page.evaluate(() => window.__dispatched), null);
    await page.getByRole("button", { name: /^skip$/i }).click();
    assert.deepEqual(await page.evaluate(() => window.__dispatched), { type: "select_targets", targets: [] });
  });
});

test("a stack tile stays readable while a targets decision owns the click", { timeout: 120000 }, async () => {
  await withFixture("forced-opponent", async (page) => {
    const tile = page.locator(".stack-card").first();
    await tile.hover();
    // The tile's click is spoken for by the decision; hover is what hands the
    // spell to the inspector, and it resolves to the card, not the stack object.
    await page.waitForFunction(() => window.__hoveredObjectId === "10", null, { timeout: 5000 });
    await page.mouse.move(5, 5);
    await page.waitForFunction(() => window.__hoveredObjectId == null, null, { timeout: 5000 });
  });
});

// Publishing hover state is not the same as showing a card frame. The passive
// hover surface rejects anything a visible stack entry refers to, and every
// Workspace inspector dock is mounted with allowHoverFallback={false}, so this
// asserts the frame itself -- against the fixture mounting both real surfaces.
for (const [label, query] of [
  ["waiting on the stack", "&resolving=0"],
  ["resolving", "&resolving=1"],
  // A dies trigger: its source is already in the graveyard under a new object
  // id, so inspect_object_id is stale and only source_stable_id finds it.
  ["resolving after its source died", "&resolving=1&orphan=1"],
]) {
  test(`a stack card's frame is readable while the ability is ${label}`, { timeout: 120000 }, async () => {
    await withFixture("forced-opponent", async (page) => {
      const frame = page.locator(".interactive-card-frame-stage");
      assert.equal(await frame.count(), 0, "nothing is previewed before the hover");

      await page.locator(".stack-card").first().hover();
      await page.waitForSelector(".interactive-card-frame-stage", { timeout: 5000 });
      const text = (await frame.first().textContent()).replace(/\s+/g, " ");
      assert.match(text, /Sephiroth, Fabled SOLDIER/, "the source card's frame is shown");
      assert.match(text, /Whenever another creature dies/, "including its rules text");

      await page.mouse.move(5, 5);
      await page.waitForFunction(
        () => document.querySelectorAll(".interactive-card-frame-stage").length === 0,
        null,
        { timeout: 5000 },
      );
    }, query);
  });
}

test("the stack's card frame opens flush against the stack and survives the trip into it", { timeout: 120000 }, async () => {
  await withFixture("forced-opponent", async (page) => {
    const frame = page.locator(".floating-card-preview");
    const stackBox = await page.locator("[data-stack-preview-anchor]").boundingBox();

    await page.locator(".stack-card").first().hover();
    await page.waitForFunction(
      () => document.querySelector(".floating-card-preview")?.dataset.visible === "true",
      null,
      { timeout: 5000 },
    );
    assert.equal(await frame.getAttribute("data-placement"), "beside-stack");

    // Flush against the stack: any gap here is a dead zone the pointer would
    // cross on the way in, closing the frame before it arrives.
    const frameBox = await frame.boundingBox();
    assert.equal(
      Math.round(frameBox.x),
      Math.round(stackBox.x + stackBox.width),
      "the frame starts exactly where the stack ends",
    );

    // Walking off the tile and into the frame must not dismiss it.
    await page.mouse.move(frameBox.x + 20, frameBox.y + 60);
    await page.waitForTimeout(500);
    assert.equal(await frame.getAttribute("data-visible"), "true",
      "entering the frame keeps it open, so its contents can be used");

    await page.mouse.move(5, 5);
    await page.waitForFunction(
      () => document.querySelector(".floating-card-preview")?.dataset.visible !== "true",
      null,
      { timeout: 5000 },
    );
  }, "&resolving=1");
});

test("clicking a stack tile leaves the hovered card frame exactly as it was", { timeout: 120000 }, async () => {
  await withFixture("forced-opponent", async (page) => {
    const frame = page.locator(".floating-card-preview");
    const tile = page.locator(".stack-card").first();

    await tile.hover();
    await page.waitForFunction(
      () => document.querySelector(".floating-card-preview")?.dataset.visible === "true",
      null,
      { timeout: 10000 },
    );
    const before = {
      visible: await frame.getAttribute("data-visible"),
      previewObjectId: await frame.getAttribute("data-preview-object-id"),
      left: Math.round((await frame.boundingBox()).x),
    };

    await tile.click();
    await page.waitForTimeout(700);
    const after = {
      visible: await frame.getAttribute("data-visible"),
      previewObjectId: await frame.getAttribute("data-preview-object-id"),
      left: Math.round((await frame.boundingBox()).x),
    };

    // The click has nothing to reveal that hovering did not already show, so
    // it must not blink the frame out and back in from the pinned path.
    assert.deepEqual(after, before, "clicking a stack tile changes nothing");
    assert.equal(before.visible, "true");
  }, "&resolving=1");
});

for (const layout of ["panel", "strip"]) {
  test(`optional target clicks and last-pick shortcuts submit once (${layout})`, { timeout: 120000 }, async () => {
    await withFixture("optional-one", async (page) => {
      const bob = page.locator('.decision-option-row[aria-pressed]').filter({ hasText: "Bob" });
      await bob.hover();
      assert.equal(await page.evaluate(() => window.__dispatched), null);
      assert.deepEqual(await placedTargets(page), []);
      assert.equal(await page.locator(".decision-target-quick-submit").count(), 0);
      assert.equal(await page.getByRole("button", { name: /^skip$/i }).count(), 1);
      await bob.click();
      await page.waitForFunction(() => window.__dispatches.length === 1);
      assert.deepEqual(await page.evaluate(() => window.__dispatched), {
        type: "select_targets", targets: [{ kind: "player", player: 1 }],
      });
      assert.equal(await page.evaluate(() => window.__dispatches.length), 1, "one gesture dispatches once");
    }, `&layout=${layout}`);
    await withFixture("optional-two", async (page) => {
      const bob = page.locator('.decision-option-row[aria-pressed]').filter({ hasText: "Bob" });
      await bob.hover();
      assert.equal(await page.locator(".decision-target-quick-submit").count(), 0);
      await bob.click();
      assert.equal(await page.evaluate(() => window.__dispatched), null);
      assert.deepEqual(await placedTargets(page), ["Bob"]);
      await page.locator('.decision-option-row[aria-pressed]').filter({ hasText: "Carol" }).hover();
      await page.getByRole("button", { name: "Select Carol and submit targets", exact: true }).click();
      assert.deepEqual(await page.evaluate(() => window.__dispatched), {
        type: "select_targets", targets: [{ kind: "player", player: 1 }, { kind: "player", player: 2 }],
      });
      assert.equal(await page.evaluate(() => window.__dispatches.length), 1, "one gesture dispatches once");
    }, `&layout=${layout}`);
  });
}

test("a forced target does not submit an accompanying optional choice", { timeout: 120000 }, async () => {
  await withFixture("forced-and-optional", async (page) => {
    // The forced opponent is placed and the optional creature slot becomes
    // the active requirement, so Bob shows as a selected chip.
    await page.waitForSelector('[aria-label="Remove target: Bob"]');
    await page.waitForTimeout(400);
    assert.match(await page.locator(".decision-target-requirement.is-active").textContent(), /Target 2:/);
    assert.equal(await page.evaluate(() => window.__dispatched), null);
  });
});

for (const layout of ["panel", "strip"]) {
  test(`a forced target advances to the next optional slot instead of skipping it (${layout})`, { timeout: 120000 }, async () => {
    await withFixture("forced-then-two-optional", async (page) => {
      await page.waitForSelector('[aria-label="Remove target: Bob"]');
      await page.waitForTimeout(400);
      assert.equal(await page.evaluate(() => window.__dispatched), null);
      const text = () => page.locator("[data-decision-menu]").innerText();
      assert.match(await text(), /Target 2:/);
      assert.match(await text(), /Target 3:/, "the later optional slot is listed before it is reached");
      assert.equal(await page.locator(".decision-target-quick-submit").count(), 0,
        "a one-click submit on Target 2 would skip Target 3");
      await page.locator(".decision-option-row", { hasText: "Goblin Piker" }).first().click();
      await page.waitForSelector('[aria-label="Remove target: Goblin Piker"]');
      assert.ok(await page.locator(".decision-option-row", { hasText: "Goblin Piker" }).count() > 0,
        "Target 3 offers its creature");
      assert.ok(await page.locator(".decision-target-quick-submit").count() > 0,
        "the genuinely last slot keeps its one-click submit");
      assert.equal(await page.evaluate(() => window.__dispatched), null);
    }, `&layout=${layout}`);
  });
}

test("a spectator does not auto-submit forced targets", { timeout: 120000 }, async () => {
  await withFixture("forced-opponent", async (page) => {
    await page.waitForTimeout(400);
    assert.equal(await page.evaluate(() => window.__dispatched), null);
  }, "&canAct=0");
});

test("a shared type limits the second target and removing the first restores options", async () => {
  await withFixture("same-type", async page => {
    const pick = name => page.locator(".decision-option-row").filter({ hasText: name });
    await pick("Bear").click();
    assert.equal(await pick("Equipment").isDisabled(), true);
    assert.equal(await pick("Construct").isEnabled(), true);
    assert.equal(await pick("Giant").isEnabled(), true);
    // Leave the button's 100 ms duplicate-press guard before deselecting.
    await page.waitForTimeout(120);
    await pick("Bear").click();
    await pick("Equipment").click();
    assert.equal(await pick("Giant").isDisabled(), true);
    await pick("Construct").click();
    await submitButton(page).click();
    assert.deepEqual(await page.evaluate(() => window.__dispatched.targets),
      [{ kind: "object", object: 102 }, { kind: "object", object: 103 }]);
  });
});

test("an optional target respects distinctness and the allowed pairs", async () => {
  await withFixture("dependent-targets", async page => {
    const pick = name => page.locator(".decision-option-row").filter({ hasText: name });
    await pick("Bob").click();
    await pick("Dan").waitFor();
    assert.equal(await pick("Dan").isDisabled(), true);
    assert.equal(await pick("Bob").isDisabled(), true);
    assert.equal(await pick("Carol").isEnabled(), true);
    assert.equal(await submitButton(page).isEnabled(), true, "the second target remains optional");
  });
});

test("two independent forced slots can both name Bob", async () => {
  await withFixture("independent-forced", async page => {
    await page.waitForFunction(() => window.__dispatches.length === 1);
    assert.deepEqual(await page.evaluate(() => window.__dispatched.targets),
      [{ kind: "player", player: 1 }, { kind: "player", player: 1 }]);
  });
});

test("a first pick must leave enough distinct players for both later slots", async () => {
  await withFixture("distinct-chain", async page => {
    const pick = name => page.locator(".decision-option-row").filter({ hasText: name });
    assert.equal(await pick("Bob").isDisabled(), true);
    assert.equal(await pick("Carol").isDisabled(), true);
    assert.equal(await pick("Dan").isEnabled(), true);
  });
});
