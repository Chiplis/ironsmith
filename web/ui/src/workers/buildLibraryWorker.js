import { setCatalogRows } from '../lib/build-catalog.js';
import { readBundledAsset } from '../lib/bundled-custom-sets.js';

// Process one set at a time per fetch slot. Never retain or post the full
// drafts (which may include artwork) after building the read-only rows.
async function indexSource({ index, name, url, value }) {
  try {
    const source = url ? await readBundledAsset(url) : value;
    const rows = setCatalogRows({ ...source, customCards: source.customCards ?? source.cards }, name);
    for (const kind of Object.keys(rows)) {
      rows[kind] = rows[kind].map(({ name, source, index, detail, cards }) => ({
        name, source, index, detail, cards,
      }));
    }
    self.postMessage({ index, rows });
  } catch (error) {
    self.postMessage({ index, error: error.message || String(error) });
  }
}

self.onmessage = async ({ data: jobs }) => {
  let next = 0;
  await Promise.all(Array.from({ length: 4 }, async () => {
    while (next < jobs.length) await indexSource(jobs[next++]);
  }));
};
