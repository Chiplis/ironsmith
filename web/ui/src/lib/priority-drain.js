import { PRIORITY_REWIND_MS } from './priority-stops.js';

// Rewinds in flight, keyed by the controller's rewind stamp. The rewind is
// timed from the first frame after an animation picks it up, not from the
// hover, so a slow commit can't eat into it; every animation joining it gets
// the same startTime and so the same progress on every frame.
const rewinds = new Map();

function joinRewind(rewind, animation, resync) {
  let entry = rewinds.get(rewind.at);
  if (!entry) {
    if (rewinds.size > 8) rewinds.clear();
    entry = { start: null, members: [] };
    rewinds.set(rewind.at, entry);
    requestAnimationFrame(() => {
      entry.start = document.timeline.currentTime;
      for (const member of entry.members) begin(entry, rewind, ...member);
    });
  }
  // Hold at the hover point until the shared start.
  animation.playbackRate = -rewind.from / PRIORITY_REWIND_MS;
  animation.pause();
  animation.currentTime = rewind.from;
  if (entry.start == null) entry.members.push([animation, resync]);
  else begin(entry, rewind, animation, resync);
}

function begin(entry, rewind, animation, resync) {
  if (animation.priorityRewind !== rewind.at || animation.playState === 'idle') return;
  // With a negative rate, currentTime = rate * (now - startTime): this puts
  // `from` at the shared start and zero PRIORITY_REWIND_MS later.
  animation.startTime = entry.start + PRIORITY_REWIND_MS;
  const left = entry.start + PRIORITY_REWIND_MS - document.timeline.currentTime;
  globalThis.setTimeout(() => {
    if (animation.priorityRewindDone === rewind.at) return;
    animation.priorityRewindDone = rewind.at;
    animation.playbackRate = 1;
    resync();
  }, Math.max(0, left));
}

// Plays a drain animation (hold-button fill, stack card shrink) backwards
// from the hover point to its start, through the same keyframes, so both stay
// in step. Returns true while it owns the animation; `resync` hands it back
// to the window's clock once the rewind ends.
export function rewindPriorityDrain(animation, window, resync, { reduced = false } = {}) {
  const rewind = window?.rewind;
  if (!rewind || animation.priorityRewindDone === rewind.at) return false;
  const entry = rewinds.get(rewind.at);
  const over = entry?.start != null && document.timeline.currentTime >= entry.start + PRIORITY_REWIND_MS;
  if (reduced || over || (!entry && performance.now() - rewind.at > 1000)) {
    animation.priorityRewindDone = rewind.at;
    animation.playbackRate = 1;
    return false;
  }
  if (animation.priorityRewind !== rewind.at) {
    animation.priorityRewind = rewind.at;
    joinRewind(rewind, animation, resync);
  }
  return true;
}
