import test from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'vite';

import { normalizeDraftForApi } from '../src/lib/custom-card-draft.js';

test('legacy drafts keep coverage unless both checks were disabled', () => {
  for (const filter of [undefined, false, true]) {
    for (const line of [undefined, false, true]) {
      const draft = normalizeDraftForApi({ faces: [], enforceFilterClaims: filter, enforceLineClaims: line });
      const enabled = filter !== false || line !== false;
      assert.equal(draft.enforceFilterClaims, enabled);
      assert.equal(draft.enforceLineClaims, enabled);
    }
  }
});

test('one full coverage setting controls preview and creation', { timeout: 120000 }, async () => {
  const vite = await createServer({ server: { host: '127.0.0.1', port: 0, hmr: false, watch: null }, logLevel: 'silent' });
  await vite.listen();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
    await page.route('https://**', route => route.abort());
    await page.route('**/card-glint/*/magic.css', route => route.abort());
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/tests/build-workspace.html`, { waitUntil: 'domcontentloaded', timeout: 80000 });
    await page.getByRole('button', { name: 'Build', exact: true }).click();
    await page.getByText('Compilation settings', { exact: true }).click();
    const coverage = page.getByRole('checkbox', { name: 'Enforce full parser coverage', exact: true });
    assert.equal(await coverage.isChecked(), true);
    assert.equal(await page.getByRole('checkbox', { name: /Enforce .*coverage/ }).count(), 1);
    const waitForCoverage = enabled => page.waitForFunction(value => {
      const draft = window.buildPreviewCalls?.at(-1);
      return draft?.enforceFilterClaims === value && draft?.enforceLineClaims === value;
    }, enabled);
    await waitForCoverage(true);
    await coverage.click();
    await waitForCoverage(false);
    await coverage.click();
    await waitForCoverage(true);
    await coverage.click();
    await waitForCoverage(false);
    await page.getByRole('button', { name: 'Add to game', exact: true }).click();
    await page.waitForFunction(() => window.lastAdded?.custom);
    const draft = (await page.evaluate(() => window.lastAdded)).custom.draft;
    assert.equal(draft.enforceFilterClaims, false);
    assert.equal(draft.enforceLineClaims, false);
  } finally {
    await browser.close();
    await vite.close();
  }
});
