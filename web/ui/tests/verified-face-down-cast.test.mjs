import test from 'node:test';
import assert from 'node:assert/strict';
import { SeatHub } from './helpers/seat-hub.mjs';
import { chooseCommand } from './helpers/play-driver.mjs';

const MORPHS = ['Battering Craghorn', 'Skirk Marauder', 'Skirk Commando', 'Fortune Thief', 'Snapping Thragg',
  'Charging Slateback', 'Goblin Taskmaster'];
const DECK = ['32 Mountain', ...MORPHS.map(name => `4 ${name}`)].join('\n');

// The opponent never learns which card is cast face down, so their engine has
// to accept the cast on the morph the caster declares.
test('a Verified opponent accepts a face-down cast without learning the card', { timeout: 600_000 }, async () => {
  const hub = new SeatHub();
  try {
    const host = await hub.spawn('host', { deckText: DECK });
    const guest = await hub.spawn('guest', { deckText: DECK });
    await host.lobby('createLobby', { name: 'Host', desiredPlayers: 2, securityMode: 'verified', deckText: DECK });
    const lobbyId = await host.until('lobby id', s => s.multiplayer.lobbyId);
    await guest.lobby('joinLobby', { name: 'Guest', lobbyId, deckText: DECK });
    await host.until('lobby ready', s => s.canStart);
    await host.lobby('startHostedMatch');
    await Promise.all([host, guest].map(seat => seat.until('match start', s => s.multiplayer.matchStarted, 180_000)));

    const faceDownSpell = state => state.stack_size === 1;
    let caster = null;
    const end = Date.now() + 400_000;
    while (Date.now() < end) {
      for (const [seat, index] of [[host, 0], [guest, 1]]) {
        const { state, multiplayer } = await seat.snapshot();
        if (Number(state?.decision?.player) !== index || multiplayer.submittingAction) continue;
        let command = chooseCommand(state.decision);
        if (state.decision.kind === 'mana_payment') {
          const { mana_payment: payment } = await seat.engine('uiState');
          command = payment?.can_confirm ? { type: 'mana_payment', response: { action: 'confirm',
            plan_id: payment.plan_id, request_hash: payment.request_hash } } : null;
        } else if (state.decision.kind === 'priority' && !caster) {
          const cast = state.decision.actions.find(action => action.payment_proven !== false
            && action.action_ref?.casting_method?.kind === 'face_down');
          if (cast) { caster = index; command = { type: 'priority_action', action_ref: cast.action_ref }; }
        } else if (caster != null && command?.type === 'priority_action') continue; // hold the spell on the stack
        if (command) await seat.lobby('submitMultiplayerCommand', command, 'test');
      }
      if (caster != null && (await Promise.all([host, guest].map(seat => seat.engine('uiState')))).every(faceDownSpell)) break;
    }
    assert.notEqual(caster, null, 'a face-down cast came up');
    const other = await [guest, host][caster].engine('uiState');
    assert.equal(other.stack_size, 1, 'the opponent has the face-down spell on the stack');
    assert.ok(!MORPHS.some(name => JSON.stringify(other.stack_objects).includes(name)), 'its identity stays hidden');
    for (const seat of [host, guest]) {
      const { errors, multiplayer } = await seat.snapshot();
      assert.deepEqual(errors.filter(text => !/reconnect identity/.test(text)), []);
      assert.ok(!multiplayer.matchDisputed && !multiplayer.disputed);
    }
  } finally { await hub.dispose(); }
});
