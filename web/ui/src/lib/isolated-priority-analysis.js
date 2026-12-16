import { localReplayTransfer } from './local-analysis-replay.js';

/** Speculation owns an isolated worker or an exact, sliced native runtime branch. */
export function createIsolatedPriorityAnalysis({ capture, identity, pending, createWorker,
  publish, fail, deliver = operation => operation(), eligible = () => true, schedule = (fn, delay = 0) => setTimeout(fn, delay), cancel = clearTimeout }) {
  let revision = 0, generation = 0, worker = null, timer = null, requestedKey = null;
  let active = null, inspectorId = 0, publicationSequence = 0, idle = false;
  const inspectors = new Map();
  let recovery = null, workerToken = null, workerPhase = 'initializing', waiting = null;
  let cancellationSerial = 0;
  const clearRecovery = () => { if (recovery !== null) cancel(recovery); recovery = null; };
  const retire = () => {
    clearRecovery(); worker?.terminate(); worker = null; idle = false;
    workerToken = null; workerPhase = 'initializing';
  };
  // Only the latest requested menu needs a capture. Let the previous search
  // return its replica position first, or replace a genuinely stuck worker.
  const resume = () => {
    if (waiting) timer = schedule(waiting);
    waiting = null;
  };
  const cancelWork = () => {
    if (!worker || idle || recovery !== null) return;
    const retiring = worker;
    const serial = ++cancellationSerial;
    // Normal searches yield every slice. Allow one-time registry setup to
    // finish, but retain hard preemption for a worker stuck in synchronous WASM.
    recovery = schedule(() => {
      if (worker !== retiring || serial !== cancellationSerial || recovery === null) return;
      retire();
      resume();
    }, workerPhase === 'initializing' ? 5000 : 100);
    worker.postMessage({ type: 'cancel', token: workerToken, serial });
  };
  const invalidate = (dispose = false) => {
    generation++;
    revision++;
    if (timer !== null) cancel(timer);
    timer = null; waiting = null;
    if (dispose) retire(); else cancelWork();
    active = null; requestedKey = null;
    for (const entry of inspectors.values()) entry.resolve([]);
    inspectors.clear();
  };
  const start = (viewRevision = revision) => {
    if (!pending() && !inspectors.size) return;
    const key = identity();
    if (requestedKey === key) return;
    requestedKey = key;
    const token = ++generation;
    if (timer !== null) cancel(timer);
    timer = null; active = null;
    cancelWork();
    const launch = async () => {
      timer = null;
      try {
        const input = await capture({ replicaMark: worker?.replicaMark ?? null });
        if (token !== generation || identity() !== key) return;
        if (worker && Boolean(worker.runtimeFallback) !== Boolean(input.runtimeFallback)) retire();
        if (!worker) {
          worker = createWorker(input);
          worker.runtimeFallback = Boolean(input.runtimeFallback);
          worker.replicaMark = null;
        }
        idle = false;
        active = { token, key, viewRevision };
        const current = () => token === generation && identity() === key;
        const failed = error => {
          if (!current()) return;
          fail({ revision: viewRevision, error });
          for (const entry of inspectors.values()) entry.reject(error);
          inspectors.clear();
          retire(); active = null; requestedKey = null;
        };
        worker.onerror = event => deliver(() => failed(new Error(event.message)));
        const targetWorker = worker;
        worker.onmessage = ({ data }) => {
          if (worker !== targetWorker) return;
          // Lifecycle acknowledgements do not read the authoritative runtime.
          // Accept an obsolete job's yield so its initialized worker can survive.
          // Replay progress survives cancellation; later captures skip seeds.
          if (data.type === 'replica') {
            targetWorker.replicaMark = data.mark;
            return;
          }
          if (data.type === 'available') {
            if (recovery !== null && data.cancelSerial === cancellationSerial) {
              clearRecovery();
              idle = true;
              resume();
            }
            return;
          }
          if (data.type === 'phase') {
            if (data.token === workerToken) workerPhase = data.phase;
            return;
          }
          return deliver(() => {
            if (!current() || data.token !== token) return;
            if (data.type === 'error') { failed(new Error(data.error)); return; }
            if (data.type === 'idle' && [...inspectors.values()].every(entry => entry.settled)) idle = true;
            if (data.type === 'priority') publish({ revision: viewRevision, decision: data.decision, sequence: ++publicationSequence });
            if (data.type === 'inspector') {
              for (const entry of inspectors.values()) {
                if (entry.id === data.id) { entry.settled = true; entry.resolve(data.result); }
              }
            }
          });
        };
        workerToken = token;
        workerPhase = 'initializing';
        worker.postMessage({ type: 'analyze', token, ...input }, localReplayTransfer(input.localReplay));
        for (const entry of inspectors.values()) worker.postMessage({ type: 'inspector', token, id: entry.id, args: entry.args });
      } catch (error) {
        if (token !== generation || identity() !== key) return;
        fail({ revision: viewRevision, error });
        for (const entry of inspectors.values()) entry.reject(error);
        inspectors.clear();
        retire();
        active = null; requestedKey = null;
      }
    };
    if (recovery !== null) waiting = launch;
    else timer = schedule(launch);
  };
  const inspector = (...args) => {
    if (!eligible()) return Promise.resolve([]);
    const key = args.map(String).join(':');
    if (inspectors.has(key)) return inspectors.get(key).promise;
    let resolve, reject;
    const promise = new Promise((done, failed) => { resolve = done; reject = failed; });
    const entry = { id: ++inspectorId, args, promise, resolve, reject };
    inspectors.set(key, entry);
    if (worker && active?.key === identity()) {
      idle = false;
      worker.postMessage({ type: 'inspector', token: active.token, id: entry.id, args });
    } else start();
    return promise;
  };
  return { start, invalidate, inspector, revision: () => revision, dispose: () => invalidate(true) };
}
