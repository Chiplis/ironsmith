import 'fake-indexeddb/auto';
import test from 'node:test';
import assert from 'node:assert/strict';

const memory = new Map();
globalThis.localStorage = { getItem: key => memory.get(key) ?? null, setItem: (key, value) => memory.set(key, String(value)), removeItem: key => memory.delete(key) };
const { saveCommunityItem, loadSavedCommunityLibrary } = await import('../src/lib/community-library.js');
const { restoreCustomRecords, listSavedCustomCards } = await import('../src/lib/custom-card-library.js');
const { createLibraryBackup, parseLibraryBackup, restoreLibraryBackup, libraryBackupIsEmpty } = await import('../src/lib/library-backup.js');

const card = name => ({ id: `saved:${name.toLowerCase()}`, savedAt: 1, draft: { faces: [{ name, manaCost: '{1}{G}', cardTypes: ['Creature'], subtypes: ['Bear'], oracleText: '' }] } });

test('a library backup survives the browser clearing its storage', async () => {
  assert.ok(libraryBackupIsEmpty(await createLibraryBackup()));
  await restoreCustomRecords({ cards: [card('Grove Bear')] });
  await saveCommunityItem('set', { name: 'Glub Set', cards: [card('Grove Bear'), card('Moss Bear')] });
  await saveCommunityItem('format', { name: 'Glub Format', includedSets: [], excludedSets: [], includedCards: [], excludedCards: [], customSets: [], customCards: [] });
  const text = JSON.stringify(await createLibraryBackup());

  // Same file restored into the same library adds nothing.
  const again = await restoreLibraryBackup(parseLibraryBackup(text));
  assert.deepEqual([again.sets, again.formats, again.cards], [0, 0, 0]);

  for (const name of ['ironsmith-community-v1', 'ironsmith-custom-cards-v1']) {
    await new Promise(resolve => { const request = indexedDB.deleteDatabase(name); request.onsuccess = request.onerror = request.onblocked = resolve; });
  }
  assert.equal((await loadSavedCommunityLibrary()).sets.length, 0);

  const restored = await restoreLibraryBackup(parseLibraryBackup(text));
  assert.deepEqual(restored.problems, []);
  assert.deepEqual([restored.sets, restored.formats, restored.cards], [1, 1, 1]);
  const library = await loadSavedCommunityLibrary();
  assert.deepEqual(library.sets.map(set => [set.name, set.cards.length]), [['Glub Set', 2]]);
  assert.deepEqual((await listSavedCustomCards()).map(entry => entry.id), ['saved:grove bear']);
});

test('restoring never overwrites a different set with the same name', async () => {
  await saveCommunityItem('set', { name: 'Clash', cards: [card('Old Bear')] });
  const backup = { ...(await createLibraryBackup()), sets: [{ name: 'Clash', cards: [card('New Bear')] }] };
  const restored = await restoreLibraryBackup(parseLibraryBackup(JSON.stringify(backup)));
  assert.equal(restored.sets, 1);
  const names = (await loadSavedCommunityLibrary()).sets.map(set => set.name).sort();
  assert.ok(names.includes('Clash') && names.includes('Clash (imported 2)'));
});

test('other files are rejected', () => {
  assert.throws(() => parseLibraryBackup('{"schema":"ironsmith-community","version":1}'), /library backup/);
  assert.throws(() => parseLibraryBackup('nope'), /valid JSON/);
});
