// Custom cards, sets and formats exist only in this browser. Without a
// persistence grant they are "best-effort" storage that the browser may evict
// under disk pressure or after a long absence. Ask once per session after the
// first successful save; a refusal is retried on a later save because Chromium
// grants persistence from site engagement that can change over time.
let pending;

export function requestPersistentStorage() {
  if (!pending) pending = (async () => {
    const storage = globalThis.navigator?.storage;
    if (typeof storage?.persist !== 'function') return false;
    try {
      if (await storage.persisted?.()) return true;
      return await storage.persist();
    } catch { return false; }
  })().then(granted => { if (!granted) pending = null; return granted; });
  return pending;
}

// null when the browser cannot report persistence at all.
export async function storagePersisted() {
  const storage = globalThis.navigator?.storage;
  if (typeof storage?.persisted !== 'function') return null;
  try { return await storage.persisted(); } catch { return null; }
}
