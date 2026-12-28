import { SeatHub } from './helpers/seat-hub.mjs';
import { chooseCommand } from './helpers/play-driver.mjs';
const DECK = ['32 Mountain', ...['Battering Craghorn', 'Skirk Marauder', 'Skirk Commando', 'Fortune Thief', 'Snapping Thragg', 'Charging Slateback', 'Goblin Taskmaster'].map(n => `4 ${n}`)].join('\n');
const hub = new SeatHub(); const t0 = Date.now();
const log = (...a) => console.log(((Date.now() - t0) / 1000).toFixed(1), ...a);
setTimeout(() => { log('TIMEOUT'); process.exit(1); }, 150000);
const host = await hub.spawn('host', { deckText: DECK }), guest = await hub.spawn('guest', { deckText: DECK });
await host.lobby('createLobby', { name: 'Host', desiredPlayers: 2, securityMode: 'verified', deckText: DECK });
const lobbyId = await host.until('id', s => s.multiplayer.lobbyId);
await guest.lobby('joinLobby', { name: 'Guest', lobbyId, deckText: DECK });
await host.until('ready', s => s.canStart); await host.lobby('startHostedMatch');
await Promise.all([host, guest].map(s => s.until('start', x => x.multiplayer.matchStarted, 120000)));
log('started');
let cast = null, after = 0;
while (after < 40) {
  for (const [seat, index] of [[host, 0], [guest, 1]]) {
    const snap = await seat.snapshot(), d = snap.state?.decision;
    if (!d || Number(d.player) !== index || snap.multiplayer.submittingAction) continue;
    let command = chooseCommand(d);
    if (d.kind === 'priority' && !cast) {
      const down = d.actions.find(a => a.kind === 'cast_spell' && a.payment_proven !== false && JSON.stringify(a.action_ref).includes('face_down'));
      if (down) { cast = { seat, index }; command = { type: 'priority_action', action_ref: down.action_ref }; log('CAST', snap.state.turn_number, JSON.stringify(down.action_ref)); }
    } else if (d.kind === 'mana_payment') {
      const p = snap.state.mana_payment; if (!p?.can_confirm) continue;
      command = { type: 'mana_payment', response: { action: 'confirm', plan_id: p.plan_id, request_hash: p.request_hash } }; log('PAY');
    }
    if (command) await seat.lobby('submitMultiplayerCommand', command, 'x').catch(e => log('REJECT', String(e).slice(0, 400)));
  }
  if (cast) { after++; await new Promise(r => setTimeout(r, 150)); }
}
for (const seat of [host, guest]) { const s = await seat.snapshot();
  log(seat.name, JSON.stringify({ head: s.multiplayer.lastAppliedSequence, field: s.state.players.map(p => p.battlefield?.map(c => c.name)), d: s.state.decision?.kind, by: s.state.decision?.player, status: s.status, errors: s.errors?.filter(e => !/reconnect identity/.test(e)).slice(-3) }).slice(0, 1500)); }
await hub.dispose(); process.exit(0);
