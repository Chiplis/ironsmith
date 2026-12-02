import { normalizeDraftForApi } from "./custom-card-draft.js";
import { prepareCustomCard, mergeMechanics, installCustomMechanics, uninstallCustomMechanic, validateMechanic, probeMechanic } from "./custom-mechanics.js";
import { installCustomTokens, uninstallCustomToken, validateToken, tokenKey } from "./custom-tokens.js";
import { cardSearchKey } from "./card-search.js";
import { requestPersistentStorage } from "./persistent-storage.js";
export const CUSTOM_CARD_LIBRARY_CHANGED = "custom-card-library-changed";
export const CUSTOM_MECHANICS_CHANGED = "custom-mechanics-changed";
export const CUSTOM_TOKENS_CHANGED = "custom-tokens-changed";
let connection;
const normalize = value => String(value || "").trim().toLowerCase();

function database() {
  if (!connection) {
    connection = new Promise((resolve, reject) => {
      if (!globalThis.indexedDB) return reject(new Error("IndexedDB is unavailable in this browser"));
      const request = indexedDB.open("ironsmith-custom-cards-v1", 3);
      request.onupgradeneeded = () => {
        if (!request.result.objectStoreNames.contains("cards")) request.result.createObjectStore("cards", { keyPath: "id" });
        if (!request.result.objectStoreNames.contains("mechanics")) request.result.createObjectStore("mechanics", { keyPath: "keyword" });
        if (!request.result.objectStoreNames.contains("tokens")) request.result.createObjectStore("tokens", { keyPath: "key" });
      };
      request.onerror = () => reject(request.error);
      request.onblocked = () => reject(new Error("Close other Ironsmith tabs to open your card library"));
      request.onsuccess = () => {
        const db = request.result;
        db.onversionchange = () => { db.close(); connection = null; };
        db.onclose = () => { connection = null; };
        resolve(db);
      };
    }).catch(error => { connection = null; throw error; });
  }
  return connection;
}

async function transaction(mode, operation) {
  const db = await database();
  return new Promise((resolve, reject) => {
    const tx = db.transaction("cards", mode);
    const request = operation(tx.objectStore("cards"));
    tx.oncomplete = () => resolve(request.result);
    tx.onerror = tx.onabort = () => reject(tx.error || new Error("Could not access saved custom cards"));
  });
}

export function savedCardRecord(draft) {
  const name = draft?.faces?.[0]?.name?.trim();
  if (!name) throw new Error("Give your card a name before saving");
  // Saving an edited version of the same named card replaces its prior version.
  return { id: `saved:${normalize(name)}`, draft: structuredClone(draft), savedAt: Date.now() };
}

export async function listCustomMechanics() {
  const db = await database();
  return new Promise((resolve, reject) => {
    const tx = db.transaction("mechanics", "readonly");
    const request = tx.objectStore("mechanics").getAll();
    tx.oncomplete = () => { installCustomMechanics(request.result); resolve(request.result); };
    tx.onerror = tx.onabort = () => reject(tx.error || new Error("Could not load custom mechanics"));
  });
}

export async function reserveCustomMechanics(definitions) {
  if (!definitions.length) return;
  const db = await database();
  // One read/write transaction serializes competing tabs. No partial reservation
  // is committed when any of the definitions conflict.
  const stored = await new Promise((resolve, reject) => {
    const tx = db.transaction("mechanics", "readwrite"), store = tx.objectStore("mechanics");
    let merged, failure;
    const request = store.getAll();
    request.onsuccess = () => {
      try {
        merged = mergeMechanics(request.result, definitions);
        for (const definition of merged) store.put(definition);
      } catch (error) { failure = error; tx.abort(); }
    };
    tx.oncomplete = () => resolve(merged);
    tx.onerror = tx.onabort = () => reject(failure || tx.error || new Error("Could not reserve custom mechanics"));
  });
  installCustomMechanics(stored);
  void requestPersistentStorage();
  globalThis.dispatchEvent?.(new Event(CUSTOM_MECHANICS_CHANGED));
}

// Defined directly in the Mechanics tab rather than discovered on a card.
export async function saveCustomMechanic(definition, { compile } = {}) {
  const def = validateMechanic({ sourceCard: "the Mechanics tab", ...definition });
  const stored = await listCustomMechanics();
  const existing = stored.find(mechanic => mechanic.keyword === def.keyword);
  if (existing) throw new Error(`"${def.keyword}" is already saved (from ${existing.sourceCard}). Delete it first to redefine it.`);
  if (compile) {
    try { await probeMechanic(def, compile); }
    catch (failure) { throw new Error(`The reminder text does not compile: ${failure?.message || failure}`); }
  }
  await reserveCustomMechanics([def]);
  return def;
}

// Saved cards keep their own copy of each definition they use, so deleting a
// mechanic never changes an existing card; it only frees the name.
export async function deleteCustomMechanic(keyword) {
  const db = await database();
  await new Promise((resolve, reject) => {
    const tx = db.transaction("mechanics", "readwrite");
    tx.objectStore("mechanics").delete(keyword);
    tx.oncomplete = resolve;
    tx.onerror = tx.onabort = () => reject(tx.error || new Error("Could not delete the custom mechanic"));
  });
  uninstallCustomMechanic(keyword);
  globalThis.dispatchEvent?.(new Event(CUSTOM_MECHANICS_CHANGED));
}

export async function listCustomTokens() {
  const db = await database();
  return new Promise((resolve, reject) => {
    const tx = db.transaction("tokens", "readonly");
    const request = tx.objectStore("tokens").getAll();
    tx.oncomplete = () => { installCustomTokens(request.result); resolve(request.result); };
    tx.onerror = tx.onabort = () => reject(tx.error || new Error("Could not load custom tokens"));
  });
}

// A token draft from the Card tab, compiled as a token before it is saved.
// Saving the same name updates the token; cards that create it pick up the
// new version the next time they compile here.
export async function saveCustomToken(draft, { compile } = {}) {
  if (typeof compile !== "function") throw new Error("Saving a custom token requires compiler validation.");
  if (!draft?.token || draft.faces?.length !== 1) throw new Error("A custom token is a single-face card marked as a token.");
  await database();
  const prepared = await prepareCustomDraftForCreation(draft, compile);
  const token = validateToken({ face: prepared.draft.faces[0], input: prepared.input.faces[0], customSubtypes: prepared.input.customSubtypes });
  const db = await database();
  await new Promise((resolve, reject) => {
    const tx = db.transaction("tokens", "readwrite");
    tx.objectStore("tokens").put(token);
    tx.oncomplete = resolve;
    tx.onerror = tx.onabort = () => reject(tx.error || new Error("Could not save the custom token"));
  });
  installCustomTokens([token]);
  void requestPersistentStorage();
  globalThis.dispatchEvent?.(new Event(CUSTOM_TOKENS_CHANGED));
  return token;
}

// Cards keep their own copy of each token they create, so deleting a token
// never breaks an existing card; it only frees the name.
export const listCustomTokenRecords = async () => {
  const db = await database();
  return new Promise((resolve, reject) => {
    const tx = db.transaction("tokens", "readonly");
    const request = tx.objectStore("tokens").getAll();
    tx.oncomplete = () => resolve(request.result);
    tx.onerror = tx.onabort = () => reject(tx.error || new Error("Could not load custom tokens"));
  });
};

// Backup restore: add validated cards and tokens that are missing here. A card
// saved in both places keeps the newer save; an existing token is never replaced.
export async function restoreCustomRecords({ cards = [], tokens = [] }) {
  const db = await database();
  const counts = await new Promise((resolve, reject) => {
    const tx = db.transaction(["cards", "tokens"], "readwrite");
    const result = { cards: 0, tokens: 0, skipped: 0 };
    for (const card of cards) {
      const store = tx.objectStore("cards"), existing = store.get(card.id);
      existing.onsuccess = () => {
        if (existing.result && Number(existing.result.savedAt || 0) >= Number(card.savedAt || 0)) { result.skipped++; return; }
        store.put(card); result.cards++;
      };
    }
    for (const token of tokens) {
      const store = tx.objectStore("tokens"), existing = store.get(token.key);
      existing.onsuccess = () => {
        if (existing.result) { result.skipped++; return; }
        store.put(token); result.tokens++;
      };
    }
    tx.oncomplete = () => resolve(result);
    tx.onerror = tx.onabort = () => reject(tx.error || new Error("Could not restore custom cards"));
  });
  if (counts.tokens) { installCustomTokens(tokens); globalThis.dispatchEvent?.(new Event(CUSTOM_TOKENS_CHANGED)); }
  if (counts.cards) globalThis.dispatchEvent?.(new Event(CUSTOM_CARD_LIBRARY_CHANGED));
  if (counts.cards || counts.tokens) void requestPersistentStorage();
  return counts;
}

export async function deleteCustomToken(name) {
  const db = await database();
  await new Promise((resolve, reject) => {
    const tx = db.transaction("tokens", "readwrite");
    tx.objectStore("tokens").delete(tokenKey(name));
    tx.oncomplete = resolve;
    tx.onerror = tx.onabort = () => reject(tx.error || new Error("Could not delete the custom token"));
  });
  uninstallCustomToken(name);
  globalThis.dispatchEvent?.(new Event(CUSTOM_TOKENS_CHANGED));
}

export async function previewCustomDraft(draft, compile) {
  const scoped = draft.customMechanicsScope === 'card';
  const prepared = await prepareCustomCard(draft, compile, {
    known: scoped ? [] : await listCustomMechanics().catch(() => []), knownTokens: await listCustomTokens().catch(() => []),
  });
  if (!scoped) installCustomMechanics(prepared.draft.customMechanics);
  prepared.preview.customMechanics = prepared.draft.customMechanics;
  for (const face of prepared.preview.faces || []) face.customMechanics = prepared.draft.customMechanics;
  return prepared;
}

export async function prepareCustomDraftForCreation(draft, compile) {
  const scoped = draft.customMechanicsScope === 'card';
  const normalized = scoped ? normalizeDraftForApi(draft) : null;
  const input = normalized ? {...draft, ...normalized, faces:draft.faces.map((face,index)=>({...face,...normalized.faces[index]}))} : draft;
  const prepared = await prepareCustomCard(input, compile, {
    known: scoped ? [] : await listCustomMechanics().catch(() => []), ...(scoped ? {} : {reserve: reserveCustomMechanics}),
    knownTokens: await listCustomTokens().catch(() => []),
  });
  if (!scoped) installCustomMechanics(prepared.draft.customMechanics);
  prepared.preview.customMechanics = prepared.draft.customMechanics;
  for (const face of prepared.preview.faces || []) face.customMechanics = prepared.draft.customMechanics;
  return prepared;
}

export async function saveCustomCard(draft, { compile } = {}) {
  if (typeof compile !== "function") throw new Error("Saving a custom card requires compiler validation.");
  savedCardRecord(draft); // Validate the name before reserving any definitions.
  await database(); // A save must never succeed without durable storage.
  const prepared = await prepareCustomDraftForCreation(draft, compile);
  const card = savedCardRecord(prepared.draft);
  await transaction("readwrite", store => store.put(card));
  void requestPersistentStorage();
  globalThis.dispatchEvent?.(new Event(CUSTOM_CARD_LIBRARY_CHANGED));
  return card;
}

export const listSavedCustomCards = async () => {
  await listCustomMechanics();
  return transaction("readonly", store => store.getAll());
};

export function customCardOptions(cards, query, limit = 5) {
  const needle = cardSearchKey(query);
  return cards.filter(card => card.draft.faces.some(face => cardSearchKey(face.name).includes(needle)))
    .sort((a, b) => {
      const exact = card => card.draft.faces.some(face => cardSearchKey(face.name) === needle);
      return Number(exact(b)) - Number(exact(a));
    }).slice(0, limit).map(card => ({
      name: card.draft.faces.map(face => face.name).join(" // "),
      card,
    }));
}
