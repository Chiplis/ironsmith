import test from 'node:test';
import assert from 'node:assert/strict';
import { SeatHub } from './helpers/seat-hub.mjs';
import { chooseCommand } from './helpers/play-driver.mjs';
import { sharedPriorityPolicy, withSharedPriority } from '../src/lib/shared-priority.js';
import { createPriorityPolicy } from '../src/lib/priority-policy.js';

// Real isolated engines, signed intents, quorum and hidden libraries. Everyone
// stops in first main on their own turn. The third seat in priority order
// stops at begin combat, regardless of who won the starting player roll.
test('four verified seats advance together and honor a signed out-of-turn revocation', { timeout: 480_000 }, async () => {
  const hub = new SeatHub();
  const deckText = '60 Mountain';
  const seats = [];
  try {
    for (let i = 0; i < 4; i++) seats.push(await hub.spawn('player' + i, { deckText }));
    const [host] = seats;
    await host.lobby('createLobby', { name: 'Player 0', desiredPlayers: 4, securityMode: 'verified', deckText });
    const lobbyId = await host.until('lobby id', s => s.multiplayer.lobbyId);
    for (let i = 1; i < 4; i++) {
      await seats[i].lobby('joinLobby', { name: 'Player ' + i, lobbyId, deckText });
      await host.until('guest connected', s => s.multiplayer.players.length === i + 1);
    }
    await host.until('lobby ready', s => s.canStart);
    await host.lobby('startHostedMatch');
    await Promise.all(seats.map(seat => seat.until('match start', s => s.multiplayer.matchStarted, 180_000)));
    const byIndex = [];
    for (const seat of seats) byIndex[(await seat.snapshot()).multiplayer.localPlayerIndex] = seat;
    const send = async (player, command) => {
      const seq = (await host.snapshot()).multiplayer.lastAppliedSequence + 1;
      await byIndex[player].lobby('submitMultiplayerCommand', command, command.type);
      await Promise.all(seats.map(seat => seat.until('signed action ' + seq,
        s => s.multiplayer.lastAppliedSequence === seq && !s.multiplayer.submittingAction, 30_000)));
      return host.engine('uiState');
    };
    let state = await host.engine('uiState');
    const pass = { type: 'priority_action', action_ref: { kind: 'pass_priority' } };
    const policies = byIndex.map(() => createPriorityPolicy({ storage: null }));
    // Each opening draw can give several seats a private reveal decision.
    for (let i = 0; i < 160 && !/first main/i.test(state.phase); i++) {
      const actor = state.decision.player;
      const view = await byIndex[actor].engine('uiState');
      const stops = { 'phase:Main': 'off', ['player:' + actor + ':phase:Main']: 'can_act' };
      stops['player:' + ((actor + 2) % 4) + ':step:BeginCombat'] = 'can_act';
      const policy = sharedPriorityPolicy(view, policies[actor].status(view), stops, true);
      const command = chooseCommand(view.decision);
      assert.ok(command, 'expected a pregame choice or priority');
      state = await send(actor, withSharedPriority(command, view, policy));
    }
    assert.match(state.phase, /first main/i);
    assert.equal(state.priority_policies.filter(Boolean).length, 4);
    assert.equal(state.decision.player, state.active_player);
    const paused = (state.active_player + 2) % 4;
    const next = (paused + 1) % 4;
    const before = (await host.snapshot()).multiplayer.lastAppliedSequence;
    state = await send(state.decision.player, pass);
    assert.match(state.step, /begin.*combat/i);
    assert.equal(state.decision.player, paused);
    assert.equal((await host.snapshot()).multiplayer.lastAppliedSequence, before + 1);
    state = await send(next, { type: 'set_priority_policy', player: next, policy: { windows: [0, 0, 0, 0], stack: 'hold' } });
    assert.equal(state.decision.player, paused);
    state = await send(paused, pass);
    assert.equal(state.decision.player, next);
    for (const seat of seats) {
      const snapshot = await seat.snapshot();
      assert.match(snapshot.state.step, /begin.*combat/i);
      assert.equal(snapshot.state.decision.player, next);
      assert.deepEqual(snapshot.errors.filter(text => !/reconnect identity/.test(text)), []);
      assert.ok(!snapshot.multiplayer.matchDisputed && !snapshot.multiplayer.disputed);
    }
  } finally {
    await hub.dispose();
  }
});
