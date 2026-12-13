import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { sounds } from '../src/lib/audio/library.js';
import { RATE } from '../src/lib/audio/foley.js';
import { render } from './render-sound.mjs';

const hashes = new Set();
let duration = 0;
for (const sound of sounds) {
  const [left, right] = render(sound);
  const name = sound.bank + '/' + sound.media;
  const hash = createHash('sha256').update(left).update(right).digest('hex');
  assert(!hashes.has(hash), 'Duplicate ' + name);
  hashes.add(hash);
  assert.equal(left.length, right.length);
  assert(left.some((v, i) => v !== right[i]), 'Mono ' + name);
  for (const channel of [left, right]) {
    let peak = 0;
    for (const value of channel) peak = Math.max(peak, Math.abs(value));
    assert(peak > .01 && peak < .99, 'Invalid peak ' + name);
    assert(Math.abs(channel[0]) === 0 && Math.abs(channel.at(-1)) === 0, 'Unfinished envelope ' + name);
  }
  duration += left.length / RATE;
}
console.log(hashes.size, 'distinct stereo renders,', duration.toFixed(2), 'seconds');
