import { test, withFullUiMatch, offeredAction } from './peerjs-resync-harness.js';
for (const n of [0, 1, 3]) test('gates '+n, {timeout:1200000}, async () => {
 await withFullUiMatch({hostDeckText:'60 Mountain',guestDeckText:'60 Mountain',hands:[{least:n},{least:0}],actor:0}, async m => {
  const seen={}; const start=(await m.settled()).views[0].multiplayer.lastAppliedSequence;
  const {views}=await m.playUntil('main', now=>{ const d=now.state.decision; seen[now.seat+':'+(d.private_gate||d.kind)+':'+(now.state.step||now.state.phase)]=(seen[now.seat+':'+(d.private_gate||d.kind)+':'+(now.state.step||now.state.phase)]||0)+1; return d.kind==='priority'&&Boolean(offeredAction(now.state,'play_land'))||undefined;});
  console.log('LOG', n, 'mulligans; sequence at start', start, 'at first main', views[0].multiplayer.lastAppliedSequence, JSON.stringify(seen));
 });
});
