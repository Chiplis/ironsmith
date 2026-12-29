import { baseAssetUrl } from '../asset-base.js';
import { CARD_ASSET_FETCH_OPTIONS, versionedCardAssetUrl } from '../card-asset-cache.js';
import { cardFrameSnapshot, cardFrameFaceIndex } from '../card-frame-snapshot.mjs';
import { combinedFaceLayout, withOfficialOracleText } from '../hand-oracle-text.js';
import { fetchCardFaceSource } from '../scryfall.js';
import { cardGlintFace } from './card.mjs';

// Only immutable printed fields are shared by name. Finished canvases always
// use the complete face key, including the actual art, text, price and stats.
const chunks = new Map();
const sources = new Map();
const pending = new Map();
const key = name => name.trim().toLowerCase();

function remember(name, source) {
  if (source) {
    sources.set(key(name), source);
    if (sources.size > 1024) sources.delete(sources.keys().next().value);
  }
  return source;
}

export function peekHandSource(name) {
  return sources.get(key(name));
}

function readChunk(index) {
  if (!chunks.has(index)) {
    const url = versionedCardAssetUrl(new URL(`hand-frames/${index}.json`, baseAssetUrl()).href);
    const request = fetch(url, CARD_ASSET_FETCH_OPTIONS).then(response => {
      if (!response.ok) throw new Error('Hand frame data unavailable');
      return response.json();
    }).catch(error => { chunks.delete(index); throw error; });
    chunks.set(index, request);
    if (chunks.size > 128) chunks.delete(chunks.keys().next().value);
  }
  return chunks.get(index);
}

// A speculative read must never wait for the embedded catalogue (the WASM
// worker may still be downloading). Verify the name even on a stale deploy.
export async function readDeckHandSource(card) {
  const entries = await readChunk(card.handChunk);
  const entry = entries.find(item => item?.name === card.name);
  if (!entry) return null;
  const source = { ...entry, card_types: card.types.map(type => type.toLowerCase()) };
  return remember(card.name, source);
}

export function loadHandSource(name) {
  const id = key(name);
  if (sources.has(id)) return Promise.resolve(sources.get(id));
  if (!pending.has(id)) {
    const request = fetchCardFaceSource(name).then(source => remember(name, source))
      .finally(() => pending.delete(id));
    pending.set(id, request);
  }
  return pending.get(id);
}

export function handFrameFace(card, { source, imageUrl, printing }) {
  // A deck entry carries its own printed parts. Combine them exactly as the
  // mounted hand card does, so both request the same finished canvas.
  const live = !source && combinedFaceLayout(card) ? { ...card, card_faces: undefined } : card;
  const snapshot = cardFrameSnapshot(withOfficialOracleText(live, source ?? card));
  return cardGlintFace(JSON.parse(snapshot), {
    imageUrl, printing, faceIndex: cardFrameFaceIndex(card, imageUrl),
  });
}
