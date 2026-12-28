import test from 'node:test';
import assert from 'node:assert/strict';
import { buildSignedMatchGenesisAck, exportAuditPublicKey, createAuditSessionKey } from '../src/lib/multiplayer-audit.js';
import { checkPeerGenesisAck } from '../src/hooks/peer-lobby/genesis-binding.js';

async function match(payloadHash) {
  const keys = [await createAuditSessionKey(), await createAuditSessionKey()];
  const players = await Promise.all(keys.map(async (keyPair, index) => ({
    index, name: ['Host', 'Guest'][index], peerId: ['lobby', 'guest'][index], auditPublicKey: await exportAuditPublicKey(keyPair),
  })));
  const payload = { auditMatchId: 'match', genesis: { payloadHash }, players };
  const ack = (keyPair, seat, peerId) => buildSignedMatchGenesisAck({ keyPair, matchId: 'match', genesisPayloadHash: payloadHash, seat, peerId });
  return { keys, payload, ack };
}

async function violations(payload, peer, ack) {
  const seen = [];
  await checkPeerGenesisAck({ peer }, ack, { payload, onViolation: (reason, seat) => seen.push({ reason, seat }) });
  return seen;
}

test('a seat hosting on the original host\'s address does not accuse that host', async () => {
  const { keys, payload, ack } = await match('a'.repeat(64));
  assert.deepEqual(await violations(payload, 'lobby', await ack(keys[1], 1, 'guest')), []);
  // The original host is still checked under its own key afterwards.
  assert.equal((await violations(payload, 'lobby', await ack(keys[1], 0, 'lobby')))[0]?.seat, 0);
});

test('a substituted key is still reported', async () => {
  const { payload, ack } = await match('b'.repeat(64));
  const other = await createAuditSessionKey();
  assert.equal((await violations(payload, 'guest', await ack(other, 1, 'guest')))[0]?.seat, 1);
});

test('naming another seat does not excuse an acknowledgement that seat never signed', async () => {
  const { payload, ack } = await match('c'.repeat(64));
  const other = await createAuditSessionKey();
  assert.equal((await violations(payload, 'guest', await ack(other, 0, 'guest')))[0]?.seat, 1);
});
