// Works from the already-built renderer, including deploy-site.sh snapshots.
// No rebuild of the engine, upstream renderer, or card registry is needed.
import { createHash } from 'node:crypto';
import { readFile, readdir, unlink, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { assetKey } from '../../src/lib/card-glint/asset-urls.mjs';
import { frameInventory, cachedTree, installFrames, installSetIcons } from './frame-assets.mjs';
import { setIcons, writePrintings } from './printings.mjs';

const ui = fileURLToPath(new URL('../../', import.meta.url));
const cache = join(ui, 'node_modules/.cache/card-glint');
const current = join(cache, 'current.json');
const { revision } = JSON.parse(await readFile(current, 'utf8'));
const root = join(ui, 'public/card-glint');
const bundle = join(root, revision);
const shared = join(root, 'shared');
const api = await import(pathToFileURL(join(bundle, 'magic-presentation.js')));
if (!api.setAssetFetcher) throw Error('CardGlint build missing setAssetFetcher');
const files = await frameInventory(api, (repo, hash) => cachedTree(join(cache, 'trees'), repo, hash));
const paths = await installFrames(files, shared);
const icons = await setIcons(cache);
Object.assign(paths, await installSetIcons(icons, api, shared, cache));

const css = (await readFile(join(bundle, 'magic.css'), 'utf8')).replace(/https:\/\/[^'"\s)]+/g, (url) => {
  const name = paths[assetKey(url)];
  if (!name) throw Error('Missing CardGlint font: ' + url);
  return '../shared/' + name;
});
const index = JSON.stringify(paths);
const assets = createHash('sha256').update(index).update(css).digest('hex').slice(0, 16);
await writeFile(join(bundle, 'local.css'), css);
await writeFile(join(bundle, 'local.json'), index);

const cards = JSON.parse(await readFile(join(ui, '../../cards.json'), 'utf8'));
const printings = await writePrintings(join(root, 'printings'), cards, icons);
const used = new Set(Object.values(paths));
for (const name of await readdir(shared)) {
  if (/^[a-f0-9]{40}\.[a-z0-9]+$/.test(name) && !used.has(name)) await unlink(join(shared, name));
}
await writeFile(current, JSON.stringify({ revision, assets, printings }));
console.log('[card-glint] Ready to serve ' + used.size + ' local assets');
