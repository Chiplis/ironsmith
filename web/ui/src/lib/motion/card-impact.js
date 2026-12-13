// Each snapshot has its own animations. A layout effect reserves the impact
// before audio runs, even if the launch is waiting for a target or a DOM slot.
const impacts = new WeakMap();

export function reserveImpact(state, key) {
  if (!impacts.has(state)) impacts.set(state, new Map());
  let resolve;
  const impact = new Promise(done => { resolve = done; });
  impacts.get(state).set(key, impact);
  return duration => resolve(duration == null ? null : performance.now() + duration);
}

export function cardImpact(state, key) {
  return impacts.get(state)?.get(key);
}
