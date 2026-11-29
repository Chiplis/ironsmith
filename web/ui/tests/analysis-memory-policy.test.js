import test from 'node:test';
import assert from 'node:assert/strict';
import { shouldShareAnalysisRuntime, preferredVerifierWorkerCount, preferredAnalysisShardCount,
  analysisShardsForWorkload, ANALYSIS_SOURCES_PER_SHARD } from '../src/lib/analysis-memory-policy.js';

test('iOS avoids duplicate analysis heaps, including desktop-mode iPadOS', () => {
  assert.equal(shouldShareAnalysisRuntime({ userAgent: 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)' }), true);
  assert.equal(shouldShareAnalysisRuntime({ userAgent: 'Mozilla/5.0 (iPad; CPU OS 18_0 like Mac OS X)' }), true);
  assert.equal(shouldShareAnalysisRuntime({ userAgent: 'Mozilla/5.0 (Macintosh)', platform: 'MacIntel', maxTouchPoints: 5 }), true);
  assert.equal(shouldShareAnalysisRuntime({ platform: 'MacIntel', maxTouchPoints: 0 }), false);
  assert.equal(shouldShareAnalysisRuntime({ userAgent: 'Chrome', platform: 'Win32', maxTouchPoints: 10 }), false);
  assert.equal(shouldShareAnalysisRuntime(undefined), false);
});

test('iOS uses one verifier heap even with many cores or a configured pool', () => {
  assert.equal(preferredVerifierWorkerCount({ userAgent: 'iPhone', hardwareConcurrency: 8 }, 8), 1);
  assert.equal(preferredVerifierWorkerCount({ platform: 'MacIntel', maxTouchPoints: 5, hardwareConcurrency: 16 }, 8), 1);
  assert.equal(preferredVerifierWorkerCount({ platform: 'MacIntel', hardwareConcurrency: 8 }), 4);
  assert.equal(preferredVerifierWorkerCount({ hardwareConcurrency: 8 }, 2), 2);
});

test('priority analysis fans out by memory first, then cores, and never on a shared runtime', () => {
  const shards = (navigator, options) => preferredAnalysisShardCount(navigator, options);
  assert.equal(shards({ userAgent: 'iPhone', hardwareConcurrency: 8 }, { configured: 4 }), 1);
  assert.equal(shards({ hardwareConcurrency: 16 }, { shared: true }), 1);
  // The page and the authoritative engine each keep a core.
  assert.equal(shards({ hardwareConcurrency: 2 }), 1);
  assert.equal(shards({ hardwareConcurrency: 4 }), 2);
  assert.equal(shards({ hardwareConcurrency: 16 }), 4);
  assert.equal(shards({ hardwareConcurrency: 16, deviceMemory: 4 }), 2);
  assert.equal(shards({ hardwareConcurrency: 16, deviceMemory: 2 }), 1);
  assert.equal(shards({ hardwareConcurrency: 8, deviceMemory: 8, userAgent: 'Mozilla/5.0 (Linux; Android 15) Mobile' }), 2);
  assert.equal(shards({ hardwareConcurrency: 16 }, { configured: '1' }), 1);
  assert.equal(shards({ hardwareConcurrency: 2 }, { configured: 3 }), 3);
  assert.equal(shards({}), 1);
});

test('a small menu wakes one replica and a large one no more than the device allows', () => {
  assert.equal(analysisShardsForWorkload(0, 4), 1);
  assert.equal(analysisShardsForWorkload(ANALYSIS_SOURCES_PER_SHARD * 2 - 1, 4), 1);
  assert.equal(analysisShardsForWorkload(ANALYSIS_SOURCES_PER_SHARD * 2, 4), 2);
  assert.equal(analysisShardsForWorkload(10_000, 4), 4);
  assert.equal(analysisShardsForWorkload(10_000, 1), 1);
  assert.equal(analysisShardsForWorkload(undefined, 4), 1);
});
