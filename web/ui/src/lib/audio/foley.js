// Render off the UI thread. Times in the scores are milliseconds to the
// audible accent, so a different take needn't change the gesture's timing.
export const RATE = 24000;
const frames = ms => Math.round(ms * RATE / 1000);

export function readBank(bytes) {
  const size = new DataView(bytes).getUint32(0, true);
  const manifest = JSON.parse(new TextDecoder().decode(new Uint8Array(bytes, 4, size)));
  const bank = new Map();
  let offset = size + 4;
  for (const [name, [count, peak]] of Object.entries(manifest)) {
    const pcm = new Int16Array(bytes, offset, count);
    const samples = new Float32Array(count);
    for (let i = 0; i < count; i++) samples[i] = pcm[i] / 32768;
    bank.set(name, { samples, peak });
    offset += count * 2;
  }
  if (offset !== bytes.byteLength) throw new Error('Invalid foley bank size');
  return bank;
}

export function mixer(bank, index) {
  let seed = Math.imul(index + 1, 0x9e3779b1);
  function random(lo = 0, hi = 1) {
    seed ^= seed << 13;
    seed ^= seed >>> 17;
    seed ^= seed << 5;
    return lo + (hi - lo) * ((seed >>> 0) / 4294967296);
  }
  const pick = (...values) => values[Math.floor(random() * values.length)];
  const side = pick(-1, 1);
  let left, right, ceiling, send, decay;
  function room(duration, max, wet, tail = 350) {
    left = new Float32Array(frames(duration));
    right = new Float32Array(left.length);
    ceiling = max;
    send = wet;
    decay = tail;
  }

  // Negative rates reverse the sample. The two filters isolate material
  // layers so a thump doesn't compete with the paper edge or cloth.
  function hit(name, ms, gain, rate = 1, pan = 0, { low = 0, high = 11000, spread = 0, center = false } = {}) {
    const { samples, peak } = bank.get(name);
    const speed = Math.abs(rate);
    const anchor = center ? samples.length / 2 : rate < 0 ? samples.length - 1 - peak : peak;
    const start = frames(ms) - Math.round(anchor / speed);
    const length = Math.floor((samples.length - 1) / speed);
    const end = Math.min(left.length, start + length);
    const hp = 1 - Math.exp(-2 * Math.PI * low / RATE);
    const lp = 1 - Math.exp(-2 * Math.PI * high / RATE);
    let bass = 0, body = 0;
    for (let i = Math.max(start, 0); i < end; i++) {
      const t = i - start;
      const pos = rate < 0 ? samples.length - 1 + t * rate : t * rate;
      const j = Math.min(samples.length - 2, Math.floor(pos));
      const v = samples[j] + (samples[j + 1] - samples[j]) * (pos - j);
      bass += hp * (v - bass);
      body += lp * (v - bass - body);
      const offset = side * (pan + spread * (t / length - .5));
      const mono = body * gain;
      left[i] += mono * (1 - offset);
      right[i] += mono * (1 + offset);
    }
  }
  function swell(name, ms, gain, rate, width = .75, pan = 0) {
    hit(name, ms, gain, rate, pan, { center: true, spread: width });
  }

  // Plucked string modes. The pluck position suppresses some harmonics,
  // stiffness stretches the upper partials and the high end dies away first.
  function pluck(ms, hz, gain, life, pan = 0, attack = 4) {
    const start = frames(ms);
    const position = random(.16, .29) * Math.PI;
    const stiffness = random(.00009, .00028);
    const pickTime = frames(attack * random(.8, 1.2));
    for (let n = 1; n <= 10; n++) {
      const frequency = hz * n * Math.sqrt(1 + stiffness * n * n);
      if (frequency > RATE * .4) break;
      const period = frames(life / (1 + .14 * (n - 1)));
      const end = Math.min(left.length, start + 6 * period);
      const step = 2 * Math.PI * frequency / RATE;
      const damping = Math.exp(-1 / period);
      const coeff = 2 * Math.cos(step) * damping;
      const amplitude = gain * Math.sin(position * n) / (Math.sin(position) * n ** 1.32);
      // Damped oscillator recurrence avoids per-sample trig in the worker.
      let prev = 0, current = amplitude * Math.sin(step);
      for (let i = start; i < end; i++) {
        const value = current * Math.min(1, (i - start) / pickTime);
        left[i] += value * (1 - side * pan);
        right[i] += value * (1 + side * pan);
        const next = coeff * current - damping * damping * prev;
        prev = current;
        current = next;
      }
    }
  }

  // A damped resonator under the recorded contact, with a short pitch fall
  // as the surface flexes. Keep the low end centered.
  function body(ms, hz, gain, life, bend = .32) {
    const start = frames(ms);
    const end = Math.min(left.length, start + frames(life * 5));
    let phase = 0;
    const step = 2 * Math.PI * hz / RATE;
    for (let i = start; i < end; i++) {
      const t = (i - start) / (RATE / 1000);
      phase += step * (1 + bend * Math.exp(-t / 19));
      const a = gain * Math.min(1, t / 8) * Math.exp(-t / life);
      const v = a * (Math.sin(phase) + .27 * Math.sin(phase * 1.49) + .09 * Math.sin(phase * 2.9));
      left[i] += v;
      right[i] += v;
    }
  }

  // A zero-phase treble shelf keeps transient detail without delaying the
  // strike. Limit the boost on already bright recordings, then round peaks.
  function balance(brightness) {
    let energy = 0, edge = 0;
    for (let i = 1; i < left.length; i += 3) {
      energy += left[i] ** 2 + right[i] ** 2;
      edge += (left[i] - left[i - 1]) ** 2 + (right[i] - right[i - 1]) ** 2;
    }
    const target = [.016, .25, .52, 1.16, 2.35][brightness];
    const ratio = edge / Math.max(energy, .000001);
    const boost = Math.min(7, Math.max(-.44, Math.sqrt(target / Math.max(ratio, .0001)) - 1));
    // Let a little more air through bright paper and glass. Remove low
    // handling noise instead of only increasing their highest frequencies.
    const cut = [0, .05, .11, .38, .91][brightness];
    let peak = 0;
    for (const channel of [left, right]) {
      let prev = 0, low = 0;
      for (let i = 0; i < channel.length - 1; i++) {
        const x = channel[i];
        low += .37 * (x - low);
        const v = x - cut * low + boost * (x - .5 * (prev + channel[i + 1]));
        prev = x;
        channel[i] = v;
        peak = Math.max(peak, Math.abs(v));
      }
    }
    const drive = (brightness <= 2 ? 1.33 : .82) / Math.max(peak, .001);
    for (const channel of [left, right]) {
      for (let i = 0; i < channel.length; i++) {
        const x = channel[i] * drive;
        channel[i] = x / Math.sqrt(1 + x * x);
      }
    }
  }

  function finish(brightness) {
    if (brightness != null) balance(brightness);
    // Diffuse later reflections with four unequal delay lines and an
    // orthogonal feedback matrix. The direct attack remains intact.
    const a = new Float32Array(397), b = new Float32Array(521);
    const c = new Float32Array(677), d = new Float32Array(809);
    const feedback = .5 * Math.exp(-6.91 * 600 / frames(decay));
    const fade = Math.min(frames(75), left.length / 5);
    let peak = 0, damp = 0;
    for (let i = 0; i < left.length; i++) {
      const ai = i % a.length, bi = i % b.length, ci = i % c.length, di = i % d.length;
      const u = a[ai], v = b[bi], w = c[ci], z = d[di];
      damp += .57 * ((left[i] + right[i]) * .5 - damp);
      a[ai] = damp + feedback * (u + v + w + z);
      b[bi] = .8 * damp + feedback * (u - v + w - z);
      c[ci] = -.55 * damp + feedback * (u + v - w - z);
      d[di] = .32 * damp + feedback * (u - v - w + z);
      const env = Math.min(1, i / 72, (left.length - i - 1) / fade);
      left[i] = (left[i] + send * (u + w)) * env;
      right[i] = (right[i] + send * (v - z)) * env;
      peak = Math.max(peak, Math.abs(left[i]), Math.abs(right[i]));
    }
    const norm = ceiling / Math.max(peak, .0001);
    for (let i = 0; i < left.length; i++) {
      left[i] *= norm;
      right[i] *= norm;
    }
    return [left, right];
  }
  return { random, pick, room, hit, swell, pluck, body, finish };
}
