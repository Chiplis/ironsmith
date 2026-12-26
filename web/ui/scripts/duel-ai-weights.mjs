import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';

export async function verifyDuelWeights(memory) {
  const engine = Buffer.from(memory.buffer);
  const models = 'ironsmith-engine/examples/ai_duel';
  const assets = [
    `${models}/spellbench/diverse-deep.bin`,
    `${models}/spellbench/diverse-reader.bin`,
    'ironsmith-duel-ai/card-value-tuned.json',
    `${models}/cantrip/basilisk/b3.f32le`,
    `${models}/cantrip/basilisk/b4.f32le`,
  ];
  for (const asset of assets) {
    const weights = await readFile(new URL(`../../../crates/${asset}`, import.meta.url));
    assert.ok(weights.length > 0 && engine.includes(weights), `Missing IronSmith weights in WASM: ${asset}`);
  }
}
