use super::*;
use ironsmith::{
    AttackTarget as At, AttackerDeclaration, CardType as T, CombatState, DecisionMaker, StackEntry,
    StaticAbility as S, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::BooleanContext,
    game_loop::{
        apply_attacker_declarations_with_dm, apply_multiplayer_blocker_declarations,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
const P: CounterType = CounterType::PlusOnePlusOne;
fn table(n: usize) -> GameState {
    let mut g = GameState::new((0..n).map(|i| format!("Player {i}")).collect(), 40);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn named(name: &str, route: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn stack(g: &mut GameState, mut q: TriggerQueue, id: ObjectId) -> usize {
    q.entries.retain(|e| e.source == id);
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn ready(g: &mut GameState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.refresh_continuous_state().unwrap();
}
fn attack(g: &mut GameState, ds: &[(ObjectId, At)]) -> TriggerQueue {
    ready(g);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut combat, &mut q, &ds, &mut First).unwrap();
    g.combat = Some(combat);
    q
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn set(g: &mut GameState, x: ObjectId, n: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: n.into(),
            toughness: n.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn fighter(g: &mut GameState, p: PlayerId, sub: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Fighter")
        .card_types(vec![T::Creature])
        .subtypes(vec![sub])
        .power_toughness(PowerToughness::fixed(3, 3))
        .build();
    place(g, &d, p)
}
fn named_a(g: &mut GameState, n: &str, r: &str) -> ObjectId {
    place(g, &named(n, r), A)
}
fn vanilla(g: &mut GameState) -> ObjectId {
    fighter(g, A, Subtype::Goblin)
}
fn go(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    attack(
        g,
        &ids.iter().map(|&x| (x, At::Player(B))).collect::<Vec<_>>(),
    )
}
fn count(q: &TriggerQueue, id: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == id).count()
}
fn targets(g: &mut GameState, q: TriggerQueue, id: ObjectId, n: usize) {
    assert_eq!(stack(g, q, id), n);
    assert_eq!(g.stack.len(), n);
}
fn filler(g: &mut GameState, p: PlayerId, t: T, z: Zone) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Filler")
        .card_types(vec![t])
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn block(g: &mut GameState, ds: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    let ds = ds
        .iter()
        .map(|&(b, x)| BlockerDeclaration {
            blocker: b,
            blocking: x,
        })
        .collect::<Vec<_>>();
    let mut q = TriggerQueue::new();
    apply_multiplayer_blocker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    assert!(combat.block_declaration_complete);
    g.combat = Some(combat);
    q
}
use ironsmith::{
    AbilityKind, TurnRunner, TurnRunnerState as State, static_abilities::StaticAbilityId as K,
};
struct Decide(bool);
impl DecisionMaker for Decide {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Decide(yes))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn ability(g: &mut GameState, s: ObjectId, ts: Vec<Target>) {
    let (i, e) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) => Some((i, a.effects)),
            _ => None,
        })
        .last()
        .unwrap();
    let o = g.object(s).unwrap();
    let e = StackEntry::ability(s, A, e)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_targets(ts);
    g.push_to_stack(e);
    resolve(g, true)
}
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>) {
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, A).with_targets(ts));
    resolve(g, true);
}
fn grant(g: &mut GameState, x: ObjectId, s: S) {
    change(g, x, Modification::AddAbility(s));
}
fn power(g: &GameState, x: ObjectId) -> i32 {
    g.current_power(x).unwrap()
}
fn life(g: &GameState) -> i32 {
    g.player(B).unwrap().life
}
use super::myriad::{act, fund};
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L};
use ironsmith::{
    Effect, LegalAction, ManaCost, ObjectFilter, OptionalCostsPaid, SelectObjectsContext,
    decisions::context::{NumberContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
    },
};
const M: CounterType = CounterType::MinusOneMinusOne;
fn body(n: i32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![T::Creature])
        .mana_cost(ManaCost::from_generic(1))
        .power_toughness(PowerToughness::fixed(n, n))
        .build()
}
fn execute(g: &mut GameState, p: PlayerId, e: Effect) {
    let x = g.new_object_id();
    g.push_to_stack(StackEntry::ability(x, p, vec![e]));
    resolve(g, true);
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    let k = g.object(id).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(id, A));
    resolve(g, true);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn queue(g: &mut GameState, s: ObjectId, n: usize) {
    let q = drain(g);
    targets(g, q, s, n);
}
fn end(g: &mut GameState) {
    g.combat = None;
    let mut q = TriggerQueue::new();
    TurnRunner::from_state_for_sync(State::EndStep)
        .advance(g, &mut q)
        .unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    while !g.stack.is_empty() {
        resolve(g, true);
    }
}
fn remove(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, X).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn can(g: &GameState, p: PlayerId, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| match a {
            LegalAction::ActivateAbility { source, .. } => *source == x,
            LegalAction::CastSpell { spell_id, .. } => *spell_id == x,
            _ => false,
        })
}
struct Pick(ObjectId);
impl DecisionMaker for Pick {
    fn decide_distribute(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        assert_eq!(c.total, 1);
        let t = Target::Object(self.0);
        assert!(c.targets.iter().any(|a| a.target == t));
        vec![(t, 1)]
    }

    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        assert!(
            c.requirements[0]
                .legal_targets
                .contains(&Target::Object(self.0))
        );
        vec![Target::Object(self.0)]
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.candidates.iter().any(|x| x.legal && x.id == self.0) {
            vec![self.0]
        } else {
            First.decide_objects(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id == Some(self.0))
        {
            vec![o.index]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn aimed(g: &mut GameState, s: ObjectId, x: ObjectId) {
    let mut q = drain(g);
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick(x)).unwrap();
    assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(x)]);
}
fn first_cards(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            73170 => {
                let s = place(&mut g, &c.def, A);
                let x = filler(&mut g, if yes { B } else { A }, T::Artifact, F);
                g.set_current_controller(x, if yes { A } else { B })
                    .unwrap();
                filler(&mut g, A, T::Land, L);
                g.move_object_by_effect(x, G).unwrap();
                queue(&mut g, s, usize::from(yes));
                if yes {
                    resolve(&mut g, true);
                }
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(yes));
            }
            73275 | 73333 | 73482 => {
                let s = place(&mut g, &c.def, A);
                if c.id == 73275 {
                    g.player_mut(B).unwrap().poison_counters = if yes { 9 } else { 8 };
                    let x = fighter(&mut g, A, Subtype::Sliver);
                    go(&mut g, &[x]);
                    block(&mut g, &[]);
                    g.turn.step = Some(Step::CombatDamage);
                    let co = g.combat.clone().unwrap();
                    let ev = ironsmith::execute_combat_damage_step(&mut g, &co, false);
                    let mut q = TriggerQueue::new();
                    ironsmith::queue_combat_damage_triggers(&mut g, &ev, &mut q);
                    targets(&mut g, q, x, 1);
                    remove(&mut g, s);
                    remove(&mut g, x);
                    resolve(&mut g, true);
                    assert_eq!(
                        g.player(B).unwrap().poison_counters,
                        if yes { 10 } else { 9 }
                    );
                    ironsmith::apply_state_based_actions(&mut g).unwrap();
                    assert_eq!(g.player(B).unwrap().has_lost, yes);
                } else if c.id == 73333 {
                    let x = vanilla(&mut g);
                    if yes {
                        grant(&mut g, x, S::toxic(1));
                    }
                    let b = fighter(&mut g, B, Subtype::Elf);
                    let y = fighter(&mut g, B, Subtype::Elf);
                    set(&mut g, y, 1);
                    set(&mut g, b, 2);
                    go(&mut g, &[s, x]);
                    block(&mut g, &[(b, s), (y, s)]);
                    let co = g.combat.clone().unwrap();
                    g.turn.step = Some(Step::CombatDamage);
                    ironsmith::execute_combat_damage_step(&mut g, &co, false);
                    g.refresh_continuous_state().unwrap();
                    assert_eq!(g.damage_on(s), 3);
                    assert_eq!(power(&g, s), 3 + i32::from(yes));
                    ironsmith::apply_state_based_actions(&mut g).unwrap();
                    assert_eq!(g.battlefield.contains(&s), yes);
                } else {
                    let x = vanilla(&mut g);
                    set(&mut g, x, 10);
                    let b = fighter(&mut g, B, Subtype::Elf);
                    let y = fighter(&mut g, B, Subtype::Elf);
                    for a in [b, y] {
                        grant(&mut g, a, if yes { S::wither() } else { S::infect() });
                    }
                    go(&mut g, &[x]);
                    block(&mut g, &[(b, x), (y, x)]);
                    let co = g.combat.clone().unwrap();
                    g.turn.step = Some(Step::CombatDamage);
                    let mut plain = g.clone();
                    remove(&mut plain, s);
                    ironsmith::execute_combat_damage_step(&mut plain, &co, false);
                    assert_eq!(
                        plain.counter_count(x, M),
                        6,
                        "two 3-power sources without Vizier"
                    );
                    ironsmith::execute_combat_damage_step(&mut g, &co, false);
                    assert_eq!(
                        g.counter_count(x, M),
                        5,
                        "one reduction per recipient in this damage step, wither={yes}"
                    );
                }
            }
            73326 => {
                let s = place(&mut g, &c.def, A);
                let x = fighter(&mut g, B, Subtype::Elf);
                g.add_counters(s, P, if yes { 2 } else { 1 }).unwrap();
                let n = g.counter_count(s, P);
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
                    .last()
                    .unwrap();
                act(&mut g, A, a, &mut Pick(x)).unwrap();
                resolve(&mut g, true);
                assert_eq!(power(&g, x), 3 - n as i32);
                assert_eq!(g.damage_on(x), 0);
                assert_eq!(g.player(A).unwrap().life, 20);
            }
            73342 => {
                for _ in 0..10 {
                    filler(&mut g, B, T::Land, L);
                }
                let before = g.player(B).unwrap().library.clone();
                g.queue_transcript_library_shuffle_order(
                    B,
                    before.to_vec(),
                    before.iter().copied().rev().collect(),
                );
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Player(B)]));
                resolve(&mut g, yes);
                let after = &g.player(B).unwrap().library;
                assert_eq!(after.len(), 10);
                assert_eq!(*after == before, !yes);
                assert!(before.iter().all(|x| after.contains(x)));
            }
            73355 => {
                let mut g = table(3);
                let x = g.create_object_from_definition(&body(2), B, G);
                let k = g.object(x).unwrap().stable_id;
                spell(&mut g, c, vec![Target::Player(B)]);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_controller(y), Some(A));
                assert!(g.battlefield.contains(&y));
                g.leave_game(if yes { A } else { B }).unwrap();
                assert!(!g.battlefield.contains(&y));
                assert_eq!(
                    g.find_object_by_stable_id(k)
                        .is_some_and(|o| g.exile.contains(&o)),
                    yes
                );
            }
            73400 => {
                let x = filler(&mut g, A, T::Artifact, F);
                let s = enter(&mut g, &c.def);
                queue(&mut g, s, 1);
                assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
                resolve(&mut g, yes);
                assert!(!g.battlefield.contains(&x));
            }
            73406 | 73407 => {
                let s = place(&mut g, &c.def, A);
                let n = if yes { 4 } else { 3 };
                for _ in 0..n {
                    vanilla(&mut g);
                }
                if c.id == 73406 {
                    execute(
                        &mut g,
                        A,
                        Effect::sacrifice(ObjectFilter::creature(), n + 1),
                    );
                    assert!(!g.battlefield.contains(&s));
                    queue(&mut g, s, n as usize);
                } else {
                    for i in 0..n {
                        let x = g.battlefield.iter().copied().find(|&x| x != s).unwrap();
                        g.push_to_stack(StackEntry::ability(
                            x,
                            A,
                            vec![Effect::sacrifice_source()],
                        ));
                        resolve(&mut g, true);
                        queue(&mut g, s, 1);
                        resolve(&mut g, true);
                        assert_eq!(g.player(A).unwrap().life, 22);
                        assert_eq!(life(&g), if i > 0 { 18 } else { 20 });
                    }
                    assert_eq!(g.battlefield.len(), 2);
                }
            }
            73428 => {
                let s = place(&mut g, &c.def, A);
                if yes {
                    vanilla(&mut g);
                }
                let n = g.counter_count(s, CounterType::Loyalty);
                let a = can(&g, A, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                resolve(&mut g, false);
                assert_eq!(g.counter_count(s, CounterType::Loyalty), n + 2);
                assert_eq!(g.battlefield.len(), 1 + usize::from(yes));
            }
            73434 => {
                let s = named_a(&mut g, "Vivien on the Hunt", "vivien-on-the-hunt");
                let x = place(&mut g, &c.def, A);
                let k = g.object(x).unwrap().stable_id;
                if yes {
                    let n = g.counter_count(s, CounterType::Loyalty);
                    g.remove_counters(s, CounterType::Loyalty, n, None, None)
                        .unwrap();
                }
                g.add_counters(x, M, 5).unwrap();
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                let y = g.find_object_by_stable_id(k).unwrap();
                assert!(g.player(A).unwrap().graveyard.contains(&y));
                fund(&mut g, "2g");
                assert_eq!(can(&g, A, y).is_some(), !yes);
            }
            _ => unreachable!(),
        }
    }
}
fn vizier(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            73444 => {
                let s = place(&mut g, &c.def, A);
                ability(&mut g, s, vec![]);
                let d = CardDefinitionBuilder::new(CardId::new(), "Big")
                    .card_types(vec![T::Creature])
                    .mana_cost(ManaCost::from_generic(3))
                    .power_toughness(PowerToughness::fixed(3, 3))
                    .build();
                let low = body(1);
                let small = g.create_object_from_definition(if yes { &d } else { &low }, A, L);
                let k = g.object(small).unwrap().stable_id;
                let big = g.create_object_from_definition(&d, A, H);
                fund(&mut g, "3");
                let a = can(&g, A, big).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                if g.stack.len() == 1 {
                    let q = drain(&mut g);
                    assert_eq!(stack(&mut g, q, s), 1);
                }
                assert_eq!(g.stack.len(), 2);
                resolve_stack_entry_with(&mut g, &mut Pick(small))
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.stack.len(), 1);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.battlefield.contains(&y), !yes);
            }
            73463..=73465 => {
                let x = if c.id == 73463 {
                    g.create_token_object_from_definition(&body(3), A, F)
                } else {
                    vanilla(&mut g)
                };
                g.remove_summoning_sickness(x);
                let k = g.object(x).unwrap().stable_id;
                let eq = named_a(&mut g, "Bonesplitter", "bonesplitter");
                attach(&mut g, eq, x);
                g.add_counters(x, P, 1).unwrap();
                if c.id == 73465 && !yes {
                    let t = vanilla(&mut g);
                    go(&mut g, &[t]);
                    g.combat
                        .as_mut()
                        .unwrap()
                        .attackers
                        .push(ironsmith::AttackerInfo {
                            creature: x,
                            target: At::Player(B),
                        });
                } else {
                    go(&mut g, &[x]);
                }
                if !yes && c.id != 73465 {
                    g.turn.phase = Phase::NextMain;
                    g.turn.step = None;
                    g.combat = None;
                }
                let s = enter(&mut g, &c.def);
                aimed(&mut g, s, x);
                resolve(&mut g, true);
                if c.id == 73465 && !yes {
                    assert!(g.battlefield.contains(&x));
                    continue;
                }
                assert!(!g.battlefield.contains(&x));
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                end(&mut g);
                if c.id == 73463 {
                    assert!(
                        !g.battlefield
                            .iter()
                            .any(|&t| g.object(t).unwrap().stable_id == k)
                    );
                } else {
                    let y = g.find_object_by_stable_id(k).unwrap();
                    assert_ne!(y, x);
                    assert!(g.battlefield.contains(&y));
                    assert_eq!(g.counter_count(y, P), 0);
                    assert!(g.object(eq).unwrap().attached_to.is_none());
                }
            }
            73473 => {
                let x = place(&mut g, &body(if yes { 4 } else { 2 }), A);
                let mut source = x;
                for d in [&c.def, &named("Clone", "clone")] {
                    let id = g.create_object_from_definition(d, A, Zone::Stack);
                    let k = g.object(id).unwrap().stable_id;
                    g.push_to_stack(StackEntry::new(id, A));
                    resolve_stack_entry_with(&mut g, &mut Pick(source))
                        .unwrap()
                        .expect_complete();
                    source = g.find_object_by_stable_id(k).unwrap();
                    assert_eq!(g.current_name(source), g.current_name(x));
                    assert_eq!(power(&g, source), power(&g, x));
                }
            }
            73481 => {
                if yes {
                    place(&mut g, &c.def, A);
                }
                let h = g.create_object_from_definition(&c.def, A, H);
                let k = g.object(h).unwrap().stable_id;
                let result = g
                    .move_object_with_etb_processing_with_initial_counters_with_dm(
                        h,
                        F,
                        vec![(M, 2)],
                        &mut First,
                    )
                    .unwrap();
                assert!(!result.pending);
                let x = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.counter_count(x, M), if yes { 1 } else { 2 });
            }
            73486 => {
                let s = place(&mut g, &c.def, A);
                let d = named("Adorned Pouncer", "adorned-pouncer");
                let id = g.create_object_from_definition(&d, A, G);
                filler(&mut g, A, T::Land, L);
                fund(&mut g, "3ww");
                let a = can(&g, A, id).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.exile.len(), 1);
                if g.stack.len() == 1 {
                    let q = drain(&mut g);
                    assert_eq!(stack(&mut g, q, s), 1);
                }
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, yes);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                assert_eq!(g.battlefield.len(), 1);
                resolve(&mut g, true);
                assert_eq!(g.battlefield.len(), 2);
            }
            _ => unreachable!(),
        }
    }
}
use ironsmith::{
    alternative_cast::CastingMethod,
    decision::SelectFirstDecisionMaker,
    game_loop::{
        CastStage, GameLoopError, PendingCast, PriorityLoopState, PriorityResponse,
        apply_priority_response_with_dm,
    },
};
use ironsmith_core::OptionalCostKind::{Kicker, Multikicker};
fn prices(def: &CardDefinition) -> Vec<usize> {
    let slots: Vec<_> = def
        .optional_costs
        .iter()
        .enumerate()
        .filter_map(|(i, cost)| matches!(cost.kind, Kicker | Multikicker).then_some(i))
        .collect();
    assert!(
        !slots.is_empty(),
        "no compiled kicker cost for {}",
        def.card.name
    );
    slots
}
fn cannot_repeat(def: &CardDefinition) {
    for i in prices(def) {
        assert_eq!(def.optional_costs[i].kind, Kicker);
        // Try both an inflated count and duplicate announcements of one price.
        for request in [vec![(i, 2)], vec![(i, 1), (i, 1)]] {
            let mut g = game();
            let id = g.create_object_from_definition(def, A, Zone::Stack);
            let mut state = PriorityLoopState::new(g.players_in_game());
            state.pending_cast = Some(PendingCast::new(
                id,
                Zone::Hand,
                A,
                Default::default(),
                CastStage::ChoosingOptionalCosts,
                None,
                vec![],
                CastingMethod::Normal,
                OptionalCostsPaid::from_costs(&def.optional_costs),
                None,
                id,
            ));
            let result = apply_priority_response_with_dm(
                &mut g,
                &mut TriggerQueue::new(),
                &mut state,
                &PriorityResponse::OptionalCosts(request),
                &mut SelectFirstDecisionMaker,
            );
            assert!(
                matches!(&result,Err(GameLoopError::ActionCancelled(message))
                if message.contains("nonrepeatable optional cost")),
                "duplicate kicker response: {result:?}"
            );
            assert!(g.stack.is_empty());
        }
    }
}
fn vodalian(c: &Case) {
    for yes in [false, true] {
        let mut g = table(3);
        let s = if c.id == 73528 {
            g.new_object_id()
        } else if c.id == 73546 {
            enter(&mut g, &c.def)
        } else {
            place(&mut g, &c.def, A)
        };
        match c.id {
            73528 => {
                cannot_repeat(&c.def);
                let prices = prices(&c.def);
                assert_eq!(prices.len(), 2);
                let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
                paid.pay_times(prices[0], 1);
                if yes {
                    paid.pay_times(prices[1], 1);
                }
                let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let k = g.object(id).unwrap().stable_id;
                g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
                g.push_to_stack(StackEntry::new(id, A).with_optional_costs_paid(paid));
                resolve(&mut g, true);
                let x = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.counter_count(x, P), if yes { 4 } else { 2 });
            }
            73535 => {
                let d = if yes {
                    named("Giant Growth", "giant-growth")
                } else {
                    named("Shimmer Myr", "shimmer-myr")
                };
                let id = g.create_object_from_definition(&d, B, Zone::Stack);
                g.push_to_stack(StackEntry::new(id, B));
                assert_eq!(can(&g, A, s).is_some(), yes);
            }
            73542 => {
                let x = fighter(&mut g, A, Subtype::Merfolk);
                if !yes {
                    g.tap(x);
                }
                assert_eq!(can(&g, A, s).is_some(), yes);
                if yes {
                    let a = can(&g, A, s).unwrap();
                    act(&mut g, A, a, &mut Pick(x)).unwrap();
                    assert!(g.is_tapped(x));
                    assert_eq!(g.stack.len(), 1);
                    assert!(can(&g, A, s).is_none());
                }
            }
            73543 => {
                let x = fighter(&mut g, A, Subtype::Merfolk);
                let y = vanilla(&mut g);
                if yes {
                    change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Knight]));
                }
                filler(&mut g, A, T::Land, L);
                execute(&mut g, A, Effect::draw(1));
                queue(&mut g, s, 1);
                resolve(&mut g, true);
                assert_eq!(g.counter_count(x, P), 1);
                assert_eq!(g.counter_count(y, P), 0);
            }
            73546 => {
                let x = vanilla(&mut g);
                fighter(&mut g, B, Subtype::Elf);
                for _ in 0..2 {
                    filler(&mut g, A, T::Land, L);
                }
                queue(&mut g, s, 1);
                if !yes {
                    remove(&mut g, x);
                }
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().hand.len(), if yes { 2 } else { 1 });
            }
            _ => unreachable!(),
        }
    }
}
fn void_cards(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            73566 | 73567 => {
                let land = CardDefinitionBuilder::new(CardId::new(), "Artifact land")
                    .card_types(vec![T::Land, T::Artifact])
                    .build();
                let x = g.create_token_object_from_definition(&unitless(), A, F);
                let y = place(&mut g, &land, B);
                let z = place(&mut g, &body(1), B);
                g.create_object_from_definition(&unitless(), B, H);
                g.create_object_from_definition(&body(1), B, H);
                let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let r = reqs(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(id), None);
                assert!(build_target_assignments(&r, &[], 0).is_err());
                let ts = vec![Target::Player(B)];
                let mut e = StackEntry::new(id, A);
                e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
                e.targets = ts;
                g.push_to_stack(e);
                struct Number(u32, bool);
                impl DecisionMaker for Number {
                    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
                        assert_eq!(c.player, A);
                        self.1 = true;
                        self.0
                    }
                }
                let mut dm = Number(u32::from(yes), false);
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert!(dm.1);
                assert_eq!(g.battlefield.contains(&x), yes);
                assert_eq!(g.battlefield.contains(&y), yes);
                assert_eq!(g.battlefield.contains(&z), !yes);
                assert_eq!(g.player(B).unwrap().hand.len(), 1);
            }
            73601 => {
                let s = place(&mut g, &c.def, A);
                let x = fighter(&mut g, B, Subtype::Elf);
                let key = g.object(x).unwrap().stable_id;
                execute(
                    &mut g,
                    A,
                    Effect::destroy_all(
                        ObjectFilter::creature()
                            .controlled_by(ironsmith::PlayerFilter::Specific(B)),
                    ),
                );
                let old = g.find_object_by_stable_id(key).unwrap();
                assert!(g.exile.contains(&old));
                if yes {
                    named_a(&mut g, "Leyline of the Void", "leyline-of-the-void");
                }
                let a = can(&g, A, s).unwrap();
                act(&mut g, A, a, &mut Pick(old)).unwrap();
                resolve(&mut g, true);
                let new = g.find_object_by_stable_id(key).unwrap();
                assert_ne!(new, old);
                assert_eq!(g.exile.contains(&new), yes);
                g.refresh_continuous_state().unwrap();
                assert!(
                    !g.get_exiled_with_source_links(s).contains(&new),
                    "replaced exiled object retained the old link"
                );
                assert!(
                    can(&g, A, s).is_none(),
                    "Void Maw reactivation after consuming its sole exiled card, Leyline={yes}, remaining links={:?}",
                    g.get_exiled_with_source_links(s)
                );
            }
            73612 | 73614 => {
                let s = place(&mut g, &c.def, A);
                let y = if c.id == 73612 {
                    fighter(&mut g, B, Subtype::Elf)
                } else if yes {
                    s
                } else {
                    vanilla(&mut g)
                };
                let k = g.object(y).unwrap().stable_id;
                let ks = g.object(s).unwrap().stable_id;
                fund(&mut g, "2u");
                let a = can(&g, A, s).unwrap();
                act(&mut g, A, a, &mut Pick(y)).unwrap();
                if c.id == 73612 {
                    g.move_object_by_effect(s, if yes { H } else { G }).unwrap();
                }
                resolve(&mut g, true);
                let t = g.find_object_by_stable_id(k).unwrap();
                if c.id == 73612 {
                    assert!(g.player(B).unwrap().library.contains(&t));
                    assert_eq!(
                        g.object(g.find_object_by_stable_id(ks).unwrap())
                            .unwrap()
                            .zone,
                        if yes { H } else { G }
                    );
                } else {
                    assert!(g.player(A).unwrap().library.contains(&t));
                    assert_eq!(g.player(A).unwrap().library.len(), if yes { 1 } else { 2 });
                    assert!(g.player(B).unwrap().library.is_empty());
                }
            }
            73619 => {
                place(&mut g, &c.def, A);
                let d = if yes { body(2) } else { unitless() };
                let id = g.create_object_from_definition(&d, B, H);
                g.turn.active_player = B;
                g.turn.priority_player = Some(B);
                g.player_mut(B).unwrap().mana_pool.colorless = 3;
                assert_eq!(can(&g, B, id).is_some(), yes);
                g.turn.active_player = A;
                g.turn.priority_player = Some(A);
                let x = vanilla(&mut g);
                let b = place(&mut g, &d, B);
                go(&mut g, &[x]);
                let mut co = g.combat.clone().unwrap();
                assert_eq!(
                    ironsmith::combat_state::declare_blockers(&g, &mut co, vec![(b, x)]).is_ok(),
                    yes
                );
            }
            73634 => {
                let d = if yes {
                    named("Elvish Visionary", "elvish-visionary")
                } else {
                    named("Walking Ballista", "walking-ballista")
                };
                let s = enter(&mut g, &d);
                let q = drain(&mut g);
                assert_eq!(stack(&mut g, q, s), usize::from(yes));
                let id = g.create_object_from_definition(&c.def, A, H);
                fund(&mut g, "guu");
                assert_eq!(can(&g, A, id).is_some(), yes);
            }
            73655 => {
                let s = enter(&mut g, &c.def);
                queue(&mut g, s, 1);
                assert_eq!(g.stack[0].targets, vec![Target::Object(s)]);
                resolve(&mut g, yes);
                assert_eq!(g.battlefield.contains(&s), !yes);
            }
            _ => unreachable!(),
        }
    }
}
fn unitless() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Zero")
        .card_types(vec![T::Creature])
        .power_toughness(PowerToughness::fixed(1, 1))
        .build()
}
fn volatile(c: &Case) {
    for yes in [false, true] {
        let mut g = table(3);
        if c.id == 73692 {
            let s = place(&mut g, &c.def, A);
            let walker = place(&mut g, &named("Prodigal Sorcerer", "prodigal-sorcerer"), B);
            let d = named("Prodigal Sorcerer", "prodigal-sorcerer");
            let p = d
                .abilities
                .into_iter()
                .find_map(|a| {
                    if let AbilityKind::Activated(a) = a.kind {
                        Some(a.effects)
                    } else {
                        None
                    }
                })
                .unwrap();
            let r = reqs(&g, &p, B, Some(walker), None);
            assert!(build_target_assignments(&r, &[Target::Object(s)], 0).is_err());
            assert!(build_target_assignments(&r, &[Target::Object(walker)], 0).is_ok());
            let id = g.create_object_from_definition(
                &named("Giant Growth", "giant-growth"),
                B,
                Zone::Stack,
            );
            let d = named("Giant Growth", "giant-growth");
            let r = reqs(&g, d.spell_effect.as_ref().unwrap(), B, Some(id), None);
            assert!(build_target_assignments(&r, &[Target::Object(s)], 0).is_ok());
            continue;
        }
        let x = place(&mut g, &body(1), B);
        let s = enter(&mut g, &c.def);
        aimed(&mut g, s, x);
        if c.id == 73681 {
            if yes {
                remove(&mut g, s);
            } else {
                grant(&mut g, x, S::shroud());
            }
            resolve(&mut g, true);
            assert_eq!(g.current_controller(x), Some(B));
            assert_eq!(g.player(A).unwrap().counter_count(CounterType::Energy), 0);
        } else {
            resolve(&mut g, true);
            assert_eq!(g.current_controller(x), Some(A));
            assert_eq!(g.current_controller(s), Some(B));
            g.leave_game(if yes { A } else { B }).unwrap();
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.battlefield.contains(&x), yes);
            assert_eq!(g.battlefield.contains(&s), !yes);
            if yes {
                assert_eq!(g.current_controller(x), Some(B));
            }
        }
    }
}
fn triggered(g: &mut GameState, s: ObjectId, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) => Some((i, t.effects)),
            _ => None,
        })
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(s, A, p)
            .with_ability_index(i)
            .with_targets(ts),
    );
    resolve(g, true);
}
fn final_cards(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            73736 => {
                let x = if yes { Some(vanilla(&mut g)) } else { None };
                let id = g.create_object_from_definition(&c.def, A, H);
                fund(&mut g, "4rr");
                let a = can(&g, A, id).unwrap();
                if let Some(x) = x {
                    act(&mut g, A, a, &mut Pick(x)).unwrap();
                    assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
                    resolve(&mut g, true);
                    assert_eq!(g.damage_on(x), 1);
                } else {
                    act(&mut g, A, a, &mut First).unwrap();
                    assert!(g.stack[0].targets.is_empty());
                    resolve(&mut g, true);
                    assert_eq!(life(&g), 20);
                    assert_eq!(g.player(A).unwrap().life, 20);
                }
            }
            73739 => {
                let s = place(&mut g, &c.def, A);
                g.next_turn();
                g.next_turn();
                g.turn.active_player = A;
                let mut q = TriggerQueue::new();
                TurnRunner::from_state_for_sync(State::Upkeep)
                    .advance(&mut g, &mut q)
                    .unwrap();
                targets(&mut g, q, s, 1);
                g.write_life_total(A, if yes { 5 } else { 6 });
                fund(&mut g, "5");
                resolve(&mut g, true);
                assert_eq!(g.battlefield.contains(&s), yes);
                if yes {
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                }
            }
            73741 => {
                execute(&mut g, B, Effect::lose_life(1));
                let x = fighter(&mut g, B, Subtype::Elf);
                let s = enter(&mut g, &c.def);
                aimed(&mut g, s, x);
                remove(&mut g, s);
                if yes {
                    fighter(&mut g, A, Subtype::Vampire);
                }
                resolve(&mut g, true);
                assert_eq!(g.damage_on(x), u32::from(yes));
            }
            73742 => {
                let s = place(&mut g, &c.faces[1], A);
                let id = g.create_token_object_from_definition(
                    &ironsmith::cards::tokens::blood_token_definition(),
                    A,
                    F,
                );
                triggered(&mut g, s, vec![Target::Object(id)]);
                assert!(
                    g.current_has_subtype(id, Subtype::Blood)
                        && g.current_has_subtype(id, Subtype::Bat)
                );
                assert!(
                    g.current_has_card_type(id, T::Artifact)
                        && g.current_has_card_type(id, T::Creature)
                );
                assert_eq!(power(&g, id), 2);
                filler(&mut g, A, T::Land, H);
                filler(&mut g, A, T::Land, L);
                if yes {
                    fund(&mut g, "1");
                }
                let a = can(&g, A, id);
                assert_eq!(a.is_some(), yes);
                if let Some(a) = a {
                    act(&mut g, A, a, &mut First).unwrap();
                    assert!(!g.battlefield.contains(&id));
                    assert!(g.player(A).unwrap().hand.is_empty());
                    resolve(&mut g, true);
                    assert_eq!(g.player(A).unwrap().hand.len(), 1);
                }
            }
            73754 => {
                let s = place(&mut g, &c.faces[1], A);
                for _ in 0..if yes { 4 } else { 2 } {
                    fighter(&mut g, B, Subtype::Elf);
                }
                triggered(&mut g, s, vec![Target::Player(B)]);
                assert_eq!(
                    g.player(B).unwrap().graveyard.len(),
                    if yes { 3 } else { 2 }
                );
            }
            73772 => {
                let x = fighter(&mut g, B, Subtype::Elf);
                if yes {
                    g.tap(x);
                }
                let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.object_mut(id).unwrap().ensure_aura_cast_spell_effect();
                let k = g.object(id).unwrap().stable_id;
                g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Object(x)]));
                resolve(&mut g, true);
                let s = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(
                    g.object(s).unwrap().attached_to,
                    Some(AttachmentTarget::Object(x))
                );
                queue(&mut g, s, usize::from(yes));
                if yes {
                    resolve(&mut g, true);
                }
                assert!(!g.is_tapped(x));
                assert_eq!(g.current_controller(x), Some(A));
            }
            73792 | 73793 => {
                let s = place(&mut g, &c.def, A);
                let ty = if yes { Subtype::Bird } else { Subtype::Elf };
                g.set_chosen_color(s, ironsmith::Color::Blue);
                g.set_chosen_creature_type(s, ty);
                ability(&mut g, s, vec![]);
                let id = *g.battlefield.iter().find(|&&x| x != s).unwrap();
                assert!(g.current_has_subtype(id, ty));
                assert_eq!(power(&g, id), 2);
                if c.id == 73792 {
                    assert!(!g.current_has_static_ability_id(id, K::Flying));
                    assert!(g.current_abilities(id).unwrap().is_empty());
                } else {
                    assert_eq!(
                        g.current_name(id).unwrap(),
                        if yes { "Bird Token" } else { "Elf Token" }
                    );
                }
            }
            _ => unreachable!(),
        }
    }
}
fn charm(c: &Case) {
    struct Types(usize);
    impl DecisionMaker for Types {
        fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            let ty = ["Forest", "Island"][self.0];
            self.0 += 1;
            vec![
                c.options
                    .iter()
                    .find(|o| o.legal && o.description.contains(ty))
                    .unwrap()
                    .index,
            ]
        }
    }
    let mut g = game();
    let x = named_a(&mut g, "Forest", "forest");
    let y = place(&mut g, &named("Forest", "forest"), B);
    let z = named_a(&mut g, "Plains", "plains");
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_chosen_modes(Some(vec![1])));
    resolve_stack_entry_with(&mut g, &mut Types(0))
        .unwrap()
        .expect_complete();
    for t in [x, y] {
        assert!(
            g.current_has_subtype(t, Subtype::Island) && !g.current_has_subtype(t, Subtype::Forest)
        );
    }
    assert!(g.current_has_subtype(z, Subtype::Plains));
}
fn offering(c: &Case) {
    for second in [B, C] {
        let mut g = table(3);
        let land = filler(&mut g, B, T::Land, F);
        let x = place(&mut g, &body(16), C);
        let id = g.create_object_from_definition(&c.def, A, H);
        fund(&mut g, "4r");
        struct Announce {
            second: PlayerId,
            land: ObjectId,
            x: ObjectId,
            asked: Vec<PlayerId>,
            picked: Vec<PlayerId>,
        }
        impl DecisionMaker for Announce {
            fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                let mut result = vec![];
                for r in &c.requirements {
                    if c.player != A {
                        self.picked.push(c.player);
                    }
                    let t = [self.land, self.x]
                        .into_iter()
                        .map(Target::Object)
                        .find(|t| r.legal_targets.contains(t))
                        .unwrap();
                    result.push(t);
                }
                result
            }
            fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
                let p = if self.asked.is_empty() {
                    B
                } else {
                    self.second
                };
                if let Some(i) = c.player_choices.iter().position(|&x| x == p).or_else(|| {
                    c.options
                        .iter()
                        .find(|o| o.legal && o.description == g.player(p).unwrap().name.to_string())
                        .map(|o| o.index)
                }) {
                    assert_eq!(c.player, A);
                    self.asked.push(p);
                    return vec![i];
                }
                First.decide_options(g, c)
            }
        }
        let mut dm = Announce {
            second,
            land,
            x,
            asked: vec![],
            picked: vec![],
        };
        let a = can(&g, A, id).unwrap();
        act(&mut g, A, a, &mut dm).unwrap();
        if c.id != 73703 {
            assert_eq!(dm.asked, [B, second]);
            assert_eq!(dm.picked, [B, second]);
        }
        assert_eq!(
            g.stack[0].targets,
            vec![
                Target::Object(land),
                Target::Object(land),
                Target::Object(x),
                Target::Object(x)
            ]
        );
        resolve(&mut g, true);
        assert!(!g.battlefield.contains(&land));
        assert_eq!(g.damage_on(x), 14);
    }
}
fn estate(c: &Case) {
    let mut g = game();
    let s = place(&mut g, &c.def, A);
    let mut vampire = body(1);
    vampire.card.subtypes = vec![Subtype::Vampire];
    let mut impostor = body(1);
    impostor.card.name = "Vampire Hunter".into();
    let x = g.create_object_from_definition(&vampire, A, H);
    let y = g.create_object_from_definition(&impostor, A, H);
    let a = ironsmith::compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==s))
        .nth(1)
        .unwrap();
    act(&mut g, A, a, &mut First).unwrap();
    assert!(g.is_tapped(s));
    assert_eq!(g.player(A).unwrap().life, 19);
    assert!(can(&g, A, x).is_some());
    assert!(can(&g, A, y).is_none());
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "first" => first_cards(c),
        "charm" => charm(c),
        "vizier" => vizier(c),
        "vodalian" => vodalian(c),
        "void" => void_cards(c),
        "volatile" => volatile(c),
        "offering" => offering(c),
        "estate" => estate(c),
        "final" => final_cards(c),
        _ => unreachable!(),
    }
}
