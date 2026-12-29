import test from 'node:test';
import assert from 'node:assert/strict';
import {
  cardArtCropUrl, cardFaceArtUrl, cardImageUri, currentCardImageUrl, fullCardImageUrl,
} from '../src/lib/card-image-variants.js';
import { registrationForImage } from '../src/lib/card-region-layout.js';

const scan = (version, extension = 'webp') =>
  `https://cards.scryfall.io/${version}/back/a/b/selected.${extension}?123`;

test('every retired Scryfall image maps to its WebP replacement', () => {
  for (const [from, to] of Object.entries({
    small: 'thumb', normal: 'grid', large: 'display', border_crop: 'crop', art_crop: 'art',
  })) {
    assert.equal(currentCardImageUrl(scan(from, 'jpg')), scan(to));
    assert.equal(currentCardImageUrl(scan(to)), scan(to));
  }
  // PNGs can no longer be hotlinked.
  assert.equal(currentCardImageUrl(scan('png', 'png')), scan('display'));
});

test('frame art follows the displayed printing, face, and image revision', () => {
  for (const url of [scan('normal', 'jpg'), scan('png', 'png'), scan('art_crop', 'jpg'), scan('grid'), scan('art')])
    assert.equal(cardArtCropUrl(url), scan('art'));
  assert.equal(fullCardImageUrl(scan('art')), scan('grid'));
  assert.equal(fullCardImageUrl(scan('art_crop', 'jpg')), scan('grid'));
  assert.equal(fullCardImageUrl(scan('grid')), '');
});

test('card images resolve with the old keys, both sets of keys, or only the new ones', () => {
  const old = { normal: scan('normal', 'jpg'), art_crop: scan('art_crop', 'jpg') };
  const current = { grid: scan('grid'), art: scan('art'), jpeg: scan('normal', 'jpg'), png: scan('png', 'png') };
  for (const uris of [old, { ...old, ...current }, current, { jpeg: current.jpeg }]) {
    assert.equal(cardImageUri(uris, 'normal'), scan('grid'));
    assert.equal(cardImageUri(uris, 'art_crop'), scan('art'));
  }
  assert.equal(cardFaceArtUrl({ image_uris: old }), scan('art'));
  assert.equal(cardFaceArtUrl({ image_uris: current }), scan('art'));
  assert.equal(cardFaceArtUrl({}), '');
  assert.equal(cardImageUri(null), '');
  assert.equal(cardImageUri({}), '');
});

test('custom and local card image URLs remain untouched', () => {
  for (const url of ['', 'data:image/svg+xml,custom', 'blob:https://example.org/image', '/cards/custom.png',
    'https://example.org/normal/custom.png', 'https://cards.scryfall.io/unknown/front/a/b/id.jpg']) {
    assert.equal(cardArtCropUrl(url), url);
    assert.equal(currentCardImageUrl(url), url);
  }
});

test('regions registered on the JPEG scan apply to the WebP image', () => {
  const registration = { source: scan('normal', 'jpg') };
  assert.equal(registrationForImage([registration], scan('grid')), registration);
  assert.equal(registrationForImage([registration], scan('art').replace('/back/', '/front/')), null);
});
