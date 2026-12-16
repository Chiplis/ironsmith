import { createHash } from 'node:crypto';
import { mkdir, readFile, rename, writeFile } from 'node:fs/promises';
import { join, extname } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

// Select the pack's source families, including colors, alternate frames and
// masks absent from today's cards. Do not mirror scans, thumbnails or scripts.
const components = [
  /^img\/(?:bg|boxes|frames|legendary_crowns|pt_boxes|class_frames|leveler(?:_frames)?|adventure_frames|planeswalker(?:_(?:large_)?(?:bg|frames|boxes))?|saga(?:_(?:bg|frames|textboxes))?)\/[^/]+\.webp$/,
  /^img\/(?:class_level_bg\.webp|symbols\/[^/]+\.svg)$/,
];
const retro = [
  /^img\/frames\/(?:old\/(?:abu|fourth)|seventh\/regular)\/(?:[awubrgcml]l?|l[A-Z][a-zA-Z]*|borderBlack|borderWhite|dualLand)\.png$/,
  /^img\/frames\/(?:(?:old\/abu|seventh\/regular)\/border\.svg|old\/legends\/legendsFrameM\.png|m15\/basics\/[wubrgc]\.png)$/,
];
const conjurer = [
  /^img\/frames\/(?:8th|m15\/new)\/(?:[awubrgcmlv]|[wubrgm]l|l[wubrgm]|border|frame|title|type|rules|pinline)\.png$/,
  /^img\/frames\/(?:8th\/(?:colorshifted|pt)\/[a-z]|m15\/(?:colorshifted\/[a-z]pt|regular\/m15PT[A-Z]|crowns\/m15Crown[A-Z]|holoStamps\/(?:m15HoloStamp[A-Z]|stamp)))\.png$/,
  /^img\/frames\/m15\/(?:split(?:\/fuse)?|aftermath)\/[a-z]\.png$/,
  /^img\/frames\/(?:adventure\/regular\/(?:[a-z]\.png|bookLeft\.png|pinline\.svg)|prepare\/regular\/[^/]+\.png|future\/regular\/future(?:Frame|PT)[A-Z]\.png)$/,
  /^img\/frames\/planeswalker\/(?:regular\/planeswalkerFrame[A-Z]|tall\/planeswalkerTall[A-Z]|holo\/[a-z])\.png$/,
  /^img\/frames\/(?:old\/abu\/dualLand\.png|m15\/transform\/icons\/fanClosed\.svg|saga\/(?:saga\w+|stamp|dfc\/[a-z]|regular\/l)\.png)$/,
  /^data\/images\/cardImages\/saga\/sagaFrame[A-Z]\.png$/,
  /^img\/manaSymbols\/(?:(?:whitebrush|brush|\d|old\/old[wubrg])\.svg|future\/f(?:[0-6x]|[wubrg]{2})\.png)$/,
  /^img\/watermarks\/guild-[a-z]+\.svg$/,
  /^img\/setSymbols\/official\/[a-z0-9]+-[cmrsu]\.svg$/,
];
const templates = [
  /^data\/magic-(?:future(?:-textless)?|new-flip|old)\.mse-style\/(?:[a-z]{1,2}(?:card|pt2?|textbox|typeline)|mask_(?:image|pt2?)|hybrid_blend_(?:card|typeline))\.(?:png|jpg)$/,
  /^data\/magic-future-common\.mse-include\/[a-z]+_(?:white|black)\.png$/,
  /^data\/magic-m15-mainframe-battles\.mse-style\/(?:border|cards\/(?:texture\/)?[a-z]card)\.png$/,
  /^data\/magic-(?:old|new)-split(?:-fuse)?\.mse-style\/(?:[a-z](?:card[12]?|bridge)|bridgemask|multicolor_blend_card[12]?)\.(?:jpg|png)$/,
  /^data\/magic-m15-split-fusable\.mse-style\/(?:namebox|typebox)\/texture\/normal\/c\.png$/,
  /^data\/magic-modules\.mse-include\/(?:indicators\/[awubrg]identity|loyalty\/defense)\.png$/,
  /^data\/magic-mana-(?:future|old)\.mse-symbol-font\/mana_[wubrg]\.png$/,
];

export function pinnedSource(url) {
  const match = url.match(
    /^https:\/\/(?:cdn\.jsdelivr\.net\/gh|raw\.githubusercontent\.com)\/([\w.-]+\/[\w.-]+)[@/]([0-9a-f]{40})\/(.*)$/,
  );
  if (!match) throw new Error('Expected pinned CardGlint URL: ' + url);
  return { repo: match[1], revision: match[2], path: decodeURIComponent(match[3]) };
}

export async function frameInventory(api, loadTree) {
  const fonts = new Set(api.canvasFontAssets.map(({ url }) => url));
  const groups = [
    [api.RENDERER_COMPONENT_ROOT + '/', components],
    [api.RETRO_ROOT + '/', retro],
    [api.PLAIN_SECURITY_STAMP, conjurer],
    [api.MSE_TEMPLATE_ROOT, templates],
    [api.setSymbolAsset('ice', 'common', 'keyrune'), [/^svg\/[\w-]+\.svg$/]],
    [api.RETRO_SYMBOL_FONT, []],
  ];
  const files = [];
  for (const [url, patterns] of groups) {
    const { repo, revision, path } = pinnedSource(url);
    const prefix = patterns === components ? path : '';
    const tree = await loadTree(repo, revision);
    if (tree.truncated || tree.sha !== revision) throw new Error('Incomplete Git tree for ' + repo);
    const root = 'https://raw.githubusercontent.com/' + repo + '/' + revision + '/';
    const cdn = 'https://cdn.jsdelivr.net/gh/' + repo + '@' + revision + '/';
    for (const file of tree.tree) {
      if (file.type !== 'blob' || !file.path.startsWith(prefix) || file.path.includes('Thumb.')) continue;
      const name = file.path.split('/').map(encodeURIComponent).join('/');
      const font = fonts.delete(root + name) || fonts.delete(cdn + name);
      if (!font && !patterns.some((re) => re.test(file.path.slice(prefix.length)))) continue;
      const category = font ? 'fonts' : /^(?:img\/setSymbols|svg\/)/.test(name) ? 'set icons' : 'frames';
      files.push({ url: root + name, alternate: cdn + name, sha: file.sha, bytes: file.size, category });
    }
  }
  if (fonts.size) throw new Error('Unresolved CardGlint fonts: ' + [...fonts].join(', '));
  return files;
}

const blobHash = (bytes) =>
  createHash('sha1')
    .update('blob ' + bytes.length + '\0')
    .update(bytes)
    .digest('hex');
export async function download(url, alternate, verify = () => true) {
  for (let attempt = 0; ; attempt++) {
    try {
      const response = await fetch((attempt % 2 && alternate) || url, {
        signal: AbortSignal.timeout(45000),
        headers: { 'User-Agent': 'Ironsmith/1.0 (CardGlint build)', Accept: '*/*' },
      });
      if (!response.ok) throw Error('HTTP ' + response.status);
      const bytes = Buffer.from(await response.arrayBuffer());
      if (!verify(bytes)) throw Error('Invalid asset contents');
      return bytes;
    } catch (error) {
      if (attempt >= 3)
        throw Error('Unable to fetch ' + url + ': ' + (error.cause?.message || error.message), {
          cause: error,
        });
      await delay(500 * 2 ** attempt);
    }
  }
}

export async function cachedTree(cache, repo, revision) {
  await mkdir(cache, { recursive: true });
  const file = join(cache, revision + '.json');
  try {
    return JSON.parse(await readFile(file, 'utf8'));
  } catch {
    /* cold cache */
  }
  const data = await download(
    'https://api.github.com/repos/' + repo + '/git/trees/' + revision + '?recursive=1',
  );
  const tree = JSON.parse(data);
  if (!tree.truncated && tree.sha === revision) await writeFile(file, data);
  return tree;
}

export async function installFrames(files, directory) {
  await mkdir(directory, { recursive: true });
  const jobs = new Map(),
    totals = {},
    paths = {};
  for (const file of files) {
    const name = file.sha + extname(file.url);
    paths[file.url] = name;
    if (jobs.has(name)) continue;
    jobs.set(name, file);
    totals[file.category] = (totals[file.category] || 0) + file.bytes;
  }
  console.log('[card-glint] ' + jobs.size + ' unique assets (bytes)', totals);
  const pending = jobs.entries();
  let fetched = 0;
  await Promise.all(
    Array.from({ length: 8 }, async () => {
      for (const [name, file] of pending) {
        const target = join(directory, name);
        const valid = (bytes) => bytes.length === file.bytes && blobHash(bytes) === file.sha;
        const existing = await readFile(target).catch(() => null);
        if (existing && valid(existing)) continue;
        const bytes = await download(file.url, file.alternate, valid);
        const temp = target + '.' + process.pid + '.tmp';
        await writeFile(temp, bytes);
        await rename(temp, target);
        if (++fetched % 200 === 0) console.log('[card-glint] Downloaded ' + fetched + ' assets');
      }
    }),
  );
  return paths;
}

// Scryfall supplies a fallback when CardGlint has neither a styled symbol nor
// a Keyrune vector. Fetch only the missing symbols and cache by source revision.
export async function installSetIcons(icons, api, directory, cache) {
  const paths = {};
  const index = join(cache, 'set-icon-hashes.json');
  const hashes = JSON.parse(await readFile(index, 'utf8').catch(() => '{}'));
  const next = {};
  for (const url of new Set(Object.values(icons))) {
    const key = url.split('?')[0];
    const code = key.split('/').pop().slice(0, -4);
    const source = api.setSymbolAsset(code, 'common', 'keyrune');
    if (source && !api.setSymbolAsset(code)?.startsWith('https://svgs.scryfall.io/')) continue;
    let sha = hashes[url];
    const existing = sha && (await readFile(join(directory, sha + '.svg')).catch(() => null));
    if (!existing || blobHash(existing) !== sha) {
      const bytes = await download(url, null, (bytes) => /<svg[\s>]/i.test(bytes.toString()));
      sha = blobHash(bytes);
      await writeFile(join(directory, sha + '.svg'), bytes);
    }
    paths[key] = sha + '.svg';
    next[url] = sha;
  }
  await writeFile(index, JSON.stringify(next));
  return paths;
}
