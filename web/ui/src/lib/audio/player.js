// One mixer per tab. Sound never touches the simulation or its RNG.
const preference = 'ironsmith.effectsVolume';
export const DEFAULT_VOLUME = 0;
let volume = DEFAULT_VOLUME;
try {
  const stored = localStorage.getItem(preference);
  if (stored !== null && Number.isFinite(+stored)) volume = Math.max(0, Math.min(100, +stored));
} catch { /* storage disabled */ }
let previousVolume = volume || 45;

const listeners = new Set();
const active = new Map();
const recent = new Map();
let context, master, worker, generation = 0, preview = 0;
let previewVoice;
export const getVolume = () => volume;
export function subscribeVolume(listener) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function fade(voice) {
  const level = active.get(voice);
  if (!level) return;
  const at = context.currentTime;
  level.gain.setTargetAtTime(0, at, .004);
  voice.stop(at + .022);
  active.delete(voice);
}

function stopAll() {
  generation++;
  for (const voice of active.keys()) fade(voice);
  active.clear();
  recent.clear();
}

export function setVolume(value) {
  volume = Math.round(Math.min(100, Math.max(0, Number(value) || 0)));
  if (volume) previousVolume = volume;
  try { localStorage.setItem(preference, String(volume)); } catch { /* session only */ }
  if (master) master.gain.setTargetAtTime(volume / 100, context.currentTime, .01);
  if (!volume) stopAll();
  else unlockSound();
  listeners.forEach(fn => fn());
}

export function toggleMute() {
  setVolume(volume ? 0 : previousVolume);
}

function mix({ data }) {
  if (data.generation !== generation || !volume || document.hidden || context?.state !== 'running') return;
  if (data.preview ? data.preview !== preview : performance.now() - (data.startAt ?? data.requested) > 400) return;
  const buffer = context.createBuffer(2, data.channels[0].length, data.rate);
  data.channels.forEach((channel, i) => buffer.copyToChannel(channel, i));
  const voice = context.createBufferSource();
  voice.buffer = buffer;
  const level = context.createGain();
  voice.connect(level);
  const pan = data.motion && context.createStereoPanner?.();
  if (data.motion) {
    voice.playbackRate.value = .88 + .26 * data.motion.speed;
    level.gain.value = .28 + .44 * data.motion.speed;
  }
  if (pan) {
    pan.pan.value = data.motion.pan;
    level.connect(pan).connect(master);
  } else level.connect(master);
  if (active.size >= 8) fade(active.keys().next().value);
  active.set(voice, level);
  if (data.preview) previewVoice = voice;
  voice.onended = () => {
    active.delete(voice);
    if (previewVoice === voice) previewVoice = null;
    voice.disconnect();
    level.disconnect();
    pan?.disconnect();
  };
  const delay = data.startAt ? Math.max(0, data.startAt - performance.now()) : 0;
  voice.start(context.currentTime + delay / 1000);
}

function prepareWorker() {
  if (!volume || worker || document.hidden) return;
  try {
    worker = new Worker(new URL('../../workers/sound.worker.js', import.meta.url), { type: 'module' });
    worker.onmessage = mix;
  } catch { /* Worker disabled by the host. */ }
}

// WebKit needs creation and resume directly inside the user gesture.
export function unlockSound() {
  if (!volume || document.hidden || !window.AudioContext) return;
  try {
    if (!context) {
      context = new AudioContext({ latencyHint: 'interactive' });
      master = context.createGain();
      master.gain.value = volume / 100;
      const limiter = context.createDynamicsCompressor();
      limiter.threshold.value = -9;
      limiter.ratio.value = 8;
      master.connect(limiter).connect(context.destination);
    }
    if (context.state !== 'running') context.resume().catch(() => {});
    prepareWorker();
  } catch { /* Unavailable audio must not interrupt play. */ }
}

export function playSwish(motion) {
  requestCue(['basicloc_place_whoosh'], motion);
}

export function playCue(...candidates) {
  requestCue(candidates);
}

export function playHoverCue(objectId) {
  // Debounce repeated events for one card without skipping its neighbors.
  requestCue(['ui_hovercard'], undefined, `hover:${objectId}`);
}

// The worker can render while the card travels. Schedule on the audio clock,
// accounting for the lead-in before the recorded contact.
export function playImpact(candidates, impact, leadMs) {
  if (!volume || !context || document.hidden) return;
  const current = generation;
  impact.then(at => {
    if (at != null && current === generation) {
      requestCue(candidates, undefined, candidates[0], at - leadMs);
    }
  });
}

function requestCue(candidates, motion, key = candidates[0], startAt) {
  if (!volume || !worker || !context || document.hidden || !candidates.length) return;
  const requested = performance.now();
  if (requested - (recent.get(key) ?? -Infinity) < (candidates[0] === 'ui_hovercard' ? 85 : 45)) return;
  if (recent.size >= 96) recent.delete(recent.keys().next().value);
  recent.set(key, requested);
  worker.postMessage({ candidates, generation, requested, motion, startAt });
}

export function previewSound(index, event) {
  unlockSound();
  if (!volume || !worker || !context) return;
  fade(previewVoice);
  worker.postMessage({ index, event, generation, preview: ++preview });
}

export function attachSoundControls() {
  // Parse the sound index off the main thread before the first gesture.
  // Keep AudioContext creation behind activation and muted tabs idle.
  if (window.AudioContext) prepareWorker();
  function visibility() {
    if (document.hidden) stopAll();
  }
  function click(event) {
    const button = event.target.closest?.('button:not(:disabled)');
    if (!button || button.closest('[data-sound-settings]')) return;
    if (button.matches('.action-strip-mulligan-button')) playCue('ui_mulligan_discard');
    else if (button.matches('.mana-payment-source-picker')) playCue('combat_manawheel_click');
    else if (button.matches('.decision-cancel-button')) playCue('ui_cancel');
    else if (button.matches('.mana-payment-pay-button, [data-mana-payment]')) return;
    else if (button.matches('.decision-submit-button')) playCue('basicloc_hightlight_on_selection');
    else if (button.matches('.pass-priority-btn')) playCue('ui_phaseladder_click');
    else if (button.matches('.settings-sheet-tab')) playCue('ui_main_page_state_change');
    else if (button.closest('.settings-sheet, .topbar-menu-trigger, .topbar-brand-menu-trigger, .topbar-build-trigger')) playCue('basicloc_generic_click');
  }
  const inspect = e => {
    // Entering the hand clears the field preview without closing a pinned card.
    if (e.detail?.source === 'hover') return;
    playCue(e.detail?.locked ? 'basicloc_single_card_examine_in' : 'basicloc_single_card_examine_out');
  };
  const handlers = { pointerdown: unlockSound, pointerup: unlockSound, keydown: unlockSound,
    click, 'ironsmith:hand-inspection': inspect, 'ironsmith:mana-payout': () => playCue('mana_payout'),
    'ironsmith:ui-cancel': () => playCue('ui_cancel') };
  for (const [type, handler] of Object.entries(handlers)) window.addEventListener(type, handler, true);
  document.addEventListener('visibilitychange', visibility);
  return () => {
    for (const [type, handler] of Object.entries(handlers)) window.removeEventListener(type, handler, true);
    document.removeEventListener('visibilitychange', visibility);
    stopAll();
    worker?.terminate();
    worker = null;
    context?.close().catch(() => {});
    context = master = null;
  };
}
