// Scryfall's JPEG "small", "large", "border_crop" and "art_crop" images stop
// being served after January 1, 2027, and its PNGs may no longer be hotlinked.
// The app keeps asking for "normal" and "art_crop"; this module maps those names,
// and any older URL saved in a deck, custom card or catalog, to the WebP files.
// https://scryfall.com/blog/new-webp-images-jpeg-deprecations-237
const WEBP_VERSIONS = {
  small: 'thumb', normal: 'grid', large: 'display', png: 'display', border_crop: 'crop', art_crop: 'art',
};
const SERVED_VERSIONS = new Set(Object.values(WEBP_VERSIONS));
const SCRYFALL_IMAGE = /^(https:\/\/cards\.scryfall\.io\/)(\w+)(\/[^?#]+)\.(?:jpe?g|png|webp)(?=[?#]|$)/;

// The WebP file for a Scryfall image URL, optionally in another version of the
// same picture. Any other URL is returned unchanged.
export function currentCardImageUrl(imageUrl, version = '') {
  const url = String(imageUrl || '');
  const from = url.match(SCRYFALL_IMAGE)?.[2];
  if (!from || !(Object.hasOwn(WEBP_VERSIONS, from) || SERVED_VERSIONS.has(from))) return url;
  const wanted = version || from;
  return url.replace(SCRYFALL_IMAGE, `$1${WEBP_VERSIONS[wanted] || wanted}$3.webp`);
}

// Read one version from a card's image_uris, whether they use Scryfall's old
// keys, its new keys, or hold a custom card's own URLs.
export function cardImageUri(imageUris, version = 'normal') {
  if (!imageUris) return '';
  const keys = [WEBP_VERSIONS[version], version,
    'grid', 'normal', 'jpeg', 'display', 'large', 'art', 'art_crop', 'thumb', 'small'];
  const url = keys.map(key => imageUris[key]).find(Boolean);
  return currentCardImageUrl(url, version);
}

// A face's own artwork, ignoring images that show the whole card.
export function cardFaceArtUrl(face) {
  return currentCardImageUrl(face?.image_uris?.art || face?.image_uris?.art_crop);
}

export function cardArtCropUrl(imageUrl) {
  return currentCardImageUrl(imageUrl, 'art_crop');
}

// The full card for an art crop, or "" when the URL is not a Scryfall crop.
export function fullCardImageUrl(artUrl) {
  return /^https:\/\/cards\.scryfall\.io\/art(?:_crop)?\//.test(artUrl || '')
    ? currentCardImageUrl(artUrl, 'normal') : '';
}
