import { baseAssetUrl } from './asset-base.js';

// loadBundledSetCatalog returns stable metadata objects. Local saves and the
// current draft are read again on every refresh, even if the name matches.
const bundledRows = new WeakMap();

export function indexLibrary(entries, publish, report) {
  const catalog = entries.map(entry => ({ name: entry.name, rows: bundledRows.get(entry) }));
  const jobs = [];
  entries.forEach((entry, index) => {
    if (catalog[index].rows) return;
    const { name, bundlePath, customMechanics, customSubtypes } = entry;
    if (bundlePath) {
      // Vite's relative base must resolve against the page, not the worker.
      jobs.push({ index, name, url: new URL(bundlePath, baseAssetUrl()).href });
    } else {
      const customCards = entry.customCards ?? entry.cards ?? [];
      if (!customCards.length && !customMechanics?.length && !customSubtypes?.length) return;
      jobs.push({ index, name, value: { customCards, customMechanics, customSubtypes } });
    }
  });

  let pending = jobs.length;
  let timer;
  const flush = () => {
    timer = undefined;
    publish([...catalog].sort((a, b) => a.name.localeCompare(b.name)), pending === 0);
  };
  flush();
  if (!pending) return;

  const worker = new Worker(new URL('../workers/buildLibraryWorker.js', import.meta.url), { type: 'module' });
  const cancel = () => {
    clearTimeout(timer);
    worker.terminate();
  };
  const finish = () => {
    cancel();
    pending = 0;
    flush();
  };
  worker.onmessage = ({ data: { index, rows, error } }) => {
    const entry = entries[index];
    if (error) report(new Error(`${entry.name}: ${error}`));
    else {
      if (entry.bundlePath) bundledRows.set(entry, rows);
      catalog[index] = { name: entry.name, rows };
    }
    // Allow searching as results arrive without rerendering for every set.
    if (--pending === 0) finish();
    else if (!timer) timer = setTimeout(flush, 100);
  };
  worker.onerror = event => {
    report(event);
    finish();
  };
  try {
    worker.postMessage(jobs);
  } catch (error) {
    cancel();
    throw error;
  }
  return cancel;
}
