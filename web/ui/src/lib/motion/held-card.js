// Critically damped spring, solved analytically between pointer samples.
// The anchor stays at the pointer. Only the face has inertia.
export function advanceTilt({ offset, speed }, seconds) {
  const damping = 29;
  const decay = Math.exp(-damping * seconds);
  const impulse = speed + damping * offset;
  return {
    offset: (offset + impulse * seconds) * decay,
    speed: (speed - damping * impulse * seconds) * decay,
  };
}

export function heldCardMotion(node) {
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  let x, y, time, frame;
  let horizontal = { offset: 0, speed: 0 };
  let vertical = { offset: 0, speed: 0 };

  function update(now) {
    const dt = Math.max(0, (now - time) / 1000);
    time = Math.max(time, now);
    horizontal = advanceTilt(horizontal, dt);
    vertical = advanceTilt(vertical, dt);
  }
  function draw(now) {
    frame = null;
    update(now);
    const rest = reduced.matches || [horizontal, vertical].every(axis =>
      Math.abs(axis.offset) < .15 && Math.abs(axis.speed) < 4);
    const dx = rest ? 0 : Math.tanh(horizontal.offset / 46);
    const dy = rest ? 0 : Math.tanh(vertical.offset / 54);
    node.style.transform = `translate(-50%, -55%) perspective(760px) translate3d(${-dx * 5}px, ${-dy * 5}px, 0)
      rotateX(${-dy * 12}deg) rotateY(${dx * 14}deg) rotateZ(${dx * 5}deg)`;
    node.style.setProperty('--held-light', `${45 - dx * 39}% ${20 - dy * 35}%`);
    if (!rest) frame = requestAnimationFrame(draw);
  }
  return {
    move(nextX, nextY) {
      const now = performance.now();
      if (x != null && !reduced.matches) {
        update(now);
        horizontal.offset += nextX - x;
        vertical.offset += nextY - y;
        if (!frame) frame = requestAnimationFrame(draw);
      }
      x = nextX;
      y = nextY;
      time = now;
    },
    dispose() { cancelAnimationFrame(frame); },
  };
}

// A prepared face may contain painted canvases. A DOM clone alone loses them.
export function copyPaintedFace(frame) {
  const clone = frame.cloneNode(true);
  const sources = frame.querySelectorAll('canvas');
  clone.querySelectorAll('canvas').forEach((canvas, index) => {
    const source = sources[index];
    if (!source?.width || !source?.height) return;
    try { canvas.getContext('2d')?.drawImage(source, 0, 0); }
    catch { /* An unavailable canvas must never interrupt a play. */ }
  });
  return clone;
}

// A played land may not have its new battlefield ID or its final position
// until the engine replies. Keep the painted face at the release point.
const releasedLands = new Map();

export function takeReleasedLand(id) {
  const key = String(id);
  const release = releasedLands.get(key);
  if (!release) return null;
  releasedLands.delete(key);
  clearTimeout(release.timeout);
  return release;
}

export function settleHeldCard(id, waitForLand = false) {
  if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  const held = document.querySelector(`[data-held-card="${CSS.escape(String(id))}"]`);
  if (!held) return;
  const copy = copyPaintedFace(held);
  copy.removeAttribute('data-held-card');
  copy.inert = true;
  copy.setAttribute('aria-hidden', 'true');
  const anchor = held.parentElement.getBoundingClientRect();
  const width = held.offsetWidth, height = held.offsetHeight;
  // Match the moving pickup exactly, including a release mid-tilt. The
  // pointer grips the card 5% below center, so compensate as it shrinks.
  const pose = getComputedStyle(held);
  const start = { transform: pose.transform, scale: pose.scale, translate: pose.translate, opacity: 1 };
  const land = (size, dx = 0, dy = 0) => ({
    transform: `translate(-50%, -55%) translate(${dx}px, ${dy + height * .05 * size}px) scale(${size})`,
    scale: 1, translate: '0px 0px',
  });
  Object.assign(copy.style, {
    position: 'fixed', pointerEvents: 'none', zIndex: 998, animation: 'none',
    left: `${anchor.left}px`, top: `${anchor.top}px`,
  });
  document.body.append(copy);
  const timing = { duration: 230, easing: 'cubic-bezier(.24,.65,.4,1)', fill: 'forwards' };
  if (!waitForLand) {
    // The stack comet launches here. The chosen battlefield slot is only
    // relevant later, if the spell resolves.
    const flight = copy.animate([start, { ...land(.08), opacity: 0 }], timing);
    flight.onfinish = flight.oncancel = () => copy.remove();
    return;
  }
  const rest = copy.animate([start, land(.72)], timing);
  takeReleasedLand(id)?.node.remove();
  const discard = () => {
    if (releasedLands.get(String(id))?.node === copy) takeReleasedLand(id).node.remove();
  };
  releasedLands.set(String(id), {
    node: copy,
    timeout: setTimeout(discard, 10000),
    settle(rect, duration, finish) {
      const pose = getComputedStyle(copy);
      const from = { transform: pose.transform, scale: pose.scale, translate: pose.translate };
      rest.cancel();
      const to = land(Math.min(1, rect.width / width, rect.height / height),
        rect.left + rect.width / 2 - anchor.left, rect.top + rect.height / 2 - anchor.top);
      const flight = copy.animate([from, to], { ...timing, duration });
      flight.onfinish = () => {
        finish();
        copy.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 100, fill: 'forwards' })
          .onfinish = () => copy.remove();
      };
    },
  });
  // The engine can finish several frames before React commits its snapshot.
  // Only an unclaimed copy after that commit represents a failed play.
  return function afterDispatch(isRendered) {
    if (releasedLands.get(String(id))?.node !== copy) return;
    if (isRendered && !isRendered()) requestAnimationFrame(() => afterDispatch(isRendered));
    else discard();
  };
}
