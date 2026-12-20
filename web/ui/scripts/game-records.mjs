// Replay opt-in game records (src/lib/game-records.js) through a fresh engine.
//
//   node scripts/game-records.mjs report RECORDS.jsonl [--decisions OUT.jsonl]
//
// `report` prints, per AI difficulty, the AI's score against the people who
// played it (win 1, draw 0.5) with a 95% Wilson interval: the one number the
// AI-only panels cannot measure. `--decisions` writes every human decision as
// {record, seq, turn, phase, step, decision, command}: the pending menu exactly
// as the engine offered it and the person's answer, for supervised training or
// for scoring the AI's agreement with people. Each replayed call is checked
// against the fingerprint the browser recorded; a record that diverges stops
// at that call and is reported, so a mismatched engine build cannot leak
// wrong labels into the output.
import { readFile, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';

const CHECKED = ['turn', 'phase', 'step', 'activePlayer', 'stackSize', 'battlefieldSize', 'decisionKind', 'decisionPlayer'];
const ANSWERS = /^dispatch\w*$/;
const SKIPPED = /RuntimeSavepoint$|PriorityAnalysis|PaymentAnalysis/;

function fingerprint(state) {
  if (!state || typeof state !== 'object') return null;
  return {
    turn: state.turn_number ?? null, phase: state.phase ?? null, step: state.step ?? null,
    activePlayer: state.active_player ?? null, stackSize: state.stack_size ?? null,
    battlefieldSize: state.battlefield_size ?? null, decisionKind: state.decision?.kind ?? null,
    decisionPlayer: state.decision?.player ?? null,
  };
}

function differs(expected, actual) {
  if (!expected || !actual) return null;
  const fields = CHECKED.filter(key => key in expected && expected[key] !== actual[key]);
  return fields.length ? fields.map(key => `${key}: ${expected[key]} != ${actual[key]}`).join(', ') : null;
}

/**
 * Re-execute one record. Calls `onHumanDecision(row)` before each answer
 * a human seat gave. Returns {steps, decisions, divergence}.
 */
export async function replayRecord(game, record, { onHumanDecision = () => {}, prepare = async () => {} } = {}) {
  await prepare(game, record);
  let steps = 0;
  let decisions = 0;
  for (const entry of record.entries) {
    if (entry.runtimeBranch != null || SKIPPED.test(entry.method)) continue;
    if (typeof game[entry.method] !== 'function') {
      return { steps, decisions, divergence: `seq ${entry.seq}: engine lacks ${entry.method}` };
    }
    if (ANSWERS.test(entry.method)) {
      const state = game.uiState();
      const player = state?.decision?.player;
      if (player != null && record.seats?.[player] === 'human') {
        decisions += 1;
        onHumanDecision({
          seq: entry.seq, turn: state.turn_number, phase: state.phase, step: state.step,
          player, decision: state.decision, command: entry.args?.[0] ?? null,
        });
      }
    }
    let result;
    try {
      result = game[entry.method](...(entry.args || []));
    } catch (error) {
      return { steps, decisions, divergence: `seq ${entry.seq}: ${entry.method} failed: ${error?.message || error}` };
    }
    steps += 1;
    const mismatch = differs(entry.after, fingerprint(result));
    if (mismatch) return { steps, decisions, divergence: `seq ${entry.seq}: ${mismatch}` };
  }
  return { steps, decisions, divergence: null };
}

/** AI score against humans for one record, or null. */
export function aiResult(record) {
  const seats = Object.entries(record.seats || {});
  const ai = seats.find(([, who]) => String(who).startsWith('ai:'));
  if (!ai || !seats.some(([, who]) => who === 'human') || !record.result) return null;
  const winner = record.result.winner ?? record.result.winner_id ?? null;
  const score = winner == null ? 0.5 : Number(winner) === Number(ai[0]) ? 1 : 0;
  return { difficulty: ai[1].slice(3), score };
}

export function wilson(score, n, z = 1.96) {
  if (!n) return [null, null];
  const p = score / n;
  const d = 1 + z * z / n;
  const c = (p + z * z / (2 * n)) / d;
  const h = z * Math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / d;
  return [Math.max(0, c - h), Math.min(1, c + h)];
}

async function nodeEngine() {
  const { default: initEngine, WasmGame } = await import('../../wasm_demo/pkg/engine.js');
  await initEngine({ module_or_path: await readFile(new URL('../../wasm_demo/pkg/engine_bg.wasm', import.meta.url)) });
  const index = JSON.parse(await readFile(new URL('../public/cards/index.json', import.meta.url)));
  const routes = new Map((index.cards || index).map(card => [card.name, card.route]));
  return {
    create: () => new WasmGame(),
    // Register every card the match's decks name before replaying it.
    prepare: async (game, record) => {
      const start = record.entries.find(entry => entry.method === 'startMatch');
      const names = new Set((start?.args?.[0]?.decks || []).flat().map(String));
      const wanted = [...new Set([...(record.cardRoutes || []), ...[...names].map(name => routes.get(name)).filter(Boolean)])];
      const sources = await Promise.all(wanted.map(async route =>
        JSON.parse(await readFile(new URL(`../public/cards/${route}.json`, import.meta.url)))));
      if (sources.length) game.registerExternalCardSourcesJson(JSON.stringify(sources));
      game.setDeferredPriorityAnalysis(true);
      game.setDeferredManaOptions(true);
    },
  };
}

async function main([command, file, ...rest]) {
  if (command !== 'report' || !file) {
    console.error('usage: node scripts/game-records.mjs report RECORDS.jsonl [--decisions OUT.jsonl]');
    process.exit(2);
  }
  const out = rest[0] === '--decisions' ? rest[1] : null;
  const records = (await readFile(file, 'utf8')).split('\n').filter(Boolean).map(line => JSON.parse(line));
  const engine = await nodeEngine();
  const rows = [];
  const tally = {};
  const problems = [];
  for (const [i, record] of records.entries()) {
    const game = engine.create();
    const local = [];
    const { decisions, divergence } = await replayRecord(game, record, {
      prepare: engine.prepare,
      onHumanDecision: row => local.push({ record: i, ...row }),
    });
    if (divergence) { problems.push({ record: i, divergence }); continue; }
    rows.push(...local);
    const r = aiResult(record);
    if (r) {
      const t = (tally[r.difficulty] ??= { games: 0, score: 0, humanDecisions: 0 });
      t.games += 1;
      t.score += r.score;
      t.humanDecisions += decisions;
    }
  }
  for (const t of Object.values(tally)) {
    t.aiScore = +(t.score / t.games).toFixed(4);
    t.ci95 = wilson(t.score, t.games).map(v => +v.toFixed(4));
  }
  if (out) await writeFile(out, rows.map(row => JSON.stringify(row)).join('\n') + (rows.length ? '\n' : ''));
  console.log(JSON.stringify({ records: records.length, replayed: records.length - problems.length, humanDecisions: rows.length, byDifficulty: tally, problems }, null, 1));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) await main(process.argv.slice(2));
