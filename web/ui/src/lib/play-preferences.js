export function playPreferenceStorage() {
  try { return typeof window === 'undefined' ? null : window.localStorage; }
  catch { return null; }
}

export function readPlayPreference(key, storage = playPreferenceStorage()) {
  try { return JSON.parse(storage?.getItem(key) ?? 'null'); }
  catch { return null; }
}

export function writePlayPreference(key, value, storage = playPreferenceStorage()) {
  try { storage?.setItem(key, JSON.stringify(value)); }
  catch { /* Keep controls usable when browser storage is unavailable. */ }
}

const GOLDFISH_SEATS_KEY = 'ironsmith.goldfishSeats';
export function readGoldfishSeats(storage = playPreferenceStorage()) {
  const saved = readPlayPreference(GOLDFISH_SEATS_KEY, storage);
  return new Set(Array.isArray(saved) && saved.every(seat => Number.isInteger(seat) && seat >= 0)
    ? saved : [1]);
}

export function storeGoldfishSeats(seats, storage = playPreferenceStorage()) {
  writePlayPreference(GOLDFISH_SEATS_KEY, [...seats], storage);
}

// Local AI engines a seat can hand control to. The value is the engine's
// difficulty name for `enableDuelAi`.
export const SEAT_AI_OPTIONS = Object.freeze([
  { value: 'basilisk', label: 'Basilisk' },
  { value: 'guide-long', label: 'IronSmith' },
  { value: 'ace', label: 'IronSmith Ace' },
  { value: 'forge', label: 'Forge' },
]);
export const DEFAULT_DUEL_AI = SEAT_AI_OPTIONS[0].value;
const SEAT_AI_KEY = 'ironsmith.seatAi';
export function readSeatAi(storage = playPreferenceStorage()) {
  const saved = readPlayPreference(SEAT_AI_KEY, storage);
  return SEAT_AI_OPTIONS.some(option => option.value === saved) ? saved : DEFAULT_DUEL_AI;
}
export function storeSeatAi(value, storage = playPreferenceStorage()) {
  writePlayPreference(SEAT_AI_KEY, value, storage);
}

// A new local two-player game gives the opponent seat to the AI.
// Choosing another mode for that seat turns it off.
const AI_SEAT_KEY = 'ironsmith.aiSeat';
export function readAiSeat(storage = playPreferenceStorage()) {
  const saved = readPlayPreference(AI_SEAT_KEY, storage);
  if (saved === false) return null;
  return Number.isInteger(saved) && saved >= 0 ? saved : 1;
}
export function storeAiSeat(seat, storage = playPreferenceStorage()) {
  writePlayPreference(AI_SEAT_KEY, Number.isInteger(seat) && seat >= 0 ? seat : false, storage);
}
