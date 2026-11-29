import test from 'node:test';
import assert from 'node:assert/strict';
import { createPriorityAnalysisPool } from '../src/lib/priority-analysis-pool.js';
import { createIsolatedPriorityAnalysis } from '../src/lib/isolated-priority-analysis.js';

function harness(size = 3) {
  const members = [], out = [];
  const pool = createPriorityAnalysisPool({ size, createMember() {
    const member = { sent: [], transfers: [], terminated: false,
      postMessage(message, transfer = []) { this.sent.push(message); this.transfers.push(transfer); },
      terminate() { this.terminated = true; },
      reply(data) { this.onmessage({ data }); } };
    members.push(member);
    return member;
  } });
  pool.onmessage = ({ data }) => out.push(data);
  return { pool, members, out };
}
const seeded = () => ({ epoch: 1, identityOrigin: {}, base: 200, operations: [],
  seed: { handles: [], image: { buildId: 'b', memory: new Uint8Array([1, 2, 3]) } } });

test('a menu engages only the shards it asks for, each with its own seed memory', () => {
  const h = harness(3), replay = seeded();
  h.pool.postMessage({ type: 'analyze', token: 7, module: 'm', shards: 2, localReplay: replay });
  assert.equal(h.members.length, 2);
  assert.deepEqual(h.members.map(member => [member.sent[0].shard, member.sent[0].shards]), [[0, 2], [1, 2]]);
  const [lead, helper] = h.members.map(member => member.sent[0].localReplay.seed.image.memory);
  assert.equal(lead, replay.seed.image.memory);
  assert.notEqual(helper, lead);
  assert.notEqual(helper.buffer, lead.buffer);
  assert.deepEqual([...helper], [1, 2, 3]);
  // Every member's seed is transferred, never structured-cloned a second time.
  assert.deepEqual(h.members.map(member => member.transfers[0][0]), [lead.buffer, helper.buffer]);
  h.pool.postMessage({ type: 'analyze', token: 8, module: 'm', shards: 9, localReplay: { epoch: 1, operations: [] } });
  assert.equal(h.members.length, 3);
  assert.equal(h.members[2].sent[0].shards, 3);
  h.pool.postMessage({ type: 'analyze', token: 9, module: 'm', localReplay: { epoch: 1, operations: [] } });
  assert.deepEqual(h.members.map(member => member.sent.filter(message => message.token === 9).length), [1, 0, 0]);
  assert.equal(h.members[0].sent.at(-1).shards, 1);
});

test('helper reports reach the lead, and only the lead speaks for the pool', () => {
  const h = harness(2);
  h.pool.postMessage({ type: 'analyze', token: 3, shards: 2, localReplay: { epoch: 1, operations: [] } });
  const [lead, helper] = h.members;
  helper.reply({ type: 'shard', token: 3, report: 'R' });
  helper.reply({ type: 'shard', token: 2, report: 'stale' });
  assert.deepEqual(lead.sent.slice(1), [{ type: 'absorb', token: 3, report: 'R' }]);
  helper.reply({ type: 'idle', token: 3 });
  helper.reply({ type: 'priority', token: 3, decision: {} });
  assert.deepEqual(h.out, []);
  lead.reply({ type: 'priority', token: 3, decision: { analysis_complete: true } });
  lead.reply({ type: 'idle', token: 3 });
  assert.deepEqual(h.out.map(message => message.type), ['priority', 'idle']);
  helper.reply({ type: 'error', token: 3, error: 'diverged' });
  assert.equal(h.out.at(-1).error, 'diverged');
  h.pool.postMessage({ type: 'inspector', token: 3, id: 1, args: [5] });
  assert.equal(lead.sent.at(-1).type, 'inspector');
  assert.equal(helper.sent.some(message => message.type === 'inspector'), false);
});

test('the pool is searching only once every engaged member is', () => {
  const h = harness(2);
  h.pool.postMessage({ type: 'analyze', token: 1, shards: 2, localReplay: { epoch: 1, operations: [] } });
  h.members[0].reply({ type: 'phase', token: 1, phase: 'search' });
  assert.equal(h.out.at(-1).phase, 'initializing');
  h.members[1].reply({ type: 'phase', token: 1, phase: 'search' });
  assert.equal(h.out.at(-1).phase, 'search');
});

test('a cancel is acknowledged once, after every live member has yielded', () => {
  const h = harness(3);
  h.pool.postMessage({ type: 'analyze', token: 1, shards: 2, localReplay: { epoch: 1, operations: [] } });
  h.members[0].reply({ type: 'available', token: 1, cancelSerial: 0 });
  assert.deepEqual(h.out, []);
  h.pool.postMessage({ type: 'cancel', token: 1, serial: 4 });
  assert.deepEqual(h.members.map(member => member.sent.at(-1).serial), [4, 4]);
  h.members[0].reply({ type: 'available', token: 1, cancelSerial: 4 });
  h.members[1].reply({ type: 'available', token: 1, cancelSerial: 3 });
  assert.deepEqual(h.out, []);
  // A member started after the cancel owes it nothing.
  h.pool.postMessage({ type: 'analyze', token: 2, shards: 3, localReplay: { epoch: 1, operations: [] } });
  h.members[1].reply({ type: 'available', token: 1, cancelSerial: 4 });
  assert.deepEqual(h.out, [{ type: 'available', token: 1, cancelSerial: 4 }]);
});

test('seeding follows the least caught-up replica a menu will wake', () => {
  const h = harness(3);
  assert.equal(h.pool.markFor(1), null);
  h.pool.postMessage({ type: 'analyze', token: 1, shards: 2, localReplay: { epoch: 1, operations: [] } });
  h.members[0].reply({ type: 'replica', token: 1, mark: { epoch: 1, position: 40 } });
  assert.deepEqual(h.pool.markFor(1), { epoch: 1, position: 40 });
  assert.equal(h.pool.markFor(2), null);
  h.members[1].reply({ type: 'replica', token: 1, mark: { epoch: 1, position: 25 } });
  assert.deepEqual(h.pool.markFor(2), { epoch: 1, position: 25 });
  assert.equal(h.pool.markFor(3), null);
  h.members[1].reply({ type: 'replica', token: 1, mark: { epoch: 2, position: 90 } });
  assert.equal(h.pool.markFor(2), null);
  assert.equal(h.out.length, 0);
  h.pool.terminate();
  assert.ok(h.members.every(member => member.terminated) && h.pool.markFor(1) === null);
});

test('the scheduler drives a pool exactly as it drives one worker', async () => {
  const timers = [], events = [], members = [];
  let pool;
  const scheduler = createIsolatedPriorityAnalysis({ identity: () => 'A', pending: () => true,
    capture: async () => ({ shards: 2, localReplay: { epoch: 1, operations: [] } }),
    publish: value => events.push(value), fail: value => { throw value.error; },
    schedule: fn => { timers.push(fn); return timers.length; }, cancel: () => {},
    createWorker: () => pool = createPriorityAnalysisPool({ size: 2, createMember() {
      const member = { sent: [], postMessage(message) { this.sent.push(message); }, terminate() { this.terminated = true; } };
      members.push(member);
      return member;
    } }) });
  scheduler.start(5);
  await timers.shift()();
  const token = members[0].sent[0].token;
  members[1].onmessage({ data: { type: 'shard', token, report: 'R' } });
  assert.deepEqual(members[0].sent.at(-1), { type: 'absorb', token, report: 'R' });
  members[0].onmessage({ data: { type: 'priority', token, decision: { analysis_complete: true, actions: ['cast'] } } });
  assert.deepEqual(events.map(event => [event.revision, event.decision.actions]), [[5, ['cast']]]);
  scheduler.dispose();
  assert.ok(members.every(member => member.terminated));
});
