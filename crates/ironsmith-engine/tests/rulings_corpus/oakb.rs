//! Reservoir Kraken through Riku of Two Reflections.
use super::myriad::{act, fund};
use super::*;
use CounterType::PlusOnePlusOne as Plus;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library, Stack};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, ManaSymbol, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    apply_attacker_declarations,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        apply_multiplayer_blocker_declarations, check_and_apply_sbas,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget::Object,
};
#[derive(Default)]
struct Plan {
    pick: Vec<ObjectId>,
    ts: Vec<Target>,
    m: Vec<usize>,
    seats: Vec<(PlayerId, usize)>,
    opts: Vec<PlayerId>,
    no: bool,
    last: bool,
    riku: bool,
    x_value: Option<u32>,
    menus: Vec<(usize, bool)>,
}
impl DecisionMaker for Plan {
    fn decide_order(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::OrderContext,
    ) -> Vec<ObjectId> {
        let mut order = c.items.iter().map(|i| i.0).collect::<Vec<_>>();
        self.opts.push(c.player);
        if self.last {
            order.reverse();
        }
        order
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x_value.unwrap_or(2).clamp(c.min, c.max)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.seats.push((c.player, g.battlefield.len()));
        assert!(self.seats.len() < 24);
        let mut ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        if !self.pick.is_empty() {
            ids.retain(|x| self.pick.contains(x));
        }
        ids.truncate(if self.no {
            c.min
        } else {
            c.max.unwrap_or(ids.len())
        });
        ids
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.opts.push(c.player);
        if c.description.to_lowercase().contains("choose mode")
            || (self.riku && c.description.starts_with("Choose ") && c.description.contains("mode"))
        {
            self.menus
                .push((c.max, c.options.iter().any(|o| o.repeatable)));
            if self.riku && self.menus.len() == 2 {
                return (0..c.max).collect();
            }
            return self.m.clone();
        }
        if self.last && c.max == 1 {
            if let Some(o) = c.options.iter().rev().find(|x| x.legal) {
                return vec![o.index];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_distribute(
        &mut self, _: &GameState, c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        // Fire requires a legal division during announcement, even when
        // the spell is being cast for free from a copy.
        let spare = c.total - c.min_per_target * c.targets.len() as u32;
        c.targets.iter().enumerate().map(|(i, recipient)| {
            (recipient.target, c.min_per_target + if i == 0 { spare } else { 0 })
        }).collect()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.no && self.ts.is_empty() && c.requirements.iter().all(|r| r.min_targets == 0) {
            return vec![];
        }
        if self.ts.is_empty() {
            return First.decide_targets(g, c);
        }
        for t in &self.ts {
            assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)));
        }
        self.ts.clone()
    }
}
fn pop(g: &mut GameState, d: &mut Plan) {
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    pop(g, &mut Plan::default());
}
fn stack(g: &mut GameState, q: &mut TriggerQueue, d: &mut Plan) -> usize {
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, q, d).unwrap();
    n
}
fn drain(g: &mut GameState, d: &mut Plan) -> usize {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    stack(g, &mut q, d)
}
fn step(g: &mut GameState, s: Step) {
    g.turn.phase = if s == Step::BeginCombat {
        Phase::Combat
    } else if s == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, &mut q, &mut Plan::default());
}
fn place(g: &mut GameState, n: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&real(n), p, z)
}
fn put(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, BF)
}
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>) -> ObjectId {
    let s = g.create_object_from_definition(&c.def, A, Stack);
    g.push_to_stack(StackEntry::new(s, A).with_targets(ts));
    s
}
fn activate(g: &mut GameState, s: ObjectId, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) => Some((i, t.effects)),
            _ => None,
        })
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(s, A, p)
            .with_ability_index(i)
            .with_targets(ts),
    );
}
fn action(g: &GameState, x: ObjectId) -> LegalAction {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| {
            matches!(a,LegalAction::ActivateAbility{source,..}if *source==x)
                || matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x)
        })
        .unwrap()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect()
}
fn fill(g: &mut GameState) {
    let d = real("Forest");
    for _ in 0..10 {
        g.create_object_from_definition(&d, A, Library);
    }
}
fn effect(g: &mut GameState, s: ObjectId, p: PlayerId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, p, vec![e]));
    resolve(g);
}
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ','\''],"-"),"faces":[n]}))
        .remove(0)
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    let v = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(B),
            }
        })
        .collect::<Vec<_>>();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut q = TriggerQueue::new();
    let mut state = CombatState::default();
    apply_attacker_declarations(g, &mut state, &mut q, &v).unwrap();
    g.combat = Some(state);
    q
}
fn cast(g: &mut GameState, c: &Case, fee: &str, d: &mut Plan) {
    let id = g.create_object_from_definition(&c.def, A, Hand);
    fund(g, fee);
    let a = action(g, id);
    act(g, A, a, d).unwrap()
}
fn hit(g: &mut GameState, x: ObjectId, p: PlayerId, to: PlayerId) {
    effect(
        g,
        x,
        p,
        Effect::deal_damage(2, ChooseSpec::SpecificPlayer(to)),
    )
}
fn combat(g: &mut GameState, d: &mut Plan) {
    let mut co = g.combat.clone().unwrap();
    co.block_declaration_complete = true;
    g.combat = Some(co.clone());
    g.turn.step = Some(Step::CombatDamage);
    let events = ironsmith::execute_combat_damage_step_with_dm(g, &co, false, d);
    let mut q = TriggerQueue::new();
    ironsmith::queue_combat_damage_triggers(g, &events, &mut q);
    stack(g, &mut q, d);
}
fn block(g: &mut GameState, x: ObjectId, y: Option<ObjectId>) {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut co = g.combat.take().unwrap();
    let bs = y
        .into_iter()
        .map(|blocker| BlockerDeclaration {
            blocker,
            blocking: x,
        })
        .collect::<Vec<_>>();
    apply_multiplayer_blocker_declarations(g, &mut co, &mut TriggerQueue::new(), &bs).unwrap();
    g.combat = Some(co)
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn count(g: &GameState, x: ObjectId) -> usize {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
        .count()
}
pub(super) fn run(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        let mut d = Plan::default();
        match c.id {
            53329 => {
                let x = put(&mut g, c);
                let y = place(&mut g, "Grizzly Bears", B, BF);
                step(&mut g, Step::BeginCombat);
                assert_eq!(g.stack.len(), 1);
                assert!(g.stack[0].targets.is_empty());
                assert!(g.combat.as_ref().is_none_or(|co| co.attackers.is_empty()));
                d.no = !flag;
                pop(&mut g, &mut d);
                assert_eq!(
                    (g.is_tapped(x), g.is_tapped(y), tokens(&g).len()),
                    (flag, flag, flag as usize)
                );
            }
            53351 | 53352 => {
                let a = creature(&mut g, "Old", 2, 2);
                let b = creature(&mut g, "New", 2, 2);
                let x = creature(&mut g, "Target", 2, 2);
                let eq = place(&mut g, "Bonesplitter", A, BF);
                assert!(g.attach_object_to_target(eq, Object(a)));
                spell(&mut g, c, vec![O(x)]);
                let invalid = flag && c.id == 53351;
                if invalid {
                    g.move_object_by_effect(x, Exile).unwrap();
                }
                if flag && c.id == 53352 {
                    assert!(g.attach_object_to_target(eq, Object(b)));
                }
                resolve(&mut g);
                let (old, new) = if flag && c.id == 53352 {
                    (b, a)
                } else {
                    (a, b)
                };
                assert!(g.attach_object_to_target(eq, Object(new)));
                g.refresh_continuous_state().unwrap();
                assert_eq!(
                    g.object_has_ability(old, &StaticAbility::indestructible()),
                    !invalid
                );
                assert!(!g.object_has_ability(new, &StaticAbility::indestructible()));
            }
            53365 | 53366 => {
                let x = put(&mut g, c);
                if c.id == 53366 {
                    place(&mut g, "Pixie Guide", A, BF);
                }
                for _ in 0..(1 + flag as usize) {
                    effect(
                        &mut g,
                        x,
                        A,
                        Effect::roll_die(6, ironsmith::PlayerFilter::You),
                    );
                }
                assert_eq!(drain(&mut g, &mut d), 0);
                if c.id == 53365 {
                    g.force_next_die_roll(1);
                    g.force_next_die_roll(1);
                    let s = place(&mut g, "Reckless Endeavor", A, Stack);
                    g.push_to_stack(StackEntry::new(s, A));
                    resolve(&mut g);
                } else {
                    effect(
                        &mut g,
                        x,
                        A,
                        Effect::roll_die(6, ironsmith::PlayerFilter::You),
                    );
                }
                assert_eq!(
                    g.turn_store.turn_history.completed_die_roll_count(A),
                    if c.id == 53365 {
                        3 + flag as u32
                    } else {
                        2 + flag as u32
                    }
                );
                let fires = c.id == 53365 || flag;
                assert_eq!(drain(&mut g, &mut d), fires as usize);
                if fires {
                    resolve(&mut g);
                }
                assert_eq!(g.counter_count(x, Plus), fires as u32);
            }
            53396 => {
                fill(&mut g);
                let x = place(&mut g, "Grizzly Bears", A, GY);
                let a = place(&mut g, "Sol Ring", A, if flag { Hand } else { BF });
                spell(&mut g, c, vec![O(x)]);
                g.move_object_by_effect(a, if flag { BF } else { GY })
                    .unwrap();
                resolve(&mut g);
                assert_eq!(hand(&g, A), 1 + flag as usize)
            }
            53484 => {
                let c3 = PlayerId(2);
                g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
                g.turn.active_player = if flag { A } else { B };
                g.turn.phase = Phase::FirstMain;
                for p in [A, B, c3] {
                    for _ in 0..if p == c3 { 1 } else { 2 } {
                        place(&mut g, "Forest", p, BF);
                        place(&mut g, "Grizzly Bears", p, BF);
                        place(&mut g, "Forest", p, Hand);
                    }
                }
                spell(&mut g, c, vec![]);
                pop(&mut g, &mut d);
                let order = if flag { [A, B] } else { [B, A] };
                let choices = d
                    .seats
                    .into_iter()
                    .filter(|(p, _)| *p != c3)
                    .collect::<Vec<_>>();
                let expected = [10, 8, 6]
                    .into_iter()
                    .flat_map(|size| order.map(|p| (p, size)))
                    .collect::<Vec<_>>();
                assert_eq!(choices, expected);
                assert_eq!(g.battlefield.len(), 6);
                assert_eq!((hand(&g, A), hand(&g, B)), (1, 1));
            }
            53482 | 53483 => {
                let p = if flag { A } else { B };
                g.turn.active_player = p;
                place(&mut g, "Forest", A, BF);
                place(&mut g, "Forest", A, Hand);
                place(&mut g, "Mayhem Devil", A, BF);
                place(&mut g, "Glint-Horn Buccaneer", A, BF);
                spell(&mut g, c, vec![]);
                pop(&mut g, &mut d);
                assert!(g.stack.is_empty());
                assert!(g.battlefield.is_empty());
                assert_eq!(hand(&g, A), 0);
                d.ts = vec![P(B)];
                // Devil sees the land and both creatures. Buccaneer is gone for discard.
                assert_eq!(drain(&mut g, &mut d), 3);
                for _ in 0..3 {
                    resolve(&mut g);
                }
                assert_eq!(life(&g, B), 17);
            }
            53501 => {
                let x = creature(&mut g, "Witness", 2, 2);
                let y = creature(&mut g, "Idle", 2, 2);
                hit(&mut g, x, A, if flag { A } else { B });
                spell(&mut g, c, vec![]);
                resolve(&mut g);
                assert_eq!(life(&g, if flag { A } else { B }), 18);
                assert_eq!(hand(&g, A), 1);
                assert!(g.battlefield.contains(&y));
            }
            53540 => {
                let x = creature(&mut g, "Old", 2, 2);
                spell(&mut g, c, vec![]);
                resolve(&mut g);
                let y = creature(&mut g, "Late", 2, 2);
                if flag {
                    fund(&mut g, "1");
                }
                assert_eq!((count(&g, x), count(&g, y)), (flag as usize, 0))
            }
            53542..=53545 => {
                let s = g.create_object_from_definition(&c.def, B, BF);
                let p = if flag { A } else { B };
                let n = match c.id {
                    53542 => {
                        let x = place(&mut g, "Lightning Bolt", p, Stack);
                        g.push_to_stack(StackEntry::new(x, p).with_targets(vec![P(B)]));
                        resolve(&mut g);
                        3
                    }
                    53545 => {
                        let x = place(
                            &mut g,
                            if flag { "Grizzly Bears" } else { "Hill Giant" },
                            A,
                            BF,
                        );
                        attack(&mut g, &[x]);
                        combat(&mut g, &mut d);
                        if flag { 2 } else { 3 }
                    }
                    _ => {
                        let x = place(&mut g, "Deathbringer Thoctar", p, BF);
                        let (i, e) = g
                            .current_abilities(x)
                            .unwrap()
                            .into_iter()
                            .enumerate()
                            .find_map(|(i, a)| match a.kind {
                                AbilityKind::Activated(t) => Some((i, t.effects)),
                                _ => None,
                            })
                            .unwrap();
                        g.push_to_stack(
                            StackEntry::ability(x, p, e)
                                .with_ability_index(i)
                                .with_targets(vec![P(B)]),
                        );
                        if c.id == 53544 {
                            g.move_object_by_effect(x, Exile).unwrap();
                        }
                        resolve(&mut g);
                        1
                    }
                };
                assert_eq!(life(&g, B), 20 - n);
                drain(&mut g, &mut d);
                let fires = flag || c.id == 53545;
                assert_eq!(g.stack.len(), fires as usize);
                if fires {
                    resolve(&mut g);
                }
                assert_eq!(g.counter_count(s, Plus), if fires { n as u32 } else { 0 });
            }
            53567 => {
                let x = put(&mut g, c);
                if flag {
                    fund(&mut g, "3");
                }
                assert_eq!(count(&g, x), flag as usize);
                g.move_object_by_effect(x, GY).unwrap();
                d.ts = vec![P(B)];
                drain(&mut g, &mut d);
                resolve(&mut g);
                assert_eq!(life(&g, B), 15)
            }
            53594 => {
                let s = place(&mut g, "Xenograft", A, BF);
                g.set_chosen_creature_type(s, if flag { Subtype::Elf } else { Subtype::Knight });
                let x = place(&mut g, "Grizzly Bears", A, GY);
                spell(&mut g, c, vec![O(x)]);
                resolve(&mut g);
                assert_eq!(tokens(&g).len(), 2 * flag as usize);
            }
            53610 => {
                let x = place(&mut g, "Brion Stoutarm", A, BF);
                g.remove_summoning_sickness(x);
                let n = if flag { 4 } else { 2 };
                let a = creature(&mut g, "Sacrifice", n, n);
                let b = creature(&mut g, "Other", 1, 1);
                fund(&mut g, "r");
                d.pick = vec![a];
                d.ts = vec![P(B)];
                let ac = action(&g, x);
                act(&mut g, A, ac, &mut d).unwrap();
                assert!(!g.battlefield.contains(&a));
                let t = g.stack[0].target_id();
                let s = g.create_object_from_definition(&c.def, A, Stack);
                g.push_to_stack(
                    StackEntry::new(s, A)
                        .with_chosen_modes(Some(vec![0]))
                        .with_targets(vec![O(t)]),
                );
                d.no = true;
                pop(&mut g, &mut d);
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g);
                assert_eq!(life(&g, B), 20 - n);
                resolve(&mut g);
                assert_eq!(life(&g, B), 20 - 2 * n);
                assert!(g.battlefield.contains(&b))
            }
            53632 | 53633 => {
                let a = place(&mut g, "Sol Ring", B, BF);
                let b = place(&mut g, "Bonesplitter", B, BF);
                if flag && c.id == 53633 {
                    g.turn.phase = Phase::Combat;
                    g.turn.step = Some(Step::BeginCombat);
                }
                d.ts = vec![O(a), O(b)];
                cast(&mut g, c, "2ww", &mut d);
                assert_eq!(g.stack[0].targets, d.ts);
                if flag && c.id == 53632 {
                    let x = g.new_object_id();
                    let obj = ironsmith::Object::spell_copy_of(
                        g.object(g.stack[0].target_id()).unwrap(),
                        x,
                        A,
                    );
                    g.add_object(obj);
                    g.push_to_stack(StackEntry::new(x, A).with_targets(d.ts.clone()));
                }
                resolve(&mut g);
                assert!(!g.battlefield.contains(&a));
                assert_eq!(g.battlefield.contains(&b), flag);
                assert_eq!(g.objects_in_zone(Exile).len(), if flag { 1 } else { 2 });
            }
            53643..=53645 => {
                let n = if c.id == 53643 {
                    8
                } else if flag {
                    5
                } else {
                    1
                };
                let mut ts = vec![];
                let number = if c.id == 53643 { 1 } else { 10 / n };
                for _ in 0..number {
                    let x = creature(&mut g, "Witness", n, n);
                    ts.push(O(g.move_object_by_effect(x, GY).unwrap()));
                }
                if c.id == 53643 {
                    ts.push(O(place(&mut g, "Mortivore", A, GY)));
                } else {
                    for _ in 0..3 {
                        ts.push(O(place(
                            &mut g,
                            if c.id == 53645 {
                                "Arcbound Worker"
                            } else {
                                "Ornithopter"
                            },
                            A,
                            GY,
                        )));
                    }
                }
                let id = spell(&mut g, c, ts.clone());
                let r = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                    &g,
                    c.def.spell_effect.as_ref().unwrap(),
                    A,
                    Some(id),
                    None,
                );
                g.stack[0].target_assignments =
                    ironsmith::game_loop::build_target_assignments(&r, &ts, 0).unwrap();
                if flag && c.id == 53643 {
                    place(&mut g, "Grizzly Bears", B, GY);
                }
                resolve(&mut g);
                let illegal = flag && c.id == 53643;
                assert_eq!(g.battlefield.len(), if illegal { 0 } else { ts.len() });
                assert_eq!(g.objects_in_zone(Exile).len(), (!illegal) as usize);
            }
            53670 => {
                g.create_object_from_definition(&c.def, B, BF);
                let x = place(&mut g, "Grave Titan", A, BF);
                g.write_life_total(A, if flag { 1 } else { 2 });
                let mut q = attack(&mut g, &[x]);
                stack(&mut g, &mut q, &mut d);
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g);
                assert_eq!(life(&g, B), 21);
                assert!(tokens(&g).is_empty());
                check_and_apply_sbas(&mut g, &mut q).unwrap();
                assert_eq!(g.player(A).unwrap().has_lost, flag);
                if !flag {
                    resolve(&mut g);
                    assert_eq!(tokens(&g).len(), 2);
                }
            }
            53688 => {
                let x = place(&mut g, "Hill Giant", A, BF);
                if flag {
                    place(&mut g, "Hill Giant", B, BF);
                }
                let s = place(&mut g, "Pyroclasm", B, Stack);
                g.push_to_stack(StackEntry::new(s, B));
                spell(&mut g, c, vec![O(s)]);
                resolve(&mut g);
                resolve(&mut g);
                assert_eq!(g.damage_on(x), 0);
                assert_eq!(life(&g, B), if flag { 16 } else { 18 })
            }
            53701 => {
                let faces = subject(&json!({"route":"fire-ice","faces":["Fire","Ice"]}));
                for f in &faces {
                    g.register_linked_face_definition(f);
                }
                g.create_object_from_definition(&faces[0], B, Hand);
                place(&mut g, "Forest", A, BF);
                spell(&mut g, c, vec![P(B)]);
                d.last = flag;
                pop(&mut g, &mut d);
                assert_eq!(
                    g.stack.len(),
                    1,
                    "split copy last={flag}, options {:?} selections {:?}",
                    d.opts,
                    d.seats
                );
                assert_eq!(
                    g.object(g.stack[0].target_id()).unwrap().name,
                    if flag { "Ice" } else { "Fire" }
                );
                assert_eq!(hand(&g, B), 1);
            }
            53710 | 53847 => {
                let x = place(&mut g, "Hill Giant", B, BF);
                d.pick = vec![x];
                if c.id == 53710 {
                    spell(&mut g, c, vec![]);
                } else {
                    let a = put(&mut g, c);
                    activate(&mut g, a, vec![]);
                }
                pop(&mut g, &mut d);
                if flag {
                    let y = creature(&mut g, "Witness", 3, 3);
                    effect(
                        &mut g,
                        x,
                        B,
                        Effect::deal_damage(2, ChooseSpec::SpecificObject(y)),
                    );
                    assert_eq!(g.damage_on(y), 2);
                }
                let n = if c.id == 53710 { 22 } else { 20 };
                hit(&mut g, x, B, A);
                assert_eq!(life(&g, A), n);
                hit(&mut g, x, B, A);
                assert_eq!(life(&g, A), n - 2);
            }
            53730 => {
                let n = if flag { -3 } else { 3 };
                g.write_life_total(A, n);
                let x = g.create_object_from_definition(&c.faces[1], A, Stack);
                g.push_to_stack(StackEntry::new(x, A).with_targets(vec![P(B)]));
                resolve(&mut g);
                assert_eq!((life(&g, A), life(&g, B)), (2 * n, 10))
            }
            53739 => {
                for n in [
                    "Sol Ring",
                    "Grizzly Bears",
                    "Isamaru, Hound of Konda",
                    "Forest",
                    "Snow-Covered Island",
                ] {
                    place(&mut g, n, A, GY);
                }
                if flag {
                    place(&mut g, "Fervor", A, GY);
                }
                spell(&mut g, c, vec![]);
                resolve(&mut g);
                assert_eq!(g.battlefield.len(), 3 + flag as usize);
                assert_eq!(life(&g, A), 11 - 3 * flag as i32);
            }
            53746 | 53747 => {
                let x = place(&mut g, "Grizzly Bears", A, GY);
                let y = place(&mut g, "Fervor", A, GY);
                let both = c.id == 53746 || flag;
                d.m = if both { vec![0, 1] } else { vec![0] };
                d.ts = if both { vec![O(x), O(y)] } else { vec![O(x)] };
                cast(&mut g, c, "2g", &mut d);
                assert_eq!(g.stack[0].chosen_modes.as_ref(), Some(&d.m));
                d.m = vec![1];
                if c.id == 53746 {
                    g.move_object_by_effect(if flag { x } else { y }, Exile)
                        .unwrap();
                }
                pop(&mut g, &mut d);
                assert_eq!(
                    hand(&g, A),
                    if c.id == 53747 && flag { 2 } else { 1 },
                    "creature removed {flag}"
                );
                assert!(
                    g.objects_in_zone(Hand)
                        .into_iter()
                        .any(|z| g.object(z).unwrap().name
                            == if c.id == 53746 && flag {
                                "Fervor"
                            } else {
                                "Grizzly Bears"
                            })
                )
            }
            53807 => {
                let x = put(&mut g, c);
                let y = place(&mut g, "Hill Giant", B, BF);
                g.remove_summoning_sickness(x);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                let mut co = CombatState::default();
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::apply_attacker_declarations_with_dm(
                    &mut g,
                    &mut co,
                    &mut q,
                    &[AttackerDeclaration {
                        creature: x,
                        target: AttackTarget::Player(B),
                    }],
                    &mut d,
                )
                .unwrap();
                g.combat = Some(co);
                stack(&mut g, &mut q, &mut d);
                drain(&mut g, &mut d);
                pop(&mut g, &mut d);
                assert_eq!(g.current_power(x), Some(3));
                block(&mut g, x, Some(y));
                if flag {
                    change(
                        &mut g,
                        y,
                        Modification::ModifyPowerToughness {
                            power: -2,
                            toughness: 0,
                        },
                    );
                }
                combat(&mut g, &mut d);
                assert_eq!(g.damage_on(x), if flag { 1 } else { 3 });
                assert_eq!(life(&g, B), 20)
            }
            53845 | 53846 => {
                let x = put(&mut g, c);
                let z = place(&mut g, "Lightning Bolt", A, Hand);
                if flag {
                    g.player_mut(B)
                        .unwrap()
                        .mana_pool
                        .add(ManaSymbol::Colorless, 1);
                }
                let legal = ironsmith::compute_legal_actions(&g, A).unwrap();
                assert!(
                    !legal
                        .iter()
                        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==z))
                );
                let a = legal.into_iter().find(|a|matches!(a,
                    LegalAction::ActivateManaAbility{source,..}|LegalAction::ActivateAbility{source,..}if *source==x)).expect("Cave activation at priority");
                act(&mut g, A, a, &mut d).unwrap();
                if !g.stack.is_empty() {
                    pop(&mut g, &mut d);
                }
                assert!(g.is_tapped(x));
                assert_eq!(g.player(A).unwrap().mana_pool.total(), (!flag) as u32);
                assert_eq!(g.player(B).unwrap().mana_pool.total(), 0);
            }
            53863 => {
                let x = put(&mut g, c);
                let y = place(&mut g, "Rescuer Sphinx", A, Stack);
                d.pick = vec![x];
                d.m = vec![usize::from(flag)];
                d.last = flag;
                g.push_to_stack(StackEntry::new(y, A));
                pop(&mut g, &mut d);
                assert_eq!(hand(&g, A), 1);
                let z = g.battlefield[0];
                assert_eq!(
                    g.counter_count(z, Plus)
                        + g.object_has_ability(z, &StaticAbility::haste()) as u32,
                    2
                )
            }
            53864 => {
                put(&mut g, c);
                let x = creature(&mut g, "Witness", 2, 2);
                place(&mut g, "Furnace of Rath", A, BF);
                d.ts = vec![O(x)];
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                stack(&mut g, &mut q, &mut d);
                pop(&mut g, &mut d);
                attack(&mut g, &[x]);
                d.last = flag;
                d.opts.clear();
                combat(&mut g, &mut d);
                assert!(d.opts.contains(&B));
                assert_eq!(life(&g, B), 20);
                assert!(matches!(tokens(&g).len(), 2 | 4));
            }
            53872 => {
                let x = put(&mut g, c);
                change(
                    &mut g,
                    x,
                    Modification::AddCardTypes(vec![CardType::Creature]),
                );
                if flag {
                    change(
                        &mut g,
                        x,
                        Modification::AddAbility(StaticAbility::lifelink()),
                    );
                }
                let n = g.current_power(x).unwrap();
                attack(&mut g, &[x]);
                combat(&mut g, &mut d);
                assert_eq!(g.player(B).unwrap().poison_counters, 2);
                assert_eq!(life(&g, A), 20 + n * flag as i32);
            }
            53882 => {
                let x = place(&mut g, if flag { "Opt" } else { "Shock" }, B, Hand);
                g.turn.priority_player = Some(B);
                place(&mut g, "Island", B, Library);
                g.player_mut(B).unwrap().mana_pool.add(
                    if flag {
                        ManaSymbol::Blue
                    } else {
                        ManaSymbol::Red
                    },
                    1,
                );
                let a = ironsmith::compute_legal_actions(&g, B)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
                    .unwrap();
                act(&mut g, B, a, &mut d).unwrap();
                resolve(&mut g);
                let y = place(&mut g, "Lightning Bolt", B, Stack);
                g.push_to_stack(StackEntry::new(y, B).with_targets(vec![P(A)]));
                g.turn.priority_player = Some(A);
                let z = g.create_object_from_definition(&c.def, A, Hand);
                fund(&mut g, "r");
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==z));
                assert_eq!(a.is_some(), flag);
                if let Some(a) = a {
                    d.ts = vec![O(y)];
                    act(&mut g, A, a, &mut d).unwrap();
                    assert_eq!(g.stack[1].targets, d.ts);
                }
            }
            53894 | 53905 => {
                let x = if c.id == 53894 {
                    let id = g.create_object_from_definition(&c.def, A, Hand);
                    let x = g.move_object_by_effect(id, BF).unwrap();
                    g.set_summoning_sick(x);
                    x
                } else {
                    cast(&mut g, c, "gu", &mut d);
                    assert!(g.stack[0].targets.is_empty());
                    resolve(&mut g);
                    creature(&mut g, "Late", 2, 2)
                };
                let z = place(&mut g, "Sol Ring", A, Hand);
                fund(&mut g, "1");
                let a = action(&g, z);
                if c.id == 53905 && flag {
                    d.ts = vec![O(x)];
                }
                d.no = c.id == 53905 && !flag;
                act(&mut g, A, a, &mut d).unwrap();
                assert_eq!(g.stack.len(), 2);
                if c.id == 53905 {
                    if flag {
                        assert_eq!(g.stack[1].targets, d.ts);
                    }
                    pop(&mut g, &mut d);
                    assert_eq!(g.counter_count(x, Plus), flag as u32);
                } else {
                    pop(&mut g, &mut d);
                    assert_eq!(g.current_power(x), Some(3));
                    if flag {
                        change(&mut g, x, Modification::AddAbility(StaticAbility::haste()));
                    }
                    assert_eq!(ironsmith::can_attack(g.object(x).unwrap(), &g), flag);
                }
            }
            53901 | 53902 => {
                let x = creature(&mut g, "Attacker", 3, 3);
                attack(&mut g, &[x]);
                let y = if flag {
                    let y = place(&mut g, "Grizzly Bears", B, BF);
                    block(&mut g, x, Some(y));
                    y
                } else {
                    block(&mut g, x, None);
                    let y = place(&mut g, "Grizzly Bears", B, BF);
                    let co = g.combat.as_mut().unwrap();
                    co.blockers.insert(x, vec![y]);
                    co.remember_blocked_attackers();
                    y
                };
                spell(&mut g, c, vec![O(y)]);
                resolve(&mut g);
                assert!(!g.battlefield.contains(&y));
                assert_eq!(g.object_has_ability(x, &StaticAbility::trample()), flag)
            }
            53915 | 53917 => {
                let x = put(&mut g, c);
                let n = g.current_toughness(x).unwrap();
                attack(&mut g, &[x]);
                g.combat = None;
                step(&mut g, Step::End);
                assert_eq!(g.stack.len(), 1);
                if flag {
                    g.move_object_by_effect(x, if c.id == 53915 { Exile } else { Hand })
                        .unwrap();
                }
                resolve(&mut g);
                assert_eq!(tokens(&g).len(), if flag { 0 } else { n as usize });
                assert_eq!(hand(&g, A), (!(flag && c.id == 53915)) as usize);
            }
            53920 => {
                let x = creature(&mut g, "Rider", 2, 2);
                spell(&mut g, c, vec![O(x)]);
                resolve(&mut g);
                g.next_turn();
                let y = if flag {
                    let a = g.move_object_by_effect(x, Exile).unwrap();
                    g.move_object_by_effect(a, BF).unwrap()
                } else {
                    x
                };
                assert_eq!(g.current_power(y), Some(if flag { 2 } else { 4 }));
                assert_eq!(
                    g.object_has_ability(y, &StaticAbility::horsemanship()),
                    !flag
                )
            }
            53984 => {
                let y = creature(&mut g, "Haunted", 2, 2);
                let x = place(&mut g, "Blind Hunter", A, BF);
                g.move_object_by_effect(x, GY).unwrap();
                d.ts = vec![O(y)];
                drain(&mut g, &mut d);
                pop(&mut g, &mut d);
                let z = g.objects_in_zone(Exile)[0];
                if flag {
                    let s = g.create_object_from_definition(&c.def, A, Stack);
                    g.push_to_stack(StackEntry::new(s, A));
                    resolve(&mut g);
                    d.ts = vec![O(z)];
                    drain(&mut g, &mut d);
                    resolve(&mut g);
                    assert_eq!(g.objects_in_zone(Library).len(), 1);
                }
                g.move_object_by_effect(y, GY).unwrap();
                d.ts = vec![P(B)];
                assert_eq!(drain(&mut g, &mut d), (!flag) as usize);
            }
            54003 | 54004 => {
                let x = creature(&mut g, "Attacker", 3, 3);
                if flag {
                    change(
                        &mut g,
                        x,
                        Modification::AddAbility(StaticAbility::indestructible()),
                    );
                }
                let s = g.create_object_from_definition(&c.def, B, Stack);
                g.push_to_stack(StackEntry::new(s, B));
                resolve(&mut g);
                attack(&mut g, &[x]);
                combat(&mut g, &mut d);
                drain(&mut g, &mut d);
                resolve(&mut g);
                assert_eq!(g.battlefield.contains(&x), flag);
                assert_eq!(tokens(&g).len(), 1);
                assert_eq!(g.current_controller(tokens(&g)[0]).unwrap(), B);
            }
            54025 | 54027 | 54028 => {
                let x = put(&mut g, c);
                fill(&mut g);
                let one = flag;
                let z = place(
                    &mut g,
                    if one {
                        "Three Steps Ahead"
                    } else {
                        "Mystic Confluence"
                    },
                    A,
                    Hand,
                );
                fund(&mut g, "4uuu");
                d.m = vec![2; if one { 1 } else { 3 }];
                d.riku = true;
                let a = action(&g, z);
                act(&mut g, A, a, &mut d).unwrap();
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(d.m.as_slice()));
                assert_eq!(
                    d.menus.len(),
                    2,
                    "Riku announcements {:?}, menus {:?}",
                    g.stack[1].chosen_modes,
                    d.menus
                );
                let n = if one { 1 } else { 3 };
                assert_eq!(d.menus[1], (n, false));
                pop(&mut g, &mut d);
                assert_eq!(g.counter_count(x, Plus), (!one) as u32);
                assert_eq!(tokens(&g).len(), (!one) as usize);
                assert_eq!(g.objects_in_zone(Exile).len(), 1);
            }
            54034 => {
                put(&mut g, c);
                fund(&mut g, "gu");
                let z = place(&mut g, "Walking Ballista", A, Hand);
                let n = if flag { 2 } else { 3 };
                d.x_value = Some(n);
                fund(&mut g, if flag { "4" } else { "6" });
                let a = action(&g, z);
                act(&mut g, A, a, &mut d).unwrap();
                assert_eq!(g.stack[0].x_value, Some(n));
                resolve(&mut g);
                let original = *g.battlefield.last().unwrap();
                assert_eq!(g.counter_count(original, Plus), n as u32);
                drain(&mut g, &mut d);
                pop(&mut g, &mut d);
                assert_eq!(tokens(&g).len(), 1);
                assert_eq!(g.counter_count(tokens(&g)[0], Plus), 0);
            }
            _ => unreachable!(),
        }
    }
}
