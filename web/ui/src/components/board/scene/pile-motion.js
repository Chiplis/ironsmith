import { battlefieldObjectIds } from '../../../lib/battlefield-scene-layout.js';

// The snapshot groups by tap state. Follow runtime IDs across those groups,
// so a blink, a new token or another copy with the same name cannot fly in
// from a pile it never belonged to.
export function pileTransfers(before, after) {
  const origins = new Map();
  for (const card of before.orderedCards) {
    const key = before.visualKeyById.get(String(card.id));
    for (const id of battlefieldObjectIds(card)) origins.set(id, { key, tapped: !!card.tapped });
  }
  const transfers = [];
  for (const card of after.orderedCards) {
    const to = after.visualKeyById.get(String(card.id));
    const sources = new Set();
    for (const id of battlefieldObjectIds(card)) {
      const source = origins.get(id);
      if (!source || source.key === to || source.tapped === !!card.tapped || sources.has(source.key)) continue;
      sources.add(source.key);
      transfers.push({ from: source.key, to, tapping: !!card.tapped });
    }
  }
  return transfers;
}

export function animatePileTransfers(transfers, objects, registry, motions) {
  for (const { from, to, tapping } of transfers) {
    const start = objects.get(from)?.current;
    const host = registry.get(to);
    const face = host?.querySelector('.battlefield-arena-card');
    if (!start || !face) continue;

    const destination = objects.get(to)?.current;
    const angle = 12;
    // Keep rotation local to the card. The scene host's transform includes
    // its world position, so rotating that node would swing it off the table.
    let target = face, x = 0, y = 0;
    if (destination) {
      // An existing pile keeps its front card. Slide the incoming copy
      // underneath it, in the rotated coordinate space of its backing fan.
      target = face.querySelector('.battlefield-group-stack-layer:last-child');
      if (!target) continue;
      target.removeAttribute('data-arriving');
      const inverse = new DOMMatrix();
      if (tapping) inverse.rotateSelf(-angle).scaleSelf(1 / .87);
      const delta = inverse.transformPoint({
        x: (start.x - destination.x) / destination.scale,
        y: (start.y - destination.y) / destination.scale,
      });
      x = delta.x;
      y = delta.y;
    }
    const counterRotation = tapping ? -angle : angle;
    for (const active of motions) {
      if (active.effect?.target === target) active.cancel();
    }
    const motion = target.animate([
      { translate: `${x}px ${y}px`, rotate: `${counterRotation}deg`, scale: tapping ? 1.1 : .9 },
      { translate: `${x * .42}px ${y * .42 - 11}px`, rotate: `${counterRotation * .32}deg`, scale: 1.06, offset: .42 },
      { translate: '0px 0px', rotate: '0deg', scale: 1 },
    ], { duration: 320, easing: 'cubic-bezier(.22,.65,.35,1)' });
    motions.add(motion);
    motion.onfinish = motion.oncancel = () => motions.delete(motion);
  }
}
