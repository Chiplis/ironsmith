import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { assetKey, localAssetFetcher } from '../src/lib/card-glint/asset-urls.mjs';
import { installFrames } from '../scripts/card-glint/frame-assets.mjs';
import { writePrintings } from '../scripts/card-glint/printings.mjs';
import { printingForImageFace } from '../src/lib/card-printing-face.js';

test('the build deduplicates identical files, reuses a verified download and repairs corruption', async (t) => {
  const directory = await mkdtemp(join(tmpdir(), 'glint-assets-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  const file = {
    url: 'https://example.test/a.png',
    bytes: 5,
    sha: 'b6fc4c620b67d95f953a5c1c1230aaab5db5a1b0',
    category: 'frames',
  };
  const files = [file, { ...file, url: 'https://example.test/b.png' }];
  const fetch = t.mock.method(globalThis, 'fetch', async () => new Response('hello'));
  const paths = await installFrames(files, directory);
  assert.equal(paths[files[0].url], paths[files[1].url]);
  await installFrames(files, directory);
  assert.equal(fetch.mock.callCount(), 1);
  const target = join(directory, paths[file.url]);
  await writeFile(target, 'wrong');
  await installFrames(files, directory);
  assert.equal(fetch.mock.callCount(), 2);
  assert.equal(await readFile(target, 'utf8'), 'hello');
});

test('one pinned file can be loaded through either upstream URL under a subdirectory', async (t) => {
  const sha = 'a'.repeat(40);
  const raw = 'https://raw.githubusercontent.com/example/frames/' + sha + '/Magic%20Fonts/font.ttf';
  const cdn = 'https://cdn.jsdelivr.net/gh/example/frames@' + sha + '/Magic%20Fonts/font.ttf';
  assert.equal(assetKey(cdn), raw);
  const fetch = t.mock.method(globalThis, 'fetch', async () => new Response('ok'));
  const load = localAssetFetcher('https://site.test/ironsmith/card-glint/rev/', { [raw]: 'test.ttf' });
  const signal = new AbortController().signal;
  await load(cdn, { signal });
  const [url, options] = fetch.mock.calls[0].arguments;
  assert.equal(url, 'https://site.test/ironsmith/card-glint/shared/test.ttf');
  assert.equal(options.signal, signal);
  for (const source of [
    'blob:foo',
    'data:image/png;base64,abc',
    'https://cards.scryfall.io/art_crop/front/a/b/x.jpg',
    cdn.replace(sha, 'main'),
  ]) {
    await load(source);
    assert.equal(fetch.mock.calls.at(-1).arguments[0], source);
  }
});

test('the local catalog shares one printing across both faces and only serves the exact ID', async (t) => {
  const dir = await mkdtemp(join(tmpdir(), 'glint-printings-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const id = '12345678-1234-1234-1234-123456789012';
  const url = (side) => 'https://cards.scryfall.io/art_crop/' + side + '/1/2/' + id + '.jpg';
  const card = {
    id,
    set: 'tneo',
    artist: 'Artist',
    frame: '2015',
    oracle_text: 'Not used in a frame',
    card_faces: ['front', 'back'].map((side) => ({
      name: side,
      type_line: 'Creature',
      image_uris: { art_crop: url(side) },
      flavor_text: side,
      colors: ['R'],
    })),
  };
  const version = await writePrintings(dir, [card], { tneo: 'https://svgs.scryfall.io/sets/neo.svg?123' });
  const shard = JSON.parse(await readFile(join(dir, '123.json')));
  assert.equal(shard[id].oracle_text, undefined);
  assert.equal(
    printingForImageFace(shard[id], url('back').replace('art_crop', 'normal') + '?new').name,
    'back',
  );
  globalThis.__CARD_PRINTINGS__ = version;
  t.after(() => {
    delete globalThis.__CARD_PRINTINGS__;
  });
  const other = id.slice(0, -1) + '3';
  const requests = [];
  t.mock.method(globalThis, 'fetch', async (url) => {
    requests.push(url);
    if (url === 'https://api.scryfall.com/cards/' + other)
      return Response.json({ id: other, set: 'tneo', artist: 'Alternate' });
    return new Response(await readFile(join(dir, new URL(url).pathname.split('/').pop())));
  });
  const { resolveScryfallPrintingMetadata: lookup, resolveScryfallFlavorText: flavor } = await import(
    '../src/lib/scryfall.js'
  );
  const [front, back, text] = await Promise.all([
    lookup(url('front')),
    lookup(url('back')),
    flavor(url('back')),
  ]);
  assert.equal(front.name, 'front');
  assert.equal(back.name, 'back');
  assert.equal(back.printingSymbol.code, 'neo');
  assert.equal(text, 'back');
  assert.equal(requests.length, 2);
  assert.equal((await lookup(url('front').replace(id, other))).artist, 'Alternate');
  assert.equal(requests.length, 3);
  assert.equal(requests[2], 'https://api.scryfall.com/cards/' + other);
});

test('an alternate print found by Scryfall search is reused for the frame', async (t) => {
  const id = 'f2345678-1234-1234-1234-123456789012';
  const url = 'https://cards.scryfall.io/normal/front/f/2/' + id + '.jpg';
  const card = { id, frame: '2015', name: 'Example', artist: 'Artist', image_uris: { normal: url } };
  const requests = [];
  t.mock.method(globalThis, 'fetch', async (url) => {
    requests.push(url);
    if (url.includes('/cards/search?')) return Response.json({ data: [card] });
    return new Response(null, { status: 404 });
  });
  const { resolveScryfallImageUrl, resolveScryfallPrintingMetadata } = await import('../src/lib/scryfall.js');
  const image = await resolveScryfallImageUrl(card.name);
  assert.equal(image, 'https://cards.scryfall.io/grid/front/f/2/' + id + '.webp');
  assert.equal((await resolveScryfallPrintingMetadata(image)).artist, 'Artist');
  assert.equal(requests.filter((url) => url.includes('api.scryfall.com')).length, 1);
});
