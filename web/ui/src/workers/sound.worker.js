import { chooseSound, sounds } from '../lib/audio/library.js';
import { readBank, RATE } from '../lib/audio/foley.js';
import { TRIGGER_TAKES } from '../lib/audio/spell-sounds.js';
import { renderSound } from '../lib/audio/instruments.js';

const last = new Map();
const cache = new Map();
const budget = 12 * 1024 * 1024;
let used = 0;
let triggerTake = 0;
let bank;

async function load() {
  const response = await fetch(new URL('../lib/audio/foley.bin', import.meta.url));
  if (!response.ok) throw new Error('Unable to read foley samples');
  return readBank(await response.arrayBuffer());
}

// The table may mount before browser audio activation. Only load local
// samples here. A failed request can be retried on a later gesture.
function prepare() {
  bank ??= load().catch(error => {
    bank = null;
    console.warn('Sound bank unavailable', error);
    return null;
  });
  return bank;
}
prepare();

self.onmessage = async ({ data }) => {
  const { index, candidates, generation, requested, preview, motion } = data;
  const samples = await prepare();
  if (!samples) return;
  const selected = index == null ? chooseSound(candidates, last) : { sound: sounds[index], event: data.event };
  if (!selected?.sound) return;
  const { sound, event } = selected;
  // The generic trigger has just one catalog entry. Rotate three sympathetic
  // string voicings in play so successive triggers don't repeat one note.
  const varyTrigger = event === 'sfx_flash_effect' && index == null;
  const take = varyTrigger ? triggerTake : 0;
  if (varyTrigger) triggerTake = (triggerTake + 1) % TRIGGER_TAKES;
  const key = sound.index + ':' + (event || '') + ':' + take;
  let channels = cache.get(key);
  if (channels) {
    cache.delete(key);
  } else {
    channels = renderSound(samples, sound, event, take);
    used += channels[0].byteLength * 2;
    while (used > budget && cache.size) {
      const oldest = cache.keys().next().value;
      used -= cache.get(oldest)[0].byteLength * 2;
      cache.delete(oldest);
    }
  }
  cache.set(key, channels);
  const output = channels.map(channel => channel.slice());
  self.postMessage({ generation, requested, preview, motion, startAt: data.startAt, rate: RATE, channels: output },
    output.map(channel => channel.buffer));
};
