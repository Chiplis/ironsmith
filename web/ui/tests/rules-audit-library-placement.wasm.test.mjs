import assert from 'node:assert/strict';
import {add, attack, beginCombat, player, reset, scenario} from './fixtures/combat-rules.mjs';
import {finishPuzzlePregame, passToFirstMain} from './fixtures/native-game-setup.mjs';
import {castWithOmniscience, passPriority} from './fixtures/rules-audit-game.mjs';

const creatures = ['Grizzly Bears', 'Benalish Hero', 'Ornithopter'];
const artifacts = ['Memnite', 'Ornithopter', 'Darksteel Myr'];
const lands = ['Island', 'Forest'];
const enchantments = ['Fervor', 'Glorious Anthem', "Gaea's Anthem"];

function start(game, spell, setup) {
  reset(game);
  add(game, 0, 'Omniscience');
  const id = add(game, 0, spell, 'hand');
  const targets = setup();
  finishPuzzlePregame(game);
  return {state: castWithOmniscience(game, passToFirstMain(game), id), targets};
}

// The ordering decision is separate from announcing targets and choosing an edge.
function resolve(game, initial, {targets = [], reverse = false, bottom = [], mode, hand, publicHand = false} = {}) {
  let state = initial;
  const orders = [];
  for (let i = 0; i < 80; i++) {
    if (state.decision.kind !== 'priority') {
      game.setPerspective(state.decision.player);
      state = game.uiState();
    }
    const d = state.decision;
    if (d.kind === 'priority') {
      if (!state.stack_objects.length) return orders;
      state = passPriority(game);
    } else if (d.kind === 'targets') {
      state = game.dispatch({type:'select_targets', targets: targets.map(object => ({kind:'object',object}))});
    } else if (d.kind === 'select_objects' && hand) {
      const choices = hand.map(name => d.candidates.find(o => o.name === name));
      assert.ok(choices.every(Boolean), JSON.stringify(d));
      state = game.dispatch({type:'select_objects', object_ids:choices.map(o=>Number(o.id))});
    } else {
      assert.equal(d.kind, 'select_options', JSON.stringify(d));
      const options = d.options;
      let selected;
      if (/order/i.test(d.description)) {
        // The other seat may watch resolution without inspecting the chooser's options.
        if (!publicHand) {
          game.setPerspective(1-d.player);
          const observer = game.uiState().decision;
          assert.ok(observer.options.every(o => o.object_id == null && !(o.related_object_ids?.length)
            && !options.some(choice => choice.description === o.description)),
            'private ordering options must not identify cards to the other player');
          game.setPerspective(d.player);
        }
        const sorted = [...options].sort((a,b)=>a.description.localeCompare(b.description));
        selected = reverse ? sorted.reverse() : sorted;
        const names = selected.map(o => o.description);
        orders.push({player:d.player, names:/bottom-most/i.test(d.description) ? names.reverse() : names});
      } else if (options.some(o=>/top of library/i.test(o.description))) {
        const edge = bottom.some(name => d.description.includes(name)) ? /bottom of library/i : /top of library/i;
        selected = options.filter(o => edge.test(o.description));
      } else if (mode) {
        selected = options.filter(o => mode.test(o.description));
      } else assert.fail(JSON.stringify(d));
      assert.ok(selected.length);
      state = game.dispatch({type:'select_options', option_indices:selected.map(o=>o.index)});
    }
  }
  assert.fail('The spell did not finish resolving.');
}

function rows(game, viewer, owner, names) {
  game.setPerspective(viewer);
  return game.uiState().players[owner].library_memory.filter(row=>names.includes(row.name));
}

function checkBlock(game, owner, names, first, ordered) {
  const known = rows(game, owner, owner, names);
  assert.equal(known.length, names.length);
  const actual = known.sort((a,b)=>a.position-b.position);
  assert.deepEqual(actual.map(row=>row.position), names.map((_,i)=>first+i));
  if (ordered) assert.deepEqual(actual.map(row=>row.name), ordered);
  const seen = rows(game, 1-owner, owner, names);
  assert.equal(seen.length, names.length);
  for (const row of seen) {
    assert.equal(row.range_start, first);
    assert.equal(row.range_end, first+names.length-1);
    if (names.length > 1) {
      assert.ok(row.position == null, 'other players know the block but not the order');
      assert.ok(row.id == null);
    }
  }
}

for (const [spell, names, top] of [
  ['Hallowed Burial',creatures,false], ['Terminus',creatures,false],
  ['Harmonic Convergence',enchantments,true],
]) {
  for (const reverse of [false,true]) {
    scenario(spell+' lets each owner choose '+(reverse?'reverse':'forward')+' library order',
      [spell,'Omniscience',...names], game => {
        const {state} = start(game,spell,()=>{
          for (const owner of [0,1]) for (const name of names) add(game,owner,name);
        });
        const orders = resolve(game,state,{reverse});
        assert.deepEqual(orders.map(o=>o.player), [0,1]);
        for (const owner of [0,1]) {
          const group = spell === 'Harmonic Convergence' && owner === 0 ? [...names,'Omniscience'] : names;
          assert.deepEqual([...orders[owner].names].sort(), [...group].sort());
          checkBlock(game,owner,group,top?0:10,orders[owner].names);
        }
      });
  }
  scenario(spell+' keeps the order private even when every card came from the battlefield',
    [spell,'Omniscience',...names], game=>{
      const {state}=start(game,spell,()=>{for(const name of names)add(game,1,name);});
      resolve(game,state);
      checkBlock(game,1,names,top?0:10);
    });
}

for (const [spell,names] of [['Plow Under',lands],['Rebuking Ceremony',artifacts.slice(0,2)]]) {
  for (const shared of [false,true]) {
    scenario(spell+' with two targets belonging to '+(shared?'one owner':'different owners'),
      [spell,'Omniscience',...names], game=>{
        const owners = shared ? [1,1] : [1,0];
        const {state,targets}=start(game,spell,()=>names.map((name,i)=>add(game,owners[i],name)));
        const order=resolve(game,state,{targets,reverse:true});
        assert.deepEqual(order.map(o=>o.player),shared?[1]:[]);
        if (shared) checkBlock(game,1,names,0,order[0].names);
        else names.forEach((name,i)=>checkBlock(game,owners[i],[name],0,[name]));
      });
  }
}

for (const [spell,names,draws] of [
  ['Reinforcements',creatures,false],['Bone Harvest',creatures,false],
  ['Footbottom Feast',creatures,true], ['Gravepurge',creatures,true],
  ['Forever Young',creatures,true], ['Frantic Salvage',artifacts,true],
]) {
  for (const count of [1,3]) {
    scenario(spell+' resolves with '+count+' chosen graveyard card'+(count===1?'':'s'),
      [spell,'Omniscience',...names], game=>{
        const selected=names.slice(0,count);
        const {state,targets}=start(game,spell,()=>selected.map(name=>add(game,0,name,'graveyard')));
        const order=resolve(game,state,{targets,reverse:true});
        assert.deepEqual(order.map(o=>o.player),count===1?[]:[0]);
        const sorted=count===1?selected:order[0].names;
        if (!draws) return checkBlock(game,0,selected,0,sorted);
        game.setPerspective(0);
        assert.ok(game.uiState().players[0].hand_cards.some(o=>o.name===sorted[0]),'draw the chosen top card');
        const rest=rows(game,0,0,sorted.slice(1)).sort((a,b)=>a.position-b.position);
        assert.deepEqual(rest.map(o=>o.name),sorted.slice(1));
        assert.deepEqual(rest.map(o=>o.position),rest.map((_,i)=>i));
        assert.deepEqual(rows(game,1,0,names),[],'a hidden draw cannot tell another player which card was drawn');
      });
  }
}

for (const bottoms of [[],[creatures[0]],[creatures[1],'Memnite'],[...creatures,'Memnite']]) {
  scenario('Aetherspouts independently orders the groups with '+bottoms.length+' attackers sent to the bottom',
    ['Aetherspouts','Omniscience',...creatures,'Memnite'], game=>{
      reset(game); add(game,0,'Fervor'); add(game,1,'Omniscience');
      const spell=add(game,1,'Aetherspouts','hand');
      const names=[...creatures,'Memnite'];
      const ids=names.map(name=>add(game,0,name));
      beginCombat(game);
      let state=attack(game,ids.map(id=>[id,player(1)]));
      while(state.decision.kind==='priority' && state.decision.player!==1)state=passPriority(game);
      const orders=resolve(game,castWithOmniscience(game,state,spell),{reverse:true,bottom:bottoms});
      const tops=names.filter(n=>!bottoms.includes(n));
      const groups=[tops,bottoms].filter(group=>group.length);
      assert.equal(orders.length,groups.filter(group=>group.length>1).length);
      for(const group of groups) {
        const ordered = group.length === 1 ? group : orders.find(o=>o.names.includes(group[0])).names;
        assert.deepEqual([...ordered].sort(),[...group].sort());
        checkBlock(game,0,group,group===tops?0:10+tops.length,ordered);
      }
    });
}

for (const spell of ['Valakut Awakening','Into the Fire','Brainstorm','Brainsurge']) {
  const top = spell === 'Brainstorm' || spell === 'Brainsurge';
  for (const reverse of [false,true]) {
    scenario(spell+' keeps the '+(reverse?'reverse':'forward')+' order of cards from hand private',
      [spell,'Omniscience',...creatures], game=>{
        const hand = creatures.slice(0,2);
        const {state}=start(game,spell,()=>{for (const name of hand)add(game,0,name,'hand');});
        const order=resolve(game,state,{hand,reverse,mode:spell==='Into the Fire'?/bottom of your library/i:undefined});
        assert.equal(order.length,1);
        assert.deepEqual([...order[0].names].sort(),[...hand].sort());
        const known=rows(game,0,0,hand).sort((a,b)=>a.position-b.position);
        const librarySize=game.uiState().players[0].library_size;
        assert.deepEqual(known.map(row=>row.position),top?[0,1]:[librarySize-2,librarySize-1]);
        assert.deepEqual(known.map(row=>row.name),order[0].names);
        assert.deepEqual(rows(game,1,0,hand),[]);
      });
  }
}

for (const reveal of ['Telepathy', 'Wandering Eye', 'Revelation']) {
  for (const spell of ['Valakut Awakening', 'Into the Fire', 'Brainstorm', 'Brainsurge']) {
    scenario(spell+' returns known cards from a hand revealed by '+reveal,
      [reveal,spell,'Omniscience',...creatures], game=>{
        const hand = creatures.slice(0,2);
        const {state} = start(game,spell,()=>{
          add(game,1,reveal);
          for (const name of hand) add(game,0,name,'hand');
        });
        const order = resolve(game,state,{hand,publicHand:true,mode:spell==='Into the Fire'?/bottom of your library/i:undefined});
        const top = spell === 'Brainstorm' || spell === 'Brainsurge';
        const size = game.uiState().players[0].library_size;
        checkBlock(game,0,hand,top?0:size-hand.length,order[0]?.names);
      });
  }
}

for (const [spell,position] of [
  ...['Excommunicate','Forced Retreat','Grasp of Phantoms','Griptide','Repel','Roil Spout',
    'Temporal Eddy','Time Ebb','Totally Lost','Vanishment','Banishment Decree','Temporal Spring',
    'Set Adrift','Submerge','Ether Well','Run Out of Town'].map(name=>[name,0]),
  ['Oust',1],['Banishing Stroke',10],['Run Out of Town',10],
]) {
  scenario(spell+' publicly identifies a departing face-down permanent at library position '+(position+1),
    [spell,'Ixidron','Grizzly Bears','Omniscience'],game=>{
      reset(game); add(game,0,'Omniscience'); const subject=add(game,1,'Grizzly Bears');
      const ixidron=add(game,0,'Ixidron','hand'), tuck=add(game,0,spell,'hand');
      finishPuzzlePregame(game);
      resolve(game,castWithOmniscience(game,passToFirstMain(game),ixidron));
      assert.ok(game.uiState().players[1].battlefield.some(o=>o.face_down));
      const before=game.uiState().players[1].library_size;
      resolve(game,castWithOmniscience(game,game.uiState(),tuck),{
        targets:[subject],bottom:position===10?['']:[],
      });
      assert.equal(game.uiState().players[1].library_size,before+1);
      checkBlock(game,1,['Grizzly Bears'],position,['Grizzly Bears']);
    });
}
