import assert from 'node:assert/strict';
import test from 'node:test';
import { createServer } from 'vite';
import { buildPrivateDeckManifest } from '../src/lib/multiplayer-audit.js';

test('a verified lobby can start with a guest’s committed library and sideboard kept private', async () => {
  const vite = await createServer({ server: { middlewareMode: true }, logLevel: 'silent' });
  try {
    const { deckSlotOpeningsForManifest, playerCryptoSeatBindingReady, toPublicPlayer } =
      await vite.ssrLoadModule('/src/hooks/peer-lobby/shared.js');
    const deck = ['Island', 'Mystical Tutor'];
    const sideboard = ['Opt'];
    const manifest = await buildPrivateDeckManifest({ matchId: 'lobby', owner: 1, deck, sideboard });
    const guest = {
      peerId: 'guest', index: 1, deck, sideboard, deckCount: 2, sideboardCount: 1,
      commanderCount: 0, deckAuditManifest: manifest, deckSlotOpenings: deckSlotOpeningsForManifest(manifest),
      ziffleKey: { player: 1 }, playerGenesisSignature: { signer: 1 },
      auditPublicKey: 'public-key', auditEncryptionPublicKey: 'encryption-key',
    };
    assert.equal(playerCryptoSeatBindingReady(guest, 'guest'), true);
    const published = toPublicPlayer(guest);
    assert.deepEqual([published.deck, published.sideboard, published.deckSlotOpenings], [[], [], []]);
    assert.equal(playerCryptoSeatBindingReady(published, 'host'), true);
    const reordered = { ...published.deckAuditManifest, slotCommitments: [...manifest.slotCommitments].reverse() };
    assert.equal(playerCryptoSeatBindingReady({ ...published, deckAuditManifest: reordered }, 'host'), true);
    assert.equal(playerCryptoSeatBindingReady(published, 'guest'), false);
    assert.equal(playerCryptoSeatBindingReady({ ...published, deckCount: 1 }, 'host'), false);
    const incomplete = { ...published.deckAuditManifest, slotCommitments: manifest.slotCommitments.slice(1) };
    assert.equal(playerCryptoSeatBindingReady({ ...published, deckAuditManifest: incomplete }, 'host'), false);
    assert.equal(playerCryptoSeatBindingReady({ ...published, playerGenesisSignature: null }, 'host'), false);
  } finally {
    await vite.close();
  }
});

test('the owner checks constructed copy limits across a closed main deck and sideboard', async () => {
  const { WasmGame, registerCatalogCards } = await import('./fixtures/rules-audit-game.mjs');
  const game = new WasmGame();
  const vite = await createServer({ server: { middlewareMode: true }, logLevel: 'silent' });
  try {
    const { privateLobbyDeckError } = await vite.ssrLoadModule('/src/hooks/peer-lobby/shared.js');
    registerCatalogCards(game, ['Island', 'Forest', 'Mystical Tutor', 'Relentless Rats', 'Azusa, Lost but Seeking', 'Jade Mage']);
    const submission = {
      deck: [...Array(56).fill('Island'), ...Array(4).fill('Mystical Tutor')],
      sideboard: [], commanders: [], ready: true,
    };
    assert.equal(await privateLobbyDeckError(game, 'normal', 'verified', submission), '');
    assert.match(await privateLobbyDeckError(game, 'normal', 'verified', {
      ...submission, sideboard: ['Mystical Tutor'],
    }), /no more than 4 cards named Mystical Tutor/);
    assert.equal(await privateLobbyDeckError(game, 'normal', 'verified', {
      ...submission, deck: Array(60).fill('Relentless Rats'),
    }), '');
    for (const [format, commander] of [['commander', 'Azusa, Lost but Seeking'], ['paupercommander', 'Jade Mage']]) {
      assert.equal(await privateLobbyDeckError(game, format, 'verified', {
        ...submission, deck: Array(99).fill('Forest'), commanders: [commander],
      }), '');
    }
  } finally {
    game.free();
    await vite.close();
  }
});

test('a Modern lobby can start with a legal private deck from the guest', async t => {
  const vite = await createServer({ server: { middlewareMode: true }, logLevel: 'silent' });
  try {
    const { readFile } = await import('node:fs/promises');
    const catalog = new URL('../src/lib/relay/format-catalog.generated.json', import.meta.url);
    t.mock.method(globalThis, 'fetch', async url => {
      assert.match(String(url), /format-catalog\.generated\.json$/);
      return new Response(await readFile(catalog));
    });
    const { assertRelayMatchFormat, canHostedMatchStart, deckStateForLobbyBroadcast, toPublicPlayer } =
      await vite.ssrLoadModule('/src/hooks/peer-lobby/shared.js');
    const { loadFormatCatalog } = await vite.ssrLoadModule('/src/lib/relay/format-legality.js');
    await loadFormatCatalog();
    const deck = Array(60).fill('Island');
    const manifest = await buildPrivateDeckManifest({ matchId: 'lobby', owner: 1, deck });
    const host = { peerId: 'host', deck, index: 0, deckCount: 60, ziffleKey: { player: 0 }, ready: true };
    const guest = toPublicPlayer({ ...host, peerId: 'guest', index: 1, ziffleKey: { player: 1 }, deckAuditManifest: manifest });
    const lobby = { role: 'host', localPeerId: 'host', desiredPlayers: 2, format: 'modern', securityMode: 'verified', players: [host, guest] };
    const closedHost = toPublicPlayer({ ...host, deckAuditManifest: await buildPrivateDeckManifest({ matchId: 'lobby', owner: 0, deck }) });
    const closedMatch = { ...lobby, auditMatchId: 'lobby', players: [closedHost, guest], openDecklists: false,
      startingLife: 20, decks: [[], []], commanders: [[], []], sideboards: [[], []] };
    for (const format of ['modern', 'vintage']) {
      const session = { ...lobby, format };
      assert.doesNotThrow(() => assertRelayMatchFormat({ ...closedMatch, format }));
      const players = session.players.map(player => deckStateForLobbyBroadcast(session, player));
      assert.equal(players[1].deckCount, 60);
      assert.deepEqual(players[1].deck, []);
      assert.equal(canHostedMatchStart({ ...session, players }), true);
      const rejected = { ...guest, ready: false, formatErrors: ['Invalid deck'] };
      assert.deepEqual(deckStateForLobbyBroadcast(session, rejected), rejected);
      assert.equal(deckStateForLobbyBroadcast(session, { ...host, deck: [] }).ready, false);
      assert.equal(deckStateForLobbyBroadcast({ ...session, securityMode: 'trusted' }, guest).ready, false);
    }
    assert.equal(canHostedMatchStart(lobby), true);
    assert.equal(canHostedMatchStart({ ...lobby, players: [host, { ...guest, ready: false }] }), false);
    assert.equal(canHostedMatchStart({ ...lobby, securityMode: 'trusted' }), false);
    assert.throws(() => assertRelayMatchFormat({ ...closedMatch, startingLife: 40 }), /20 life/);
    assert.throws(() => assertRelayMatchFormat({ ...closedMatch, securityMode: 'trusted' }), /at least 60/);
    assert.throws(() => assertRelayMatchFormat({ ...closedMatch, openDecklists: true }), /at least 60/);
    assert.throws(() => assertRelayMatchFormat({ ...closedMatch, players: [closedHost, { ...guest, deckCount: 70 }] }), /inconsistent/);
    for (const [count, sideboard, error] of [[59, [], /at least 60/], [60, Array(16).fill('Island'), /at most 15/]]) {
      const manifest = await buildPrivateDeckManifest({ matchId: 'lobby', owner: 1, deck: deck.slice(0, count), sideboard });
      const invalidGuest = { ...guest, deckCount: count, sideboardCount: sideboard.length, deckAuditManifest: manifest };
      assert.throws(() => assertRelayMatchFormat({ ...closedMatch, players: [closedHost, invalidGuest] }), error);
    }
    const commanders = [['Isamaru, Hound of Konda'], ['Isamaru, Hound of Konda']];
    const commanderPlayers = await Promise.all(closedMatch.players.map(async (player, owner) => ({
      ...player, deckCount: 99, commanderCount: 1, commanders: commanders[owner],
      deckAuditManifest: await buildPrivateDeckManifest({
        matchId: 'lobby', owner, deck: Array(99).fill('Plains'), commanders: commanders[owner],
      }),
    })));
    const commanderMatch = { ...closedMatch, format: 'commander', startingLife: 40, commanders, players: commanderPlayers };
    assert.doesNotThrow(() => assertRelayMatchFormat(commanderMatch));
    assert.throws(() => assertRelayMatchFormat({ ...commanderMatch, commanders: [commanders[0], ['Lightning Bolt']] }), /commander/i);
  } finally {
    await vite.close();
  }
});
