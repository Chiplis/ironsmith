import { createHash } from 'node:crypto';
import { mkdir, readFile, readdir, stat, unlink, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { cardImageUri } from '../../src/lib/card-image-variants.js';
import { download } from './frame-assets.mjs';

// Keep the displayed printing's decoration and face identity. Artwork and
// gameplay text already have their own sources.
const faceFields = [
  'name',
  'printed_name',
  'oracle_id',
  'type_line',
  'artist',
  'colors',
  'color_indicator',
  'flavor_text',
];
const fields = [
  ...faceFields,
  'set',
  'collector_number',
  'lang',
  'rarity',
  'frame',
  'frame_effects',
  'border_color',
  'layout',
  'color_identity',
  'security_stamp',
  'released_at',
  'full_art',
  'promo',
  'promo_types',
];
const pick = (card, keys) =>
  Object.fromEntries(keys.filter((key) => card[key] != null).map((key) => [key, card[key]]));

export function compactPrinting(card) {
  const value = pick(card, fields);
  if (card.card_faces)
    value.card_faces = card.card_faces.map((face) => {
      const result = pick(face, faceFields);
      // printingForImageFace matches by side and ID across all CDN variants.
      const image = cardImageUri(face.image_uris, 'art_crop');
      if (image) result.image_uris = { art: image };
      return result;
    });
  return value;
}

export async function setIcons(cache) {
  const file = join(cache, 'sets.json');
  const updated = await stat(file).catch(() => null);
  const fresh = updated && Date.now() - updated.mtimeMs < 86400000;
  let body = fresh ? await readFile(file) : null;
  if (!fresh) {
    try {
      body = await download('https://api.scryfall.com/sets');
    } catch (error) {
      if (!updated) throw error;
      console.warn('[card-glint] Using cached Scryfall set list:', error.message);
      body = await readFile(file);
    }
  }
  const { data, has_more } = JSON.parse(body);
  if (has_more || !data?.length) throw Error('Incomplete Scryfall set inventory');
  const icons = {};
  for (const { code, icon_svg_uri: url } of data) {
    if (/^https:\/\/svgs\.scryfall\.io\/sets\/[a-z0-9_-]+\.svg(?:\?\d+)?$/i.test(url)) icons[code] = url;
  }
  if (!Object.keys(icons).length) throw Error('No Scryfall set icons');
  if (!fresh) await writeFile(file, body);
  return icons;
}

export async function writePrintings(directory, cards, icons) {
  await mkdir(directory, { recursive: true });
  // Three hex digits keep each cold lookup to a few KB. IDs come from the
  // image being displayed, so a preferred reprint can never get default metadata.
  const shards = new Map();
  for (const card of cards) {
    if (!/^[0-9a-f-]{36}$/.test(card.id)) continue;
    const prefix = card.id.slice(0, 3);
    if (!shards.has(prefix)) shards.set(prefix, {});
    shards.get(prefix)[card.id] = compactPrinting(card);
  }
  if (!shards.size) throw Error('No Scryfall printings in cards.json');
  shards.set('sets', icons);
  const hash = createHash('sha256');
  let bytes = 0;
  for (const [name, data] of shards) {
    const text = JSON.stringify(data);
    hash.update(name).update(text);
    bytes += Buffer.byteLength(text);
    shards.set(name, text);
  }
  const pending = shards.entries();
  await Promise.all(
    Array.from({ length: 16 }, async () => {
      for (const [name, text] of pending) {
        const file = join(directory, name + '.json');
        if ((await readFile(file, 'utf8').catch(() => null)) !== text) await writeFile(file, text);
      }
    }),
  );
  for (const file of await readdir(directory)) {
    if (/^[0-9a-f]{3}\.json$/.test(file) && !shards.has(file.slice(0, 3)))
      await unlink(join(directory, file));
  }
  console.log(
    '[card-glint] ' +
      cards.length +
      ' printings and ' +
      Object.keys(icons).length +
      ' set references: ' +
      bytes +
      ' bytes',
  );
  return hash.digest('hex').slice(0, 16);
}
