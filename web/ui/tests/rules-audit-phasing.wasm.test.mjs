import assert from 'node:assert/strict';
import test from 'node:test';
import {WasmGame, castWithOmniscience, passPriority, registerCatalogCards} from './fixtures/rules-audit-game.mjs';
import {passToFirstMain} from './fixtures/native-game-setup.mjs';

function scenario(name, {battlefield, hand, counters}, run) {
  test(name, () => {
    const game = new WasmGame();
    try {
      const permanents = ['Omniscience', 'Plains', 'Plains', 'Plains', 'Grizzly Bears', ...battlefield];
      registerCatalogCards(game, [...new Set([...permanents, ...hand, 'Mountain'])]);
      game.resetEmpty(['Alice', 'Bob'], 20, 13);
      const placements = [
        ...permanents.map(cardName => ({cardName, zoneName: 'battlefield'})),
        ...hand.map(cardName => ({cardName, zoneName: 'hand'})),
      ].map(card => ({...card, playerIndex: 0, skipTriggers: true}));
      for (const playerIndex of [0, 1]) {
        for (let i = 0; i < 8; i++) placements.push({playerIndex, cardName: 'Mountain', zoneName: 'library', skipTriggers: true});
      }
      const ids = game.stagePuzzleCardsToZones(placements);
      const id = name => ids[placements.findIndex(card => card.cardName === name)];
      if (counters) game.addObjectCountersForSetup(BigInt(id('Grizzly Bears')), '+1/+1', 2);
      game.finishPuzzleSetup();
      let state = passToFirstMain(game);
      const object = name => game.exportPublicAuditCheckpoint().objects.find(o => o.id === Number(id(name)));
      const pass = () => { state = passPriority(game); };
      function ownPriority() {
        for (let i = 0; i < 2 && state.decision.player !== 0; i++) pass();
        assert.equal(state.decision.player, 0);
      }
      function targetsAndMana(target) {
        for (let i = 0; i < 5; i++) {
          const d = state.decision;
          if (d.kind === 'targets') {
            const entry = d.requirements[0].legal_targets.find(t => t.name === target || t.object === target);
            assert.ok(entry, JSON.stringify({target, legal: d.requirements[0].legal_targets}));
            state = game.dispatch({type: 'select_targets', targets: [entry]});
          } else if (d.kind === 'mana_payment') {
            state = game.dispatch({type: 'mana_payment', response: {action: 'confirm', plan_id: d.plan_id, request_hash: d.request_hash}});
          } else return;
        }
        assert.fail('Targets and mana payment did not complete');
      }
      function cast(card, target) {
        ownPriority();
        state = castWithOmniscience(game, state, id(card));
        targetsAndMana(target);
      }
      function activate(card, target) {
        ownPriority();
        const ability = state.decision.actions.find(a => a.action_ref.kind === 'activate_ability' && Number(a.object_id) === Number(id(card)));
        assert.ok(ability, card);
        state = game.dispatch({type: 'priority_action', action_ref: ability.action_ref});
        targetsAndMana(target);
      }
      function resolveOne() {
        assert.equal(state.decision.kind, 'priority');
        assert.ok(state.stack_objects.length);
        pass();
        pass();
      }
      function settle(target) {
        for (let i = 0; i < 30; i++) {
          if (state.decision.kind === 'targets') { targetsAndMana(target); continue; }
          if (state.decision.choice_kind === 'order') {
            state = game.dispatch({type: 'select_options', option_indices: state.decision.options.map(o => o.index)});
            continue;
          }
          if (state.decision.kind === 'priority' && !state.stack_objects.length) return;
          assert.equal(state.decision.kind, 'priority', JSON.stringify(state.decision));
          pass();
        }
        assert.fail('Stack did not finish resolving');
      }
      function chooseObject(name) {
        const d = state.decision;
        assert.equal(d.kind, 'select_objects', JSON.stringify(d));
        const candidate = d.candidates.find(o => o.name === name && o.legal);
        assert.ok(candidate, JSON.stringify(d.candidates));
        state = game.dispatch({type:'select_objects',object_ids:[candidate.id]});
      }
      run({game, id, object, state: () => state, activate, cast, settle, resolveOne, chooseObject, targetsAndMana});
    } finally {
      game.free();
    }
  });
}

const source = 'The Pandorica';
const bear = 'Grizzly Bears';
const exchange = 'Time and Tide';
const prison = {battlefield: [source, 'Voltaic Key'], hand: [exchange, 'Disenchant', 'Stifle', 'Reality Ripple']};

scenario('The Pandorica prohibits an explicit phase-in while it remains tapped', prison, t => {
  t.activate(source, bear);
  t.settle();
  assert.equal(t.object(bear).phasedOut, true);
  t.cast(exchange);
  t.settle();
  assert.equal(t.object(bear).phasedOut, true);
});

for (const event of ['leaves', 'untaps']) {
  scenario('The Pandorica puts a counterable phase-in trigger on the stack when it ' + event, prison, t => {
    t.activate(source, bear);
    t.settle();
    if (event === 'leaves') t.cast('Disenchant', source);
    else t.activate('Voltaic Key', source);
    t.resolveOne();
    const top = t.state().stack_objects[0];
    assert.equal(top?.ability_kind, 'Triggered');
    assert.equal(t.object(bear).phasedOut, true);
    t.cast('Stifle', top.target_object_id);
    t.settle();
    assert.equal(t.object(bear).phasedOut, true);
    if (event === 'untaps') {
      t.cast('Disenchant', source);
      t.resolveOne();
      assert.equal(t.state().stack_objects.length, 0);
      assert.equal(t.object(bear).phasedOut, true);
    }
    t.cast(exchange);
    t.settle();
    assert.equal(t.object(bear).phasedOut, false);
  });

  scenario('The Pandorica still phases its target out if the source ' + event + ' before resolution', prison, t => {
    t.activate(source, bear);
    if (event === 'leaves') t.cast('Disenchant', source);
    else t.activate('Voltaic Key', source);
    t.settle();
    assert.equal(t.object(bear).phasedOut, true);
    if (event === 'untaps') {
      t.cast('Disenchant', source);
      t.resolveOne();
      assert.equal(t.state().stack_objects[0]?.ability_kind, 'Triggered');
      t.settle();
    } else {
      t.cast(exchange);
      t.settle();
    }
    assert.equal(t.object(bear).phasedOut, false);
  });
}

scenario('Untapping and retapping The Pandorica in response ends the original tapped duration',
  {...prison, battlefield:[...prison.battlefield, 'Icy Manipulator', 'Plains']}, t => {
    t.activate(source, bear);
    t.activate('Voltaic Key', source);
    t.resolveOne();
    t.activate('Icy Manipulator', source);
    t.resolveOne();
    t.settle();
    assert.equal(t.object(source).tapped, true);
    assert.equal(t.object(bear).phasedOut, true);
    t.cast(exchange);
    t.settle();
    assert.equal(t.object(bear).phasedOut, false);
  });

scenario('Phasing out The Pandorica ends its continuous prohibition without triggering its return', prison, t => {
  t.activate(source, bear);
  t.settle();
  t.cast('Reality Ripple', source);
  t.settle();
  assert.equal(t.object(source).phasedOut, true);
  assert.equal(t.object(bear).phasedOut, true);
  t.cast(exchange);
  t.settle();
  assert.equal(t.object(bear).phasedOut, false);
});

const disciple = 'Disciple of Caelus Nin';
const oubliette = {battlefield: [], hand:['Oubliette', exchange, 'Disenchant', 'Planar Cleansing'], counters:true};
for (const mode of ['explicit return', 'enchantment leaves', 'prohibited return', 'simultaneous departure']) {
  const global = ['prohibited return', 'simultaneous departure'].includes(mode);
  scenario('Oubliette handles ' + mode + ' with the original creature and its counters', {...oubliette,battlefield:global?[disciple]:[]}, t => {
    t.cast('Oubliette');
    t.settle(bear);
    const card = t.object(bear);
    assert.equal(card.phasedOut, true);
    assert.equal(card.tapped, false);
    assert.ok(card.counters.some(c => c.amount === 2), JSON.stringify(card.counters));
    if (mode === 'explicit return') t.cast(exchange);
    else if (mode === 'simultaneous departure') t.cast('Planar Cleansing');
    else t.cast('Disenchant', 'Oubliette');
    t.settle();
    const after = t.object(bear);
    assert.equal(after.id, card.id);
    assert.deepEqual(after.counters, card.counters);
    assert.equal(after.phasedOut, mode === 'prohibited return');
    assert.equal(after.tapped, mode === 'enchantment leaves' || mode === 'simultaneous departure');
  });
}

scenario('Countering the Oubliette entry trigger leaves the creature phased in',
  {battlefield:[], hand:['Oubliette','Stifle']}, t => {
    t.cast('Oubliette');
    t.resolveOne();
    t.targetsAndMana(bear);
    const trigger = t.state().stack_objects[0];
    assert.equal(trigger.ability_kind, 'Triggered');
    t.cast('Stifle', trigger.target_object_id);
    t.settle();
    assert.equal(t.object(bear).phasedOut, false);
  });

scenario('Fallowsage phases back in tapped with Oubliette without a becomes-tapped trigger',
  {battlefield:['Fallowsage'], hand:['Oubliette','Disenchant']}, t => {
    t.cast('Oubliette');
    t.settle('Fallowsage');
    assert.equal(t.object('Fallowsage').phasedOut, true);
    t.cast('Disenchant','Oubliette');
    t.resolveOne();
    assert.equal(t.object('Fallowsage').phasedOut, false);
    assert.equal(t.object('Fallowsage').tapped, true);
    assert.equal(t.state().stack_objects.length, 0);
  });

scenario('Two Auras enchanting each other both phase out with Teferi’s Protection',
  {battlefield:[], hand:['Confiscate', 'Steal Enchantment', 'Aura Graft', "Teferi's Protection"]}, t => {
    t.cast('Confiscate', 'Omniscience');
    t.settle();
    t.cast('Steal Enchantment', 'Confiscate');
    t.settle();
    const onBoard = name => t.state().players[0].battlefield.find(c => c.name === name).id;
    const a = onBoard('Confiscate'), b = onBoard('Steal Enchantment');
    t.cast('Aura Graft', 'Confiscate');
    t.resolveOne();
    t.chooseObject('Steal Enchantment');
    t.settle();
    const current = id => t.game.exportPublicAuditCheckpoint().objects.find(o => o.id === id);
    assert.ok(current(a).attachments.includes(b) && current(b).attachments.includes(a));
    t.cast("Teferi's Protection");
    t.settle();
    assert.equal(current(a).phasedOut, true);
    assert.equal(current(b).phasedOut, true);
    passToFirstMain(t.game, {seat:0, turn:3});
    assert.equal(t.object('Omniscience').phasedOut, false);
    assert.equal(current(a).phasedOut, true);
    assert.equal(current(b).phasedOut, true);
  });

for (const {limited, withDisciple, caster} of [
  {limited:false,withDisciple:false,caster:0}, {limited:true,withDisciple:false,caster:0},
  {limited:false,withDisciple:true,caster:2}, {limited:true,withDisciple:true,caster:2},
]) {
  test((withDisciple ? 'Disciple of Caelus Nin prohibits phase-ins' : 'Time and Tide returns creatures') +
    ' within its controller’s ' + (limited ? 'limited' : 'unlimited') + ' range', () => {
    const game = new WasmGame();
    try {
      registerCatalogCards(game, [exchange, 'Breezekeeper', 'Omniscience', 'Mountain', disciple]);
      game.resetEmpty(['Alice', 'Bob', 'Carol', 'Dan'], 20, 19);
      if (limited) game.setLimitedRangeOfInfluence([1, 1, 1, 1]);
      const cards = [[caster, exchange, 'hand'], [caster, 'Omniscience', 'battlefield'],
        [1, 'Breezekeeper', 'battlefield'], [2, 'Breezekeeper', 'battlefield']];
      if (withDisciple) cards.push([0, disciple, 'battlefield']);
      for (let p = 0; p < 4; p++) {
        for (let i = 0; i < 6; i++) cards.push([p, 'Mountain', 'library']);
      }
      const ids = game.stagePuzzleCardsToZones(cards.map(([playerIndex, cardName, zoneName]) =>
        ({playerIndex, cardName, zoneName, skipTriggers:true})));
      game.finishPuzzleSetup();
      let s = game.uiState();
      for (let i = 0; i < 300; i++) {
        if (s.active_player === 2 && s.step === 'upkeep step' && s.decision?.player === caster) break;
        if (s.decision.kind === 'attackers' || s.decision.kind === 'blockers') {
          s = game.dispatch({type:'declare_'+s.decision.kind, declarations:[]});
        } else {
          assert.equal(s.decision.kind, 'priority');
          s = passPriority(game);
        }
      }
      assert.equal(s.step, 'upkeep step');
      assert.equal(s.active_player, 2);
      const phased = id => game.exportPublicAuditCheckpoint().objects.find(o => o.id === Number(id)).phasedOut;
      assert.equal(phased(ids[2]), true);
      assert.equal(phased(ids[3]), true);
      s = castWithOmniscience(game, s, ids[0]);
      for (let i = 0; s.stack_objects.length && i < 12; i++) s = passPriority(game);
      assert.equal(s.stack_objects.length, 0);
      assert.equal(phased(ids[2]), withDisciple);
      assert.equal(phased(ids[3]), withDisciple ? !limited : limited);
    } finally {
      game.free();
    }
  });
}
