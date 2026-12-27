export const DEFAULT_WASM_INTERACTION_DEBOUNCE_MS = 100;

function defaultNow() {
  if (typeof performance !== "undefined" && typeof performance.now === "function") {
    return performance.now();
  }
  return Date.now();
}

export function createWasmInteractionGate({
  debounceMs = DEFAULT_WASM_INTERACTION_DEBOUNCE_MS,
  now = defaultNow,
} = {}) {
  let inFlight = false;
  let cooldownUntil = -Infinity;

  const isBlocked = () => inFlight || now() < cooldownUntil;

  const run = async (task, { automatic = false } = {}) => {
    if (typeof task !== "function" || inFlight || (!automatic && isBlocked())) {
      return undefined;
    }

    inFlight = true;
    try {
      return await task();
    } finally {
      inFlight = false;
      if (!automatic) cooldownUntil = now() + debounceMs;
    }
  };

  return {
    isBlocked,
    isInFlight: () => inFlight,
    run,
    // Continuations are not new clicks. Serialize them without waiting for or
    // extending the user-input cooldown.
    runAutomatic: (task) => run(task, { automatic: true }),
    async runWhenReady(task, isCurrent = () => true, isReady = () => true) {
      while (isCurrent()) {
        if (!isBlocked() && isReady()) return run(task);
        await new Promise((resolve) => setTimeout(resolve, 25));
      }
      return undefined;
    },
  };
}

// Forced targets can arrive while Pay is still finishing. They are submitted
// once, so dropping the command during the input cooldown strands the prompt.
export function runTargetSubmission(gate, task, stateRef, isSnapshotRendered) {
  const snapshot = stateRef.current;
  if (snapshot?.decision?.kind !== "targets") return;
  // Background hand pricing republishes the view with new player data while
  // preserving the pending decision. Only abandon a pick if its owner or
  // decision changed, including another occurrence of the same trigger.
  return gate.runWhenReady(task, () => {
    const current = stateRef.current;
    return current?.decision === snapshot.decision
      && current.snapshot_id === snapshot.snapshot_id
      && current.perspective === snapshot.perspective;
  }, isSnapshotRendered);
}
