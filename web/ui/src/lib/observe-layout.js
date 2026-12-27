// Anchors can move without resizing. Track motion at frame rate, then check
// infrequently for position-only changes once the layout has settled.
export function observeLayout(measure, extraEvents = []) {
  let frame;
  let timer;
  let stable = 0;
  function stop() {
    cancelAnimationFrame(frame);
    clearTimeout(timer);
    frame = null;
  }
  function tick() {
    frame = null;
    if (document.hidden) return;
    stable = measure() ? 0 : stable + 1;
    if (stable < 4) frame = requestAnimationFrame(tick);
    else timer = setTimeout(wake, 250);
  }
  function wake(event) {
    if (event) stable = 0;
    clearTimeout(timer);
    if (!document.hidden && frame == null) frame = requestAnimationFrame(tick);
  }
  function visibility() {
    stop();
    if (!document.hidden) tick();
  }
  const events = ["resize", "scroll", "ironsmith:zone-piles-moved", "ironsmith:stack-lane-changed", ...extraEvents];
  for (const event of events) window.addEventListener(event, wake, true);
  document.addEventListener("visibilitychange", visibility);
  tick();
  return () => {
    stop();
    for (const event of events) window.removeEventListener(event, wake, true);
    document.removeEventListener("visibilitychange", visibility);
  };
}
