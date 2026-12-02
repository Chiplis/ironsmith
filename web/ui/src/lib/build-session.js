// Where the person was in the Build sheet, kept for this browser tab only.
// Browsers discard background tabs to reclaim memory (Ironsmith's engine is
// large, so it is an early candidate); returning to the tab then reloads the
// page from scratch. sessionStorage survives that reload, so the sheet can
// reopen on the same tab with the same drafts instead of the start screen.
const STORAGE_KEY = 'ironsmith-build-session-v1';
const TABS = new Set(['card', 'library', 'sets', 'formats', 'sandbox']);
let claimed = false;
let pendingWrite = null;

const isDraft = value => value && typeof value === 'object' && Array.isArray(value.faces) && value.faces.length > 0;
const isCommunityDraft = value => value && typeof value === 'object' && typeof value.name === 'string';

function read() {
  try {
    const value = JSON.parse(globalThis.sessionStorage?.getItem(STORAGE_KEY) || 'null');
    if (!value || typeof value !== 'object') return null;
    return {
      open: value.open === true,
      workspaceTab: TABS.has(value.workspaceTab) ? value.workspaceTab : 'card',
      draft: isDraft(value.draft) ? value.draft : null,
      customSetDraft: isCommunityDraft(value.customSetDraft) ? value.customSetDraft : null,
      customFormatDraft: isCommunityDraft(value.customFormatDraft) ? value.customFormatDraft : null,
    };
  } catch {
    return null;
  }
}

// Two Build sheets can exist (the home navigation and the topbar menu); only
// the first one mounted restores and records, so a reload never opens both.
export function claimBuildSession() {
  if (claimed) return null;
  claimed = true;
  return read() || { open: false, workspaceTab: 'card', draft: null, customSetDraft: null, customFormatDraft: null };
}

export function releaseBuildSession() {
  claimed = false;
}

let latest = null;
function flush() {
  if (pendingWrite) { clearTimeout(pendingWrite); pendingWrite = null; }
  if (!latest) return;
  try { globalThis.sessionStorage?.setItem(STORAGE_KEY, JSON.stringify(latest)); }
  catch { /* Storage full (large uploaded art) or blocked: resuming is best effort. */ }
  latest = null;
}
// Leaving the tab is exactly when it may be discarded: write immediately.
globalThis.document?.addEventListener?.('visibilitychange', () => { if (document.visibilityState === 'hidden') flush(); });
globalThis.addEventListener?.('pagehide', flush);

export function saveBuildSession(snapshot) {
  latest = snapshot;
  if (pendingWrite) clearTimeout(pendingWrite);
  // Drafts change on every keystroke; write once typing pauses.
  pendingWrite = setTimeout(flush, 300);
}
