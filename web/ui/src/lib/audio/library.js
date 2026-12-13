// Only coarse descriptor bins and event routing data. Audio is rendered locally.
import rows from './events.generated.json' with { type: 'json' };

function eventId(name) {
  let hash = 2166136261;
  for (const ch of name) hash = Math.imul(hash, 16777619) ^ ch.charCodeAt(0);
  return String(hash >>> 0);
}

const compact = name => name.toLowerCase().replace(/^sfx_/, '').replace(/[^a-z0-9]/g, '');
const byEvent = new Map();
const byTitle = new Map();
const titles = new Map();
export const sounds = rows.map(([bank, media, events, length, brightness, rise], index) => {
  const sound = { bank, media, events, length, brightness, rise, index };
  for (const event of events) {
    const id = /^\d+$/.test(event) ? event : eventId(event);
    if (!byEvent.has(id)) byEvent.set(id, []);
    byEvent.get(id).push(sound);
    if (id !== event) {
      byTitle.set(compact(event), id);
      titles.set(id, event);
    }
  }
  return sound;
});

export function variants(event) {
  const key = String(event);
  return byEvent.get(key) || byEvent.get(byTitle.get(compact(key)));
}

// Never match a fragment of a card name. A subtype or generic event is safer
// than accidentally using a different card's signature.
export function chooseSound(candidates, previous, random = Math.random) {
  for (const event of candidates) {
    const pool = variants(event);
    if (!pool) continue;
    const last = previous.get(pool);
    const skip = pool.length > 1 && last != null;
    let i = Math.floor(random() * (pool.length - Number(skip)));
    if (skip && i >= last) i++;
    previous.set(pool, i);
    const id = byTitle.get(compact(String(event))) ?? String(event);
    return { sound: pool[i], event: titles.get(id) ?? id };
  }
  return null;
}

export function searchSounds(query) {
  const terms = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!terms.length) return sounds;
  return sounds.filter(sound => {
    const keys = [sound.bank.toLowerCase(), String(sound.media), ...sound.events];
    return terms.every(term => byEvent.get(term)?.includes(sound)
      || keys.some(key => key.includes(term)));
  });
}

// A clip may be routed to both tap and untap. Preview the requested gesture.
export function previewEvent(sound, query) {
  const terms = query.toLowerCase().split(/\s+/).filter(Boolean);
  const title = titles.get(query.trim());
  if (title && sound.events.includes(title)) return title;
  return sound.events.find(e => terms.every(term => e.split('_').includes(term)))
    || sound.events.find(e => terms.every(term => e.includes(term))) || sound.events[0];
}
