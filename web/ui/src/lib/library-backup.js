// One-file backup of everything a person builds in this browser: saved sets and
// formats, personal custom cards, mechanics, tokens and subtypes. Shipped
// (bundled) sets are left out; they come back with the app.
import { loadSavedCommunityLibrary, saveCommunityItem } from './community-library.js';
import { validateCommunityShare } from './community-sharing.js';
import { listSavedCustomCards, listCustomMechanics, listCustomTokenRecords, reserveCustomMechanics, restoreCustomRecords } from './custom-card-library.js';
import { listCustomSubtypes, storeCustomSubtypes } from './custom-subtypes.js';
import { validateToken } from './custom-tokens.js';

export const LIBRARY_BACKUP_MAX_BYTES = 64_000_000;
const SCHEMA = 'ironsmith-library-backup';
const list = value => Array.isArray(value) ? value : [];
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

export async function createLibraryBackup() {
  const [community, cards, mechanics, tokens] = await Promise.all([
    loadSavedCommunityLibrary(), listSavedCustomCards(), listCustomMechanics(), listCustomTokenRecords(),
  ]);
  return {
    schema: SCHEMA, version: 1, exportedAt: new Date().toISOString(),
    sets: community.sets, formats: community.formats, cards, mechanics, tokens, subtypes: listCustomSubtypes(),
  };
}

export function libraryBackupFilename(date = new Date()) {
  return `ironsmith-library-${date.toISOString().slice(0, 10)}.json`;
}

export function libraryBackupIsEmpty(backup) {
  return ['sets', 'formats', 'cards', 'mechanics', 'tokens', 'subtypes'].every(key => !list(backup[key]).length);
}

export function parseLibraryBackup(text) {
  if (new TextEncoder().encode(text).length > LIBRARY_BACKUP_MAX_BYTES) throw new Error('Library backups must be no larger than 64 MB.');
  let file;
  try { file = JSON.parse(text); } catch { throw new Error('This file is not valid JSON.'); }
  if (file?.schema !== SCHEMA) throw new Error('Choose an Ironsmith library backup file.');
  if (file.version !== 1) throw new Error('Unsupported library backup version.');
  return file;
}

// Adds what is missing and never overwrites: a set or format whose name is
// already taken by different content is restored under an "(imported N)" name.
// Invalid or conflicting entries are skipped and listed in `problems`.
export async function restoreLibraryBackup(file) {
  const problems = [];
  const attempt = (label, action) => { try { return action(); } catch (error) { problems.push(`${label}: ${error.message}`); return null; } };
  const result = { sets: 0, formats: 0, cards: 0, mechanics: 0, tokens: 0, subtypes: 0, skipped: 0, problems };

  // Definitions first, so restored cards and sets find their vocabulary.
  for (const subtype of list(file.subtypes)) {
    const before = listCustomSubtypes().length;
    const stored = attempt(`Subtype ${subtype?.singular || '?'}`, () => storeCustomSubtypes([...listCustomSubtypes(), subtype]));
    if (stored) stored.length > before ? result.subtypes++ : result.skipped++;
  }
  const knownMechanics = new Set((await listCustomMechanics()).map(mechanic => mechanic.keyword));
  for (const mechanic of list(file.mechanics)) {
    if (knownMechanics.has(mechanic?.keyword)) { result.skipped++; continue; }
    try { await reserveCustomMechanics([mechanic]); result.mechanics++; }
    catch (error) { problems.push(`Mechanic ${mechanic?.keyword || '?'}: ${error.message}`); }
  }

  const cards = list(file.cards).filter(card => attempt(`Card ${card?.draft?.faces?.[0]?.name || card?.id || '?'}`, () => {
    if (typeof card?.id !== 'string' || !card.id) throw new Error('missing id.');
    validateCommunityShare('set', { name: 'Backup', cards: [card] });
    return true;
  }));
  const tokens = list(file.tokens).map(token => attempt(`Token ${token?.name || '?'}`, () => validateToken(token))).filter(Boolean);
  const restored = await restoreCustomRecords({ cards, tokens });
  result.cards = restored.cards; result.tokens = restored.tokens; result.skipped += restored.skipped;

  const existing = await loadSavedCommunityLibrary();
  for (const [kind, key] of [['set', 'sets'], ['format', 'formats']]) {
    const byName = new Map(existing[key].map(entry => [entry.name.toLowerCase(), entry]));
    for (const entry of list(file[key])) {
      const data = attempt(`${kind === 'set' ? 'Set' : 'Format'} ${entry?.name || '?'}`, () => validateCommunityShare(kind, entry));
      if (!data) continue;
      if (same(byName.get(data.name.toLowerCase()), entry) || same(byName.get(data.name.toLowerCase()), data)) { result.skipped++; continue; }
      try { await saveCommunityItem(kind, data, { keepExisting: true }); result[key]++; }
      catch (error) { problems.push(`${data.name}: ${error.message}`); }
    }
  }
  return result;
}
