import { Download, RefreshCw, Upload } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { loadCommunityLibrary } from '@/lib/community-library';
import { indexLibrary } from '@/lib/build-library-index';
import { CUSTOM_CARD_LIBRARY_CHANGED, CUSTOM_MECHANICS_CHANGED, listSavedCustomCards, listCustomMechanics } from '@/lib/custom-card-library';
import { CUSTOM_SUBTYPES_CHANGED, listCustomSubtypes } from '@/lib/custom-subtypes';
import { createLibraryBackup, libraryBackupFilename, libraryBackupIsEmpty, parseLibraryBackup, restoreLibraryBackup, LIBRARY_BACKUP_MAX_BYTES } from '@/lib/library-backup';
import { storagePersisted } from '@/lib/persistent-storage';
import useUiText from '@/i18n/useUiText';
import BuildCatalogList from './BuildCatalogList';
import MechanicsPanel from './MechanicsPanel';
import SubtypesPanel from './SubtypesPanel';

function LibraryEditor({ kind }) {
  const ui = useUiText();
  const [opened, setOpened] = useState(false);
  // The official keyword list is large. Mount it on demand and preserve
  // edits if the user collapses the disclosure and opens it again.
  return <details className="build-disclosure" onToggle={event => { if (event.currentTarget.open) setOpened(true); }}>
    <summary className="cursor-pointer font-semibold">{ui(kind === 'mechanics' ? 'Official mechanics & personal mechanic editor' : 'Personal subtype editor')}</summary>
    {opened && (kind === 'mechanics' ? <MechanicsPanel /> : <SubtypesPanel />)}
  </details>;
}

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
    let cancel;
    const report = error => { if (active) setErrors(previous => [...previous, error.message]); };
    async function load() {
      const [community, personal] = await Promise.allSettled([
        loadCommunityLibrary(),
        Promise.all([listSavedCustomCards(), listCustomMechanics()]).then(([cards, customMechanics]) => ({
          name: 'Personal library', customCards: cards, customMechanics, customSubtypes: listCustomSubtypes(),
        })),
      ]);
      if (!active) return;
      const entries = [];
      if (personal.status === 'fulfilled') entries.push(personal.value);
      else report(personal.reason);
      if (community.status === 'fulfilled') entries.push(...community.value.sets);
      else report(community.reason);
      if (currentSet.name.trim()) {
        const previous = entries.findIndex(entry => entry.name === currentSet.name);
        if (previous >= 0) entries.splice(previous, 1);
        entries.unshift(currentSet);
      }
      cancel = indexLibrary(entries, (catalog, complete) => {
        setSources(catalog);
        setLoading(!complete);
      }, report);
    }
    load().catch(error => {
      if (!active) return;
      report(error);
      setLoading(false);
    });
    return () => {
      active = false;
      cancel?.();
    };
  }, [revision, currentSet]);
  const rows = useMemo(() => sources.flatMap(source =>
    source.rows && (!scope || source.name === scope) ? source.rows[kind] : []
  ), [sources, scope, kind]);
  return <div className="build-page build-library">
    <header className="build-page-heading">
      <h2>{ui('Library')}</h2>
      <div className="build-tools">
        <button className="build-button" disabled={backupBusy} onClick={downloadBackup}><Download size={15} />{ui('Back up library')}</button>
        <button className="build-button" disabled={backupBusy} onClick={() => restoreInput.current?.click()}><Upload size={15} />{ui('Restore backup')}</button>
        <input ref={restoreInput} type="file" accept="application/json,.json" hidden aria-label={ui('Restore backup')}
          onChange={event => { const file = event.target.files?.[0]; event.target.value = ''; if (file) void restoreBackup(file); }} />
        <button className="build-button" title={ui('Refresh library')} aria-label={ui('Refresh library')} disabled={loading}
          onClick={() => { setLoading(true); setErrors([]); setRevision(value => value + 1); }}>
          <RefreshCw size={16} className={loading ? "animate-spin" : ""} />
        </button>
      </div>
    </header>
    {persisted === false && <p className="build-hint">{ui('This browser may clear local data. Back up your library to keep a copy.')}</p>}
    {backupNotice && <div role={backupNotice.error ? 'alert' : 'status'} className={`text-sm ${backupNotice.error ? 'text-red-300' : ''}`}>{backupNotice.message}{backupNotice.problems?.length > 0 && <details><summary>{ui('Some entries could not be restored.')}</summary>{backupNotice.problems.map((problem, index) => <p key={index}>{problem}</p>)}</details>}</div>}
    <div className="build-library-filters">
      <div className="build-subnav" role="group" aria-label={ui('Library contents')}>{[['cards', 'Cards'], ['mechanics', 'Mechanics'], ['subtypes', 'Subtypes']].map(([value, label]) => <button key={value} aria-pressed={kind === value} onClick={() => setKind(value)}>{ui(label)}</button>)}</div>
      <label className="build-source-picker">{ui('Source set')}<select aria-label={ui('Source set')} className="fantasy-field max-w-full px-3 py-2" value={scope} onChange={event => setScope(event.target.value)}><option value="">{ui('All sets and personal library')}</option>{sources.map(source => <option key={source.name} value={source.name}>{source.name === 'Personal library' ? ui('Personal library') : source.name}</option>)}</select></label>
    </div>
    {currentSet.name.trim() && (!scope || scope === currentSet.name) && <p className="build-hint">{ui('The current set includes unsaved changes.')}</p>}
    {loading && <p role="status">{ui('Loading set contents…')}</p>}
    {errors.length > 0 && <div role="alert" className="text-sm text-red-300">{ui('Some sources could not be loaded. Refresh to retry.')}<details><summary>{ui('Details')}</summary>{errors.map((error, index) => <p key={index}>{error}</p>)}</details></div>}
    <BuildCatalogList key={kind} rows={rows} loading={loading} showSource label={ui('Search library')} />
    {kind !== 'cards' && <LibraryEditor kind={kind} />}
  </div>;
}
