import { useEffect, useMemo, useRef, useState } from 'react';
import { loadCommunityLibrary } from '@/lib/community-library';
import { resolveBundledSet } from '@/lib/bundled-custom-sets';
import { CUSTOM_CARD_LIBRARY_CHANGED, CUSTOM_MECHANICS_CHANGED, listSavedCustomCards, listCustomMechanics } from '@/lib/custom-card-library';
import { CUSTOM_SUBTYPES_CHANGED, listCustomSubtypes } from '@/lib/custom-subtypes';
import { setCatalogRows } from '@/lib/build-catalog';
import { createLibraryBackup, libraryBackupFilename, libraryBackupIsEmpty, parseLibraryBackup, restoreLibraryBackup, LIBRARY_BACKUP_MAX_BYTES } from '@/lib/library-backup';
import { storagePersisted } from '@/lib/persistent-storage';
import useUiText from '@/i18n/useUiText';
import BuildCatalogList from './BuildCatalogList';
import MechanicsPanel from './MechanicsPanel';
import SubtypesPanel from './SubtypesPanel';

export default function BuildLibrary({ currentSet }) {
  const ui = useUiText();
  const [sources, setSources] = useState([]);
  const [kind, setKind] = useState('cards');
  const [scope, setScope] = useState('');
  const [loading, setLoading] = useState(true);
  const [errors, setErrors] = useState([]);
  const [revision, setRevision] = useState(0);
  const [backupBusy, setBackupBusy] = useState(false);
  const [backupNotice, setBackupNotice] = useState(null);
  const [persisted, setPersisted] = useState(null);
  const restoreInput = useRef(null);
  useEffect(() => { void storagePersisted().then(setPersisted); }, [revision]);
  const backupTask = action => async (...args) => {
    setBackupBusy(true); setBackupNotice(null);
    try { setBackupNotice(await action(...args)); }
    catch (error) { setBackupNotice({ error: true, message: error.message }); }
    finally { setBackupBusy(false); }
  };
  const downloadBackup = backupTask(async () => {
    const backup = await createLibraryBackup();
    if (libraryBackupIsEmpty(backup)) return { message: ui('Nothing to back up yet.') };
    const url = URL.createObjectURL(new Blob([JSON.stringify(backup)], { type: 'application/json' }));
    const link = document.createElement('a');
    link.href = url; link.download = libraryBackupFilename();
    document.body.append(link); link.click(); link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    return { message: ui('Backup downloaded.') };
  });
  const restoreBackup = backupTask(async file => {
    if (file.size > LIBRARY_BACKUP_MAX_BYTES) throw new Error(ui('Library backups must be no larger than 64 MB.'));
    const result = await restoreLibraryBackup(parseLibraryBackup(await file.text()));
    setLoading(true); setErrors([]); setRevision(value => value + 1);
    return {
      message: ui('Restored {0} sets, {1} formats, {2} cards, {3} mechanics, {4} tokens and {5} subtypes. {6} already here were kept.', { 0: result.sets, 1: result.formats, 2: result.cards, 3: result.mechanics, 4: result.tokens, 5: result.subtypes, 6: result.skipped }),
      problems: result.problems,
    };
  });
  useEffect(() => {
    const refresh = () => { setLoading(true); setErrors([]); setRevision(value => value + 1); };
    const events = [CUSTOM_CARD_LIBRARY_CHANGED, CUSTOM_MECHANICS_CHANGED, CUSTOM_SUBTYPES_CHANGED];
    events.forEach(event => window.addEventListener(event, refresh));
    return () => events.forEach(event => window.removeEventListener(event, refresh));
  }, []);
  useEffect(() => {
    let active = true;
    const report = error => { if (active) setErrors(previous => [...previous, error.message]); };
    async function load() {
      const next = [];
      const results = await Promise.allSettled([
        loadCommunityLibrary(),
        Promise.all([listSavedCustomCards(), listCustomMechanics()]).then(([cards, customMechanics]) => ({ name: 'Personal library', customCards: cards, customMechanics, customSubtypes: listCustomSubtypes() })),
      ]);
      if (!active) return;
      if (results[1].status === 'fulfilled') next.push(results[1].value);
      else report(results[1].reason);
      if (results[0].status === 'fulfilled') {
        const queue = [...results[0].value.sets];
        // Limit asset fetches; large bundled collections must not flood the browser.
        await Promise.all(Array.from({ length: 4 }, async () => {
          while (active && queue.length) {
            const entry = queue.shift();
            try {
              const set = await resolveBundledSet(entry);
              next.push({ ...set, customCards: set.cards });
            } catch (error) { report(new Error(`${entry.name}: ${error.message}`)); }
          }
        }));
      } else report(results[0].reason);
      if (active) { setSources(next); setLoading(false); }
    }
    void load();
    return () => { active = false; };
  }, [revision]);
  const catalog = useMemo(() => {
    const values = currentSet.name.trim()
      ? [...sources.filter(source => source.name !== currentSet.name), currentSet]
      : sources;
    return values.map(source => ({ name: source.name, rows: setCatalogRows(source) })).sort((a, b) => a.name.localeCompare(b.name));
  }, [sources, currentSet]);
  const rows = catalog.filter(source => !scope || source.name === scope).flatMap(source => source.rows[kind]);
  return <div className="mx-auto grid w-full max-w-6xl gap-5 p-4 sm:p-6">
    <header className="flex flex-wrap items-start justify-between gap-3"><div><h2 className="text-xl font-semibold">{ui('Library')}</h2><p className="mt-1 text-sm text-muted-foreground">{ui('Browse cards, custom mechanics, and custom subtypes across your sets and personal library. Expand an entry to see its rules and usage. The current set includes unsaved changes.')}</p></div><div className="flex flex-wrap gap-2"><button className="stone-pill px-3 py-2" disabled={backupBusy} onClick={downloadBackup}>{ui('Back up library')}</button><button className="stone-pill px-3 py-2" disabled={backupBusy} onClick={() => restoreInput.current?.click()}>{ui('Restore backup')}</button><input ref={restoreInput} type="file" accept="application/json,.json" hidden aria-label={ui('Restore backup')} onChange={event => { const file = event.target.files?.[0]; event.target.value = ''; if (file) void restoreBackup(file); }} /><button className="stone-pill px-3 py-2" disabled={loading} onClick={() => { setLoading(true); setErrors([]); setRevision(value => value + 1); }}>{ui('Refresh library')}</button></div></header>
    {persisted === false && <p className="text-sm text-muted-foreground">{ui('Your sets and custom cards are saved only in this browser, which may clear them when storage runs low or after a long absence. Back up your library to keep a copy.')}</p>}
    {backupNotice && <div role={backupNotice.error ? 'alert' : 'status'} className={`text-sm ${backupNotice.error ? 'text-red-300' : ''}`}>{backupNotice.message}{backupNotice.problems?.length > 0 && <details><summary>{ui('Some entries could not be restored.')}</summary>{backupNotice.problems.map((problem, index) => <p key={index}>{problem}</p>)}</details>}</div>}
    <div className="flex flex-wrap items-end gap-4">
      <div className="flex flex-wrap gap-2" role="group" aria-label={ui('Library contents')}>{[['cards', 'Cards'], ['mechanics', 'Mechanics'], ['subtypes', 'Subtypes']].map(([value, label]) => <button key={value} className={`stone-pill px-3 py-2 ${kind === value ? 'ui-primary-action' : ''}`} aria-pressed={kind === value} onClick={() => setKind(value)}>{ui(label)}</button>)}</div>
      <label className="grid min-w-0 gap-1 text-sm">{ui('Source set')}<select aria-label={ui('Source set')} className="fantasy-field max-w-full px-3 py-2" value={scope} onChange={event => setScope(event.target.value)}><option value="">{ui('All sets and personal library')}</option>{catalog.map(source => <option key={source.name} value={source.name}>{source.name}</option>)}</select></label>
    </div>
    {loading && <p role="status">{ui('Loading set contents…')}</p>}
    {errors.length > 0 && <div role="alert" className="text-sm text-red-300">{ui('Some sources could not be loaded. Refresh to retry.')}<details><summary>{ui('Details')}</summary>{errors.map((error, index) => <p key={index}>{error}</p>)}</details></div>}
    <BuildCatalogList key={kind} rows={rows} showSource label={ui('Search library')} />
    {kind !== 'cards' && <details className="fantasy-sheet-section p-4"><summary className="cursor-pointer font-semibold">{ui(kind === 'mechanics' ? 'Official mechanics & personal mechanic editor' : 'Personal subtype editor')}</summary>{kind === 'mechanics' ? <MechanicsPanel /> : <SubtypesPanel />}</details>}
  </div>;
}
