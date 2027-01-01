import test from 'node:test';
import assert from 'node:assert/strict';
import { createPriorityPolicy, abilityKey, booleanChoice } from '../src/lib/priority-policy.js';
import { createPriorityStops } from '../src/lib/priority-stops.js';
const pass = { kind: 'pass_priority', index: 0, action_ref: { kind: 'pass_priority' } };
const base = (extra = {}) => ({ perspective: 0, active_player: 0, turn_number: 1, phase: 'FirstMain', step: null,
 stack_size: 0, stack_objects: [], decision: { kind: 'priority', player: 0, actions: [pass], can_act: true }, ...extra });
function setup() { const stops = createPriorityStops({ resolveMode: 'manual' }); return { stops, policy: createPriorityPolicy({ stops }) }; }
const entry = (extra = {}) => ({ id: 10, controller: 1, ability_kind: 'Triggered', source_stable_id: 25,
 inspect_object_id: 6, name: 'Soul Warden', automation_identity: 'trigger:123', ...extra });
const stack = (top = entry()) => base({ stack_size: 1, stack_objects: [top] });
test('normal stops wait without a timer; off steps pass; opponent additions stop', () => {
 const { policy, stops } = setup(); assert.equal(policy.evaluate(base()), null); assert.equal(stops.getSnapshot().window, null);
 assert.ok(policy.evaluate(base({ phase: 'Beginning', step: 'Upkeep' }))); assert.equal(policy.evaluate(stack()), null);
 assert.equal(policy.evaluate(stack(entry({ controller: 0 }))), null);
});
test('default pauses follow the local seat and wait for playability only at conditional stops', () => {
 const { policy } = setup();
 for (const active_player of [2, 0, 3]) {
  const ownTurn = active_player === 2;
  for (const [phase, step, mode] of [
   ['FirstMain', null, 'can_act'],
   ['NextMain', null, ownTurn ? 'can_act' : 'off'],
   ['Ending', 'End', ownTurn ? 'off' : 'can_act'],
  ]) {
   const state = base({ perspective: 2, active_player, phase, step,
    decision: { kind: 'priority', player: 2, actions: [pass], can_act: null } });
   const label = `player ${active_player}, ${phase}`;
   assert.equal(policy.needsAnalysis(state), mode === 'can_act', label);
   assert.equal(policy.evaluate(state) === null, mode !== 'off', label);
   assert.equal(policy.evaluate(state, false) === null, false, label);
   assert.equal(policy.evaluate(state, true) === null, mode !== 'off', label);
  }
 }
});
test('passing releases a stop; casting does not consume main phase', () => {
 const { policy, stops } = setup(); stops.beforeCommand({ type: 'priority_action', action_ref: { kind: 'cast_spell' } }, base());
 assert.equal(policy.evaluate(base()), null); stops.beforeCommand({ type: 'priority_action', action_ref: pass.action_ref }, base()); assert.ok(policy.evaluate(base()));
});
test('response yield pauses for opposition and cancels on a game action', () => {
 const { policy } = setup(); policy.start('responses', base()); assert.ok(policy.evaluate(base())); assert.equal(policy.evaluate(stack()), null);
 policy.beforeCommand({ type: 'priority_action', action_ref: { kind: 'cast_spell' } }, stack()); assert.equal(policy.status(base()).yield, null);
});
for (const mode of ['turn','responses','until','no_play']) test(`${mode} never guesses incomplete combat data, targets, discards or payment`, () => {
 const { policy } = setup(); policy.start(mode, base(), { key: 'phase:End', player: 0 });
 for (const kind of ['attackers','blockers','select_objects','targets','mana_payment','select_options']) assert.equal(policy.evaluate(base({ decision: { kind, player: 0 } })), null);
});
test('through-turn resumes after required choices and expires next turn', () => {
 const { policy } = setup(); policy.start('turn', base()); assert.ok(policy.evaluate(stack()));
 assert.equal(policy.evaluate(base({ decision: { kind: 'attackers', player: 0 } })), null); assert.ok(policy.evaluate(base())); assert.equal(policy.evaluate(base({ turn_number: 2 })), null);
});
test('no-play requires known legal analysis and persists across turns', () => {
 const { policy } = setup(); policy.start('no_play', base());
 for (const can_act of [true, null]) assert.equal(policy.evaluate(base({ decision: { kind: 'priority', player: 0, actions: [pass], can_act } })), null);
 assert.ok(policy.evaluate(base(), false)); assert.ok(policy.evaluate(base({ turn_number: 2 }), false));
});
test('future stop is seat-specific and overrides an off preference', () => {
 const { policy } = setup(); policy.start('until', base(), { player: 1, key: 'phase:End' });
 assert.ok(policy.evaluate(base({ phase: 'Ending', step: 'End' })));
 assert.equal(policy.evaluate(base({ turn_number: 2, active_player: 1, phase: 'Ending', step: 'End' })), null);
});
test('current-phase target waits for next occurrence rather than stack changes', () => {
 const { policy } = setup(); policy.start('until', base(), { player: 0, key: 'phase:Main' }); assert.ok(policy.evaluate(stack()));
 policy.observe(base({ phase: 'Combat', step: 'BeginCombat' })); assert.equal(policy.evaluate(base({ turn_number: 3 })), null);
});
test('Ctrl hold survives payment and stops when the action reaches the stack', () => {
 const { policy } = setup(); policy.setStackMode('pass', base()); policy.beforeCommand({ type: 'priority_action', action_ref: { kind: 'cast_spell' } }, base(), { maintain: true });
 assert.equal(policy.evaluate(base({ decision: { kind: 'mana_payment', player: 0 } })), null);
 policy.beforeCommand({ type: 'mana_payment' }, base()); const state = stack(entry({ controller: 0 })); assert.equal(policy.evaluate(state), null);
 policy.beforeCommand({ type: 'priority_action', action_ref: pass.action_ref }, state); assert.ok(policy.evaluate(state));
});
test('clear stops immediately, clears preferences, and preserves phase stops', () => {
 const { policy, stops } = setup(); stops.setStop('phase:End','can_act',base(),1); policy.start('turn',base());
 policy.setRule(entry(),'source',{ yield: true, answer: 'yes' },base()); policy.setGroupTriggers(true,base()); policy.clear(base());
 assert.equal(policy.evaluate(base()),null); assert.equal(policy.status(base()).rules.length,0); assert.equal(policy.status(base()).groupTriggers,false);
 assert.equal(stops.getSnapshot().stops['player:1:phase:End'],'can_act');
});
test('source and name preferences use structural identities and expire when requested', () => {
 const { policy } = setup(); policy.setRule(entry(),'source',{ yield: true },base()); assert.ok(policy.evaluate(stack()));
 assert.equal(policy.evaluate(stack(entry({ automation_identity:'trigger:999' }))),null);
 assert.equal(policy.evaluate(stack(entry({ source_stable_id:26 }))),null);
 assert.equal(abilityKey(entry({ automation_identity:null })),null);
 policy.setRule(entry(),'name',{ yield:true },base(),true); assert.ok(policy.evaluate(stack(entry({ source_stable_id:26 }))));
 assert.equal(policy.evaluate({ ...stack(entry({ source_stable_id:26 })),turn_number:2 }),null);
});
test('yes/no uses native indices and only answers Boolean choices of the resolving source', () => {
 const { policy } = setup(); const decision = { kind:'select_options',choice_kind:'boolean',player:0,source_id:6,options:[{index:1,legal:true},{index:0,legal:true}] };
 const state=base({decision,resolving_stack_object:entry()}); policy.setRule(entry(),'source',{answer:'yes'},state);
 assert.deepEqual(policy.evaluate(state).option_indices,[1]); assert.equal(policy.evaluate({...state,decision:{...decision,source_id:7}}),null);
 assert.equal(policy.evaluate({...state,decision:{...decision,choice_kind:'modes'}}),null);
 assert.equal(booleanChoice({...decision,options:[{index:1,legal:false}]},true),null); assert.deepEqual(booleanChoice(decision,false).option_indices,[0]);
});
test('identical target-free trigger ordering is opt-in and mixed groups remain manual', () => {
 const {policy}=setup(); const state=base({decision:{kind:'select_options',choice_kind:'trigger_order',player:0,
 options:[{index:2,automation_identity:'trigger:1'},{index:4,automation_identity:'trigger:1'}]}});
 assert.equal(policy.evaluate(state),null); policy.setGroupTriggers(true,state); assert.deepEqual(policy.evaluate(state).option_indices,[2,4]);
 state.decision.options[1].automation_identity=null; assert.equal(policy.evaluate(state),null);
});
test('full control wins; remote seats and loop shortcuts cannot be automated', () => {
 const {policy}=setup(); policy.start('turn',base()); policy.setFullControl(true,base()); assert.equal(policy.evaluate(base()),null);
 policy.setFullControl(false,base()); assert.equal(policy.evaluate(base({decision:{kind:'priority',player:1,actions:[pass]}})),null);
 assert.equal(policy.evaluate(base({loop_shortcut:{}})),null);
});

test('mixed trigger groups stay manually ordered but duplicates move together', async () => {
 const {groupedTriggerOrder}=await import('../src/lib/priority-policy.js');
 const decision={choice_kind:'trigger_order',options:[{index:0,automation_identity:'a'},{index:1,automation_identity:'b'},{index:2,automation_identity:'a'},{index:3}]};
 assert.deepEqual(groupedTriggerOrder(decision,[0,1,2,3]),[0,2,1,3]);
});

test('no-play ignores mana abilities alone but stops for payable spells and non-mana abilities',()=>{
 const {policy}=setup();policy.start('no_play',base());
 const state=base({decision:{kind:'priority',player:0,can_act:false,analysis_complete:true,
 actions:[pass,{kind:'activate_mana_ability',index:1,payment_proven:true}]}});
 assert.ok(policy.evaluate(state));
 for (const kind of ['cast_spell', 'activate_ability']) {
  state.decision.actions=[pass,{kind:'activate_mana_ability',index:1},{kind,index:2,payment_proven:true}];
  state.decision.can_act=true;
  assert.equal(policy.evaluate(state),null);
 }
 state.decision.can_act=false;
 state.decision.actions=[pass];state.decision.analysis_complete=false;
 assert.equal(policy.evaluate(state),null);
});

test('touch-accessible hold-next-action waits for an actual cast rather than holding immediately',()=>{
 const {policy}=setup(); policy.holdNextAction(true,base());
 assert.ok(policy.evaluate(base({phase:'Beginning',step:'Upkeep'})));
 policy.beforeCommand({type:'priority_action',action_ref:{kind:'cast_spell'}},base());
 assert.equal(policy.evaluate(stack(entry({controller:0}))),null);
 assert.equal(policy.status(base()).holdNextAction,false);
});
test('a new game clears match-scoped preferences',()=>{
 const {policy}=setup(); policy.observe(base({turn_number:9}));policy.setRule(entry(),'source',{yield:true},base({turn_number:9}));
 assert.equal(policy.status(base()).rules.length,0);
});
test('manual mixed-group movement preserves the order within each group',async()=>{
 const {moveTriggerGroup}=await import('../src/lib/priority-policy.js');
 const decision={choice_kind:'trigger_order',options:[{index:0,automation_identity:'a'},{index:1,automation_identity:'b'},{index:2,automation_identity:'a'}]};
 assert.deepEqual(moveTriggerGroup(decision,[0,2,1],0,1),[1,0,2]);
});

test('hold-next-action survives mulligans, land plays and mana production',()=>{
 const {policy}=setup();policy.holdNextAction(true,base());
 for(const kind of ['keep_opening_hand','play_land','activate_mana_ability']) {
  policy.beforeCommand({type:'priority_action',action_ref:{kind}},base());
  assert.equal(policy.status(base()).holdNextAction,true);
 }
});

test('next-end-step yield reaches the next player when requested during cleanup',()=>{
 const {policy}=setup();policy.start('until',base({phase:'Ending',step:'Cleanup'}),{key:'phase:End',anyPlayer:true});
 assert.equal(policy.evaluate(base({phase:'Ending',step:'End',active_player:1,turn_number:2})),null);
});
test('temporary ability yields do not shorten a permanent optional-answer preference',()=>{
 const {policy}=setup();policy.setRule(entry(),'source',{answer:'yes'},base());
 policy.setRule(entry(),'source',{yield:true},base(),true);
 const rules=policy.status(base({turn_number:2})).rules;
 assert.equal(rules.length,1);assert.equal(rules[0].answer,'yes');
});

test('an explicit wait rule stops an own trigger and can be changed back to yield', () => {
 const { policy } = setup();
 policy.setStackMode('pass', base());
 const own = entry({ controller: 0 });
 policy.setRule(own, 'source', { yield: false }, base());
 assert.equal(policy.evaluate(stack(own)), null);
 assert.ok(policy.evaluate(stack(entry({ controller: 0, automation_identity: 'trigger:other' }))));
 policy.setRule(own, 'source', { yield: true }, base());
 assert.ok(policy.evaluate(stack(own)));
});


test('stack modes default to countdown, and pass is explicit for either controller', () => {
 const {policy}=setup();
 assert.equal(policy.status(base()).stackMode,'countdown');
 for (const controller of [0,1]) assert.equal(policy.evaluate(stack(entry({controller}))),null);
 policy.setStackMode('pass',base());
 for (const controller of [0,1]) assert.ok(policy.evaluate(stack(entry({controller}))));
 policy.setStackMode('hold',base());assert.equal(policy.evaluate(stack()),null);
 assert.equal(policy.status(base({perspective:1})).stackMode,'countdown');
});

test('countdown arms a single window, and hold/full control/ability overrides cancel it', () => {
 const {policy,stops}=setup();const state=stack();
 assert.equal(policy.evaluate(state),null);
 const first=stops.getSnapshot().window;assert.equal(first.kind,'policy-resolve');
 policy.evaluate(state);assert.equal(stops.getSnapshot().window.id,first.id);
 policy.setStackMode('hold',state);assert.equal(stops.getSnapshot().window,null);
 policy.setRule(entry(),'source',{yield:'countdown'},state);policy.evaluate(state);
 assert.equal(stops.getSnapshot().window.kind,'policy-resolve');
 policy.setFullControl(true,state);assert.equal(stops.getSnapshot().window,null);
 assert.equal(policy.evaluate(state),null);
 policy.setFullControl(false,state);policy.evaluate(state);
 policy.setRule(entry(),'source',{yield:false},state);assert.equal(policy.evaluate(state),null);
 assert.equal(stops.getSnapshot().window,null);
 policy.setRule(entry(),'source',{yield:true},state);assert.ok(policy.evaluate(state));
});

test('End turn in an AI duel waits only for pending card views', () => {
 const { policy } = setup();
 const view = { zone: 'Library', card_ids: [10], inspector_only: false };
 const state = base({ duel_ai_seat: 1, viewed_cards: { ...view, acknowledged: true } });
 policy.start('turn', state);
 assert.deepEqual(policy.evaluate(state), {
   type: 'priority_action', action_index: pass.index, action_ref: pass.action_ref,
 });
 for (const pending of [view, { ...view, acknowledged: false }]) {
   assert.equal(policy.evaluate({ ...state, viewed_cards: pending }), null);
 }
});
test('End turn declares no attackers but pauses for mandatory attacks and required choices', () => {
 const { policy } = setup();
 const combat = (extra = {}) => base({ phase: 'Combat', step: 'DeclareAttackers',
   decision: { kind: 'attackers', player: 0, attacker_options: [{ creature: 10, must_attack: false }], ...extra } });
 assert.equal(policy.evaluate(combat()), null);
 policy.start('turn', base());
 assert.deepEqual(policy.evaluate(combat()), { type: 'declare_attackers', declarations: [] });
 assert.equal(policy.evaluate(combat({ attacker_options: [{ creature: 10, must_attack: true }] })), null);
 assert.equal(policy.evaluate(combat({ kind: 'blockers' })), null);
 for (const kind of ['targets', 'select_objects', 'select_options', 'mana_payment']) {
   assert.equal(policy.evaluate(combat({ kind })), null);
 }
 policy.setFullControl(true, base());
 assert.equal(policy.evaluate(combat()), null);
 policy.setFullControl(false, base());
 assert.equal(policy.evaluate(combat({ player: 1 })), null);
 assert.equal(policy.evaluate({ ...combat(), active_player: 1 }), null);
 policy.clear(base());
 assert.equal(policy.evaluate(combat()), null);
 policy.start('turn', base());
 assert.deepEqual(policy.evaluate(combat()), { type: 'declare_attackers', declarations: [] });
 assert.equal(policy.evaluate({ ...combat(), turn_number: 2 }), null);
 policy.start('responses', base());
 assert.equal(policy.evaluate(combat()), null);
});

const attackDecision = (options = [{ creature: 10, valid_targets: [{ kind: 'player', player: 1 }], must_attack: false }]) => base({
 phase: 'Combat', step: 'DeclareAttackers', decision: { kind: 'attackers', player: 0, attacker_options: options },
});
test('End turn skips optional attackers despite participation and combat stops', () => {
 const { policy, stops } = setup(); const state = attackDecision();
 stops.setStop('step:DeclareAttackers', 'can_act', state, 0);
 policy.start('turn', base());
 assert.deepEqual(policy.evaluate(state), { type: 'declare_attackers', declarations: [] });
 const [optional] = state.decision.attacker_options;
 assert.equal(policy.evaluate(attackDecision([optional, { ...optional, creature: 11, must_attack: true }])), null);
 policy.clear(state);
 assert.equal(policy.evaluate(state), null);
});
test('attack protection stops legal attacks unless disabled or ending the turn', () => {
 const { policy } = setup(); const state = attackDecision();
 assert.equal(policy.evaluate(state), null);
 policy.start('turn', state);
 assert.deepEqual(policy.evaluate(state), { type: 'declare_attackers', declarations: [] });
 policy.clear(state);
 policy.setCombatParticipationStop('attackers', false, state);
 assert.deepEqual(policy.evaluate(state), { type: 'declare_attackers', declarations: [] });
 policy.setCombatParticipationStop('attackers', true, state);
 assert.equal(policy.evaluate(state), null);
});
test('every configured combat stop preserves attack declaration, including conditional and scoped stops', () => {
 for (const key of ['phase:Combat', 'step:BeginCombat', 'step:DeclareAttackers', 'step:DeclareBlockers', 'step:FirstStrikeDamage', 'step:CombatDamage', 'step:EndCombat']) {
  const mode = 'can_act';
  const { policy, stops } = setup(); const state = attackDecision();
  policy.setCombatParticipationStop('attackers', false, state);
  stops.setStop(key, mode, state, 0);
  assert.equal(policy.evaluate(state), null, `${key}: ${mode}`);
  stops.setStop(key, 'off', state, 0);
  stops.setStop(key, mode, state, 1);
  assert.ok(policy.evaluate(state), 'another player’s combat stop does not apply');
 }
});
test('combat protection uses legal options, preserves required attacks and unknown data', () => {
 const { policy } = setup();
 assert.ok(policy.evaluate(attackDecision([])));
 assert.ok(policy.evaluate(attackDecision([{ creature: 10, valid_targets: [] }])));
 policy.setCombatParticipationStop('attackers', false, base());
 assert.equal(policy.evaluate(attackDecision([{ creature: 10, valid_targets: [{ player: 1 }], must_attack: true }])), null);
 assert.equal(policy.evaluate(attackDecision([{ creature: 10 }])), null);
 policy.setFullControl(true, base());
 assert.equal(policy.evaluate(attackDecision()), null);
});
test('empty fields no longer override phase stops or full control', () => {
 const { policy, stops } = setup();
 const state = base({ phase: 'Combat', step: 'BeginCombat', players: [{ id: 0, battlefield: [] }] });
 stops.setStop('phase:Combat', 'can_act', state, 0);
 assert.equal(policy.evaluate(state), null);
 stops.setStop('phase:Combat', 'off', state, 0);
 assert.ok(policy.evaluate(state));
 policy.setFullControl(true, state);
 assert.equal(policy.evaluate(state), null);
});
test('blocker protection holds legal blocks; disabling retains normal blocker decisions', () => {
 const { policy } = setup();
 const state = base({ phase: 'Combat', step: 'DeclareBlockers', active_player: 1,
  decision: { kind: 'blockers', player: 0, blocker_options: [{ valid_blockers: [10] }] } });
 policy.start('turn', state);
 assert.equal(policy.evaluate(state), null);
 policy.setCombatParticipationStop('blockers', false, state);
 assert.equal(policy.evaluate(state), null);
 assert.equal(policy.status(state).stopWithAttackers, true);
 assert.equal(policy.status(state).stopWithBlockers, false);
});

test('activated inspector preferences apply to stack copies and optional resolution choices', () => {
 const { policy } = setup();
 const ability = entry({ ability_kind: 'Activated', automation_identity: 'activated:definition:123', name: 'Test Artifact' });
 policy.setRule(ability, 'source', { yield: true, answer: 'yes' }, base());
 assert.ok(policy.evaluate(stack({ ...ability, id: 99 })));
 assert.equal(policy.evaluate(stack({ ...ability, automation_identity: 'activated:definition:other' })), null);
 const resolving = base({ resolving_stack_object: { ...ability, id: 99 }, decision: {
   kind: 'select_options', player: 0, source_id: ability.inspect_object_id, choice_kind: 'boolean',
   options: [{ index: 0 }, { index: 1 }],
 } });
 assert.deepEqual(policy.evaluate(resolving), { type: 'select_options', option_indices: [1] });
});

test('remembered coin calls persist by seat, follow face rather than index, and repeat across flips', () => {
 const values = new Map();
 const storage = { getItem: key => values.get(key), setItem: (key, value) => values.set(key, value) };
 const policy = createPriorityPolicy({ storage });
 const coin = base({ decision: { kind: 'select_options', player: 0, min: 1, max: 1,
   options: [{ index: 7, description: 'Tails' }, { index: 9, description: 'Heads' }] } });
 assert.equal(policy.evaluate(coin), null);
 policy.setCoinChoice('Heads', coin);
 for (const snapshot_id of [1, 2, 3]) {
   assert.deepEqual(policy.evaluate({ ...coin, snapshot_id }), { type: 'select_options', option_indices: [9] });
 }
 const restored = createPriorityPolicy({ storage });
 assert.deepEqual(restored.evaluate(coin), { type: 'select_options', option_indices: [9] });
 assert.equal(restored.evaluate({ ...coin, perspective: 1 }), null);
 assert.equal(restored.evaluate({ ...coin, perspective: 1, decision: { ...coin.decision, player: 1 } }), null);
 restored.setFullControl(true, coin);
 assert.equal(restored.evaluate(coin), null);
 restored.setFullControl(false, coin);
 restored.clear(coin);
 assert.equal(restored.evaluate(coin), null);
 assert.equal(createPriorityPolicy({ storage }).evaluate(coin), null);
});

test('remembered coin calls do not answer unrelated, optional, repeatable, or illegal choices', () => {
 const policy = createPriorityPolicy({ storage: null });
 policy.setCoinChoice('Tails', base());
 const decision = { kind: 'select_options', player: 0, min: 1, max: 1,
   options: [{ index: 0, description: 'Heads' }, { index: 1, description: 'Tails' }] };
 for (const change of [
   { min: 0 }, { max: 2 }, { repeatable: true },
   { options: [{ index: 0, description: 'Yes' }, { index: 1, description: 'No' }] },
   { options: [decision.options[0], { ...decision.options[1], legal: false }] },
 ]) assert.equal(policy.evaluate(base({ decision: { ...decision, ...change } })), null);
 assert.equal(policy.evaluate(base({ decision, game_over: {} })), null);
});

test('Next Turn ends on any stack addition, including a friendly trigger while another seat acts', () => {
 for (const controller of [0, 1]) {
  const { policy, stops } = setup();
  const state = base({ active_player: 1 });
  policy.start('next_turn', state);
  assert.ok(policy.evaluate(state));
  assert.equal(policy.evaluate({ ...state, decision: { kind: 'blockers', player: 0 } }), null);
  const response = { ...stack(entry({ controller })), active_player: 1 };
  policy.observe({ ...response, decision: { ...response.decision, player: 1 } });
  assert.equal(policy.status(response).yield, null);
  assert.equal(policy.evaluate(response, null), null);
  assert.equal(policy.evaluate(response, true), null);
  assert.equal(stops.getSnapshot().window, null);
  assert.equal(policy.evaluate(response, false), null);
  assert.equal(stops.getSnapshot().window.duration, 1000);
  assert.equal(policy.evaluate(state), null, 'normal phase stops resume');
 }
});

test('Next Turn expires at the turn boundary and Hold Priority keeps other preferences', () => {
 const { policy } = setup();
 const state = base({ active_player: 1, phase: 'Beginning', step: 'Upkeep' });
 policy.start('next_turn', base());
 assert.equal(policy.status(base()).yield, null);
 policy.start('next_turn', state);
 assert.equal(policy.status({ ...state, turn_number: 2 }).yield, null);
 const next = { ...state, turn_number: 2 };
 policy.setCoinChoice('Heads', next);
 policy.start('next_turn', next);
 policy.cancelNextTurn({ ...next, decision: { ...next.decision, player: 1 } });
 assert.equal(policy.evaluate(next), null);
 assert.equal(policy.status(next).coinChoice, 'Heads');
 assert.equal(policy.status(next).yield, null);
});

test('only a confirmed lack of plays shortens the stack countdown', () => {
 let clock = 0;
 const stops = createPriorityStops({ now: () => clock });
 const policy = createPriorityPolicy({ stops });
 const state = stack();
 policy.evaluate(state, null);
 const first = stops.getSnapshot().window;
 assert.equal(first.duration, 2000);
 stops.armWindow(first.id);
 clock = 500;
 policy.evaluate(state, false);
 const short = stops.getSnapshot().window;
 assert.equal(short.duration, first.duration / 2);
 clock = 999;
 assert.equal(stops.expire(short.id, state), false);
 clock++;
 assert.equal(stops.expire(short.id, state), true);
});
