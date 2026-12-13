// Follow the existing per-frame motion store without rerendering the table.
// Distance and speed thresholds exclude hover jitter and stationary holds.
export function followCard(motion, play, swish, now = () => performance.now()) {
  let held = null;
  let lastAt = 0, lastX = 0, lastY = 0, lastSwish = 0, distance = 0;
  function sample() {
    const card = motion.getSnapshot();
    const id = card?.objectId ?? null;
    const time = now();
    if (held !== id) {
      if (held != null) play('ui_deckbuilding_card_place');
      if (id != null) {
        play('ui_deckbuilding_card_pickup');
        lastAt = time;
        lastSwish = -Infinity;
        distance = 0;
        lastX = card.currentX;
        lastY = card.currentY;
      }
      held = id;
      return;
    }
    if (id == null || time === lastAt) return;
    const dx = card.currentX - lastX, dy = card.currentY - lastY;
    const step = Math.hypot(dx, dy);
    const elapsed = time - lastAt;
    if (elapsed > 150) distance = 0;
    lastAt = time;
    lastX = card.currentX;
    lastY = card.currentY;
    distance += step;
    const speed = step / Math.max(8, Math.min(50, elapsed));
    if (distance < 54 || speed < .24 || time - lastSwish < 360) return;
    distance = 0;
    lastSwish = time;
    swish({ speed: Math.min(speed / 2.2, 1), pan: .32 * dx / step });
  }
  sample();
  return motion.subscribe(sample);
}
