// iOS can kill the page instead of throwing when a second WASM heap is
// allocated. iPadOS may identify as a Mac; touch points are only available on
// the window navigator, so resolve this before starting the engine worker.
export function shouldShareAnalysisRuntime(navigator = globalThis.navigator) {
  return /iPad|iPhone|iPod/.test(navigator?.userAgent || '')
    || (/Mac/.test(navigator?.platform || '') && navigator?.maxTouchPoints > 1);
}

export function preferredVerifierWorkerCount(navigator = globalThis.navigator, configured) {
  // Core counts say nothing about iOS's per-page memory budget. Even an
  // explicit desktop pool setting must not multiply verifier heaps there.
  if (shouldShareAnalysisRuntime(navigator)) return 1;
  const requested = Number(configured);
  if (Number.isFinite(requested) && requested > 0) return Math.max(1, Math.min(8, Math.floor(requested)));
  const cores = Number(navigator?.hardwareConcurrency || 2);
  if (!Number.isFinite(cores) || cores <= 2) return 1;
  if (cores <= 4) return 2;
  if (cores <= 6) return 3;
  return 4;
}

// A priority menu's candidate sources can be analysed by several engine
// replicas at once. Every replica is another complete WASM heap, so memory
// sets the ceiling before cores do:
//  - a shared runtime (iOS) has one heap and slices the search inside it;
//  - phones get at most one helper: they throttle sustained multi-core work
//    and reclaim memory from background pages;
//  - elsewhere the page and the authoritative engine keep a core each.
export function preferredAnalysisShardCount(navigator = globalThis.navigator,
  { shared = shouldShareAnalysisRuntime(navigator), configured } = {}) {
  if (shared) return 1;
  const requested = Number(configured);
  if (Number.isFinite(requested) && requested > 0) return Math.max(1, Math.min(8, Math.floor(requested)));
  const cores = Number(navigator?.hardwareConcurrency || 2);
  let shards = Number.isFinite(cores) ? Math.max(1, Math.min(4, cores - 2)) : 1;
  // Chromium reports gigabytes, capped at 8; other engines report nothing.
  const memory = Number(navigator?.deviceMemory);
  if (Number.isFinite(memory) && memory > 0) shards = Math.min(shards, memory >= 8 ? 4 : memory >= 4 ? 2 : 1);
  if (/Android|Mobile/.test(navigator?.userAgent || '')) shards = Math.min(shards, 2);
  return shards;
}

// Each engaged replica replays the session's latest commands before it can
// search, so a shard has to bring enough sources to repay that.
export const ANALYSIS_SOURCES_PER_SHARD = 16;
export function analysisShardsForWorkload(sources, limit) {
  const worthwhile = Math.floor(Number(sources) / ANALYSIS_SOURCES_PER_SHARD);
  return Math.max(1, Math.min(Number(limit) || 1, Number.isFinite(worthwhile) ? worthwhile : 1));
}
