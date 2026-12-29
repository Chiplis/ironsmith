// The build-time random-table pool (scripts/build-random-card-pool.mjs): every
// compiled card's classifyCard result, dictionary-coded to keep it small.
import { currentCardImageUrl } from "./card-image-variants.js";
import { PERMANENT_TYPES, SPELL_TYPES } from "./random-game.js";

export const RANDOM_CARD_POOL_FORMAT = "ironsmith-random-card-pool-v2";

// A printing ID and CDN revision suffice for both the normal and crop URLs.
// Only store a hint if it reproduces the image URL the app requests.
export function poolImageHint(url) {
  const scan = currentCardImageUrl(url, "normal");
  const match = scan.match(/^https:\/\/cards\.scryfall\.io\/grid\/front\/[a-f0-9]\/[a-f0-9]\/([a-f0-9-]{36})\.webp(\?\d+)?$/i);
  const hint = match && match[1] + (match[2] || "");
  return hint && poolImageUrl(hint) === scan ? hint : null;
}

export function poolImageUrl(hint) {
  if (!hint) return "";
  const [id, revision] = hint.split("?");
  return `https://cards.scryfall.io/grid/front/${id[0]}/${id[1]}/${id}.webp${revision ? "?" + revision : ""}`;
}

/** The classified cards of a pool file, shaped exactly like classifyCard's output. */
export function decodeRandomCardPool(pool) {
  if (pool?.format !== RANDOM_CARD_POOL_FORMAT || !Array.isArray(pool.cards)) return null;
  const { types = [], supertypes = [], colors = [] } = pool;
  return pool.cards.map(([name, typeCodes, supertypeCodes, colorCodes, manaValue, singleFaced, score, image], index) => {
    const cardTypes = typeCodes.map((code) => types[code]);
    const cardSupertypes = supertypeCodes.map((code) => supertypes[code]);
    return {
      name,
      types: cardTypes,
      supertypes: cardSupertypes,
      colors: colorCodes.map((code) => colors[code]),
      manaValue,
      permanent: cardTypes.some((type) => PERMANENT_TYPES.includes(type))
        && !cardTypes.some((type) => SPELL_TYPES.includes(type)),
      legendary: cardSupertypes.includes("Legendary"),
      basic: cardSupertypes.includes("Basic"),
      singleFaced: singleFaced === 1,
      score,
      ...(image != null ? { image } : {}),
      ...(pool.handChunkSize ? { handChunk: Math.floor(index / pool.handChunkSize) } : {}),
    };
  });
}
