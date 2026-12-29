import { localCardBuildSource, cardBuildDraft } from "./card-build-draft.js";
import { deckCardBaseName } from "./deck-color-notes.js";
import { customCardAssets, customCardImageUrl } from "./custom-card-assets.js";
import { localizedPrintingFlavor } from './printing-flavor.js';
import { printingForImageFace } from './card-printing-face.js';
import { cardImageUri, currentCardImageUrl } from './card-image-variants.js';
import { cardRouteKey, CARD_ASSET_FETCH_OPTIONS, versionedCardAssetUrl } from './card-asset-cache.js';
import { resolveAssetUrl, resolveCardAssetUrl } from './card-art-url.js';
import { readEmbeddedCardSource } from './embedded-card-catalog.js';
const BASIC_LAND_NAMES = new Set([
  "Plains",
  "Island",
  "Swamp",
  "Mountain",
  "Forest",
]);
const BASIC_LAND_KEYS = new Set(
  [...BASIC_LAND_NAMES].map((name) => name.toLocaleLowerCase("en-US"))
);
const PREFERRED_BASIC_LAND_SET = "fdn";

const CUSTOM_CARD_ART_URLS_STORAGE_KEY = "ironsmith-custom-card-art-urls";
const CUSTOM_CARD_COUNTER_OVERRIDES_STORAGE_KEY = "ironsmith-custom-card-counter-overrides";
const CARD_PRINT_PREFERENCES_STORAGE_KEY = "ironsmith-card-print-preferences";
const COMPILED_CARD_NAMES_STORAGE_KEY = "ironsmith-compiled-card-names";
const HIDDEN_CARD_NAMES = new Set(["hidden card"]);
// Standard Magic card back, bundled so hidden-card animations need no network request.
// Source: https://backs.scryfall.io/normal/0/a/0aeebaf5-8c7d-4636-9e82-8c27447861f7.jpg
export const HIDDEN_CARD_BACK_IMAGE_URL =
  new URL("../assets/mtg-card-back.jpg", import.meta.url).href;

const resolvedCardImageUrlCache = new Map();
const cardJsonCache = new Map();
const localCardPayloadCache = new Map();
const imagePreloadCache = new Map();
let scryfallApiQueue = Promise.resolve();
let nextScryfallApiRequestAt = 0;
let scryfallApiBackoffUntil = 0;
const missingScryfallApiUrls = new Set();

const SCRYFALL_API_MIN_INTERVAL_MS = 140;
const SCRYFALL_API_DEFAULT_BACKOFF_MS = 60_000;

function storage() {
  try {
    return globalThis?.localStorage || null;
  } catch {
    return null;
  }
}

function customArtKey(cardName) {
  return String(cardName || "").trim().toLowerCase();
}

function normalizeSetCode(raw) {
  const value = String(raw || "").trim().toLowerCase();
  return /^[a-z0-9]{2,8}$/.test(value) ? value : "";
}

function normalizeCollectorNumber(raw) {
  return String(raw || "")
    .trim()
    .replace(/\*$/, "")
    .slice(0, 24);
}

function normalizePrintPreference(raw) {
  if (!raw || typeof raw !== "object") return null;
  const setCode = normalizeSetCode(raw.setCode || raw.set || raw.code);
  if (!setCode) return null;
  const collectorNumber = normalizeCollectorNumber(
    raw.collectorNumber || raw.collector_number || raw.number
  );
  return collectorNumber ? { setCode, collectorNumber } : { setCode };
}

// Presentation metadata must remain usable even when browser storage is full
// or disabled. Keep failed writes for this session without evicting user data.
const sessionStorageMaps = new Map();

function readJsonStorageMap(storageKey) {
  const localStorage = storage();
  const pending = sessionStorageMaps.get(storageKey);
  if (pending && pending.storage === localStorage) return { ...pending.map };
  if (!localStorage) return {};

  try {
    const raw = localStorage.getItem(storageKey);
    if (!raw) return {};
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === "object" && !Array.isArray(parsed) ? parsed : {};
  } catch {
    return {};
  }
}

function writeJsonStorageMap(storageKey, map) {
  const localStorage = storage();
  const entries = Object.entries(map || {})
    .filter(([, value]) => {
      if (typeof value === "string") return value.trim();
      return value && typeof value === "object" && !Array.isArray(value);
    })
    .sort(([left], [right]) => left.localeCompare(right));
  const normalized = Object.fromEntries(entries);
  sessionStorageMaps.set(storageKey, { storage: localStorage, map: normalized });
  if (!localStorage) return;
  try {
    if (entries.length === 0) localStorage.removeItem(storageKey);
    else localStorage.setItem(storageKey, JSON.stringify(normalized));
    sessionStorageMaps.delete(storageKey);
  } catch {
    // The engine operation already succeeded; persistence is best effort.
  }
}

function readCustomCardArtUrlMap() {
  return readJsonStorageMap(CUSTOM_CARD_ART_URLS_STORAGE_KEY);
}

function writeCustomCardArtUrlMap(map) {
  writeJsonStorageMap(CUSTOM_CARD_ART_URLS_STORAGE_KEY, map);
}

function readCardPrintPreferenceMap() {
  const rawMap = readJsonStorageMap(CARD_PRINT_PREFERENCES_STORAGE_KEY);
  const out = {};
  for (const [key, raw] of Object.entries(rawMap)) {
    const preference = normalizePrintPreference(raw);
    if (preference) out[key] = preference;
  }
  return out;
}

function writeCardPrintPreferenceMap(map) {
  writeJsonStorageMap(CARD_PRINT_PREFERENCES_STORAGE_KEY, map);
}

function printPreferenceCacheKey(printPreference) {
  const preference = normalizePrintPreference(printPreference);
  if (!preference) return "default";
  return [
    `set:${preference.setCode}`,
    preference.collectorNumber ? `number:${preference.collectorNumber.toLowerCase()}` : "",
  ].filter(Boolean).join("|");
}

function clearCachedCardImageUrls(cardName) {
  const keyPrefix = `${customArtKey(cardName)}|`;
  for (const key of resolvedCardImageUrlCache.keys()) {
    if (key.startsWith(keyPrefix)) {
      resolvedCardImageUrlCache.delete(key);
    }
  }
}

function clearCachedCardJson(cardName) {
  const keyPrefix = `${customArtKey(cardName)}|`;
  for (const key of cardJsonCache.keys()) {
    if (key.startsWith(keyPrefix)) {
      cardJsonCache.delete(key);
    }
  }
}

// A card compiled in the forge may take an existing card's name, and then its
// printing is only a template: the scan's printed text is not this card's text.
// Surfaces that would otherwise show the printing as-is consult this to draw
// the live frame instead.
export function setCompiledCardNames(names) {
  const map = readJsonStorageMap(COMPILED_CARD_NAMES_STORAGE_KEY);
  for (const name of names || []) {
    const key = customArtKey(name);
    if (key) map[key] = "compiled";
  }
  writeJsonStorageMap(COMPILED_CARD_NAMES_STORAGE_KEY, map);
  compiledCardNames = null;
}

// Every card on the table asks this on every render, so the parse is kept.
let compiledCardNames = null;
export function isCompiledCardName(cardName) {
  const key = customArtKey(cardName);
  if (!key) return false;
  if (!compiledCardNames) compiledCardNames = new Set(Object.keys(readJsonStorageMap(COMPILED_CARD_NAMES_STORAGE_KEY)));
  return compiledCardNames.has(key);
}

export function customCardArtUrl(cardName) {
  const key = customArtKey(cardName);
  if (!key) return "";
  const url = readCustomCardArtUrlMap()[key];
  return typeof url === "string" ? currentCardImageUrl(url.trim()) : "";
}

// Counter Lab can preview a mixed numeric stack without changing the engine's
// counter rules. These overrides are deliberately scoped to compiled showcase
// names and only affect presentation surfaces.
export function setCustomCardCounterOverrides(overrides) {
  const localStorage = storage();
  if (!localStorage) return;
  const normalized = Object.fromEntries(
    Object.entries(overrides || {})
      .map(([name, counters]) => [
        customArtKey(name),
        Array.isArray(counters)
          ? counters
            .map((counter) => ({
              kind: String(counter?.kind || "").trim(),
              amount: Number(counter?.amount),
            }))
            .filter((counter) => counter.kind && Number.isFinite(counter.amount) && counter.amount > 0)
          : [],
      ])
      .filter(([key, counters]) => key && counters.length > 0)
  );
  if (Object.keys(normalized).length === 0) {
    localStorage.removeItem(CUSTOM_CARD_COUNTER_OVERRIDES_STORAGE_KEY);
    return;
  }
  localStorage.setItem(CUSTOM_CARD_COUNTER_OVERRIDES_STORAGE_KEY, JSON.stringify(normalized));
}

export function customCardCounterOverrides(cardName) {
  const key = customArtKey(cardName);
  if (!key) return null;
  const localStorage = storage();
  if (!localStorage) return null;
  try {
    const parsed = JSON.parse(localStorage.getItem(CUSTOM_CARD_COUNTER_OVERRIDES_STORAGE_KEY) || "{}");
    const counters = parsed?.[key];
    return Array.isArray(counters) ? counters : null;
  } catch {
    return null;
  }
}

export function preferredCardPrint(cardName) {
  const key = customArtKey(cardName);
  if (!key) return null;
  return readCardPrintPreferenceMap()[key] || null;
}

export function isHiddenCardName(cardName) {
  return HIDDEN_CARD_NAMES.has(customArtKey(cardName));
}

function cardImageCacheKey(cardName, version = "normal", printPreference = null) {
  return [
    customArtKey(cardName),
    String(version || "normal").trim() || "normal",
    printPreferenceCacheKey(printPreference),
  ].join("|");
}

function cardJsonCacheKey(cardName, printPreference = null) {
  return `${customArtKey(cardName)}|${printPreferenceCacheKey(printPreference)}`;
}

function isBasicLandName(cardName) {
  return BASIC_LAND_KEYS.has(String(cardName || "").trim().toLocaleLowerCase("en-US"));
}

function prefersLiveScryfallCard(cardName) {
  return isBasicLandName(cardName);
}

const STABLE_CARD_ASSET_FETCH_OPTIONS = CARD_ASSET_FETCH_OPTIONS;

export { cardRouteKey };

function namedCardParams(cardName, printPreference = null) {
  const query = deckCardBaseName(cardName);
  const params = new URLSearchParams();
  const setCode = normalizePrintPreference(printPreference)?.setCode || "";

  if (isBasicLandName(query)) {
    params.set("exact", query);
    params.set("set", setCode || PREFERRED_BASIC_LAND_SET);
  } else {
    params.set("fuzzy", query);
    if (setCode) params.set("set", setCode);
  }

  return params;
}

function namedCardJsonUrls(cardName, printPreference = null) {
  const query = String(cardName || "").trim();
  const preference = normalizePrintPreference(printPreference);
  const urls = [];
  if (preference?.setCode && preference?.collectorNumber) {
    urls.push(
      `https://api.scryfall.com/cards/${encodeURIComponent(preference.setCode)}/${encodeURIComponent(preference.collectorNumber)}`
    );
  }
  if (isBasicLandName(query)) {
    urls.push(`https://api.scryfall.com/cards/named?${namedCardParams(query, preference).toString()}`);
    return urls;
  }

  const exactParams = new URLSearchParams({ exact: query });
  const fuzzyParams = new URLSearchParams({ fuzzy: query });
  if (preference?.setCode) {
    exactParams.set("set", preference.setCode);
    fuzzyParams.set("set", preference.setCode);
  }
  urls.push(
    `https://api.scryfall.com/cards/named?${exactParams.toString()}`,
    `https://api.scryfall.com/cards/named?${fuzzyParams.toString()}`
  );
  return urls;
}

const STANDARD_PRINT_FILTER = "-is:fullart -border:borderless -frame:showcase -frame:extendedart -is:textless -frame:1993 -frame:1997";

function isStandardPrinting(card) {
  return Boolean(card) && card.full_art !== true && card.textless !== true
    && !["1993", "1997"].includes(card.frame)
    && card.border_color !== "borderless"
    && !(card.frame_effects || []).some(effect =>
      ["showcase", "extendedart", "borderless"].includes(effect));
}

// Older baked assets lack treatment metadata; resolve those through Scryfall.
export function isVerifiedStandardLocalPrinting(card) {
  return card?.standard_printing === true && Boolean(card.frame) && isStandardPrinting(card);
}

function standardPrintingSearchUrl(cardName, printPreference = null) {
  const query = String(cardName || "").trim();
  if (!query) return "";
  const preference = normalizePrintPreference(printPreference);
  const pieces = [`!"${query.replace(/"/g, '\\"')}"`, STANDARD_PRINT_FILTER];
  if (preference?.setCode) pieces.push(`set:${preference.setCode}`);
  const params = new URLSearchParams({
    q: pieces.join(" "),
    unique: "prints",
    order: "released",
    dir: "desc",
    include_extras: "true",
  });
  return `https://api.scryfall.com/cards/search?${params.toString()}`;
}

// Faces that name the card. Scryfall's "prepare" layout hangs a copy of an
// existing spell off the creature ("Cheerful Osteomancer // Raise Dead"), and
// that face has neither its own art nor its own identity — the name belongs to
// the real card — so only the creature side names a prepared card.
function identityFaceNames(card) {
  const faces = Array.isArray(card?.card_faces) ? card.card_faces : [];
  return (card?.layout === "prepare" ? faces.slice(0, 1) : faces).map((face) => face?.name);
}

function scryfallCardIsWholeNameMatch(card, cardName) {
  const queryKey = customArtKey(cardName);
  return Boolean(queryKey) && customArtKey(card?.name) === queryKey;
}

function scryfallCardMatchesName(card, cardName) {
  const queryKey = customArtKey(cardName);
  if (!queryKey || !card || typeof card !== "object") return false;
  if (customArtKey(card.name) === queryKey) return true;
  return identityFaceNames(card).some((name) => customArtKey(name) === queryKey);
}

function imageUrlFromScryfallCard(card, version = "normal") {
  return cardImageUri(
    card?.image_uris
      || (Array.isArray(card?.card_faces)
        ? card.card_faces.find((face) => face?.image_uris)?.image_uris
        : null),
    version
  );
}

// The versions components look up synchronously.
const CACHED_IMAGE_VERSIONS = ["normal", "art_crop"];

const imageFlavorTextCache = new Map();

function cacheImageFlavorText(card, known = true) {
  if (!card) return;
  if (known || Object.hasOwn(card, "flavor_text")) {
    const uris = card.image_uris;
    const shown = CACHED_IMAGE_VERSIONS.map((version) => cardImageUri(uris, version));
    for (const url of [...Object.values(uris || {}), ...shown]) {
      if (url) imageFlavorTextCache.set(String(url), String(card.flavor_text || "").trim());
    }
  }
  for (const face of card.card_faces || card.faces || []) {
    cacheImageFlavorText(face, known);
  }
}

// The catalog and live responses share the same printing and face lookup.
export async function resolveScryfallFlavorText(imageUrl) {
  if (imageFlavorTextCache.has(imageUrl)) return imageFlavorTextCache.get(imageUrl);
  const id = printingId(imageUrl);
  if (!id) return "";
  const printing = printingForImageFace(await readPrinting(id), imageUrl);
  const text = String(printing?.flavor_text || "").trim();
  imageFlavorTextCache.set(imageUrl, text);
  return text;
}

function tokenArtworkName(cardName) {
  return String(cardName || "").trim().replace(/\s+token$/i, "");
}

function isTokenPrinting(card) {
  return card?.layout === "token" || card?.layout === "double_faced_token";
}

function imageUrlForResolvedCard(cardName, card, version) {
  const imageName = isTokenPrinting(card) ? tokenArtworkName(cardName) : cardName;
  const face = card?.card_faces?.find(face =>
    customArtKey(face.name) === customArtKey(imageName) && face.image_uris);
  return card && !isStandardPrinting(card) && customCardArtUrl(cardName)
    || imageUrlFromScryfallCard(face || card, version);
}

function cacheResolvedImageUrls(cardName, card, printPreference = null) {
  rememberPrinting(card);
  cacheImageFlavorText(card);
  const imageUris = card?.image_uris
    || (Array.isArray(card?.card_faces)
      ? card.card_faces.find((face) => face?.image_uris)?.image_uris
      : null);
  if (!imageUris) return;
  for (const version of CACHED_IMAGE_VERSIONS) {
    const url = imageUrlForResolvedCard(cardName, card, version);
    if (url) resolvedCardImageUrlCache.set(cardImageCacheKey(cardName, version, printPreference), url);
  }
}

function cacheImageUris(cardName, imageUris) {
  if (!imageUris || typeof imageUris !== "object") return;
  for (const version of CACHED_IMAGE_VERSIONS) {
    const url = cardImageUri(imageUris, version);
    if (url) resolvedCardImageUrlCache.set(cardImageCacheKey(cardName, version), url);
  }
}

export function localScryfallPayloadForName(payload, cardName) {
  const scryfall = payload?.scryfall || null;
  if (!scryfall || typeof scryfall !== "object") return null;
  const queryKey = customArtKey(cardName);
  const faces = Array.isArray(scryfall.faces) ? scryfall.faces : [];
  const exactFace = faces.find((face) => customArtKey(face?.name) === queryKey);
  return exactFace ? { ...scryfall, ...exactFace } : scryfall;
}

function cacheLocalScryfallPayload(cardName, payload) {
  const scryfall = localScryfallPayloadForName(payload, cardName);
  cacheImageFlavorText(scryfall, false);
  if (isVerifiedStandardLocalPrinting(scryfall)) cacheImageUris(cardName, scryfall.image_uris);
}

async function fetchLocalCardPayload(cardName) {
  const query = String(cardName || "").trim();
  const route = cardRouteKey(query);
  if (!route || isHiddenCardName(query)) return null;
  if (localCardPayloadCache.has(route)) return localCardPayloadCache.get(route);

  const request = (async () => {
    const embedded = await readEmbeddedCardSource(route);
    if (embedded !== undefined) {
      cacheLocalScryfallPayload(query, embedded);
      return embedded;
    }
    const url = versionedCardAssetUrl(resolveCardAssetUrl(route));
    const response = await fetch(url, STABLE_CARD_ASSET_FETCH_OPTIONS);
    if (response.status === 404) return null;
    if (!response.ok) throw new Error(`Local card metadata fetch failed: HTTP ${response.status}`);
    const payload = await response.json();
    cacheLocalScryfallPayload(query, payload);
    return payload && typeof payload === "object" ? payload : null;
  })()
    .catch((error) => {
      localCardPayloadCache.delete(route);
      throw error;
    });

  localCardPayloadCache.set(route, request);
  return request;
}

function parseRetryAfterMs(response) {
  const raw = response?.headers?.get?.("retry-after");
  const seconds = Number(raw);
  if (Number.isFinite(seconds) && seconds > 0) {
    return Math.min(Math.ceil(seconds * 1000), 10 * 60_000);
  }
  const timestamp = Date.parse(String(raw || ""));
  if (Number.isFinite(timestamp)) {
    return Math.max(0, Math.min(timestamp - Date.now(), 10 * 60_000));
  }
  return SCRYFALL_API_DEFAULT_BACKOFF_MS;
}

function wait(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export function fetchScryfallApiJson(url) {
  const missingResponse = () => new Response(null, { status: 404 });
  if (missingScryfallApiUrls.has(url)) return Promise.resolve(missingResponse());
  const run = async () => {
    // Check again after queued requests: an earlier caller may have just
    // established that this exact resource does not exist.
    if (missingScryfallApiUrls.has(url)) return missingResponse();
    const now = Date.now();
    if (now < scryfallApiBackoffUntil) {
      throw new Error("Scryfall API temporarily backed off after rate limiting");
    }

    const delay = Math.max(0, nextScryfallApiRequestAt - now);
    if (delay > 0) await wait(delay);
    nextScryfallApiRequestAt = Date.now() + SCRYFALL_API_MIN_INTERVAL_MS;

    const response = await fetch(url, {
      headers: {
        Accept: "application/json;q=0.9,*/*;q=0.8",
      },
    });
    if (response.status === 429) {
      scryfallApiBackoffUntil = Date.now() + parseRetryAfterMs(response);
    }
    if (response.status === 404) missingScryfallApiUrls.add(url);
    return response;
  };

  const request = scryfallApiQueue.then(run, run);
  scryfallApiQueue = request.catch(() => null);
  return request;
}

async function fetchScryfallCardJson(cardName, printPreference = null) {
  const query = String(cardName || "").trim();
  const localCustom = isCompiledCardName(query) ? customCardAssets(query) : null;
  if (localCustom) return {name: query, type_line: localCustom.typeLine, flavor_text: localCustom.flavorText,
    mana_cost: localCustom.manaCost, color_indicator: localCustom.colorIndicator,
    artist: localCustom.artist, set: localCustom.set, set_name: localCustom.setName, collector_number: localCustom.collectorNumber,
    customMechanics: localCustom.customMechanics, source_url: localCustom.sourceUrl,
    power: localCustom.power, toughness: localCustom.toughness, loyalty: localCustom.loyalty, defense: localCustom.defense,
    image_uris: {normal: customCardImageUrl(query), art_crop: customCardImageUrl(query, "art_crop")}};
  const preference = normalizePrintPreference(printPreference);
  const key = cardJsonCacheKey(query, preference);
  if (!query || isHiddenCardName(query)) return null;
  if (cardJsonCache.has(key)) return cardJsonCache.get(key);

  const request = (async () => {
    let fallback = null;
    // Honor an exact printing only if it meets the same policy as defaults.
    if (preference?.collectorNumber) {
      const response = await fetchScryfallApiJson(namedCardJsonUrls(query, preference)[0]);
      if (response.ok) {
        const card = await response.json();
        if (scryfallCardMatchesName(card, query)) {
          if (isStandardPrinting(card)) {
            cacheResolvedImageUrls(query, card, preference);
            return card;
          }
          fallback = card;
        }
      } else if (response.status !== 404) {
        throw new Error(`Printing lookup failed: HTTP ${response.status}`);
      }
    }

    // Search outside the requested set before accepting a special treatment.
    for (const scope of preference?.setCode ? [preference, null] : [null]) {
      let url = standardPrintingSearchUrl(query, scope);
      // Scryfall's exact-name search also returns multi-face cards that merely
      // carry the name on a face, and release order can float one of those
      // above the card itself ("Raise Dead" finds SOS 76 first). A card whose
      // own name is the query always wins; a face match is only a fallback.
      let faceMatch = null;
      while (url) {
        const response = await fetchScryfallApiJson(url);
        if (response.status === 404) break;
        if (!response.ok) throw new Error(`Standard printing search failed: HTTP ${response.status}`);
        const payload = await response.json();
        const usable = (payload.data || []).filter(candidate =>
          scryfallCardMatchesName(candidate, query) && isStandardPrinting(candidate)
          && imageUrlFromScryfallCard(candidate));
        const card = usable.find(candidate => scryfallCardIsWholeNameMatch(candidate, query));
        if (card) {
          cacheResolvedImageUrls(query, card, preference);
          return card;
        }
        faceMatch ||= usable[0] || null;
        url = payload.has_more ? payload.next_page : null;
      }
      if (faceMatch) {
        cacheResolvedImageUrls(query, faceMatch, preference);
        return faceMatch;
      }
    }

    // A successful empty search establishes that no standard alternative exists.
    if (fallback) {
      cacheResolvedImageUrls(query, fallback, preference);
      return fallback;
    }
    for (const url of new Set([...namedCardJsonUrls(query, preference), ...namedCardJsonUrls(query)])) {
      const response = await fetchScryfallApiJson(url);
      if (!response.ok) continue;
      const card = await response.json();
      if (!scryfallCardMatchesName(card, query)) continue;
      cacheResolvedImageUrls(query, card, preference);
      return card;
    }
    // Tokens and other extra objects can have only full-art printings. Search
    // those explicitly when named lookups cannot resolve them.
    // Engine-generated tokens carry a UI suffix ("Monk Token"). Only strip
    // it in a token-only fallback, after trying the actual name unchanged.
    for (const extraQuery of new Set([query, tokenArtworkName(query)])) {
      const tokenAlias = extraQuery !== query;
      const extraParams = new URLSearchParams({
        q: `!"${extraQuery.replace(/"/g, '\\"')}" ${tokenAlias ? "is:token" : "(is:token or t:emblem or t:dungeon)"}`,
        include_extras: "true", unique: "art", order: "released", dir: "desc",
      });
      const extraResponse = await fetchScryfallApiJson(`https://api.scryfall.com/cards/search?${extraParams}`);
      if (extraResponse.ok) {
        const payload = await extraResponse.json();
        const card = (payload.data || []).find(candidate =>
          (!tokenAlias || isTokenPrinting(candidate))
          && scryfallCardMatchesName(candidate, extraQuery) && imageUrlFromScryfallCard(candidate));
        if (card) {
          cacheResolvedImageUrls(query, card, preference);
          return card;
        }
      } else if (extraResponse.status !== 404) {
        throw new Error(`Extra printing search failed: HTTP ${extraResponse.status}`);
      }
    }

    const customUrl = customCardArtUrl(query);
    if (customUrl) {
      const card = { name: query, full_art: true, image_uris: { normal: customUrl } };
      cacheResolvedImageUrls(query, card, preference);
      return card;
    }
    throw new Error(`Could not resolve Scryfall card for ${query}`);
  })()
    .catch((error) => {
      cardJsonCache.delete(key);
      throw error;
    });

  cardJsonCache.set(key, request);
  return request;
}

export function setCustomCardArtUrls(entries) {
  const map = readCustomCardArtUrlMap();
  for (const entry of entries || []) {
    const key = customArtKey(entry?.name);
    if (!key) continue;

    clearCachedCardImageUrls(entry.name);
    clearCachedCardJson(entry.name);
    const artUrl = String(entry?.artUrl || "").trim();
    if (artUrl) {
      map[key] = artUrl;
    } else {
      delete map[key];
    }
  }
  writeCustomCardArtUrlMap(map);
}

export function setPreferredCardPrints(entries) {
  const map = readCardPrintPreferenceMap();
  let changed = false;

  for (const entry of entries || []) {
    const key = customArtKey(entry?.name);
    if (!key) continue;

    const preference = normalizePrintPreference(entry);
    const previous = map[key] || null;
    if (preference) {
      if (
        previous?.setCode !== preference.setCode
        || previous?.collectorNumber !== preference.collectorNumber
      ) {
        map[key] = preference;
        changed = true;
        clearCachedCardImageUrls(entry.name);
      }
    } else if (previous) {
      delete map[key];
      changed = true;
      clearCachedCardImageUrls(entry.name);
    }
  }

  if (changed) writeCardPrintPreferenceMap(map);
}

export function scryfallImageUrl(cardName, version = "normal") {
  const query = String(cardName || "").trim();
  if (!query) return "";
  if (isHiddenCardName(query)) return HIDDEN_CARD_BACK_IMAGE_URL;
  const localCustomUrl = isCompiledCardName(query) ? customCardImageUrl(query, version) : "";
  if (localCustomUrl) return localCustomUrl;
  const customUrl = customCardArtUrl(query);
  if (customUrl) return customUrl;
  const cached = resolvedCardImageUrlCache.get(cardImageCacheKey(query, version, preferredCardPrint(query)));
  if (cached) return cached;
  return "";
}

// Snapshot preferences once per batch. Looking up a whole Commander table
// individually would parse the same two localStorage maps hundreds of times.
export function createArtPreviewLookup() {
  const custom = readCustomCardArtUrlMap();
  const preferences = readCardPrintPreferenceMap();
  return (name, hint) => {
    const key = customArtKey(name);
    const preference = preferences[key] || null;
    const url = (isCompiledCardName(name) && customCardImageUrl(name))
      || (typeof custom[key] === "string" && currentCardImageUrl(custom[key].trim()))
      || resolvedCardImageUrlCache.get(cardImageCacheKey(name, "normal", preference))
      || (!preference && !prefersLiveScryfallCard(name) && hint);
    return { url, preference };
  };
}

// Only verified pool URLs that won the normal printing selection belong in
// this cache. A mounted hand can then look up the image synchronously.
export function rememberDeckImage(cardName, normal, artCrop) {
  if (!normal || prefersLiveScryfallCard(cardName)) return;
  cacheImageUris(cardName, { normal, art_crop: artCrop });
}

export async function resolveScryfallImageUrl(cardName, version = "normal", { skipLocal = false } = {}) {
  const query = String(cardName || "").trim();
  if (!query) return "";
  if (isHiddenCardName(query)) return HIDDEN_CARD_BACK_IMAGE_URL;
  const localCustomUrl = isCompiledCardName(query) ? customCardImageUrl(query, version) : "";
  if (localCustomUrl) return localCustomUrl;
  const customUrl = customCardArtUrl(query);
  if (customUrl) return customUrl;

  const preference = preferredCardPrint(query);
  const preferredKey = cardImageCacheKey(query, version, preference);
  const cached = resolvedCardImageUrlCache.get(preferredKey);
  if (cached) return cached;

  if (preference) {
    const card = await fetchScryfallCardJson(query, preference).catch(() => null);
    const resolved = imageUrlForResolvedCard(query, card, version);
    if (resolved) {
      resolvedCardImageUrlCache.set(preferredKey, resolved);
      return resolved;
    }
  }

  const defaultKey = cardImageCacheKey(query, version);
  const defaultCached = resolvedCardImageUrlCache.get(defaultKey);
  if (defaultCached) return defaultCached;

  if (prefersLiveScryfallCard(query)) {
    const card = await fetchScryfallCardJson(query).catch(() => null);
    const resolved = imageUrlForResolvedCard(query, card, version);
    if (resolved) {
      resolvedCardImageUrlCache.set(defaultKey, resolved);
      return resolved;
    }
  }

  const localPayload = skipLocal ? null : await fetchLocalCardPayload(query).catch(() => null);
  const localScryfall = localScryfallPayloadForName(localPayload, query);
  const localResolved = isVerifiedStandardLocalPrinting(localScryfall)
    ? cardImageUri(localScryfall.image_uris, version)
    : "";
  if (localResolved) {
    resolvedCardImageUrlCache.set(defaultKey, localResolved);
    return localResolved;
  }

  const card = await fetchScryfallCardJson(query);
  const resolved = imageUrlForResolvedCard(query, card, version);
  if (resolved) {
    resolvedCardImageUrlCache.set(defaultKey, resolved);
    return resolved;
  }
  return "";
}

export async function preloadScryfallImage(cardName, version = "normal") {
  const url = await resolveScryfallImageUrl(cardName, version);
  if (!url || url === HIDDEN_CARD_BACK_IMAGE_URL) return url;
  if (imagePreloadCache.has(url)) return imagePreloadCache.get(url);

  const request = new Promise((resolve) => {
    if (typeof Image === "undefined") {
      resolve(url);
      return;
    }
    const image = new Image();
    image.decoding = "async";
    image.referrerPolicy = "no-referrer";
    image.onload = () => resolve(url);
    image.onerror = () => resolve(url);
    image.src = url;
  });

  imagePreloadCache.set(url, request);
  return request;
}

export async function preloadCardArt(cardNames, options = {}) {
  const versions = Array.isArray(options.versions) && options.versions.length > 0
    ? options.versions
    : ["normal"];
  const concurrency = Math.max(1, Math.min(Number(options.concurrency) || 4, 8));
  const names = [...new Set((cardNames || [])
    .map((name) => String(name || "").trim())
    .filter((name) => name && !isHiddenCardName(name)))];
  const jobs = [];
  for (const name of names) {
    for (const version of versions) {
      jobs.push({ name, version });
    }
  }

  let nextIndex = 0;
  const workers = Array.from({ length: Math.min(concurrency, jobs.length) }, async () => {
    while (nextIndex < jobs.length) {
      const job = jobs[nextIndex];
      nextIndex += 1;
      await preloadScryfallImage(job.name, job.version).catch(() => null);
    }
  });
  await Promise.all(workers);
  return { requested: jobs.length, cards: names.length };
}

const namedCardMetaCache = new Map();
const localizedCardTranslationCache = new Map();

export async function fetchScryfallCardMeta(cardName) {
  const query = String(cardName || "").trim();
  if (!query) {
    return { mana_cost: null, oracle_text: "", produced_mana: [] };
  }
  if (isHiddenCardName(query)) {
    return { mana_cost: null, oracle_text: "", produced_mana: [] };
  }

  if (namedCardMetaCache.has(query)) {
    return namedCardMetaCache.get(query);
  }

  const request = (async () => {
    const localPayload = await fetchLocalCardPayload(query).catch(() => null);
    const localScryfall = localScryfallPayloadForName(localPayload, query);
    if (localScryfall) {
      return {
        mana_cost: localScryfall?.mana_cost || null,
        oracle_text: localScryfall?.oracle_text || "",
        produced_mana: Array.isArray(localScryfall?.produced_mana) ? localScryfall.produced_mana : [],
      };
    }

    const fuzzyCard = await fetchScryfallCardJson(query);
    return {
      mana_cost: fuzzyCard?.mana_cost || null,
      oracle_text: fuzzyCard?.oracle_text || "",
      produced_mana: Array.isArray(fuzzyCard?.produced_mana) ? fuzzyCard.produced_mana : [],
    };
  })()
    .catch((error) => {
      namedCardMetaCache.delete(query);
      throw error;
    });

  namedCardMetaCache.set(query, request);
  return request;
}

function firstFaceValue(card, field) {
  if (card?.[field]) return card[field];
  if (Array.isArray(card?.card_faces)) {
    return card.card_faces.map((face) => face?.[field]).filter(Boolean).join("\n//\n");
  }
  return "";
}

function parenGroupCount(text) {
  return (String(text || "").match(/\(/g) || []).length;
}

function wordTokens(text) {
  return new Set(String(text || "").toLowerCase().match(/\p{L}{3,}/gu) || []);
}

// True when most of the text's words appear in the English oracle text —
// i.e. it is English data mislabeled with a target language, not a translation.
function looksUntranslated(englishTokens, text) {
  const tokens = wordTokens(text);
  if (tokens.size === 0) return false;
  let shared = 0;
  for (const token of tokens) {
    if (englishTokens.has(token)) shared += 1;
  }
  return shared / tokens.size >= 0.6;
}

function localizedCardPayload(card, locale) {
  if (!card || typeof card !== "object") return null;
  // Only the printed_* fields are localized; name/type_line/oracle_text are
  // always English on Scryfall card objects. Never backfill with those —
  // consumers fall back to their own English text when a field is empty.
  const name = firstFaceValue(card, "printed_name");
  const typeLine = firstFaceValue(card, "printed_type_line");
  const oracleText = firstFaceValue(card, "printed_text");
  if (!name && !typeLine && !oracleText) return null;
  return {
    schemaVersion: 1,
    source: "scryfall-live",
    sourceLang: "en",
    targetLang: locale,
    oracleId: card.oracle_id || null,
    englishName: card.name || "",
    route: cardRouteKey(card.name || ""),
    name,
    typeLine,
    oracleText,
    scryfallId: card.id || null,
    set: card.set || null,
    collectorNumber: card.collector_number || null,
    imageUris: card.image_uris || (
      Array.isArray(card.card_faces)
        ? card.card_faces.find((face) => face?.image_uris)?.image_uris || null
        : null
    ),
  };
}

const localizedImageRequests = new Map();
export async function resolveScryfallLocalizedImageUrl(cardName, locale, version = "normal") {
  if (isCompiledCardName(cardName) && customCardAssets(cardName)) return customCardImageUrl(cardName, version);
  const targetLang = String(locale || "").trim().toLowerCase();
  if (!targetLang || targetLang === "en" || isHiddenCardName(cardName)) return "";
  const key = `${targetLang}:${cardJsonCacheKey(cardName)}`;
  if (!localizedImageRequests.has(key)) {
    const request = (async () => {
      const english = await fetchScryfallCardJson(cardName);
      if (!english?.oracle_id) return null;
      const params = new URLSearchParams({
        q: `lang:${targetLang} oracleid:${english.oracle_id} ${STANDARD_PRINT_FILTER}`,
        unique: "prints", order: "released", dir: "desc",
      });
      let url = `https://api.scryfall.com/cards/search?${params}`;
      while (url) {
        const response = await fetchScryfallApiJson(url);
        if (response.status === 404) return null; // The hook uses the English printing.
        if (!response.ok) throw new Error(`Localized printing search failed: HTTP ${response.status}`);
        const payload = await response.json();
        const card = (payload.data || []).find(card => isStandardPrinting(card) && imageUrlFromScryfallCard(card));
        if (card) {
          rememberPrinting(card);
          return card;
        }
        url = payload.has_more ? payload.next_page : null;
      }
      return null;
    })().catch(error => { localizedImageRequests.delete(key); throw error; });
    localizedImageRequests.set(key, request);
  }
  return imageUrlFromScryfallCard(await localizedImageRequests.get(key), version);
}

export async function fetchScryfallLocalizedCardTranslation(cardName, locale) {
  const query = String(cardName || "").trim();
  const targetLang = String(locale || "").trim().toLowerCase();
  if (!query || !targetLang || targetLang === "en" || isHiddenCardName(query)) return null;

  const cacheKey = `${targetLang}:${cardJsonCacheKey(query)}`;
  if (localizedCardTranslationCache.has(cacheKey)) {
    return localizedCardTranslationCache.get(cacheKey);
  }

  const request = (async () => {
    const englishCard = await fetchScryfallCardJson(query).catch(() => null);
    const oracleId = String(englishCard?.oracle_id || "").trim();
    if (!oracleId) return null;

    const params = new URLSearchParams({
      q: `lang:${targetLang} oracleid:${oracleId}`,
      unique: "prints",
      order: "released",
      dir: "desc",
    });
    const response = await fetchScryfallApiJson(`https://api.scryfall.com/cards/search?${params.toString()}`);
    if (!response.ok) return null;
    const payload = await response.json();
    // Scryfall marks not-yet-localized printings as lang:<locale> with a
    // localized printed_name but printed_text still in English — often with
    // wording that drifted from the current oracle text, so compare by word
    // overlap rather than equality. Treat such text as absent so a properly
    // translated older printing wins instead.
    const englishTokens = wordTokens(firstFaceValue(englishCard, "oracle_text"));
    const candidates = (payload?.data || [])
      .map((card) => localizedCardPayload(card, targetLang))
      // Basic lands carry their large mana symbol as a bare letter ("B"): text
      // without a single word is not a translation either.
      .map((card) => (
        card && card.oracleText && (wordTokens(card.oracleText).size === 0 || looksUntranslated(englishTokens, card.oracleText))
          ? { ...card, oracleText: "" }
          : card
      ))
      .filter((card) => card && (card.oracleText || card.name || card.typeLine));
    // Reminder text only exists on printings that physically carried it. Prefer
    // the newest printing whose printed_text keeps at least as many parenthetical
    // (reminder) groups as the current English oracle text, then the newest with
    // any printed_text, then the newest with just a localized name/type line.
    const englishParens = parenGroupCount(firstFaceValue(englishCard, "oracle_text"));
    const translated = candidates.find((card) => card.oracleText && parenGroupCount(card.oracleText) >= englishParens)
      || candidates.find((card) => card.oracleText)
      || candidates[0];
    if (!translated) return null;
    // Not every printing records printed_name/printed_type_line; borrow them
    // from the newest sibling printing that does.
    for (const key of ["name", "typeLine"]) {
      if (!translated[key]) translated[key] = candidates.find((card) => card[key])?.[key] || "";
    }
    return translated;
  })()
    .catch((error) => {
      localizedCardTranslationCache.delete(cacheKey);
      throw error;
    });

  localizedCardTranslationCache.set(cacheKey, request);
  return request;
}

// Local printings are keyed by the actual image UUID, never by a card's name.
// Development without generated assets and unlisted reprints retain live lookup.
const printingFiles = new Map();
function localPrintingFile(name) {
  if (typeof __CARD_PRINTINGS__ !== 'string') return Promise.resolve(null);
  if (printingFiles.has(name)) return printingFiles.get(name);
  const url = resolveAssetUrl(`card-glint/printings/${name}.json?v=${__CARD_PRINTINGS__}`);
  const request = fetch(url, {cache:'force-cache'}).then(response => {
    if (!response.ok) throw Error('Local printing catalog unavailable');
    return response.json();
  }).catch(() => { printingFiles.delete(name); return null; });
  printingFiles.set(name,request);
  if (printingFiles.size > 128) printingFiles.delete(printingFiles.keys().next().value);
  return request;
}

// A name, language or preferred-printing search already returns the full
// printing. Share it with flavor and frame preparation, including in-flight work.
const printingSources = new Map();
function cachePrintingSource(id,request) {
  printingSources.set(id,request);
  if (printingSources.size > 256) printingSources.delete(printingSources.keys().next().value);
}
function rememberPrinting(card) {
  if (card?.id) cachePrintingSource(card.id,Promise.resolve(card));
}
function readPrinting(id) {
  if (printingSources.has(id)) return printingSources.get(id);
  const request = localPrintingFile(id.slice(0,3)).then(async shard => {
    if (shard?.[id]) return {...shard[id],id};
    const response = await fetchScryfallApiJson(`https://api.scryfall.com/cards/${id}`);
    if (!response.ok) throw Error('Printing metadata unavailable');
    return response.json();
  }).catch(error => { printingSources.delete(id); throw error; });
  cachePrintingSource(id,request);
  return request;
}

// Set icons (SVG) for the MSE set symbol. Promo and token sets carry their
// parent set's icon, so resolve through the set object rather than its code.
const setIconRequests = new Map(), resolvedSetIcons = new Map();
export function resolveScryfallSetIcon(setCode) {
  const code = String(setCode || '').trim().toLowerCase();
  if (!/^[a-z0-9]{2,6}$/.test(code)) return Promise.resolve(null);
  if (!setIconRequests.has(code)) {
    setIconRequests.set(code, localPrintingFile('sets').then(async icons => {
        if (icons?.[code]) return icons[code];
        const response = await fetchScryfallApiJson(`https://api.scryfall.com/sets/${code}`);
        const set = response.ok ? await response.json() : null;
        return set?.icon_svg_uri?.startsWith('https://') ? set.icon_svg_uri : null;
      })
      .then(url => { resolvedSetIcons.set(code, url); return url; })
      .catch(() => { setIconRequests.delete(code); return null; }));
  }
  return setIconRequests.get(code);
}
// Already resolved icons, read synchronously so a frame's first render
// request is complete. undefined: not resolved yet; null: no icon.
export function peekScryfallSetIcon(setCode) {
  return resolvedSetIcons.get(String(setCode || '').trim().toLowerCase());
}

// Typography follows the displayed printing, including retro reprints.
const printingMetadataRequests = new Map(), resolvedPrintingMetadata = new Map();
const printingId = imageUrl => String(imageUrl || '').match(/^https:\/\/cards\.scryfall\.io\/[^?#]+\/([0-9a-f-]{36})\.[a-z]+(?:\?.*)?$/i)?.[1];
export function resolveScryfallPrintingMetadata(imageUrl) {
  const id = printingId(imageUrl);
  if (!id) return Promise.resolve(null);
  if (printingMetadataRequests.has(id)) return printingMetadataRequests.get(id).then(printing => printingForImageFace(printing, imageUrl));
  const request = readPrinting(id).then(async printing => {
      const icon = await resolveScryfallSetSymbol(printing);
      const symbolCode = icon?.match(/\/sets\/([a-z0-9_-]+)\.svg(?:[?#]|$)/i)?.[1];
      if (icon) printing = {...printing, printingSymbol:{set:printing.set, code:symbolCode, url:icon}};
      resolvedPrintingMetadata.set(id, printing);
      if (resolvedPrintingMetadata.size > 256) resolvedPrintingMetadata.delete(resolvedPrintingMetadata.keys().next().value);
      return printing;
    }).catch(() => { printingMetadataRequests.delete(id); return null; });
  printingMetadataRequests.set(id, request);
  if (printingMetadataRequests.size > 96) printingMetadataRequests.delete(printingMetadataRequests.keys().next().value);
  return request.then(printing => printingForImageFace(printing, imageUrl));
}
// Already fetched metadata, read synchronously (undefined when not fetched).
export function peekScryfallPrintingMetadata(imageUrl) {
  const id = printingId(imageUrl);
  return !id ? null : resolvedPrintingMetadata.has(id) ? printingForImageFace(resolvedPrintingMetadata.get(id), imageUrl) : undefined;
}


// Keep the same printing and face when retrying a localized frame in English.
export async function resolveScryfallEnglishPrinting(imageUrl, printing) {
  if (!printing?.lang || printing.lang === 'en' || !printing.set || !printing.collector_number) return null;
  const response = await fetchScryfallApiJson(`https://api.scryfall.com/cards/${encodeURIComponent(printing.set)}/${encodeURIComponent(printing.collector_number)}/en`);
  if (!response.ok) return null;
  const english = await response.json();
  if (english.lang !== 'en') return null;
  const face = english.card_faces?.[/\/back\//.test(imageUrl) ? 1 : 0];
  return face?.image_uris ? {...english, ...face} : english;
}

export function resolveScryfallSetSymbol(printing) {
  const embedded = printing?.set === 'plst' ? printing.collector_number?.match(/^([a-z0-9]+)-/i)?.[1] : null;
  const code = String(embedded || printing?.set || '').toLowerCase();
  return resolveScryfallSetIcon(code);
}

const localizedFlavorRequests = new Map();
export function resolveScryfallLocalizedFlavorText(imageUrl, locale) {
  if (!imageUrl || !locale || locale === 'en') return resolveScryfallFlavorText(imageUrl);
  const key = `${imageUrl}|${locale}`;
  if (localizedFlavorRequests.has(key)) return localizedFlavorRequests.get(key);
  const request = (async () => {
    const source = await resolveScryfallPrintingMetadata(imageUrl);
    if (!source?.set || !source?.collector_number) return '';
    const url = `https://api.scryfall.com/cards/${encodeURIComponent(source.set)}/${encodeURIComponent(source.collector_number)}/${encodeURIComponent(locale)}`;
    const response = await fetchScryfallApiJson(url);
    if (!response.ok) { if(response.status === 404)return ''; throw new Error('Localized flavor unavailable'); }
    return localizedPrintingFlavor(source, await response.json(), locale);
  })().catch(error => { localizedFlavorRequests.delete(key); throw error; });
  localizedFlavorRequests.set(key, request);
  if (localizedFlavorRequests.size > 96) localizedFlavorRequests.delete(localizedFlavorRequests.keys().next().value);
  return request;
}

// The local source block supplies characteristics omitted by its image metadata.
export async function fetchCardFaceSource(cardName) {
  const local = await fetchLocalCardPayload(cardName).catch(() => null);
  const card = localCardBuildSource(local) || await fetchScryfallCardJson(cardName);
  return card;
}

export async function fetchCardBuildDraft(cardName) {
  // Rules come from the engine, independently of image/printing requests and
  // their shared caches. A missing baked source must not wait on Scryfall.
  const embedded = await readEmbeddedCardSource(cardRouteKey(cardName));
  const payload = embedded === undefined ? await fetchLocalCardPayload(cardName) : embedded;
  const source = localCardBuildSource(payload);
  if (!source) throw new Error(`No local card source for "${cardName}"`);
  return cardBuildDraft(source);
}
