// Opt-in records of finished local games, for measuring and training the
// duel AI against people.
//
// A record is the engine journal from the match's `startMatch` onwards (decks,
// seed and every dispatched command, each with the fingerprint of the state it
// produced; see engine-journal.js), plus who controlled each seat and how the
// game ended. Replaying it through a fresh engine reconstructs every decision
// with its exact legal menu, so human answers can be scored and learned from
// in the engine's own action space. The fingerprints detect divergence.
//
// Nothing is recorded unless the person opts in. Records stay in this
// browser (IndexedDB) and can be exported as JSON lines. They are uploaded
// only when the build defines VITE_GAME_RECORD_ENDPOINT, and then only for
// someone who opted in. Multiplayer matches are never recorded: their journal
// is redacted (other people's hidden cards), and the other players did not
// consent. Puzzles and sandbox edits are excluded because their boards did
// not come from a legal game.

import { getJournal } from "./engine-journal.js";
import { readPlayPreference, writePlayPreference, playPreferenceStorage } from "./play-preferences.js";

export const GAME_RECORD_SCHEMA = "ironsmith-game-record-v1";
const CONSENT_KEY = "ironsmith.shareGameRecords";
const DB_NAME = "ironsmith-game-records";
const STORE = "records";
const MAX_RECORDS = 500;

// Calls that are part of ordinary play after a match starts.
const PLAY_METHODS = /^(dispatch\w*|cancel\w*|setPerspective|setSemanticThreshold|enableDuelAi|disableDuelAi|\w*RuntimeSavepoint|\w*PriorityAnalysis\w*|\w*PaymentAnalysis\w*)$/;
// Calls that edit the board outside the rules.
const SANDBOX_METHODS = /(Card|Puzzle|Zone|Life|Counter)|^(reset\w*|load\w*|startMatch)$/;

const listeners = new Set();

export function readGameRecordConsent(storage = playPreferenceStorage()) {
  return readPlayPreference(CONSENT_KEY, storage) === true;
}

export function storeGameRecordConsent(value, storage = playPreferenceStorage()) {
  writePlayPreference(CONSENT_KEY, value === true, storage);
  for (const listener of listeners) listener();
}

export function subscribeGameRecordConsent(listener) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/**
 * Build a record from a journal, or explain why this game cannot be one.
 * `seats` maps each seat index to "human", "ai:<difficulty>" or "auto-pass".
 */
export function buildGameRecord(journal, { seats, gameOver, perspective = null, build = null }) {
  if (!journal || journal.policy !== "full") return { skip: "journal is redacted" };
  if (journal.overflowed) return { skip: "journal overflowed" };
  const entries = journal.entries || [];
  let start = -1;
  for (let i = entries.length - 1; i >= 0; i--) {
    if (entries[i].method === "startMatch") { start = i; break; }
  }
  if (start < 0) return { skip: "not a match" };
  const played = entries.slice(start);
  if (played.some(entry => entry.argsOmitted || entry.error)) return { skip: "incomplete journal" };
  const later = played.slice(1);
  if (later.some(entry => SANDBOX_METHODS.test(entry.method) && !PLAY_METHODS.test(entry.method))) {
    return { skip: "board edited during play" };
  }
  if (!Object.values(seats || {}).includes("human")) return { skip: "no human seat" };
  const unvetted = [...new Set(later.map(entry => entry.method).filter(m => !PLAY_METHODS.test(m)))];
  return {
    record: {
      schema: GAME_RECORD_SCHEMA,
      journalVersion: journal.version ?? null,
      recordedAt: new Date().toISOString(),
      build,
      seats,
      perspective,
      result: gameOver ?? null,
      unvettedMethods: unvetted,
      workerInit: journal.workerInit ?? null,
      cardRoutes: journal.cardRoutes ?? null,
      entries: played.map(({ seq, method, runtimeBranch, args, after }) => ({ seq, method, runtimeBranch, args, after })),
    },
  };
}

function openDb() {
  return new Promise((resolve, reject) => {
    if (typeof indexedDB === "undefined") { reject(new Error("IndexedDB unavailable")); return; }
    const request = indexedDB.open(DB_NAME, 1);
    request.onupgradeneeded = () => request.result.createObjectStore(STORE, { autoIncrement: true });
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

async function withStore(mode, body) {
  const db = await openDb();
  try {
    return await new Promise((resolve, reject) => {
      const tx = db.transaction(STORE, mode);
      const result = body(tx.objectStore(STORE));
      tx.oncomplete = () => resolve(result?.result ?? result);
      tx.onerror = () => reject(tx.error);
    });
  } finally {
    db.close();
  }
}

export async function saveGameRecord(record) {
  await withStore("readwrite", store => store.add(record));
  const keys = await withStore("readonly", store => store.getAllKeys());
  const excess = (keys?.length || 0) - MAX_RECORDS;
  if (excess > 0) await withStore("readwrite", store => { for (const key of keys.slice(0, excess)) store.delete(key); });
}

export async function listGameRecords() {
  return (await withStore("readonly", store => store.getAll())) || [];
}

export async function clearGameRecords() {
  await withStore("readwrite", store => store.clear());
}

/** All saved records as JSON lines, for a manual download. */
export async function exportGameRecords() {
  return (await listGameRecords()).map(record => JSON.stringify(record)).join("\n");
}

export function gameRecordEndpoint() {
  try { return import.meta.env?.VITE_GAME_RECORD_ENDPOINT || null; } catch { return null; }
}

let lastRecorded = null;

/**
 * Called when a local game ends. Never throws into the game path.
 * Returns the outcome for tests and diagnostics.
 */
export async function recordFinishedGame({ seats, gameOver, perspective, build = null, journal = getJournal(), storage = playPreferenceStorage(), endpoint = gameRecordEndpoint(), fetchImpl = globalThis.fetch }) {
  try {
    if (!readGameRecordConsent(storage)) return { skip: "no consent" };
    const { record, skip } = buildGameRecord(journal, { seats, gameOver, perspective, build });
    if (!record) return { skip };
    const key = `${record.entries[0]?.seq}:${record.entries.length}`;
    if (key === lastRecorded) return { skip: "already recorded" };
    lastRecorded = key;
    await saveGameRecord(record);
    if (endpoint && typeof fetchImpl === "function") {
      await fetchImpl(endpoint, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(record),
      }).catch(() => null);
      return { saved: true, uploaded: true };
    }
    return { saved: true, uploaded: false };
  } catch (error) {
    return { skip: `error: ${error?.message || error}` };
  }
}
