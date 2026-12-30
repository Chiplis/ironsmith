import test from "node:test";
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { createServer } from "vite";

test("the dock names each pick, without a counter, as three cards are divided among three destinations", async () => {
  const vite = await createServer({ server: { host: "127.0.0.1", port: 0 }, logLevel: "silent" });
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1710, height: 620 } });
    await page.route("https://**/*", route => route.fulfill({ status: 404, body: "" }));
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/zone-piles-table.html?decisionDock&choiceSteps`);
    const dock = page.locator(".desktop-decision-window");
    const title = dock.locator(".action-strip-decision-title");
    const summary = dock.locator(".action-strip-decision-inline-summary");
    await summary.waitFor({ state: "visible" });
    assert.equal(await title.textContent(), "Choose up to 1");
    assert.match(await summary.textContent(), /Dwarf card or Equipment card.*into your hand/);
    assert.doesNotMatch(await summary.textContent(), /library/);
    assert.equal(await summary.evaluate(el => el.scrollWidth <= el.clientWidth + 1), true);
    const none = page.getByRole("button", { name: /^Skip$/i });
    await none.waitFor();
    await none.click();
    assert.deepEqual(JSON.parse(await page.locator("output").last().textContent()), {
      type: "select_objects", object_ids: [],
    });
    const next = page.getByRole("button", { name: "Next decision", exact: true });
    await next.click();
    assert.equal(await title.textContent(), "Choose 1");
    assert.equal(await summary.textContent(), "Put into your hand");
    const options = dock.locator("[data-decision-option-object]");
    assert.equal(await options.count(), 3);
    const candidate = dock.locator('[data-decision-option-object="7101"]');
    await candidate.click();
    assert.equal(await page.locator(".decision-submit-button").count(), 0);
    assert.deepEqual(JSON.parse(await page.locator("output").last().textContent()), {
      type: "select_objects", object_ids: [7101],
    });
    await next.click();
    await candidate.waitFor({ state: "detached" });
    assert.equal(await options.count(), 2);
    assert.equal(await dock.locator('[data-decision-option-object][aria-pressed="true"]').count(), 0);
    assert.equal(await title.textContent(), "Choose 1");
    assert.equal(await summary.textContent(), "Put on top of your library");
  } finally {
    await browser.close();
    await vite.close();
  }
});
