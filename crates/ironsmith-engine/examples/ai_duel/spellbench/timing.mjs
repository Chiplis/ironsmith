// Aggregate Basilisk's priority preferences over a separate rotation. The
// spectator exports at most five actions. Compare only displayed actions.
import { readFile,writeFile,open } from 'node:fs/promises';
import { pathToFileURL } from 'node:url';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';

const [, , source, assets, output] = process.argv;
const { compileEngine,createEngine } = await import(pathToFileURL(resolve(source,'web/engine/engine.js')));
const load = async (name, digest) => {
  const file = await readFile(resolve(assets, name));
  if (createHash('sha256').update(file).digest('hex') !== digest) throw Error(name);
  return file;
};
const mod = await compileEngine(await load('engine.wasm.gz','d694ee9bcfb015f261c92442879af851c3d28593a4656ec86bb9771d46b99117'));
const bot = await createEngine(mod,await load('basilisk-3.bin','605b2e78701db20eb122b6eb8e0feaa3a8287ed4e42b072f474775a8e45f16dd'));
const decks = bot.request({op:'info'}).decks.map(d=>d.id);
// Optional second rotation for an outcome-only, browser-reproducible
// value model. Frame.state is *after* that frame's choice. Attribute
// the previous state to the current actor and discard the other hand.
if (process.argv[5] === '--outcomes') {
  const db = JSON.parse(await readFile(resolve(source, 'data/cards_v1.json'), 'utf8'));
  const lands = new Set(db.cards.filter(c => c.is_land).map(c => c.name));
  const dest = await open(output, 'wx');
  try {
    for (let i=0; i<512; i++) {
      const pair = [Math.floor(i/8)%8, i%8];
      const seed = 6282000+i;
      bot.request({op:'new_game', seed:String(seed), starting_seat:Math.floor(i/64)%2,
                   decks:pair.map(j => decks[j])});
      const game = bot.request({op:'play_out'});
      if (game.result.reason !== 'game_over') throw Error('Incomplete game '+seed);
      let last;
      const seen = [], rows = [];
      for (const {actor:p, active_seat:active, turn, state, forced} of game.frames) {
        const before = last;
        last = state;
        if (!before || before.stack.length || forced || seen[p]===turn) continue;
        const sides = [p,p^1].map(s => before.players[s]);
        const board = sides.map(a => [a.life, a.hand.length, a.battlefield.map(o =>
          [o.card, lands.has(o.card), o.power!==undefined, o.tapped, o.power??0, o.toughness??0])]);
        rows.push([p, active, turn, board, sides[0].hand.map(o => o.card), null]);
        seen[p] = turn;
      }
      await dest.write(JSON.stringify({seed, pair, winner:game.result.winner, rows})+'\n');
    }
  } finally {
    await dest.close();
  }
  process.exit(0);
}

const prefs = new Map();
for (let i=0;i<1024;i++){
  const pair=[decks[Math.floor(i/8)%8],decks[i%8]];
  bot.request({op:'new_game',seed:String(2836000+i),starting_seat:Math.floor(i/64)%2,decks:pair});
  const game = bot.request({op:'play_out'});
  let stack=[];
  for(const frame of game.frames){
    const {actor,active_seat,step,candidates=[],state}=frame;
    const enemy=stack.some(item=>item.controller!==actor);
    stack=state.stack;
    const pass=candidates.find(c=>c.label==='Pass');
    if (!pass) continue;
    const phase=enemy?'reply':actor===active_seat?(step==='main1'?'early':step==='main2'?'late':'combat'):'away';
    const grouped=new Map();
    for(const {label,p} of candidates){
      const parts=/^(Cast|Activate) (.+?)(?:'s ability)?$/.exec(label);
      if(!parts) continue;
      const key=[phase,parts[1],parts[2]].join('/');
      grouped.set(key,(grouped.get(key)||0)+p);
    }
    for (const [key,prob] of grouped){
      const entry=prefs.get(key)??[0,0];
      entry[0]++;
      entry[1]+=prob/(prob+pass.p);
      prefs.set(key,entry);
    }
  }
  if (i%64===63) {
    const rows=[...prefs].filter(([, [n]])=>n>=12).sort().map(([k,[n,s]])=>[k,Number(((s+2)/(n+4)).toFixed(4))]);
    await writeFile(output,JSON.stringify(Object.fromEntries(rows))+'\n');
    console.log(i+1,rows.length);
  }
}
