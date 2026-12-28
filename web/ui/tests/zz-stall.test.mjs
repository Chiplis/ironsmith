import { test, withFullUiMatch, offeredAction } from './zz-stall.js';
test('stall', {timeout:1500000}, async () => { await withFullUiMatch({hostDeckText:'60 Mountain',guestDeckText:'60 Mountain',hands:[{least:1},{}],actor:0}, async m => {
 await m.playUntil('main', now=> now.state.decision.kind==='priority' && Boolean(offeredAction(now.state,'play_land')) || undefined);
 const k='ZZSUBMIT'; m.pages.forEach((p,i)=>{ const l=p.__peerHarnessConsole.filter(x=>x.includes(k)&&x.includes('select_objects')&&x.includes('"object_ids":[]')); console.log('LOG seat',i,'gate answers',l.length,'by the page',l.filter(x=>/useAutomaticHandReveal/.test(x)).length, l[0]?.slice(0,900)); });
}); });
